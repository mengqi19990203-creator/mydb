use crate::keychain;
use futures_util::StreamExt;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::time::Duration;
use tauri::ipc::Channel;
use tauri::State;

use super::AppState;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AiChatMessage {
    pub role: String,
    pub content: String,
}

#[derive(Debug, Clone, Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct AiUsage {
    pub input_tokens: Option<u32>,
    pub output_tokens: Option<u32>,
}

impl AiUsage {
    fn into_option(self) -> Option<Self> {
        if self.input_tokens.is_none() && self.output_tokens.is_none() {
            None
        } else {
            Some(self)
        }
    }
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AiStreamEvent {
    /// Currently only "delta" events are emitted; the command result carries
    /// the final text, usage and cancellation state.
    pub kind: String,
    pub text: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AiStreamResult {
    pub text: String,
    pub usage: Option<AiUsage>,
    pub cancelled: bool,
}

const KEYCHAIN_ID: &str = "mydb-ai";

fn provider_name(provider: &str) -> &str {
    match provider {
        "anthropic" => "Claude",
        "openai" => "OpenAI",
        "deepseek" => "DeepSeek",
        "ollama" => "Ollama",
        _ => "自定义 OpenAI 兼容服务",
    }
}

fn normalized_base_url(base_url: &str) -> String {
    base_url.trim().trim_end_matches('/').to_string()
}

/// Keeps API keys and database context off plaintext public networks. HTTPS is
/// always allowed; HTTP is only accepted for loopback / RFC 1918 / IPv6 ULA
/// endpoints, which covers local Ollama and self-hosted LAN gateways.
fn validate_base_url(base_url: &str) -> Result<(), String> {
    let url = reqwest::Url::parse(base_url).map_err(|_| {
        "Base URL 必须是完整的 http(s) 地址，例如 https://api.example.com/v1".to_string()
    })?;
    match url.scheme() {
        "https" => Ok(()),
        "http" if is_local_or_private_host(url.host_str().unwrap_or_default()) => Ok(()),
        "http" => Err(
            "为避免 API Key、SQL 与数据库上下文在公网明文传输，HTTP Base URL 只允许本机或内网地址（localhost、127.0.0.1、10./172.16./192.168. 等）；公网端点请改用 HTTPS"
                .to_string(),
        ),
        scheme => Err(format!("不支持的 Base URL 协议: {scheme}")),
    }
}

fn is_local_or_private_host(host: &str) -> bool {
    let host = host.trim_start_matches('[').trim_end_matches(']');
    let host = host.to_ascii_lowercase();
    if host == "localhost" || host.ends_with(".localhost") {
        return true;
    }
    match host.parse::<std::net::IpAddr>() {
        Ok(std::net::IpAddr::V4(ip)) => ip.is_loopback() || ip.is_private(),
        Ok(std::net::IpAddr::V6(ip)) => ip.is_loopback() || (ip.segments()[0] & 0xfe00) == 0xfc00,
        Err(_) => false,
    }
}

/// HTTP client shared by the AI commands. Redirects are only followed while
/// they stay on the exact origin (scheme, host and port) of the original
/// request, so a 30x response can neither downgrade an HTTPS endpoint to
/// plaintext HTTP nor forward the API key and SQL to another host.
fn http_client(timeout_seconds: u64) -> Result<reqwest::Client, String> {
    reqwest::Client::builder()
        .timeout(Duration::from_secs(timeout_seconds))
        .redirect(reqwest::redirect::Policy::custom(|attempt| {
            let Some(original) = attempt.previous().first() else {
                return attempt.error(std::io::Error::new(
                    std::io::ErrorKind::PermissionDenied,
                    "AI 端点返回了无法校验的跳转",
                ));
            };
            if redirect_allowed(original, attempt.url()) {
                attempt.follow()
            } else {
                attempt.error(std::io::Error::new(
                    std::io::ErrorKind::PermissionDenied,
                    "AI 端点不允许跨域或降级跳转",
                ))
            }
        }))
        .build()
        .map_err(|error| format!("创建 AI 请求失败：{error}"))
}

fn redirect_allowed(original: &reqwest::Url, next: &reqwest::Url) -> bool {
    original.scheme() == next.scheme()
        && original.host_str() == next.host_str()
        && original.port_or_known_default() == next.port_or_known_default()
}

/// API keys are scoped by provider and Base URL so switching providers no
/// longer reuses another service's key. The URL is hashed to keep the keychain
/// account short and avoid storing the endpoint verbatim in its name.
fn api_key_kind(provider: &str, base_url: &str) -> String {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for byte in normalized_base_url(base_url).as_bytes() {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    format!(
        "api-key:{}:{hash:016x}",
        provider.trim().to_ascii_lowercase()
    )
}

fn load_api_key(provider: &str, base_url: &str) -> Result<Option<String>, String> {
    let provider = provider.trim().to_ascii_lowercase();
    if provider == "ollama" {
        return Ok(None);
    }
    let kind = api_key_kind(&provider, base_url);
    if let Some(key) = keychain::load(KEYCHAIN_ID, &kind)? {
        if !key.trim().is_empty() {
            return Ok(Some(key));
        }
    }
    Ok(None)
}

fn endpoint(provider: &str, base_url: &str) -> String {
    let base = normalized_base_url(base_url);
    if provider == "anthropic" {
        if base.ends_with("/v1") {
            format!("{base}/messages")
        } else {
            format!("{base}/v1/messages")
        }
    } else {
        format!("{base}/chat/completions")
    }
}

fn models_endpoint(provider: &str, base_url: &str) -> String {
    let base = normalized_base_url(base_url);
    if provider == "ollama" {
        let root = base.strip_suffix("/v1").unwrap_or(&base);
        format!("{root}/api/tags")
    } else if provider == "anthropic" {
        if base.ends_with("/v1") {
            format!("{base}/models")
        } else {
            format!("{base}/v1/models")
        }
    } else {
        format!("{base}/models")
    }
}

fn sanitize_error(message: &str, api_key: &str) -> String {
    if api_key.is_empty() {
        message.to_string()
    } else {
        message.replace(api_key, "***")
    }
}

fn normalized_history(history: Option<Vec<AiChatMessage>>) -> Vec<AiChatMessage> {
    history
        .unwrap_or_default()
        .into_iter()
        .filter(|message| {
            matches!(message.role.as_str(), "user" | "assistant")
                && !message.content.trim().is_empty()
                && message.content.len() <= 20_000
        })
        .rev()
        .take(20)
        .collect::<Vec<_>>()
        .into_iter()
        .rev()
        .collect()
}

fn request_messages(
    history: &[AiChatMessage],
    user_prompt: &str,
) -> Vec<Value> {
    let mut messages = history
        .iter()
        .map(|message| {
            json!({
                "role": message.role,
                "content": message.content,
            })
        })
        .collect::<Vec<_>>();
    messages.push(json!({ "role": "user", "content": user_prompt }));
    messages
}

fn text_from_response(provider: &str, body: &Value) -> Result<String, String> {
    if provider == "anthropic" {
        let content = body
            .get("content")
            .and_then(Value::as_array)
            .ok_or_else(|| "Claude 返回格式缺少 content".to_string())?;
        let text = content
            .iter()
            .filter_map(|item| item.get("text").and_then(Value::as_str))
            .collect::<Vec<_>>()
            .join("\n");
        if text.trim().is_empty() {
            return Err("Claude 返回了空内容".to_string());
        }
        return Ok(text);
    }
    let content = body
        .get("choices")
        .and_then(Value::as_array)
        .and_then(|choices| choices.first())
        .and_then(|choice| choice.get("message"))
        .and_then(|message| message.get("content"))
        .ok_or_else(|| "模型返回格式缺少 choices[0].message.content".to_string())?;
    let text = if let Some(text) = content.as_str() {
        text.to_string()
    } else if let Some(parts) = content.as_array() {
        parts
            .iter()
            .filter_map(|part| part.get("text").and_then(Value::as_str))
            .collect::<Vec<_>>()
            .join("\n")
    } else {
        return Err("模型返回了无法识别的 content 格式".to_string());
    };
    let text = text.as_str();
    if text.trim().is_empty() {
        return Err("模型返回了空内容".to_string());
    }
    Ok(text.to_string())
}

fn read_u32(value: Option<&Value>) -> Option<u32> {
    value
        .and_then(Value::as_u64)
        .and_then(|number| u32::try_from(number).ok())
}

fn response_usage(provider: &str, body: &Value) -> AiUsage {
    if provider == "anthropic" {
        AiUsage {
            input_tokens: read_u32(body.pointer("/usage/input_tokens")),
            output_tokens: read_u32(body.pointer("/usage/output_tokens")),
        }
    } else {
        AiUsage {
            input_tokens: read_u32(body.pointer("/usage/prompt_tokens")),
            output_tokens: read_u32(body.pointer("/usage/completion_tokens")),
        }
    }
}

#[tauri::command]
pub async fn ai_save_api_key(
    provider: String,
    base_url: String,
    key: String,
) -> Result<(), String> {
    let provider = provider.trim().to_ascii_lowercase();
    if provider.is_empty() {
        return Err("请先选择 AI 供应商".to_string());
    }
    let kind = api_key_kind(&provider, &base_url);
    let key = key.trim();
    if key.is_empty() {
        keychain::delete(KEYCHAIN_ID, &kind);
        Ok(())
    } else {
        validate_base_url(&base_url)?;
        keychain::store(KEYCHAIN_ID, &kind, key)
    }
}

#[tauri::command]
pub async fn ai_has_api_key(
    provider: String,
    base_url: String,
) -> Result<bool, String> {
    Ok(load_api_key(&provider, &base_url)?.is_some())
}

#[tauri::command]
pub async fn ai_chat(
    provider: String,
    base_url: String,
    model: String,
    system_prompt: String,
    user_prompt: String,
    max_tokens: Option<u32>,
    temperature: Option<f32>,
    timeout_seconds: Option<u64>,
    history: Option<Vec<AiChatMessage>>,
) -> Result<String, String> {
    let provider = provider.trim().to_ascii_lowercase();
    let base_url = base_url.trim();
    let model = model.trim();
    if base_url.is_empty() {
        return Err(format!("请先配置 {} 的 Base URL", provider_name(&provider)));
    }
    validate_base_url(base_url)?;
    if model.is_empty() {
        return Err(format!("请先配置 {} 的模型名称", provider_name(&provider)));
    }
    if user_prompt.trim().is_empty() {
        return Err("请输入需求或 SQL".to_string());
    }
    let api_key = load_api_key(&provider, base_url)?.unwrap_or_default();
    if provider != "ollama" && api_key.is_empty() {
        return Err(format!(
            "请先在设置中填写 {} 的 API Key（当前供应商 / Base URL）",
            provider_name(&provider)
        ));
    }
    let max_tokens = max_tokens.unwrap_or(2048).clamp(64, 8192);
    let temperature = temperature
        .map(|value| value.clamp(0.0, 1.0))
        .unwrap_or(0.2);
    let timeout = timeout_seconds.unwrap_or(120).clamp(15, 600);
    chat_with_key(
        &provider,
        base_url,
        model,
        &system_prompt,
        &user_prompt,
        max_tokens,
        temperature,
        timeout,
        history,
        &api_key,
    )
    .await
}

async fn chat_with_key(
    provider: &str,
    base_url: &str,
    model: &str,
    system_prompt: &str,
    user_prompt: &str,
    max_tokens: u32,
    temperature: f32,
    timeout_seconds: u64,
    history: Option<Vec<AiChatMessage>>,
    api_key: &str,
) -> Result<String, String> {
    let provider = provider.to_string();
    let history = normalized_history(history);
    let messages = request_messages(&history, user_prompt);
    let openai_messages = {
        let mut all = vec![json!({ "role": "system", "content": system_prompt })];
        all.extend(messages.iter().cloned());
        all
    };
    let url = endpoint(&provider, base_url);
    let client = http_client(timeout_seconds)?;

    let request = if provider == "anthropic" {
        client
            .post(&url)
            .header("x-api-key", api_key)
            .header("anthropic-version", "2023-06-01")
            .header("content-type", "application/json")
            .json(&json!({
                "model": model,
                "max_tokens": max_tokens,
                "temperature": temperature,
                "system": system_prompt,
                "messages": messages,
            }))
    } else {
        let mut builder = client
            .post(&url)
            .header("content-type", "application/json")
            .json(&json!({
                "model": model,
                "temperature": temperature,
                "max_tokens": max_tokens,
                "messages": openai_messages,
            }));
        if provider != "ollama" && !api_key.is_empty() {
            builder = builder.bearer_auth(api_key);
        }
        builder
    };

    let response = request.send().await.map_err(|error| {
        let message = if error.is_timeout() {
            format!("{} 请求超时（{timeout_seconds} 秒）", provider_name(&provider))
        } else {
            format!("{} 请求失败：{error}", provider_name(&provider))
        };
        sanitize_error(&message, api_key)
    })?;
    let status = response.status();
    let text = response
        .text()
        .await
        .map_err(|error| format!("读取 AI 响应失败：{error}"))?;
    let text = sanitize_error(&text, api_key);
    if !status.is_success() {
        return Err(format!(
            "{} 返回 {}：{}",
            provider_name(&provider),
            status.as_u16(),
            text.chars().take(1200).collect::<String>()
        ));
    }
    let body: Value = serde_json::from_str(&text)
        .map_err(|error| format!("解析 AI 响应失败：{error}"))?;
    text_from_response(&provider, &body)
}

enum StreamOutcome {
    None,
    Delta(String),
    Done,
}

/// Applies one SSE `data:` payload. Returns a text delta when the provider
/// emitted content, or `Done` for the terminating event.
fn apply_stream_event(
    provider: &str,
    payload: &str,
    usage: &mut AiUsage,
) -> Result<StreamOutcome, String> {
    if payload.is_empty() {
        return Ok(StreamOutcome::None);
    }
    if provider == "anthropic" {
        let value: Value = match serde_json::from_str(payload) {
            Ok(value) => value,
            Err(_) => return Ok(StreamOutcome::None),
        };
        match value.get("type").and_then(Value::as_str).unwrap_or("") {
            "message_start" => {
                usage.input_tokens =
                    read_u32(value.pointer("/message/usage/input_tokens"));
                usage.output_tokens =
                    read_u32(value.pointer("/message/usage/output_tokens"));
            }
            "content_block_delta" => {
                if let Some(text) = value.pointer("/delta/text").and_then(Value::as_str) {
                    if !text.is_empty() {
                        return Ok(StreamOutcome::Delta(text.to_string()));
                    }
                }
            }
            "message_delta" => {
                if let Some(tokens) = read_u32(value.pointer("/usage/output_tokens")) {
                    usage.output_tokens = Some(tokens);
                }
                if let Some(tokens) = read_u32(value.pointer("/usage/input_tokens")) {
                    usage.input_tokens = Some(tokens);
                }
            }
            "message_stop" => return Ok(StreamOutcome::Done),
            "error" => {
                let message = value
                    .pointer("/error/message")
                    .and_then(Value::as_str)
                    .unwrap_or("Claude 流式响应返回错误");
                return Err(message.to_string());
            }
            _ => {}
        }
        return Ok(StreamOutcome::None);
    }

    if payload == "[DONE]" {
        return Ok(StreamOutcome::Done);
    }
    let value: Value = match serde_json::from_str(payload) {
        Ok(value) => value,
        Err(_) => return Ok(StreamOutcome::None),
    };
    if let Some(message) = value.pointer("/error/message").and_then(Value::as_str) {
        return Err(message.to_string());
    }
    if let Some(tokens) = read_u32(value.pointer("/usage/prompt_tokens")) {
        usage.input_tokens = Some(tokens);
    }
    if let Some(tokens) = read_u32(value.pointer("/usage/completion_tokens")) {
        usage.output_tokens = Some(tokens);
    }
    let content = value.pointer("/choices/0/delta/content");
    let delta = match content {
        Some(Value::String(text)) => text.clone(),
        Some(Value::Array(parts)) => parts
            .iter()
            .filter_map(|part| part.get("text").and_then(Value::as_str))
            .collect::<Vec<_>>()
            .join(""),
        _ => String::new(),
    };
    if delta.is_empty() {
        Ok(StreamOutcome::None)
    } else {
        Ok(StreamOutcome::Delta(delta))
    }
}

#[tauri::command]
pub async fn ai_chat_stream(
    state: State<'_, AppState>,
    provider: String,
    base_url: String,
    model: String,
    system_prompt: String,
    user_prompt: String,
    max_tokens: Option<u32>,
    temperature: Option<f32>,
    timeout_seconds: Option<u64>,
    history: Option<Vec<AiChatMessage>>,
    request_id: String,
    on_event: Channel<AiStreamEvent>,
) -> Result<AiStreamResult, String> {
    let provider = provider.trim().to_ascii_lowercase();
    let base_url = base_url.trim().to_string();
    let model = model.trim().to_string();
    if request_id.trim().is_empty() {
        return Err("AI 请求缺少 requestId".to_string());
    }
    if base_url.is_empty() {
        return Err(format!("请先配置 {} 的 Base URL", provider_name(&provider)));
    }
    validate_base_url(&base_url)?;
    if model.is_empty() {
        return Err(format!("请先配置 {} 的模型名称", provider_name(&provider)));
    }
    if user_prompt.trim().is_empty() {
        return Err("请输入需求或 SQL".to_string());
    }
    let api_key = load_api_key(&provider, &base_url)?.unwrap_or_default();
    if provider != "ollama" && api_key.is_empty() {
        return Err(format!(
            "请先在设置中填写 {} 的 API Key（当前供应商 / Base URL）",
            provider_name(&provider)
        ));
    }
    let max_tokens = max_tokens.unwrap_or(2048).clamp(64, 8192);
    let temperature = temperature
        .map(|value| value.clamp(0.0, 1.0))
        .unwrap_or(0.2);
    let timeout = timeout_seconds.unwrap_or(120).clamp(15, 600);
    let history = normalized_history(history);
    let messages = request_messages(&history, &user_prompt);
    let openai_messages = {
        let mut all = vec![json!({ "role": "system", "content": system_prompt })];
        all.extend(messages.iter().cloned());
        all
    };
    let url = endpoint(&provider, &base_url);
    let client = http_client(timeout)?;
    let request = if provider == "anthropic" {
        client
            .post(&url)
            .header("x-api-key", &api_key)
            .header("anthropic-version", "2023-06-01")
            .header("content-type", "application/json")
            .json(&json!({
                "model": model,
                "max_tokens": max_tokens,
                "temperature": temperature,
                "stream": true,
                "system": system_prompt,
                "messages": messages,
            }))
    } else {
        let mut body = json!({
            "model": model,
            "temperature": temperature,
            "max_tokens": max_tokens,
            "stream": true,
            "messages": openai_messages,
        });
        // Only the official OpenAI API is known to return usage on streams.
        if provider == "openai" {
            if let Some(object) = body.as_object_mut() {
                object.insert(
                    "stream_options".to_string(),
                    json!({ "include_usage": true }),
                );
            }
        }
        let mut builder = client
            .post(&url)
            .header("content-type", "application/json")
            .json(&body);
        if provider != "ollama" && !api_key.is_empty() {
            builder = builder.bearer_auth(&api_key);
        }
        builder
    };

    let (cancel_tx, mut cancel_rx) = tokio::sync::watch::channel(false);
    state
        .ai_cancels
        .lock()
        .await
        .insert(request_id.clone(), cancel_tx);

    let result = stream_with_key(
        &provider,
        request,
        timeout,
        &api_key,
        &request_id,
        &on_event,
        &mut cancel_rx,
    )
    .await;

    state.ai_cancels.lock().await.remove(&request_id);
    result
}

async fn stream_with_key(
    provider: &str,
    request: reqwest::RequestBuilder,
    timeout_seconds: u64,
    api_key: &str,
    request_id: &str,
    on_event: &Channel<AiStreamEvent>,
    cancel_rx: &mut tokio::sync::watch::Receiver<bool>,
) -> Result<AiStreamResult, String> {
    let response = request.send().await.map_err(|error| {
        let message = if error.is_timeout() {
            format!("{} 请求超时（{timeout_seconds} 秒）", provider_name(provider))
        } else {
            format!("{} 请求失败：{error}", provider_name(provider))
        };
        sanitize_error(&message, api_key)
    })?;
    let status = response.status();
    if !status.is_success() {
        let text = response
            .text()
            .await
            .map_err(|error| format!("读取 AI 响应失败：{error}"))?;
        return Err(sanitize_error(
            &format!(
                "{} 返回 {}：{}",
                provider_name(provider),
                status.as_u16(),
                text.chars().take(1200).collect::<String>()
            ),
            api_key,
        ));
    }

    let send_delta = |delta: String| -> Result<(), String> {
        on_event
            .send(AiStreamEvent {
                kind: "delta".to_string(),
                text: Some(delta),
            })
            .map_err(|error| format!("发送 AI 输出失败：{error}"))
    };

    // OpenAI-compatible services occasionally ignore `stream: true` and return
    // a normal JSON body. Fall back to the non-streaming parser instead of
    // reporting an empty stream.
    let content_type = response
        .headers()
        .get(reqwest::header::CONTENT_TYPE)
        .and_then(|value| value.to_str().ok())
        .unwrap_or("")
        .to_ascii_lowercase();
    if content_type.contains("application/json") {
        let text = response
            .text()
            .await
            .map_err(|error| format!("读取 AI 响应失败：{error}"))?;
        let text = sanitize_error(&text, api_key);
        let body: Value = serde_json::from_str(&text)
            .map_err(|error| format!("解析 AI 响应失败：{error}"))?;
        let reply = text_from_response(provider, &body)?;
        let usage = response_usage(provider, &body);
        send_delta(reply.clone())?;
        return Ok(AiStreamResult {
            text: reply,
            usage: usage.into_option(),
            cancelled: false,
        });
    }

    let mut stream = response.bytes_stream();
    let mut buffer = String::new();
    let mut text = String::new();
    let mut usage = AiUsage::default();
    let mut done = false;

    while !done {
        tokio::select! {
            changed = cancel_rx.changed() => {
                if changed.is_ok() && *cancel_rx.borrow() {
                    return Ok(AiStreamResult {
                        text,
                        usage: usage.into_option(),
                        cancelled: true,
                    });
                }
            }
            next = stream.next() => {
                match next {
                    Some(Ok(bytes)) => {
                        buffer.push_str(&String::from_utf8_lossy(&bytes));
                        while let Some(index) = buffer.find('\n') {
                            let line = buffer[..index].trim_end_matches('\r').to_string();
                            buffer.drain(..=index);
                            let Some(payload) = line.strip_prefix("data:") else {
                                continue;
                            };
                            match apply_stream_event(provider, payload.trim(), &mut usage)? {
                                StreamOutcome::Delta(delta) => {
                                    text.push_str(&delta);
                                    send_delta(delta)?;
                                }
                                StreamOutcome::Done => {
                                    done = true;
                                    break;
                                }
                                StreamOutcome::None => {}
                            }
                        }
                    }
                    Some(Err(error)) => {
                        let message = if error.is_timeout() {
                            format!("{} 流式响应超时（{timeout_seconds} 秒）", provider_name(provider))
                        } else {
                            format!("读取 AI 流失败：{error}")
                        };
                        return Err(sanitize_error(&message, api_key));
                    }
                    None => done = true,
                }
            }
        }
    }

    // Some providers end without a trailing newline after the last SSE frame.
    if !done {
        for line in buffer.lines() {
            let Some(payload) = line.trim_end_matches('\r').strip_prefix("data:") else {
                continue;
            };
            match apply_stream_event(provider, payload.trim(), &mut usage)? {
                StreamOutcome::Delta(delta) => {
                    text.push_str(&delta);
                    send_delta(delta)?;
                }
                StreamOutcome::Done | StreamOutcome::None => {}
            }
        }
    }

    if text.trim().is_empty() {
        return Err(format!(
            "{} 返回了空内容（request {request_id}）",
            provider_name(provider)
        ));
    }
    Ok(AiStreamResult {
        text,
        usage: usage.into_option(),
        cancelled: false,
    })
}

#[tauri::command]
pub async fn ai_cancel(
    state: State<'_, AppState>,
    request_id: String,
) -> Result<(), String> {
    let sender = {
        let cancels = state.ai_cancels.lock().await;
        cancels.get(&request_id).cloned()
    };
    if let Some(sender) = sender {
        let _ = sender.send(true);
    }
    Ok(())
}

#[tauri::command]
pub async fn ai_list_models(
    provider: String,
    base_url: String,
) -> Result<Vec<String>, String> {
    let provider = provider.trim().to_ascii_lowercase();
    let base_url = base_url.trim();
    if base_url.is_empty() {
        return Err(format!("请先配置 {} 的 Base URL", provider_name(&provider)));
    }
    validate_base_url(base_url)?;
    let api_key = load_api_key(&provider, base_url)?.unwrap_or_default();
    if provider != "ollama" && api_key.is_empty() {
        return Err(format!(
            "请先在设置中填写 {} 的 API Key（当前供应商 / Base URL）",
            provider_name(&provider)
        ));
    }
    let url = models_endpoint(&provider, base_url);
    let client = http_client(20)?;
    let request = if provider == "anthropic" {
        client
            .get(&url)
            .header("x-api-key", &api_key)
            .header("anthropic-version", "2023-06-01")
    } else {
        let mut builder = client.get(&url);
        if provider != "ollama" && !api_key.is_empty() {
            builder = builder.bearer_auth(&api_key);
        }
        builder
    };
    let response = request.send().await.map_err(|error| {
        let message = if error.is_timeout() {
            format!("获取 {} 模型列表超时", provider_name(&provider))
        } else {
            format!("获取 {} 模型列表失败：{error}", provider_name(&provider))
        };
        sanitize_error(&message, &api_key)
    })?;
    let status = response.status();
    let body: Value = response
        .json()
        .await
        .map_err(|error| format!("解析模型列表失败：{error}"))?;
    if !status.is_success() {
        let detail = sanitize_error(&body.to_string(), &api_key);
        return Err(format!(
            "{} 返回 {}：{}",
            provider_name(&provider),
            status.as_u16(),
            detail.chars().take(800).collect::<String>()
        ));
    }
    let mut names: Vec<String> = if provider == "ollama" {
        body.get("models")
            .and_then(Value::as_array)
            .map(|models| {
                models
                    .iter()
                    .filter_map(|model| {
                        model
                            .get("name")
                            .or_else(|| model.get("model"))
                            .and_then(Value::as_str)
                            .map(str::to_string)
                    })
                    .collect()
            })
            .unwrap_or_default()
    } else {
        body.get("data")
            .and_then(Value::as_array)
            .map(|models| {
                models
                    .iter()
                    .filter_map(|model| model.get("id").and_then(Value::as_str))
                    .map(str::to_string)
                    .collect()
            })
            .unwrap_or_default()
    };
    names.sort();
    names.dedup();
    names.truncate(300);
    if names.is_empty() {
        return Err(format!(
            "{} 没有返回可用模型",
            provider_name(&provider)
        ));
    }
    Ok(names)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builds_provider_endpoints() {
        assert_eq!(
            endpoint("anthropic", "https://api.anthropic.com"),
            "https://api.anthropic.com/v1/messages"
        );
        assert_eq!(
            endpoint("anthropic", "https://api.anthropic.com/v1/"),
            "https://api.anthropic.com/v1/messages"
        );
        assert_eq!(
            endpoint("openai", "https://api.openai.com/v1/"),
            "https://api.openai.com/v1/chat/completions"
        );
        assert_eq!(
            endpoint("ollama", "http://127.0.0.1:11434/v1"),
            "http://127.0.0.1:11434/v1/chat/completions"
        );
    }

    #[test]
    fn builds_model_endpoints() {
        assert_eq!(
            models_endpoint("ollama", "http://127.0.0.1:11434/v1"),
            "http://127.0.0.1:11434/api/tags"
        );
        assert_eq!(
            models_endpoint("anthropic", "https://api.anthropic.com"),
            "https://api.anthropic.com/v1/models"
        );
        assert_eq!(
            models_endpoint("openai", "https://api.openai.com/v1/"),
            "https://api.openai.com/v1/models"
        );
    }

    #[test]
    fn rejects_plaintext_http_outside_local_and_private_networks() {
        for allowed in [
            "https://api.deepseek.com/v1",
            "https://api.anthropic.com",
            "http://127.0.0.1:11434/v1",
            "http://localhost:8000/v1",
            "http://ollama.localhost:11434/v1",
            "http://[::1]:8000",
            "http://192.168.1.20:8000/v1",
            "http://10.0.0.5:8000",
            "http://172.16.4.9:8000",
            "http://[fd00::1]:8000/v1",
        ] {
            assert!(
                validate_base_url(allowed).is_ok(),
                "{allowed} should be allowed"
            );
        }
        for rejected in [
            "http://api.example.com/v1",
            "http://203.0.113.10:8000",
            "http://[2001:db8::1]:8000",
            "ftp://example.com",
            "api.example.com/v1",
            "",
        ] {
            assert!(
                validate_base_url(rejected).is_err(),
                "{rejected} should be rejected"
            );
        }
    }

    #[test]
    fn redirects_must_stay_on_the_original_origin() {
        let base = reqwest::Url::parse("https://api.example.com/v1/chat").unwrap();
        for allowed in [
            "https://api.example.com/v2/chat",
            "https://api.example.com/v1/chat/",
        ] {
            assert!(
                redirect_allowed(&base, &reqwest::Url::parse(allowed).unwrap()),
                "{allowed} should be followed"
            );
        }
        for rejected in [
            // HTTPS -> HTTP downgrade would put the key and SQL on the wire in plaintext.
            "http://api.example.com/v1/chat",
            // A different host or port must not receive the API key.
            "https://evil.example/v1/chat",
            "https://api.example.com:8443/v1/chat",
        ] {
            assert!(
                !redirect_allowed(&base, &reqwest::Url::parse(rejected).unwrap()),
                "{rejected} should stop the redirect"
            );
        }
        let local = reqwest::Url::parse("http://127.0.0.1:11434/api/chat").unwrap();
        assert!(redirect_allowed(
            &local,
            &reqwest::Url::parse("http://127.0.0.1:11434/api/generate").unwrap()
        ));
    }

    #[test]
    fn scopes_api_keys_by_provider_and_base_url() {
        assert_eq!(
            api_key_kind("OpenAI", "https://api.openai.com/v1/"),
            api_key_kind("openai", "https://api.openai.com/v1")
        );
        assert_ne!(
            api_key_kind("openai", "https://api.openai.com/v1"),
            api_key_kind("deepseek", "https://api.deepseek.com/v1")
        );
        assert_ne!(
            api_key_kind("custom", "https://one.example/v1"),
            api_key_kind("custom", "https://two.example/v1")
        );
        assert!(
            api_key_kind("custom", "https://one.example/v1").len() < 80,
            "keychain account stays short"
        );
    }

    #[test]
    fn reads_openai_and_anthropic_text() {
        let openai = serde_json::json!({
            "choices": [{ "message": { "content": "SELECT 1" } }]
        });
        assert_eq!(text_from_response("openai", &openai).unwrap(), "SELECT 1");
        let anthropic = serde_json::json!({
            "content": [{ "type": "text", "text": "SELECT 2" }]
        });
        assert_eq!(text_from_response("anthropic", &anthropic).unwrap(), "SELECT 2");
    }

    #[test]
    fn parses_openai_stream_deltas() {
        let mut usage = AiUsage::default();
        let delta = serde_json::json!({
            "choices": [{ "delta": { "content": "SELECT" } }]
        });
        match apply_stream_event("openai", &delta.to_string(), &mut usage).unwrap() {
            StreamOutcome::Delta(text) => assert_eq!(text, "SELECT"),
            _ => panic!("expected delta"),
        }
        assert!(matches!(
            apply_stream_event("openai", "[DONE]", &mut usage).unwrap(),
            StreamOutcome::Done
        ));
    }

    #[test]
    fn parses_anthropic_stream_deltas_and_usage() {
        let mut usage = AiUsage::default();
        let start = serde_json::json!({
            "type": "message_start",
            "message": { "usage": { "input_tokens": 12, "output_tokens": 0 } }
        });
        apply_stream_event("anthropic", &start.to_string(), &mut usage).unwrap();
        assert_eq!(usage.input_tokens, Some(12));
        let delta = serde_json::json!({
            "type": "content_block_delta",
            "delta": { "type": "text_delta", "text": "1" }
        });
        match apply_stream_event("anthropic", &delta.to_string(), &mut usage).unwrap() {
            StreamOutcome::Delta(text) => assert_eq!(text, "1"),
            _ => panic!("expected delta"),
        }
        let stop = serde_json::json!({
            "type": "message_delta",
            "usage": { "output_tokens": 7 }
        });
        apply_stream_event("anthropic", &stop.to_string(), &mut usage).unwrap();
        assert_eq!(usage.output_tokens, Some(7));
    }

    #[tokio::test]
    #[ignore = "requires MYDB_TEST_AI_KEY / MYDB_TEST_AI_BASE / MYDB_TEST_AI_MODEL"]
    async fn real_ai_chat_regression() {
        let key = std::env::var("MYDB_TEST_AI_KEY").expect("AI key env");
        let base = std::env::var("MYDB_TEST_AI_BASE").expect("AI base env");
        let model = std::env::var("MYDB_TEST_AI_MODEL").expect("AI model env");
        let reply = chat_with_key(
            "deepseek",
            &base,
            &model,
            "You are a connectivity test. Reply with exactly OK.",
            "Reply with exactly OK.",
            16,
            0.2,
            90,
            None,
            &key,
        )
        .await
        .expect("AI chat should succeed");
        assert!(!reply.trim().is_empty());
    }

    #[test]
    fn redacts_api_key_from_errors() {
        assert_eq!(
            sanitize_error("bad key sk-secret", "sk-secret"),
            "bad key ***"
        );
    }
}
