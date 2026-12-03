//! At-rest encryption for local sensitive data.
//!
//! Execution history is written to `history.json`; the frontend keeps saved
//! datasets, AI conversations and other potentially sensitive values in
//! localStorage. Both use the same random 256-bit AES-GCM key, created on
//! first use and stored in the OS keychain. Losing the keychain entry makes the
//! encrypted files unreadable; the app then reports an error instead of
//! silently overwriting the data.

use aes_gcm::aead::{Aead, KeyInit};
use aes_gcm::{Aes256Gcm, Nonce};
use base64::engine::general_purpose::STANDARD as BASE64;
use base64::Engine as _;
use rand::RngCore;
use std::sync::OnceLock;

/// Envelope marker. JSON payloads never start with this prefix, so existing
/// plaintext files can be migrated on the next write.
const PREFIX: &str = "mydb:v1:";
const KEY_SCOPE: (&str, &str) = ("local-storage", "key");

fn cached_key() -> Result<[u8; 32], String> {
    static KEY: OnceLock<Result<[u8; 32], String>> = OnceLock::new();
    KEY.get_or_init(load_or_create_key).clone()
}

fn load_or_create_key() -> Result<[u8; 32], String> {
    if let Some(stored) = crate::keychain::load(KEY_SCOPE.0, KEY_SCOPE.1)? {
        let bytes = BASE64
            .decode(stored.trim())
            .map_err(|error| format!("本地存储密钥格式无效: {error}"))?;
        if bytes.len() == 32 {
            let mut key = [0u8; 32];
            key.copy_from_slice(&bytes);
            return Ok(key);
        }
    }
    let mut key = [0u8; 32];
    rand::rng().fill_bytes(&mut key);
    crate::keychain::store(KEY_SCOPE.0, KEY_SCOPE.1, &BASE64.encode(key))?;
    Ok(key)
}

fn encrypt_with_key(key: &[u8], plaintext: &[u8]) -> Result<String, String> {
    let cipher = Aes256Gcm::new_from_slice(key)
        .map_err(|error| format!("初始化本地加密失败: {error}"))?;
    let mut nonce_bytes = [0u8; 12];
    rand::rng().fill_bytes(&mut nonce_bytes);
    let nonce = Nonce::try_from(nonce_bytes.as_slice())
        .map_err(|_| "本地加密 nonce 长度无效".to_string())?;
    let ciphertext = cipher
        .encrypt(&nonce, plaintext)
        .map_err(|error| format!("本地加密失败: {error}"))?;
    Ok(format!(
        "{PREFIX}{}:{}",
        BASE64.encode(nonce_bytes),
        BASE64.encode(ciphertext)
    ))
}

fn decrypt_with_key(key: &[u8], payload: &str) -> Result<String, String> {
    let body = payload
        .strip_prefix(PREFIX)
        .ok_or_else(|| "不是有效的加密载荷".to_string())?;
    let (nonce_part, ciphertext_part) = body
        .split_once(':')
        .ok_or_else(|| "加密载荷缺少分隔符".to_string())?;
    let nonce_bytes = BASE64
        .decode(nonce_part)
        .map_err(|error| format!("加密载荷 nonce 无效: {error}"))?;
    let ciphertext = BASE64
        .decode(ciphertext_part)
        .map_err(|error| format!("加密载荷内容无效: {error}"))?;
    let cipher = Aes256Gcm::new_from_slice(key)
        .map_err(|error| format!("初始化本地解密失败: {error}"))?;
    let nonce = Nonce::try_from(nonce_bytes.as_slice())
        .map_err(|_| "加密载荷 nonce 长度无效".to_string())?;
    let plaintext = cipher
        .decrypt(&nonce, ciphertext.as_ref())
        .map_err(|_| "本地数据解密失败，密钥可能已变更".to_string())?;
    String::from_utf8(plaintext).map_err(|error| format!("解密内容不是 UTF-8: {error}"))
}

pub fn is_encrypted(raw: &str) -> bool {
    raw.starts_with(PREFIX)
}

/// Encrypts arbitrary text with the keychain-backed key.
pub fn encrypt(plaintext: &str) -> Result<String, String> {
    encrypt_with_key(&cached_key()?, plaintext.as_bytes())
}

/// Returns the base64 key so the WebView can encrypt localStorage values with
/// the same key. The key never leaves the local trust boundary.
pub fn key_base64() -> Result<String, String> {
    Ok(BASE64.encode(cached_key()?))
}

/// History is written through this helper. Unit tests cover the crypto helpers
/// directly and keep history files in plaintext so they never touch the
/// keychain.
pub fn encrypt_optional(plaintext: &str) -> Result<String, String> {
    #[cfg(test)]
    {
        Ok(plaintext.to_string())
    }
    #[cfg(not(test))]
    {
        encrypt(plaintext)
    }
}

pub fn decrypt_if_needed(raw: &str) -> Result<String, String> {
    if is_encrypted(raw) {
        decrypt_with_key(&cached_key()?, raw)
    } else {
        Ok(raw.to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trips_and_rejects_tampering() {
        let key = [7u8; 32];
        let payload = encrypt_with_key(&key, b"CREATE USER 'app' IDENTIFIED BY 'x'")
            .expect("encrypt");
        assert!(payload.starts_with(PREFIX));
        assert!(!payload.contains("IDENTIFIED"));
        assert_eq!(
            decrypt_with_key(&key, &payload).expect("decrypt"),
            "CREATE USER 'app' IDENTIFIED BY 'x'"
        );

        // Flip the first nonce character; the decoded nonce changes, so the
        // authentication tag no longer matches.
        let mut bytes = payload.clone().into_bytes();
        let index = PREFIX.len();
        bytes[index] = if bytes[index] == b'A' { b'B' } else { b'A' };
        let tampered = String::from_utf8(bytes).expect("utf-8");
        assert!(decrypt_with_key(&key, &tampered).is_err());
        assert!(decrypt_with_key(&[8u8; 32], &payload).is_err());
        assert!(decrypt_with_key(&key, "not-an-envelope").is_err());
    }

    #[test]
    fn plaintext_is_detected_for_migration() {
        assert!(!is_encrypted("[]"));
        assert!(is_encrypted(&format!("{PREFIX}abc:def")));
        assert_eq!(
            decrypt_if_needed("plain json").expect("plaintext"),
            "plain json"
        );
    }
}
