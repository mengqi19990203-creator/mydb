use crate::models::RestoreRecord;
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::PathBuf;
use tauri::{AppHandle, Manager};

const HISTORY_LIMIT: usize = 100;

#[derive(Debug, Serialize, Deserialize, Default)]
struct HistoryFile {
    #[serde(default)]
    version: u32,
    #[serde(default)]
    restores: Vec<RestoreRecord>,
}

fn history_path(app: &AppHandle) -> Result<PathBuf, String> {
    app.path()
        .app_config_dir()
        .map(|directory| directory.join("restore-history.json"))
        .map_err(|error| format!("无法获取配置目录: {error}"))
}

fn load(app: &AppHandle) -> Vec<RestoreRecord> {
    let Ok(path) = history_path(app) else {
        return Vec::new();
    };
    let Ok(raw) = fs::read_to_string(path) else {
        return Vec::new();
    };
    serde_json::from_str::<HistoryFile>(&raw)
        .unwrap_or_default()
        .restores
}

fn save(app: &AppHandle, restores: &[RestoreRecord]) -> Result<(), String> {
    let path = history_path(app)?;
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|error| format!("创建配置目录失败: {error}"))?;
    }
    let raw = serde_json::to_string_pretty(&HistoryFile {
        version: 1,
        restores: restores.to_vec(),
    })
    .map_err(|error| format!("序列化恢复历史失败: {error}"))?;
    let temp = path.with_extension("json.tmp");
    fs::write(&temp, raw).map_err(|error| format!("写入恢复历史失败: {error}"))?;
    #[cfg(windows)]
    if path.exists() {
        let _ = fs::remove_file(&path);
    }
    fs::rename(&temp, &path).map_err(|error| format!("保存恢复历史失败: {error}"))
}

pub(crate) fn load_records(app: &AppHandle) -> Vec<RestoreRecord> {
    load(app)
}

/// Inserts a new record or replaces the record with the same id.
pub(crate) fn upsert_record(app: &AppHandle, record: RestoreRecord) -> Result<(), String> {
    let mut restores = load(app);
    match restores.iter().position(|item| item.id == record.id) {
        Some(index) => restores[index] = record,
        None => restores.insert(0, record),
    }
    restores.truncate(HISTORY_LIMIT);
    save(app, &restores)
}

pub(crate) fn delete_record(app: &AppHandle, id: &str) -> Result<(), String> {
    let mut restores = load(app);
    restores.retain(|item| item.id != id);
    save(app, &restores)
}

pub(crate) fn clear_records(app: &AppHandle) -> Result<(), String> {
    save(app, &[])
}
