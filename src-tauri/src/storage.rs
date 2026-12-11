use crate::models::{ConnectionConfig, ConnectionGroup};
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};
use std::time::SystemTime;
use tauri::{AppHandle, Manager};

/// Parsing `connections.json` on every metadata call is measurable while a
/// query is running (the execute path reads it several times). Cache the
/// parsed value and invalidate it when the file's stamp changes or this
/// process saves a new copy.
struct ConnectionsCache {
    path: PathBuf,
    modified: Option<SystemTime>,
    len: u64,
    connections: Vec<ConnectionConfig>,
}

fn connections_cache() -> &'static Mutex<Option<ConnectionsCache>> {
    static CACHE: OnceLock<Mutex<Option<ConnectionsCache>>> = OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(None))
}

fn file_stamp(path: &Path) -> Option<(Option<SystemTime>, u64)> {
    fs::metadata(path)
        .ok()
        .map(|metadata| (metadata.modified().ok(), metadata.len()))
}

fn config_dir(app: &AppHandle) -> Result<PathBuf, String> {
    app.path()
        .app_config_dir()
        .map_err(|error| format!("无法获取配置目录: {error}"))
}

pub fn connections_path(app: &AppHandle) -> Result<PathBuf, String> {
    Ok(config_dir(app)?.join("connections.json"))
}

pub fn load_connections(app: &AppHandle) -> Result<Vec<ConnectionConfig>, String> {
    let path = connections_path(app)?;
    let Some((modified, len)) = file_stamp(&path) else {
        if let Ok(mut cache) = connections_cache().lock() {
            *cache = None;
        }
        return Ok(Vec::new());
    };

    if let Ok(cache) = connections_cache().lock() {
        if let Some(cached) = cache.as_ref() {
            if cached.path == path && cached.modified == modified && cached.len == len {
                return Ok(cached.connections.clone());
            }
        }
    }

    let raw = fs::read_to_string(&path).map_err(|error| format!("读取连接配置失败: {error}"))?;
    if raw.trim().is_empty() {
        if let Ok(mut cache) = connections_cache().lock() {
            *cache = Some(ConnectionsCache {
                path,
                modified,
                len,
                connections: Vec::new(),
            });
        }
        return Ok(Vec::new());
    }

    let connections: Vec<ConnectionConfig> =
        serde_json::from_str(&raw).map_err(|error| format!("解析连接配置失败: {error}"))?;
    if let Ok(mut cache) = connections_cache().lock() {
        *cache = Some(ConnectionsCache {
            path,
            modified,
            len,
            connections: connections.clone(),
        });
    }
    Ok(connections)
}

pub fn save_connections(app: &AppHandle, connections: &[ConnectionConfig]) -> Result<(), String> {
    let path = connections_path(app)?;
    let raw = serde_json::to_string_pretty(connections)
        .map_err(|error| format!("序列化连接配置失败: {error}"))?;
    crate::settings::write_json_atomic(&path, &raw, "连接配置")?;
    if let Ok(mut cache) = connections_cache().lock() {
        *cache = file_stamp(&path).map(|(modified, len)| ConnectionsCache {
            path,
            modified,
            len,
            connections: connections.to_vec(),
        });
    }
    Ok(())
}

pub fn groups_path(app: &AppHandle) -> Result<PathBuf, String> {
    Ok(config_dir(app)?.join("groups.json"))
}

#[derive(Debug, Serialize, Deserialize, Default)]
struct GroupsFile {
    #[serde(default)]
    version: u32,
    #[serde(default)]
    groups: Vec<ConnectionGroup>,
}

pub fn load_groups(app: &AppHandle) -> Result<Vec<ConnectionGroup>, String> {
    let path = groups_path(app)?;
    if !path.exists() {
        return Ok(Vec::new());
    }

    let raw = fs::read_to_string(&path).map_err(|error| format!("读取分组配置失败: {error}"))?;
    if raw.trim().is_empty() {
        return Ok(Vec::new());
    }

    let file: GroupsFile =
        serde_json::from_str(&raw).map_err(|error| format!("解析分组配置失败: {error}"))?;
    Ok(file.groups)
}

pub fn save_groups(app: &AppHandle, groups: &[ConnectionGroup]) -> Result<(), String> {
    let path = groups_path(app)?;
    let file = GroupsFile {
        version: 1,
        groups: groups.to_vec(),
    };
    let raw = serde_json::to_string_pretty(&file)
        .map_err(|error| format!("序列化分组配置失败: {error}"))?;
    crate::settings::write_json_atomic(&path, &raw, "分组配置")
}
