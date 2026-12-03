use crate::local_crypto;

/// Returns the base64 AES-256 key used for encrypting sensitive localStorage
/// values. The key is created on first use and kept in the OS keychain.
#[tauri::command]
pub fn local_storage_key() -> Result<String, String> {
    local_crypto::key_base64()
}
