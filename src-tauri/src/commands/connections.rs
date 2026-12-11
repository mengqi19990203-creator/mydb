use super::AppState;
use super::close_connection_transactions;
use super::query_window_uses_connection;
use crate::db::{DatabaseDriver, MySqlDriver, PostgresDriver, SqliteDriver};
use crate::flavor;
use crate::keychain;
use crate::models::{ConnectionConfig, ConnectionGroup, DatabaseObjects, TestConnectionInfo};
use crate::ssh::SshTunnel;
use crate::storage;
use serde::Deserialize;
use std::sync::Arc;
use std::time::Duration;
use tauri::{AppHandle, State};
use tokio::time::timeout;
use uuid::Uuid;

#[tauri::command]
pub async fn list_connections(
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<Vec<ConnectionConfig>, String> {
    let mut connections = storage::load_connections(&app)?;
    let passwords = state.passwords.lock().await;
    let mongo_uri_secrets = state.mongo_uri_secrets.lock().await;
    let ssh_passwords = state.ssh_passwords.lock().await;
    let ssh_key_passphrases = state.ssh_key_passphrases.lock().await;

    for config in &mut connections {
        config.has_password = config.save_password || passwords.contains_key(&config.id);
        config.has_mongo_uri_secret =
            config.save_password || mongo_uri_secrets.contains_key(&config.id);
        config.has_ssh_password =
            config.save_ssh_password || ssh_passwords.contains_key(&config.id);
        config.has_ssh_key_passphrase =
            config.save_ssh_key_passphrase || ssh_key_passphrases.contains_key(&config.id);
    }

    Ok(connections)
}

#[tauri::command]
pub async fn save_connection(
    app: AppHandle,
    state: State<'_, AppState>,
    mut config: ConnectionConfig,
    password: Option<String>,
    mongo_uri_secret: Option<String>,
    ssh_password: Option<String>,
    ssh_key_passphrase: Option<String>,
) -> Result<ConnectionConfig, String> {
    let mut uri_secret = mongo_uri_secret
        .map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty());
    if uri_secret.as_deref().is_some_and(|value| value.contains("******")) {
        return Err("连接串包含脱敏占位符，请重新输入完整连接串".to_string());
    }
    if config.driver == "mongodb" && config.mongo_uri_mode {
        if uri_secret.is_none() {
            let configured = config.mongo_uri.trim().to_string();
            if configured.is_empty() && !config.id.trim().is_empty() {
                uri_secret = password_for(&state, &config, "mongo-uri").await?;
            } else if !configured.contains("******") && mongo_uri_has_secret(&configured) {
                // A full URI imported from JSON keeps its password out of
                // connections.json by moving it into the credential slot.
                uri_secret = Some(configured);
            }
        }
        if let Some(secret) = uri_secret.as_deref() {
            config.mongo_uri = mask_mongo_uri(secret);
            if config.database.trim().is_empty() {
                config.database = mongo_database_from_uri(secret).unwrap_or_default();
            }
        }
    }
    if config.driver == "mongodb" && !config.mongo_uri.trim().is_empty() {
        // Imported / legacy payloads and a mode switch back to host/port must
        // never persist a plaintext password in connections.json.
        config.mongo_uri = mask_mongo_uri(&config.mongo_uri);
    }
    validate_config(&mut config)?;

    if config.id.trim().is_empty() {
        config.id = Uuid::new_v4().to_string();
    }

    let existing = storage::load_connections(&app)?
        .into_iter()
        .find(|item| item.id == config.id);

    apply_password(
        &state,
        &config.id,
        "db",
        password.as_deref(),
        config.save_password,
        existing
            .as_ref()
            .map(|item| item.save_password)
            .unwrap_or(false),
    )
    .await?;

    if config.driver == "mongodb" && config.mongo_uri_mode {
        apply_password(
            &state,
            &config.id,
            "mongo-uri",
            uri_secret.as_deref(),
            config.save_password,
            existing
                .as_ref()
                .map(|item| item.save_password)
                .unwrap_or(false),
        )
        .await?;
    }

    apply_password(
        &state,
        &config.id,
        "ssh",
        ssh_password.as_deref(),
        config.save_ssh_password,
        existing
            .as_ref()
            .map(|item| item.save_ssh_password)
            .unwrap_or(false),
    )
    .await?;

    apply_password(
        &state,
        &config.id,
        "ssh-key",
        ssh_key_passphrase.as_deref(),
        config.save_ssh_key_passphrase,
        existing
            .as_ref()
            .map(|item| item.save_ssh_key_passphrase)
            .unwrap_or(false),
    )
    .await?;

    let mut connections = storage::load_connections(&app)?;
    if let Some(current) = connections.iter_mut().find(|item| item.id == config.id) {
        *current = config.clone();
    } else {
        connections.push(config.clone());
    }
    storage::save_connections(&app, &connections)?;

    config.has_password =
        config.save_password || state.passwords.lock().await.contains_key(&config.id);
    config.has_mongo_uri_secret = config.save_password
        || state
            .mongo_uri_secrets
            .lock()
            .await
            .contains_key(&config.id);
    config.has_ssh_password =
        config.save_ssh_password || state.ssh_passwords.lock().await.contains_key(&config.id);
    config.has_ssh_key_passphrase = config.save_ssh_key_passphrase
        || state
            .ssh_key_passphrases
            .lock()
            .await
            .contains_key(&config.id);

    // Drop the cached pool/tunnel/Redis connection so the next request reconnects.
    state.drivers.lock().await.remove(&config.id);
    state.redis_clients.lock().await.remove(&config.id);
    state.redis_tunnels.lock().await.remove(&config.id);
    state.redis_databases.lock().await.remove(&config.id);
    state.mongo_clients.lock().await.remove(&config.id);
    state.mongo_tunnels.lock().await.remove(&config.id);
    close_connection_transactions(&state, &config.id).await;

    Ok(config)
}

#[tauri::command]
pub async fn clear_connection_secret(
    state: State<'_, AppState>,
    id: String,
    kind: String,
) -> Result<(), String> {
    if !matches!(kind.as_str(), "db" | "mongo-uri" | "ssh" | "ssh-key") {
        return Err("未知的凭据类型".to_string());
    }
    match kind.as_str() {
        "db" => {
            state.passwords.lock().await.remove(&id);
        }
        "mongo-uri" => {
            state.mongo_uri_secrets.lock().await.remove(&id);
        }
        "ssh" => {
            state.ssh_passwords.lock().await.remove(&id);
        }
        "ssh-key" => {
            state.ssh_key_passphrases.lock().await.remove(&id);
        }
        _ => {}
    }
    keychain::delete(&id, &kind);
    Ok(())
}

#[tauri::command]
pub async fn delete_connection(
    app: AppHandle,
    state: State<'_, AppState>,
    id: String,
) -> Result<(), String> {
    let mut connections = storage::load_connections(&app)?;
    connections.retain(|item| item.id != id);
    storage::save_connections(&app, &connections)?;

    state.drivers.lock().await.remove(&id);
    state.redis_clients.lock().await.remove(&id);
    state.redis_tunnels.lock().await.remove(&id);
    state.redis_databases.lock().await.remove(&id);
    state.mongo_clients.lock().await.remove(&id);
    state.mongo_tunnels.lock().await.remove(&id);
    state.passwords.lock().await.remove(&id);
    state.mongo_uri_secrets.lock().await.remove(&id);
    state.ssh_passwords.lock().await.remove(&id);
    state.ssh_key_passphrases.lock().await.remove(&id);
    close_connection_transactions(&state, &id).await;
    keychain::delete(&id, "db");
    keychain::delete(&id, "mongo-uri");
    keychain::delete(&id, "ssh");
    keychain::delete(&id, "ssh-key");

    Ok(())
}

pub(crate) fn connection_read_only(app: &AppHandle, connection_id: &str) -> Result<bool, String> {
    Ok(storage::load_connections(app)?
        .into_iter()
        .find(|item| item.id == connection_id)
        .map(|item| item.read_only)
        .unwrap_or(false))
}

pub(crate) fn ensure_writable(app: &AppHandle, connection_id: &str) -> Result<(), String> {
    if connection_read_only(app, connection_id)? {
        Err("当前连接为只读模式，已阻止写入".to_string())
    } else {
        Ok(())
    }
}

#[tauri::command]
pub async fn close_connection(state: State<'_, AppState>, id: String) -> Result<(), String> {
    state.drivers.lock().await.remove(&id);
    state.redis_clients.lock().await.remove(&id);
    state.redis_tunnels.lock().await.remove(&id);
    state.mongo_clients.lock().await.remove(&id);
    state.mongo_tunnels.lock().await.remove(&id);
    close_connection_transactions(&state, &id).await;
    Ok(())
}

#[tauri::command]
pub async fn set_connection_read_only(
    app: AppHandle,
    state: State<'_, AppState>,
    id: String,
    read_only: bool,
) -> Result<ConnectionConfig, String> {
    let mut connections = storage::load_connections(&app)?;
    let config = connections
        .iter_mut()
        .find(|item| item.id == id)
        .ok_or_else(|| format!("连接不存在: {id}"))?;
    config.read_only = read_only;
    let saved = config.clone();
    storage::save_connections(&app, &connections)?;
    state.drivers.lock().await.remove(&id);
    state.redis_clients.lock().await.remove(&id);
    state.redis_tunnels.lock().await.remove(&id);
    state.mongo_clients.lock().await.remove(&id);
    state.mongo_tunnels.lock().await.remove(&id);
    close_connection_transactions(&state, &id).await;
    Ok(saved)
}

#[tauri::command]
pub async fn duplicate_connection(
    app: AppHandle,
    state: State<'_, AppState>,
    id: String,
    new_name: Option<String>,
    copy_secrets: Option<bool>,
) -> Result<ConnectionConfig, String> {
    let connections = storage::load_connections(&app)?;
    let source = connections
        .iter()
        .find(|item| item.id == id)
        .cloned()
        .ok_or_else(|| format!("连接不存在: {id}"))?;

    let mut config = source.clone();
    config.id = Uuid::new_v4().to_string();
    config.name = new_name
        .map(|name| name.trim().to_string())
        .filter(|name| !name.is_empty())
        .unwrap_or_else(|| format!("{} 副本", source.name));
    config.has_password = false;
    config.has_mongo_uri_secret = false;
    config.has_ssh_password = false;
    config.has_ssh_key_passphrase = false;
    if connections.iter().any(|item| item.name == config.name) {
        return Err("连接名称已存在".to_string());
    }

    if copy_secrets.unwrap_or(false) {
        copy_secret(&state, &source, &config.id, "db").await?;
        if source.mongo_uri_mode {
            copy_secret(&state, &source, &config.id, "mongo-uri").await?;
        }
        copy_secret(&state, &source, &config.id, "ssh").await?;
        copy_secret(&state, &source, &config.id, "ssh-key").await?;
        let session_db = state.passwords.lock().await.get(&source.id).cloned();
        let session_uri = state
            .mongo_uri_secrets
            .lock()
            .await
            .get(&source.id)
            .cloned();
        let session_ssh = state.ssh_passwords.lock().await.get(&source.id).cloned();
        let session_key = state
            .ssh_key_passphrases
            .lock()
            .await
            .get(&source.id)
            .cloned();
        if let Some(password) = session_db {
            state
                .passwords
                .lock()
                .await
                .insert(config.id.clone(), password);
        }
        if let Some(secret) = session_uri {
            state
                .mongo_uri_secrets
                .lock()
                .await
                .insert(config.id.clone(), secret);
        }
        if let Some(password) = session_ssh {
            state
                .ssh_passwords
                .lock()
                .await
                .insert(config.id.clone(), password);
        }
        if let Some(passphrase) = session_key {
            state
                .ssh_key_passphrases
                .lock()
                .await
                .insert(config.id.clone(), passphrase);
        }
        config.save_password = source.save_password
            && if source.mongo_uri_mode {
                keychain::load(&source.id, "mongo-uri")
                    .ok()
                    .flatten()
                    .is_some()
            } else {
                keychain::load(&source.id, "db").ok().flatten().is_some()
            };
        config.has_mongo_uri_secret = source.mongo_uri_mode
            && source.save_password
            && keychain::load(&source.id, "mongo-uri").ok().flatten().is_some();
        config.save_ssh_password =
            source.save_ssh_password && keychain::load(&source.id, "ssh").ok().flatten().is_some();
        config.save_ssh_key_passphrase = source.save_ssh_key_passphrase
            && keychain::load(&source.id, "ssh-key")
                .ok()
                .flatten()
                .is_some();
    } else {
        config.save_password = false;
        config.save_ssh_password = false;
        config.save_ssh_key_passphrase = false;
    }

    let mut connections = storage::load_connections(&app)?;
    connections.push(config.clone());
    storage::save_connections(&app, &connections)?;
    Ok(config)
}

async fn copy_secret(
    state: &AppState,
    source: &ConnectionConfig,
    target_id: &str,
    kind: &str,
) -> Result<(), String> {
    let saved = keychain::load(&source.id, kind).ok().flatten();
    let session = match kind {
        "db" => state.passwords.lock().await.get(&source.id).cloned(),
        "mongo-uri" => state
            .mongo_uri_secrets
            .lock()
            .await
            .get(&source.id)
            .cloned(),
        "ssh" => state.ssh_passwords.lock().await.get(&source.id).cloned(),
        "ssh-key" => state
            .ssh_key_passphrases
            .lock()
            .await
            .get(&source.id)
            .cloned(),
        _ => None,
    };
    if let Some(password) = saved.or(session) {
        match kind {
            "db" => {
                state
                    .passwords
                    .lock()
                    .await
                    .insert(target_id.to_string(), password.clone());
            }
            "mongo-uri" => {
                state
                    .mongo_uri_secrets
                    .lock()
                    .await
                    .insert(target_id.to_string(), password.clone());
            }
            "ssh" => {
                state
                    .ssh_passwords
                    .lock()
                    .await
                    .insert(target_id.to_string(), password.clone());
            }
            "ssh-key" => {
                state
                    .ssh_key_passphrases
                    .lock()
                    .await
                    .insert(target_id.to_string(), password.clone());
            }
            _ => {}
        }
        if let Some(stored) = keychain::load(&source.id, kind).ok().flatten() {
            if stored == password {
                let _ = keychain::store(target_id, kind, &password);
            }
        }
    }
    Ok(())
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ConnectionInfoFormat {
    HostPort,
    Url,
    UrlWithPassword,
    Jdbc,
    Dsn,
    Cli,
}

/// JDBC scheme of the vendor's own driver. Engines whose driver is not
/// shipped separately keep the protocol default (`jdbc:mysql` /
/// `jdbc:postgresql`) because that is what their documentation uses.
fn jdbc_scheme(driver: &str, flavor: &str) -> &'static str {
    match (driver, flavor) {
        ("mysql", "oceanbase") => "jdbc:oceanbase",
        ("mysql", "mariadb") => "jdbc:mariadb",
        ("postgres", "kingbase") => "jdbc:kingbase8",
        ("postgres", "opengauss") => "jdbc:opengauss",
        ("postgres", _) => "jdbc:postgresql",
        (_, _) => "jdbc:mysql",
    }
}

/// Command-line client for PostgreSQL-protocol engines that cannot
/// authenticate with the stock `psql` (KingbaseES and openGauss use vendor
/// auth plugins).
fn pg_cli_tool(flavor: &str) -> &'static str {
    match flavor {
        "kingbase" => "ksql",
        "opengauss" => "gsql",
        _ => "psql",
    }
}

#[tauri::command]
pub async fn connection_info(
    app: AppHandle,
    state: State<'_, AppState>,
    id: String,
    format: ConnectionInfoFormat,
    include_password: Option<bool>,
) -> Result<String, String> {
    let connections = storage::load_connections(&app)?;
    let config = connections
        .iter()
        .find(|item| item.id == id)
        .cloned()
        .ok_or_else(|| format!("连接不存在: {id}"))?;

    if matches!(format, ConnectionInfoFormat::UrlWithPassword) && include_password != Some(true) {
        return Err("含密码的连接信息需要显式确认".to_string());
    }
    let with_password = matches!(format, ConnectionInfoFormat::UrlWithPassword);
    let mongo_uri_mode = config.driver == "mongodb" && config.mongo_uri_mode;
    let mongo_uri_secret = if with_password && mongo_uri_mode {
        Some(
            super::password_for(&state, &config, "mongo-uri")
                .await?
                .ok_or_else(|| "未保存连接串密码，请先编辑连接并输入".to_string())?,
        )
    } else {
        None
    };
    let password = if with_password && !mongo_uri_mode {
        Some(
            super::password_for(&state, &config, "db")
                .await?
                .ok_or_else(|| "没有可用的密码，无法生成含密码的连接信息".to_string())?,
        )
    } else {
        None
    };

    if mongo_uri_mode {
        let masked = mask_mongo_uri(&config.mongo_uri);
        let full = mongo_uri_secret.unwrap_or_else(|| masked.clone());
        let mut text = match format {
            ConnectionInfoFormat::HostPort => mongo_uri_authority(&masked),
            ConnectionInfoFormat::Url => masked,
            ConnectionInfoFormat::UrlWithPassword => full,
            ConnectionInfoFormat::Cli => format!("mongosh \"{full}\""),
            ConnectionInfoFormat::Jdbc => {
                return Err("MongoDB 不支持 JDBC 连接串".to_string());
            }
            ConnectionInfoFormat::Dsn => {
                return Err("MongoDB 不支持 DSN 连接串".to_string());
            }
        };
        text.push_str("\n# TLS / SRV 由连接串控制");
        return Ok(text);
    }

    let user = encode_component(&config.username);
    let host = config.host.clone();
    let port = config.port;
    let database = if config.database.is_empty() {
        match config.driver.as_str() {
            "mysql" => "mysql".to_string(),
            "postgres" => flavor::default_database("postgres", &config.flavor)
                .unwrap_or("postgres")
                .to_string(),
            "mongodb" => "admin".to_string(),
            other => other.to_string(),
        }
    } else {
        config.database.clone()
    };
    let dsn_database = database.clone();
    let file = config.file.clone();

    // OceanBase speaks the MySQL wire protocol, so the MySQL URL / DSN / CLI
    // forms below stay valid for it (only JDBC has a dedicated scheme).
    let mut text = match format {
        ConnectionInfoFormat::HostPort => match config.driver.as_str() {
            "sqlite" => file.clone(),
            "redis" => format!("{}:{}/{}", host, port, database),
            _ => format!("{}@{}:{}/{}", user, host, port, database),
        },
        ConnectionInfoFormat::Url => match config.driver.as_str() {
            "sqlite" => format!("sqlite:///{}", file.trim_start_matches('/')),
            "redis" => format!(
                "{}://{}:{}/{}",
                if redis_tls_enabled(&config) {
                    "rediss"
                } else {
                    "redis"
                },
                host,
                port,
                database
            ),
            "postgres" => format!("postgres://{}@{}:{}/{}", user, host, port, database),
            "mongodb" => {
                let auth = if user.is_empty() {
                    String::new()
                } else {
                    format!("{user}@")
                };
                format!("mongodb://{auth}{host}:{port}/{database}?authSource={}", if config.mongo_auth_source.is_empty() { "admin" } else { config.mongo_auth_source.as_str() })
            }
            _ => format!("mysql://{}@{}:{}/{}", user, host, port, database),
        },
        ConnectionInfoFormat::UrlWithPassword => {
            let password = encode_component(password.as_deref().unwrap_or(""));
            match config.driver.as_str() {
                "sqlite" => return Err("SQLite 不支持含密码的连接信息".to_string()),
                "redis" => format!(
                    "{}://:{}@{}:{}/{}",
                    if redis_tls_enabled(&config) {
                        "rediss"
                    } else {
                        "redis"
                    },
                    password,
                    host,
                    port,
                    database
                ),
                "postgres" => format!(
                    "postgres://{}:{}@{}:{}/{}",
                    user, password, host, port, database
                ),
                "mongodb" => {
                    let auth = if user.is_empty() {
                        String::new()
                    } else {
                        format!("{user}:{password}@")
                    };
                    format!("mongodb://{auth}{host}:{port}/{database}?authSource={}", if config.mongo_auth_source.is_empty() { "admin" } else { config.mongo_auth_source.as_str() })
                }
                _ => format!(
                    "mysql://{}:{}@{}:{}/{}",
                    user, password, host, port, database
                ),
            }
        }
        ConnectionInfoFormat::Jdbc => match config.driver.as_str() {
            "sqlite" => format!("jdbc:sqlite:{}", file),
            "redis" => return Err("Redis 不支持 JDBC 连接串".to_string()),
            "mongodb" => return Err("MongoDB 不支持 JDBC 连接串".to_string()),
            driver => format!(
                "{}://{}:{}/{}",
                jdbc_scheme(driver, &config.flavor),
                host,
                port,
                database
            ),
        },
        ConnectionInfoFormat::Dsn => match config.driver.as_str() {
            "sqlite" => format!("Data Source={}", file),
            "postgres" => format!(
                "host={} port={} user={} dbname={} sslmode={}",
                host, port, config.username, dsn_database, config.ssl_mode
            ),
            "redis" => return Err("Redis 不支持 DSN 连接串".to_string()),
            "mongodb" => return Err("MongoDB 不支持 DSN 连接串".to_string()),
            _ => format!(
                "host={} port={} user={} dbname={}",
                host, port, config.username, dsn_database
            ),
        },
        ConnectionInfoFormat::Cli => match config.driver.as_str() {
            "sqlite" => format!("sqlite3 {}", file),
            "postgres" => format!(
                "{} \"host={} port={} user={} dbname={}\"",
                pg_cli_tool(&config.flavor),
                host,
                port,
                config.username,
                dsn_database
            ),
            "redis" => format!(
                "redis-cli{}{} -h {} -p {} -n {}",
                if config.redis_mode == "cluster" {
                    " -c"
                } else {
                    ""
                },
                if redis_tls_enabled(&config) {
                    " --tls"
                } else {
                    ""
                },
                host,
                port,
                database
            ),
            "mongodb" => {
                let auth = if config.username.is_empty() {
                    String::new()
                } else {
                    format!("{}@", config.username)
                };
                format!("mongosh \"mongodb://{auth}{host}:{port}/{database}\"")
            }
            _ => format!(
                "mysql -h {} -P {} -u {} -p {}",
                host, port, config.username, dsn_database
            ),
        },
    };

    if config.driver == "redis" && config.redis_mode != "standalone" {
        let nodes = config.redis_nodes.replace('\n', "\n# ");
        if config.redis_mode == "cluster" {
            text.push_str(&format!("\n# Redis Cluster 种子节点:\n# {nodes}\n# 客户端需带 -c 才会跟随 MOVED / ASK 重定向"));
        } else {
            text.push_str(&format!(
                "\n# Redis Sentinel 节点:\n# {nodes}\n# master: {}",
                config.redis_sentinel_master
            ));
        }
    }
    if config.ssh_enabled {
        text.push_str(&format!(
            "\n# via ssh {}@{}:{}",
            config.ssh_username, config.ssh_host, config.ssh_port
        ));
    }
    Ok(text)
}

pub(crate) fn mask_mongo_uri(uri: &str) -> String {
    let trimmed = uri.trim();
    let Some(scheme_end) = trimmed.find("://") else {
        return "******".to_string();
    };
    let scheme = &trimmed[..scheme_end];
    let rest = &trimmed[scheme_end + 3..];
    let authority_end = rest
        .find(|ch| matches!(ch, '/' | '?' | '#'))
        .unwrap_or(rest.len());
    let authority = &rest[..authority_end];
    let tail = &rest[authority_end..];

    let masked_authority = match authority.rfind('@') {
        Some(at) => {
            let userinfo = &authority[..at];
            let host = &authority[at + 1..];
            if let Some(colon) = userinfo.find(':') {
                format!("{}:******@{}", &userinfo[..colon], host)
            } else {
                authority.to_string()
            }
        }
        None => authority.to_string(),
    };

    let mut result = format!("{scheme}://{masked_authority}");
    if let Some(question) = tail.find('?') {
        result.push_str(&tail[..question]);
        result.push('?');
        let query_and_fragment = &tail[question + 1..];
        let (query, fragment) = match query_and_fragment.find('#') {
            Some(index) => (&query_and_fragment[..index], Some(&query_and_fragment[index..])),
            None => (query_and_fragment, None),
        };
        let masked_query = query
            .split('&')
            .map(|pair| {
                let key = pair.split('=').next().unwrap_or(pair);
                let lower = key.to_ascii_lowercase();
                let sensitive = ["password", "secret", "token", "key"]
                    .iter()
                    .any(|needle| lower.contains(needle));
                if sensitive {
                    if pair.contains('=') {
                        format!("{}=******", key)
                    } else {
                        "******".to_string()
                    }
                } else {
                    pair.to_string()
                }
            })
            .collect::<Vec<_>>()
            .join("&");
        result.push_str(&masked_query);
        if let Some(fragment) = fragment {
            result.push_str(fragment);
        }
    } else {
        result.push_str(tail);
    }
    result
}

/// Authority (userinfo removed) for compact connection-list labels.
pub(crate) fn mongo_uri_authority(uri: &str) -> String {
    let trimmed = uri.trim();
    let rest = match trimmed.find("://") {
        Some(index) => &trimmed[index + 3..],
        None => trimmed,
    };
    let authority_end = rest
        .find(|ch| matches!(ch, '/' | '?' | '#'))
        .unwrap_or(rest.len());
    let authority = &rest[..authority_end];
    match authority.rfind('@') {
        Some(at) => authority[at + 1..].to_string(),
        None => authority.to_string(),
    }
}

/// Initial database from a MongoDB URI path, if present.
pub(crate) fn mongo_database_from_uri(uri: &str) -> Option<String> {
    let trimmed = uri.trim();
    let rest = trimmed.split_once("://")?.1;
    let authority_end = rest
        .find(|ch| matches!(ch, '/' | '?' | '#'))
        .unwrap_or(rest.len());
    let path = &rest[authority_end..];
    let path = path.strip_prefix('/')?;
    let segment = path.split(['/', '?', '#']).next()?;
    if segment.is_empty() {
        return None;
    }
    Some(
        percent_encoding::percent_decode_str(segment)
            .decode_utf8_lossy()
            .to_string(),
    )
}

fn mongo_uri_has_secret(uri: &str) -> bool {
    let trimmed = uri.trim();
    let rest = match trimmed.find("://") {
        Some(index) => &trimmed[index + 3..],
        None => return false,
    };
    let authority_end = rest
        .find(|ch| matches!(ch, '/' | '?' | '#'))
        .unwrap_or(rest.len());
    let authority = &rest[..authority_end];
    if let Some(at) = authority.rfind('@') {
        if authority[..at].contains(':') {
            return true;
        }
    }
    let query = rest[authority_end..]
        .split_once('?')
        .map(|(_, tail)| tail.split('#').next().unwrap_or(tail))
        .unwrap_or("");
    query.split('&').any(|pair| {
        let key = pair.split('=').next().unwrap_or(pair).to_ascii_lowercase();
        pair.contains('=')
            && ["password", "secret", "token", "key"]
                .iter()
                .any(|needle| key.contains(needle))
    })
}

fn encode_component(value: &str) -> String {
    value
        .bytes()
        .map(|byte| match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                (byte as char).to_string()
            }
            _ => format!("%{byte:02X}"),
        })
        .collect()
}

#[tauri::command]
pub async fn list_connection_groups(app: AppHandle) -> Result<Vec<ConnectionGroup>, String> {
    storage::load_groups(&app)
}

#[tauri::command]
pub async fn save_connection_group(
    app: AppHandle,
    group: ConnectionGroup,
) -> Result<Vec<ConnectionGroup>, String> {
    let name = group.name.trim().to_string();
    if name.is_empty() {
        return Err("分组名不能为空".to_string());
    }
    let mut groups = storage::load_groups(&app)?;
    match groups.iter_mut().find(|item| item.name == name) {
        Some(existing) => {
            if !group.color.trim().is_empty() {
                existing.color = group.color;
            }
            existing.order = group.order;
            existing.collapsed = group.collapsed;
        }
        None => groups.push(ConnectionGroup {
            name,
            color: if group.color.trim().is_empty() {
                "#58a6ff".to_string()
            } else {
                group.color
            },
            order: group.order,
            collapsed: group.collapsed,
        }),
    }
    storage::save_groups(&app, &groups)?;
    Ok(groups)
}

#[tauri::command]
pub async fn rename_connection_group(
    app: AppHandle,
    old_name: String,
    new_name: String,
) -> Result<Vec<ConnectionGroup>, String> {
    let old_name = old_name.trim().to_string();
    let new_name = new_name.trim().to_string();
    if new_name.is_empty() {
        return Err("分组名不能为空".to_string());
    }
    if old_name == new_name {
        return storage::load_groups(&app);
    }
    let mut groups = storage::load_groups(&app)?;
    if groups.iter().any(|item| item.name == new_name) {
        return Err("分组名已存在".to_string());
    }
    if let Some(group) = groups.iter_mut().find(|item| item.name == old_name) {
        group.name = new_name.clone();
    }
    let mut connections = storage::load_connections(&app)?;
    for config in &mut connections {
        if config.group == old_name {
            config.group = new_name.clone();
        }
    }
    storage::save_connections(&app, &connections)?;
    storage::save_groups(&app, &groups)?;
    Ok(groups)
}

#[tauri::command]
pub async fn delete_connection_group(
    app: AppHandle,
    name: String,
) -> Result<Vec<ConnectionGroup>, String> {
    let mut groups = storage::load_groups(&app)?;
    groups.retain(|item| item.name != name);
    let mut connections = storage::load_connections(&app)?;
    for config in &mut connections {
        if config.group == name {
            config.group.clear();
        }
    }
    storage::save_connections(&app, &connections)?;
    storage::save_groups(&app, &groups)?;
    Ok(groups)
}

#[tauri::command]
pub async fn move_connection_to_group(
    app: AppHandle,
    id: String,
    group: Option<String>,
) -> Result<(), String> {
    let mut connections = storage::load_connections(&app)?;
    let config = connections
        .iter_mut()
        .find(|item| item.id == id)
        .ok_or_else(|| format!("连接不存在: {id}"))?;
    config.group = group.unwrap_or_default().trim().to_string();
    storage::save_connections(&app, &connections)?;
    Ok(())
}

#[tauri::command]
pub async fn list_databases(
    app: AppHandle,
    state: State<'_, AppState>,
    connection_id: String,
) -> Result<Vec<String>, String> {
    let driver = driver_for(&app, &state, &connection_id).await?;
    driver.list_databases().await
}

#[tauri::command]
pub async fn switch_database(
    app: AppHandle,
    state: State<'_, AppState>,
    connection_id: String,
    database: String,
) -> Result<(), String> {
    let database = database.trim().to_string();
    if database.is_empty() {
        return Err("数据库名不能为空".to_string());
    }

    let connections = storage::load_connections(&app)?;
    let mut config = connections
        .iter()
        .find(|item| item.id == connection_id)
        .ok_or_else(|| format!("连接不存在: {connection_id}"))?
        .clone();

    let driver = driver_for(&app, &state, &connection_id).await?;
    let (current_database, _) = driver.context().await;
    if current_database.as_deref() != Some(database.as_str())
        && query_window_uses_connection(&state, &connection_id)
    {
        return Err("独立查询窗口正在使用该连接，请先关闭查询窗口再切换数据库 / 模式".to_string());
    }

    config.database = database.clone();
    // MySQL keeps the existing pool and only changes the active schema.
    if config.driver == "mysql" {
        return driver.switch_database(&database).await;
    }

    let password = password_for(&state, &config, "db").await?;
    let (host, port, tunnel) = connection_target(&state, &config, None, None).await?;

    let driver: Arc<dyn DatabaseDriver> = match config.driver.as_str() {
        "postgres" => {
            let driver =
                PostgresDriver::connect(&config, &host, port, password.as_deref(), tunnel).await?;
            driver.test_connection().await?;
            Arc::new(driver)
        }
        _ => return Err("当前连接不支持切换数据库".to_string()),
    };

    state.drivers.lock().await.insert(connection_id, driver);

    Ok(())
}

#[tauri::command]
pub async fn list_database_objects(
    app: AppHandle,
    state: State<'_, AppState>,
    connection_id: String,
) -> Result<Vec<DatabaseObjects>, String> {
    let driver = driver_for(&app, &state, &connection_id).await?;
    driver.list_database_objects().await
}

#[tauri::command]
pub async fn list_schemas(
    app: AppHandle,
    state: State<'_, AppState>,
    connection_id: String,
) -> Result<Vec<String>, String> {
    let driver = driver_for(&app, &state, &connection_id).await?;
    driver.list_schemas().await
}

#[tauri::command]
pub async fn switch_schema(
    app: AppHandle,
    state: State<'_, AppState>,
    connection_id: String,
    schema: String,
) -> Result<(), String> {
    let driver = driver_for(&app, &state, &connection_id).await?;
    let (_, current_schema) = driver.context().await;
    if current_schema.as_deref() != Some(schema.as_str())
        && query_window_uses_connection(&state, &connection_id)
    {
        return Err("独立查询窗口正在使用该连接，请先关闭查询窗口再切换数据库 / 模式".to_string());
    }
    driver.switch_schema(&schema).await
}

#[tauri::command]
pub async fn test_connection(
    state: State<'_, AppState>,
    mut config: ConnectionConfig,
    password: Option<String>,
    mongo_uri_secret: Option<String>,
    ssh_password: Option<String>,
    ssh_key_passphrase: Option<String>,
) -> Result<TestConnectionInfo, String> {
    let mongo_uri_secret = if config.driver == "mongodb" && config.mongo_uri_mode {
        let secret = match mongo_uri_secret {
            Some(value) if !value.trim().is_empty() => Some(value),
            _ => password_for(&state, &config, "mongo-uri").await?,
        };
        if let Some(secret) = secret.as_deref() {
            config.mongo_uri = mask_mongo_uri(secret);
            if config.database.trim().is_empty() {
                config.database = mongo_database_from_uri(secret).unwrap_or_default();
            }
        }
        secret
    } else {
        None
    };
    validate_config(&mut config)?;

    if config.driver == "sqlite" {
        if !std::path::Path::new(&config.file).exists() {
            return Err("数据库文件不存在".to_string());
        }
        let driver = SqliteDriver::connect(&config.file).await?;
        driver.test_connection().await?;
        return Ok(TestConnectionInfo::default());
    }

    if config.driver == "mongodb" && config.mongo_uri_mode {
        super::mongo::test_mongo_connection(
            &config,
            &config.host.clone(),
            config.port,
            None,
            mongo_uri_secret.as_deref(),
        )
        .await?;
        return Ok(TestConnectionInfo::default());
    }

    if config.driver == "redis" {
        let password = match password {
            Some(value) if !value.is_empty() => Some(value),
            _ => password_for(&state, &config, "db").await?,
        };
        let mode = crate::redis_client::connection_mode(&config)?;
        if mode == crate::redis_client::RedisMode::Standalone {
            let (host, port, tunnel) =
                connection_target(&state, &config, ssh_password, ssh_key_passphrase).await?;
            let result = crate::redis_client::test_connection(
                &config,
                Some((&host, port)),
                password.as_deref(),
            )
            .await;
            drop(tunnel);
            result?;
        } else {
            crate::redis_client::test_connection(&config, None, password.as_deref()).await?;
        }
        return Ok(TestConnectionInfo::default());
    }

    let password = match password {
        Some(value) if !value.is_empty() => Some(value),
        _ => password_for(&state, &config, "db").await?,
    };
    let (host, port, tunnel) =
        connection_target(&state, &config, ssh_password, ssh_key_passphrase).await?;

    if config.driver == "mongodb" {
        let result = super::mongo::test_mongo_connection(
            &config,
            &host,
            port,
            password.as_deref(),
            None,
        )
        .await;
        drop(tunnel);
        result?;
        return Ok(TestConnectionInfo::default());
    }

    if config.driver == "postgres" {
        let driver =
            PostgresDriver::connect(&config, &host, port, password.as_deref(), tunnel).await?;
        driver.test_connection().await?;
        let version = server_version(&driver, "SELECT version()").await;
        return Ok(TestConnectionInfo {
            flavor: detect_postgres_flavor(&driver, &version).await,
            version,
        });
    }

    let driver = MySqlDriver::connect(&config, &host, port, password.as_deref(), tunnel).await?;
    driver.test_connection().await?;
    let version = server_version(&driver, "SELECT VERSION()").await;
    Ok(TestConnectionInfo {
        flavor: detect_mysql_flavor(&driver, &version).await,
        version,
    })
}

/// MySQL-compatible vendors often report a plain numeric version and put the
/// brand in `version_comment` or a vendor variable instead (GreatSQL, PolarDB,
/// TDSQL, GoldenDB). Fall back to every version-related server variable.
async fn detect_mysql_flavor(driver: &impl DatabaseDriver, version: &str) -> String {
    let flavor = flavor::detect("mysql", version);
    if !flavor.is_empty() {
        return flavor;
    }
    let Ok(result) = driver.execute("SHOW VARIABLES LIKE '%version%'", 50).await else {
        return String::new();
    };
    let text = result
        .rows
        .iter()
        .flatten()
        .map(cell_text)
        .collect::<Vec<_>>()
        .join(" ");
    flavor::detect("mysql", &text)
}

/// HighGo's `version()` may be a stock PostgreSQL string; its proprietary
/// `kernel_version()` carries the brand and fails harmlessly elsewhere.
async fn detect_postgres_flavor(driver: &impl DatabaseDriver, version: &str) -> String {
    let flavor = flavor::detect("postgres", version);
    if !flavor.is_empty() {
        return flavor;
    }
    let kernel = server_version(driver, "SELECT kernel_version()").await;
    flavor::detect("postgres", &kernel)
}

fn cell_text(value: &serde_json::Value) -> String {
    match value {
        serde_json::Value::Null => String::new(),
        serde_json::Value::String(text) => text.clone(),
        other => other.to_string(),
    }
}

/// Best-effort version read used only for the test-connection summary; also
/// drives protocol-flavor detection (OceanBase, TiDB, KingbaseES, …).
async fn server_version(driver: &impl DatabaseDriver, sql: &str) -> String {
    let Ok(result) = driver.execute(sql, 1).await else {
        return String::new();
    };
    result
        .rows
        .first()
        .and_then(|row| row.first())
        .map(cell_text)
        .unwrap_or_default()
}

#[tauri::command]
pub async fn check_connection_health(
    app: AppHandle,
    state: State<'_, AppState>,
    connection_id: String,
) -> Result<(), String> {
    let config = storage::load_connections(&app)?
        .into_iter()
        .find(|item| item.id == connection_id)
        .ok_or_else(|| format!("连接不存在: {connection_id}"))?;
    let future = async {
        if config.driver == "redis" {
            let mut connection =
                super::redis::redis_connection(&app, &state, &connection_id).await?;
            crate::redis_client::ping(&mut connection).await?;
            Ok(())
        } else if config.driver == "mongodb" {
            super::mongo::ping(&app, &state, &connection_id).await
        } else {
            let driver = driver_for(&app, &state, &connection_id).await?;
            driver.test_connection().await
        }
    };
    match timeout(Duration::from_secs(5), future).await {
        Ok(result) => result,
        Err(_) => Err("健康检查超时（5 秒）".to_string()),
    }
}

#[tauri::command]
pub async fn reconnect_connection(
    app: AppHandle,
    state: State<'_, AppState>,
    connection_id: String,
) -> Result<super::context::ConnectionContext, String> {
    let config = storage::load_connections(&app)?
        .into_iter()
        .find(|item| item.id == connection_id)
        .ok_or_else(|| format!("连接不存在: {connection_id}"))?;

    if state
        .transactions
        .lock()
        .await
        .values()
        .any(|entry| entry.connection_id == connection_id)
    {
        return Err("该连接有未提交事务，请先提交或回滚".to_string());
    }
    if state
        .running_queries
        .lock()
        .await
        .values()
        .any(|query| query.connection_id == connection_id)
    {
        return Err("查询执行中，请先停止或等待完成".to_string());
    }
    if query_window_uses_connection(&state, &connection_id) {
        return Err("独立查询窗口正在使用该连接，请先关闭查询窗口".to_string());
    }

    if config.driver == "mongodb" {
        super::mongo::reconnect(&app, &state, &connection_id).await?;
        return Ok(super::context::ConnectionContext {
            database: if config.database.is_empty() {
                None
            } else {
                Some(config.database.clone())
            },
            schema: None,
        });
    }

    if config.driver == "redis" {
        state.redis_clients.lock().await.remove(&connection_id);
        state.redis_tunnels.lock().await.remove(&connection_id);
        state.server_samples.lock().await.remove(&connection_id);
        let mut connection = timeout(
            Duration::from_secs(10),
            super::redis::redis_connection(&app, &state, &connection_id),
        )
        .await
        .map_err(|_| "重新连接超时（10 秒）".to_string())??;
        timeout(
            Duration::from_secs(5),
            crate::redis_client::ping(&mut connection),
        )
        .await
        .map_err(|_| "Redis PING 超时（5 秒）".to_string())??;
        return Ok(super::context::ConnectionContext {
            database: None,
            schema: None,
        });
    }

    let old_driver = {
        let drivers = state.drivers.lock().await;
        drivers.get(&connection_id).cloned()
    };
    let (old_database, old_schema) = if let Some(driver) = old_driver {
        driver.context().await
    } else {
        (None, None)
    };

    state.drivers.lock().await.remove(&connection_id);
    state.server_samples.lock().await.remove(&connection_id);

    let driver = timeout(
        Duration::from_secs(10),
        super::context::isolated_driver_for(
            &app,
            &state,
            &connection_id,
            old_database.as_deref(),
            old_schema.as_deref(),
        ),
    )
    .await
    .map_err(|_| "重新连接超时（10 秒）".to_string())??;

    timeout(Duration::from_secs(5), driver.test_connection())
        .await
        .map_err(|_| "重新连接测试超时（5 秒）".to_string())??;

    state
        .drivers
        .lock()
        .await
        .insert(connection_id.clone(), driver);

    Ok(super::context::ConnectionContext {
        database: old_database,
        schema: old_schema,
    })
}

pub(crate) async fn driver_for(
    app: &AppHandle,
    state: &AppState,
    connection_id: &str,
) -> Result<Arc<dyn DatabaseDriver>, String> {
    {
        let drivers = state.drivers.lock().await;
        if let Some(driver) = drivers.get(connection_id) {
            return Ok(driver.clone());
        }
    }

    let connections = storage::load_connections(app)?;
    let config = connections
        .iter()
        .find(|item| item.id == connection_id)
        .ok_or_else(|| format!("连接不存在: {connection_id}"))?
        .clone();

    let driver: Arc<dyn DatabaseDriver> = match config.driver.as_str() {
        "sqlite" => Arc::new(
            SqliteDriver::connect_with_read_only(&config.file, config.read_only).await?,
        ),
        "mysql" => {
            let password = password_for(state, &config, "db").await?;
            let (host, port, tunnel) = connection_target(state, &config, None, None).await?;
            Arc::new(MySqlDriver::connect(&config, &host, port, password.as_deref(), tunnel).await?)
        }
        "postgres" => {
            let password = password_for(state, &config, "db").await?;
            let (host, port, tunnel) = connection_target(state, &config, None, None).await?;
            Arc::new(
                PostgresDriver::connect(&config, &host, port, password.as_deref(), tunnel).await?,
            )
        }
        other => return Err(format!("暂不支持的数据库类型: {other}")),
    };

    state
        .drivers
        .lock()
        .await
        .insert(connection_id.to_string(), driver.clone());
    Ok(driver)
}

/// MySQL / PostgreSQL TLS modes accepted by the UI. Unknown values must fail
/// instead of silently falling back to a plaintext connection: a hand-edited
/// or imported `connections.json` with e.g. `"ssl_mode": "require"` should be
/// rejected, not quietly connect without TLS.
fn redis_tls_enabled(config: &ConnectionConfig) -> bool {
    matches!(config.ssl_mode.as_str(), "required" | "preferred")
}

fn normalize_sql_ssl_mode(value: &str) -> Result<String, String> {
    match value.trim().to_ascii_lowercase().as_str() {
        "" | "disabled" => Ok("disabled".to_string()),
        "preferred" => Ok("preferred".to_string()),
        "required" => Ok("required".to_string()),
        "verify-ca" => Ok("verify-ca".to_string()),
        "verify-full" => Ok("verify-full".to_string()),
        other => Err(format!("不支持的 SSL 模式: {other}")),
    }
}

fn validate_config(config: &mut ConnectionConfig) -> Result<(), String> {
    config.name = config.name.trim().to_string();
    config.driver = config.driver.trim().to_string();
    config.flavor = config.flavor.trim().to_string();
    config.group = config.group.trim().to_string();
    config.file = config.file.trim().to_string();
    config.host = config.host.trim().to_string();
    config.username = config.username.trim().to_string();
    config.database = config.database.trim().to_string();
    config.mongo_auth_source = config.mongo_auth_source.trim().to_string();
    config.mongo_uri = config.mongo_uri.trim().to_string();
    config.environment = match config.environment.trim().to_ascii_lowercase().as_str() {
        "" => String::new(),
        environment @ ("production" | "staging" | "development") => environment.to_string(),
        other => return Err(format!("不支持的环境标记: {other}")),
    };
    config.ssh_host = config.ssh_host.trim().to_string();
    config.ssh_username = config.ssh_username.trim().to_string();
    config.ssh_key_path = config.ssh_key_path.trim().to_string();
    config.ssl_ca_path = config.ssl_ca_path.trim().to_string();
    config.ssl_client_cert_path = config.ssl_client_cert_path.trim().to_string();
    config.ssl_client_key_path = config.ssl_client_key_path.trim().to_string();
    for path in [
        &mut config.ssl_ca_path,
        &mut config.ssl_client_cert_path,
        &mut config.ssl_client_key_path,
    ] {
        if let Some(relative) = path.strip_prefix("~/") {
            if let Some(home) = std::env::var_os("HOME") {
                *path = std::path::PathBuf::from(home)
                    .join(relative)
                    .to_string_lossy()
                    .to_string();
            }
        }
    }
    if matches!(config.ssl_mode.as_str(), "verify-ca" | "verify-full")
        && config.ssl_ca_path.is_empty()
    {
        return Err("verify-ca / verify-full 必须选择 CA 证书文件".to_string());
    }
    if config.ssl_client_cert_path.is_empty() != config.ssl_client_key_path.is_empty() {
        return Err("客户端证书与私钥必须同时选择".to_string());
    }

    if let Some(relative) = config.ssh_key_path.strip_prefix("~/") {
        if let Some(home) = std::env::var_os("HOME") {
            config.ssh_key_path = std::path::PathBuf::from(home)
                .join(relative)
                .to_string_lossy()
                .to_string();
        }
    }

    if config.name.is_empty() {
        return Err("连接名称不能为空".to_string());
    }
    if config.driver.trim().is_empty() {
        config.driver = "sqlite".to_string();
    }
    // `flavor` refines a protocol-compatible driver (OceanBase / TiDB on
    // MySQL, KingbaseES / openGauss on PostgreSQL, …).
    if !flavor::accepts(&config.driver, &config.flavor) {
        config.flavor.clear();
    }
    if config.color.trim().is_empty() {
        config.color = "#58a6ff".to_string();
    }

    match config.driver.as_str() {
        "sqlite" => {
            if config.file.is_empty() {
                return Err("SQLite 文件路径不能为空".to_string());
            }
        }
        "mysql" => {
            if config.host.is_empty() {
                return Err("主机不能为空".to_string());
            }
            if config.username.is_empty() {
                return Err("用户名不能为空".to_string());
            }
            if config.database.is_empty() {
                config.database = "mysql".to_string();
            }
            if config.port == 0 {
                config.port = flavor::default_port("mysql", &config.flavor).unwrap_or(3306);
            }
            config.ssl_mode = normalize_sql_ssl_mode(&config.ssl_mode)?;
        }
        "postgres" => {
            if config.host.is_empty() {
                return Err("主机不能为空".to_string());
            }
            if config.username.is_empty() {
                return Err("用户名不能为空".to_string());
            }
            if config.database.is_empty() {
                config.database = flavor::default_database("postgres", &config.flavor)
                    .unwrap_or("postgres")
                    .to_string();
            }
            if config.port == 0 {
                config.port = flavor::default_port("postgres", &config.flavor).unwrap_or(5432);
            }
            config.ssl_mode = normalize_sql_ssl_mode(&config.ssl_mode)?;
        }
        "mongodb" => {
            if config.mongo_uri_mode {
                if config.mongo_uri.is_empty() {
                    return Err("连接串不能为空".to_string());
                }
                if config.mongo_uri.chars().count() > 2048 {
                    return Err("连接串不能超过 2048 个字符，请拆分参数或改用主机 / 端口模式".to_string());
                }
                let lower = config.mongo_uri.to_ascii_lowercase();
                if !lower.starts_with("mongodb://") && !lower.starts_with("mongodb+srv://") {
                    return Err("连接串只支持 mongodb:// 或 mongodb+srv://，例如 mongodb://user:password@127.0.0.1:27017/mydb?authSource=admin".to_string());
                }
                if config.ssh_enabled {
                    return Err("URI / SRV 连接不支持 SSH 隧道，请改用主机 / 端口模式".to_string());
                }
                if lower.starts_with("mongodb+srv://")
                    && lower.replace(' ', "").contains("directconnection=true")
                {
                    return Err("mongodb+srv 与 directConnection=true 不兼容，请移除该参数".to_string());
                }
                if config.port == 0 {
                    config.port = 27017;
                }
                if config.ssl_mode.is_empty() {
                    config.ssl_mode = "disabled".to_string();
                }
            } else {
                if config.host.is_empty() {
                    return Err("主机不能为空".to_string());
                }
                if config.port == 0 {
                    config.port = 27017;
                }
                if config.ssl_mode.is_empty() {
                    config.ssl_mode = "disabled".to_string();
                }
                if config.mongo_auth_source.is_empty() {
                    config.mongo_auth_source = "admin".to_string();
                }
            }
        }
        "redis" => {
            config.redis_mode = crate::redis_client::normalize_mode(&config.redis_mode)?.to_string();
            config.redis_nodes = config.redis_nodes.trim().to_string();
            config.redis_sentinel_master = config.redis_sentinel_master.trim().to_string();
            if config.redis_mode == "standalone" {
                config.redis_nodes.clear();
                config.redis_sentinel_master.clear();
                if config.host.is_empty() {
                    return Err("主机不能为空".to_string());
                }
                if config.port == 0 {
                    config.port = 6379;
                }
                if config.database.is_empty() {
                    config.database = "0".to_string();
                } else {
                    let db = config
                        .database
                        .parse::<i64>()
                        .map_err(|_| "Redis 数据库编号必须是整数".to_string())?;
                    if db < 0 {
                        return Err("Redis 数据库编号不能为负数".to_string());
                    }
                    config.database = db.to_string();
                }
            } else {
                if config.ssh_enabled {
                    return Err(
                        "Redis Cluster / Sentinel 不支持 SSH 隧道，请直连节点".to_string(),
                    );
                }
                let nodes =
                    crate::redis_client::parse_nodes(&config.redis_nodes, 6379)?;
                if nodes.is_empty() {
                    return Err("请至少填写一个 Redis 节点".to_string());
                }
                // Persist a canonical one-per-line list; host / port mirror
                // the first seed so the connection list shows a real address.
                config.redis_nodes = nodes
                    .iter()
                    .map(|(host, port)| {
                        if host.contains(':') {
                            format!("[{host}]:{port}")
                        } else {
                            format!("{host}:{port}")
                        }
                    })
                    .collect::<Vec<_>>()
                    .join("\n");
                config.host = nodes[0].0.clone();
                config.port = nodes[0].1;
                if config.redis_mode == "sentinel" {
                    if config.redis_sentinel_master.is_empty() {
                        return Err("Sentinel 需要填写 Master 名称".to_string());
                    }
                    if config.database.is_empty() {
                        config.database = "0".to_string();
                    } else {
                        let db = config
                            .database
                            .parse::<i64>()
                            .map_err(|_| "Redis 数据库编号必须是整数".to_string())?;
                        if db < 0 {
                            return Err("Redis 数据库编号不能为负数".to_string());
                        }
                        config.database = db.to_string();
                    }
                } else {
                    if !config.database.is_empty() && config.database != "0" {
                        return Err("Redis Cluster 只支持数据库 0".to_string());
                    }
                    config.database = "0".to_string();
                    config.redis_sentinel_master.clear();
                }
            }
            config.ssl_mode = match config.ssl_mode.trim().to_ascii_lowercase().as_str() {
                "" | "disabled" => "disabled".to_string(),
                "required" | "preferred" => "required".to_string(),
                other => return Err(format!("Redis 不支持的 SSL 模式: {other}")),
            };
        }
        other => return Err(format!("暂不支持的数据库类型: {other}")),
    }

    if config.ssh_enabled {
        if config.ssh_host.is_empty() {
            return Err("SSH 主机不能为空".to_string());
        }
        if config.ssh_username.is_empty() {
            return Err("SSH 用户名不能为空".to_string());
        }
        if config.ssh_port == 0 {
            config.ssh_port = 22;
        }
        if config.ssh_auth == "key" && config.ssh_key_path.is_empty() {
            return Err("SSH 私钥路径不能为空".to_string());
        }
    }

    Ok(())
}

pub(crate) async fn connection_target(
    state: &AppState,
    config: &ConnectionConfig,
    ssh_password_override: Option<String>,
    ssh_key_passphrase_override: Option<String>,
) -> Result<(String, u16, Option<SshTunnel>), String> {
    if !config.ssh_enabled {
        return Ok((config.host.clone(), config.port, None));
    }

    let credential = if config.ssh_auth == "key" {
        match ssh_key_passphrase_override {
            Some(value) if !value.is_empty() => Some(value),
            _ => password_for(state, config, "ssh-key").await?,
        }
    } else {
        match ssh_password_override {
            Some(value) if !value.is_empty() => Some(value),
            _ => password_for(state, config, "ssh").await?,
        }
    };
    let tunnel = SshTunnel::open(config, &config.host, config.port, credential.as_deref()).await?;
    let local_port = tunnel.local_port;

    Ok(("127.0.0.1".to_string(), local_port, Some(tunnel)))
}

pub(crate) async fn password_for(
    state: &AppState,
    config: &ConnectionConfig,
    kind: &str,
) -> Result<Option<String>, String> {
    let session_password = match kind {
        "db" => state.passwords.lock().await.get(&config.id).cloned(),
        "mongo-uri" => state
            .mongo_uri_secrets
            .lock()
            .await
            .get(&config.id)
            .cloned(),
        "ssh" => state.ssh_passwords.lock().await.get(&config.id).cloned(),
        "ssh-key" => state
            .ssh_key_passphrases
            .lock()
            .await
            .get(&config.id)
            .cloned(),
        _ => None,
    };
    if session_password.is_some() {
        return Ok(session_password);
    }

    let save_flag = match kind {
        "db" | "mongo-uri" => config.save_password,
        "ssh" => config.save_ssh_password,
        "ssh-key" => config.save_ssh_key_passphrase,
        _ => false,
    };
    if save_flag && !config.id.is_empty() {
        return keychain::load(&config.id, kind);
    }

    Ok(None)
}

async fn apply_password(
    state: &AppState,
    connection_id: &str,
    kind: &str,
    password: Option<&str>,
    save_password: bool,
    was_saved: bool,
) -> Result<(), String> {
    if let Some(value) = password {
        if !value.is_empty() {
            match kind {
                "db" => {
                    state
                        .passwords
                        .lock()
                        .await
                        .insert(connection_id.to_string(), value.to_string());
                }
                "mongo-uri" => {
                    state
                        .mongo_uri_secrets
                        .lock()
                        .await
                        .insert(connection_id.to_string(), value.to_string());
                }
                "ssh" => {
                    state
                        .ssh_passwords
                        .lock()
                        .await
                        .insert(connection_id.to_string(), value.to_string());
                }
                "ssh-key" => {
                    state
                        .ssh_key_passphrases
                        .lock()
                        .await
                        .insert(connection_id.to_string(), value.to_string());
                }
                _ => {}
            }

            if save_password {
                keychain::store(connection_id, kind, value)?;
            } else {
                keychain::delete(connection_id, kind);
            }
            return Ok(());
        }
    }

    if !save_password {
        keychain::delete(connection_id, kind);
    } else if !was_saved {
        // The user kept "save password" checked while editing and left the field blank.
        // Keep whatever is already in the keychain.
    }

    Ok(())
}

#[cfg(test)]
mod uri_tests {
    use super::*;

    fn uri_config(uri: &str) -> ConnectionConfig {
        let mut config = ConnectionConfig::default();
        config.driver = "mongodb".to_string();
        config.name = "test".to_string();
        config.mongo_uri_mode = true;
        config.mongo_uri = uri.to_string();
        config
    }

    #[test]
    fn masks_uri_password_and_sensitive_query_values() {
        let masked = mask_mongo_uri(
            "mongodb://user:p%40ss@host1:27017,host2:27017/app?authSource=admin&token=abc&replicaSet=rs0",
        );
        assert_eq!(
            masked,
            "mongodb://user:******@host1:27017,host2:27017/app?authSource=admin&token=******&replicaSet=rs0"
        );
        assert!(!masked.contains("p%40ss"));
        assert!(!masked.contains("abc"));
    }

    #[test]
    fn extracts_authority_and_initial_database() {
        let uri = "mongodb+srv://user:secret@cluster0.example.net/my%20db?retryWrites=true";
        assert_eq!(mongo_uri_authority(uri), "cluster0.example.net");
        assert_eq!(mongo_database_from_uri(uri).as_deref(), Some("my db"));
        assert_eq!(mongo_uri_authority("mongodb://u:p@h1:1,h2:2/db"), "h1:1,h2:2");
        assert_eq!(mongo_database_from_uri("mongodb://u:p@h1:1,h2:2"), None);
    }

    #[test]
    fn detects_userinfo_and_query_secrets() {
        assert!(mongo_uri_has_secret("mongodb://u:p@host/db"));
        assert!(mongo_uri_has_secret("mongodb://host/db?authSource=admin&token=abc"));
        assert!(!mongo_uri_has_secret("mongodb://host/db?authSource=admin"));
        assert!(!mongo_uri_has_secret("mongodb://host/db?tls=true"));
    }

    #[test]
    fn accepts_mongodb_and_srv_schemes() {
        let mut direct = uri_config("mongodb://u:p@h1:27017,h2:27017/db?replicaSet=rs0");
        assert!(validate_config(&mut direct).is_ok());
        let mut srv = uri_config("mongodb+srv://u:p@cluster.example.net/db");
        assert!(validate_config(&mut srv).is_ok());
    }

    #[test]
    fn rejects_bad_scheme_ssh_and_srv_direct_connection() {
        let mut http = uri_config("http://host/db");
        assert!(validate_config(&mut http).is_err());

        let mut ssh = uri_config("mongodb://u:p@host/db");
        ssh.ssh_enabled = true;
        ssh.ssh_host = "bastion".to_string();
        ssh.ssh_username = "root".to_string();
        assert!(validate_config(&mut ssh).is_err());

        let mut srv_direct =
            uri_config("mongodb+srv://u:p@cluster.example.net/db?directConnection=true");
        assert!(validate_config(&mut srv_direct).is_err());
    }

    #[test]
    fn rejects_empty_and_overlong_uris() {
        let mut empty = uri_config("");
        assert!(validate_config(&mut empty).is_err());
        let mut long = uri_config(&format!("mongodb://host/{}", "x".repeat(2048)));
        assert!(validate_config(&mut long).is_err());
    }

    fn mysql_config(flavor: &str) -> ConnectionConfig {
        ConnectionConfig {
            name: "ob".to_string(),
            driver: "mysql".to_string(),
            flavor: flavor.to_string(),
            host: "127.0.0.1".to_string(),
            username: "root@test".to_string(),
            ..Default::default()
        }
    }

    #[test]
    fn oceanbase_flavor_defaults_to_port_2881() {
        let mut config = mysql_config("oceanbase");
        validate_config(&mut config).expect("valid");
        assert_eq!(config.port, 2881);
        assert_eq!(config.flavor, "oceanbase");
        assert_eq!(config.database, "mysql");

        let mut mysql = mysql_config("");
        validate_config(&mut mysql).expect("valid");
        assert_eq!(mysql.port, 3306);
    }

    #[test]
    fn detects_flavors_from_the_server_version() {
        assert_eq!(
            flavor::detect("mysql", "5.7.25-OceanBase_CE-v4.3.0.0"),
            "oceanbase"
        );
        assert_eq!(
            flavor::detect("mysql", "5.7.25-OceanBase-v4.2.1.1"),
            "oceanbase"
        );
        assert_eq!(flavor::detect("mysql", "8.0.11-TiDB-v7.5.0"), "tidb");
        assert_eq!(flavor::detect("mysql", "8.0.36"), "");
        assert_eq!(flavor::detect("mysql", "10.11.6-MariaDB"), "mariadb");
        assert_eq!(flavor::detect("mysql", ""), "");
        assert_eq!(
            flavor::detect(
                "postgres",
                "PostgreSQL 14.5 (KingbaseES V009R001C001B0025)"
            ),
            "kingbase"
        );
    }

    #[test]
    fn flavor_must_match_the_driver_family() {
        let mut unknown = mysql_config("nonsense");
        validate_config(&mut unknown).expect("valid");
        assert!(unknown.flavor.is_empty());

        let mut tidb = mysql_config("tidb");
        validate_config(&mut tidb).expect("valid");
        assert_eq!(tidb.flavor, "tidb");
        assert_eq!(tidb.port, 4000);

        let mut postgres = mysql_config("oceanbase");
        postgres.driver = "postgres".to_string();
        validate_config(&mut postgres).expect("valid");
        assert!(postgres.flavor.is_empty());
        assert_eq!(postgres.port, 5432);
    }

    #[test]
    fn connection_info_uses_vendor_jdbc_schemes_and_cli_tools() {
        assert_eq!(jdbc_scheme("mysql", ""), "jdbc:mysql");
        assert_eq!(jdbc_scheme("mysql", "tidb"), "jdbc:mysql");
        assert_eq!(jdbc_scheme("mysql", "mariadb"), "jdbc:mariadb");
        assert_eq!(jdbc_scheme("mysql", "oceanbase"), "jdbc:oceanbase");
        assert_eq!(jdbc_scheme("postgres", ""), "jdbc:postgresql");
        assert_eq!(jdbc_scheme("postgres", "highgo"), "jdbc:postgresql");
        assert_eq!(jdbc_scheme("postgres", "kingbase"), "jdbc:kingbase8");
        assert_eq!(jdbc_scheme("postgres", "opengauss"), "jdbc:opengauss");

        assert_eq!(pg_cli_tool(""), "psql");
        assert_eq!(pg_cli_tool("kingbase"), "ksql");
        assert_eq!(pg_cli_tool("opengauss"), "gsql");
        // Other PostgreSQL-protocol kernels authenticate through libpq.
        assert_eq!(pg_cli_tool("gaussdb"), "psql");
    }

    #[test]
    fn postgres_flavors_get_their_default_ports() {
        let mut kingbase = mysql_config("kingbase");
        kingbase.driver = "postgres".to_string();
        validate_config(&mut kingbase).expect("valid");
        assert_eq!(kingbase.flavor, "kingbase");
        assert_eq!(kingbase.port, 54321);
        // KingbaseES initializes a `test` database instead of `postgres`.
        assert_eq!(kingbase.database, "test");

        let mut highgo = mysql_config("highgo");
        highgo.driver = "postgres".to_string();
        validate_config(&mut highgo).expect("valid");
        assert_eq!(highgo.database, "highgo");
    }

    #[test]
    fn ssl_mode_validation_rejects_unknown_values() {
        assert_eq!(normalize_sql_ssl_mode("").expect("empty"), "disabled");
        assert_eq!(
            normalize_sql_ssl_mode(" Verify-Full ").expect("normalized"),
            "verify-full"
        );
        for unsupported in ["require", "true", "on", "tls"] {
            assert!(
                normalize_sql_ssl_mode(unsupported).is_err(),
                "{unsupported} must be rejected"
            );
        }
    }

    #[test]
    fn environment_is_normalized_and_unknown_values_are_rejected() {
        let mut config = mysql_config("mysql");
        config.environment = " Production ".to_string();
        validate_config(&mut config).expect("valid");
        assert_eq!(config.environment, "production");

        config.environment = "prod".to_string();
        assert!(validate_config(&mut config).is_err());
    }
}
