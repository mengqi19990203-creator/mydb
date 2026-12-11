// Portions derived from DBX (Apache-2.0); modified for mydb.
// Reference: crates/dbx-core/src/persistence/history.rs (retention options),
// src-tauri/src/commands/app_settings.rs (validated setting persistence).

use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};
use std::time::SystemTime;
use tauri::{AppHandle, Manager};

pub const DEFAULT_HISTORY_RETENTION_LIMIT: usize = 1000;
pub const HISTORY_RETENTION_OPTIONS: [usize; 5] = [0, 200, 1000, 5000, 10000];

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct AppSettings {
    pub history_retention_limit: usize,
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            history_retention_limit: DEFAULT_HISTORY_RETENTION_LIMIT,
        }
    }
}

pub fn is_valid_history_retention(limit: usize) -> bool {
    HISTORY_RETENTION_OPTIONS.contains(&limit)
}

pub fn settings_path(app: &AppHandle) -> Result<PathBuf, String> {
    let dir = app
        .path()
        .app_config_dir()
        .map_err(|error| format!("无法获取配置目录: {error}"))?;
    Ok(dir.join("settings.json"))
}

struct SettingsCache {
    path: PathBuf,
    modified: Option<SystemTime>,
    len: u64,
    settings: AppSettings,
}

fn settings_cache() -> &'static Mutex<Option<SettingsCache>> {
    static CACHE: OnceLock<Mutex<Option<SettingsCache>>> = OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(None))
}

/// `retention_limit` is read for every executed statement, so cache the
/// parsed settings file and refresh it only when its stamp changes.
pub fn load(app: &AppHandle) -> AppSettings {
    let Ok(path) = settings_path(app) else {
        return AppSettings::default();
    };
    let stamp = fs::metadata(&path)
        .ok()
        .map(|metadata| (metadata.modified().ok(), metadata.len()));

    if let Some((modified, len)) = stamp {
        if let Ok(cache) = settings_cache().lock() {
            if let Some(cached) = cache.as_ref() {
                if cached.path == path && cached.modified == modified && cached.len == len {
                    return cached.settings.clone();
                }
            }
        }
    }

    let settings = load_at(&path);
    if let Ok(mut cache) = settings_cache().lock() {
        *cache = stamp.map(|(modified, len)| SettingsCache {
            path,
            modified,
            len,
            settings: settings.clone(),
        });
    }
    settings
}

pub fn load_at(path: &Path) -> AppSettings {
    let raw = match fs::read_to_string(path) {
        Ok(raw) if !raw.trim().is_empty() => raw,
        _ => return AppSettings::default(),
    };
    let mut settings: AppSettings = match serde_json::from_str(&raw) {
        Ok(settings) => settings,
        Err(_) => return AppSettings::default(),
    };
    if !is_valid_history_retention(settings.history_retention_limit) {
        settings.history_retention_limit = DEFAULT_HISTORY_RETENTION_LIMIT;
    }
    settings
}

pub fn save_at(path: &Path, settings: &AppSettings) -> Result<(), String> {
    let raw = serde_json::to_string_pretty(settings)
        .map_err(|error| format!("序列化设置失败: {error}"))?;
    write_json_atomic(path, &raw, "设置")?;
    if let Ok(mut cache) = settings_cache().lock() {
        *cache = fs::metadata(path).ok().map(|metadata| SettingsCache {
            path: path.to_path_buf(),
            modified: metadata.modified().ok(),
            len: metadata.len(),
            settings: settings.clone(),
        });
    }
    Ok(())
}

pub(crate) fn write_json_atomic(path: &Path, raw: &str, label: &str) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|error| format!("创建配置目录失败: {error}"))?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            // Connection metadata, SQL history and AI usage records are
            // user-private; keep the whole configuration directory private.
            let _ = fs::set_permissions(parent, fs::Permissions::from_mode(0o700));
        }
    }
    let file_name = path
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("settings.json");
    // Random suffix + create_new: never reuse or follow a pre-existing path
    // (e.g. a symlink planted in the config directory).
    let temp_path = path.with_file_name(format!(
        ".{file_name}.{}.tmp",
        uuid::Uuid::new_v4().simple()
    ));
    {
        use std::io::Write;

        let mut options = fs::OpenOptions::new();
        options.write(true).create_new(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        let mut file = options
            .open(&temp_path)
            .map_err(|error| format!("写入{label}失败: {error}"))?;
        file.write_all(raw.as_bytes())
            .map_err(|error| format!("写入{label}失败: {error}"))?;
        file.sync_all()
            .map_err(|error| format!("写入{label}失败: {error}"))?;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = fs::set_permissions(&temp_path, fs::Permissions::from_mode(0o600));
    }

    #[cfg(windows)]
    if path.exists() {
        fs::remove_file(path).map_err(|error| format!("替换{label}失败: {error}"))?;
    }

    fs::rename(&temp_path, path).map_err(|error| format!("保存{label}失败: {error}"))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn loads_defaults_when_file_is_missing_or_corrupt() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.json");
        assert_eq!(
            load_at(&path).history_retention_limit,
            DEFAULT_HISTORY_RETENTION_LIMIT
        );

        fs::write(&path, "{not json").unwrap();
        assert_eq!(
            load_at(&path).history_retention_limit,
            DEFAULT_HISTORY_RETENTION_LIMIT
        );

        fs::write(&path, r#"{"historyRetentionLimit": 123}"#).unwrap();
        assert_eq!(
            load_at(&path).history_retention_limit,
            DEFAULT_HISTORY_RETENTION_LIMIT
        );
    }

    #[test]
    fn saves_and_reloads_valid_limits() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.json");
        save_at(
            &path,
            &AppSettings {
                history_retention_limit: 200,
            },
        )
        .unwrap();
        assert_eq!(load_at(&path).history_retention_limit, 200);
    }

    #[test]
    fn accepts_only_supported_retention_limits() {
        for limit in HISTORY_RETENTION_OPTIONS {
            assert!(is_valid_history_retention(limit));
        }
        assert!(!is_valid_history_retention(123));
        assert!(!is_valid_history_retention(1));
    }
}
