// Portions derived from DBX (Apache-2.0); modified for mydb.
// Reference: crates/dbx-core/src/persistence/history.rs
// (load_history_entries / clear_history_entries / delete_history_entry_by_id,
// retention limit options) and src-tauri/src/commands/history.rs
// (delete_history_entry ordering: persist before notifying the UI).

use crate::redact;
use crate::settings;
use crate::settings::AppSettings;
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};
use std::time::Duration;
use tauri::{AppHandle, Manager};
use uuid::Uuid;

/// History is not critical data. Keep it in memory and persist writes after a
/// short quiet period so a burst of statements (or a fast auto-refresh) does
/// not encrypt, fsync and rewrite the whole file once per statement.
const FLUSH_DELAY: Duration = Duration::from_millis(300);

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HistoryEntry {
    pub id: String,
    pub connection_id: String,
    pub connection_name: String,
    pub sql: String,
    pub executed_at: String,
    pub elapsed_ms: u64,
    pub success: bool,
    pub error: Option<String>,
}

struct HistoryBuffer {
    path: PathBuf,
    entries: Vec<HistoryEntry>,
    loaded: bool,
    dirty: bool,
    flush_scheduled: bool,
}

impl HistoryBuffer {
    fn new(path: &Path) -> Self {
        Self {
            path: path.to_path_buf(),
            entries: Vec::new(),
            loaded: false,
            dirty: false,
            flush_scheduled: false,
        }
    }

    fn ensure_loaded(&mut self) -> Result<(), String> {
        if self.loaded {
            return Ok(());
        }
        let mut entries = load_file(&self.path)?;
        // Upgrade history written before credential redaction existed.
        if scrub(&mut entries) {
            write_file(&self.path, &entries)?;
        }
        self.entries = entries;
        self.loaded = true;
        Ok(())
    }

    fn flush_now(&mut self) -> Result<(), String> {
        self.flush_scheduled = false;
        if !self.dirty {
            return Ok(());
        }
        self.dirty = false;
        if let Err(error) = save_file(&self.path, &self.entries) {
            self.dirty = true;
            return Err(error);
        }
        Ok(())
    }
}

#[derive(Default)]
struct HistoryState {
    buffer: Option<HistoryBuffer>,
}

impl HistoryState {
    fn buffer_for(&mut self, path: &Path) -> &mut HistoryBuffer {
        let stale = self
            .buffer
            .as_ref()
            .is_none_or(|buffer| buffer.path != path);
        if stale {
            self.buffer = Some(HistoryBuffer::new(path));
        }
        self.buffer
            .as_mut()
            .expect("history buffer was just created")
    }
}

fn history_state() -> &'static Mutex<HistoryState> {
    static STATE: OnceLock<Mutex<HistoryState>> = OnceLock::new();
    STATE.get_or_init(|| Mutex::new(HistoryState::default()))
}

fn with_state<T>(
    action: impl FnOnce(&mut HistoryState) -> Result<T, String>,
) -> Result<T, String> {
    let mut state = history_state()
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    action(&mut state)
}

#[cfg(test)]
fn with_lock<T>(action: impl FnOnce() -> Result<T, String>) -> Result<T, String> {
    with_state(|_| action())
}

/// Writes the latest in-memory snapshot once, after `FLUSH_DELAY`. Additional
/// records that arrive during the delay are folded into the same write. The
/// state lock is held while writing, so `clear` / `delete` can never race a
/// stale snapshot back onto disk.
fn flush_loop() {
    std::thread::sleep(FLUSH_DELAY);
    let _ = with_state(|state| {
        let Some(buffer) = state.buffer.as_mut() else {
            return Ok(());
        };
        if let Err(error) = buffer.flush_now() {
            eprintln!("保存执行历史失败: {error}");
        }
        Ok(())
    });
}

/// Persists pending history before the process exits. The regular flush may
/// still be sleeping or waiting for the lock; this call is synchronous.
pub fn flush(app: &AppHandle) -> Result<(), String> {
    let path = history_path(app)?;
    with_state(|state| match state.buffer.as_mut() {
        Some(buffer) if buffer.path == path => buffer.flush_now(),
        _ => Ok(()),
    })
}

fn history_path(app: &AppHandle) -> Result<PathBuf, String> {
    let dir = app
        .path()
        .app_config_dir()
        .map_err(|error| format!("无法获取配置目录: {error}"))?;
    Ok(dir.join("history.json"))
}

fn load_file(path: &Path) -> Result<Vec<HistoryEntry>, String> {
    if !path.exists() {
        return Ok(Vec::new());
    }

    let raw = fs::read_to_string(path).map_err(|error| format!("读取执行历史失败: {error}"))?;
    if raw.trim().is_empty() {
        return Ok(Vec::new());
    }
    let raw = crate::local_crypto::decrypt_if_needed(&raw)
        .map_err(|error| format!("读取执行历史失败: {error}"))?;

    serde_json::from_str(&raw).map_err(|error| format!("解析执行历史失败: {error}"))
}

/// Masks credential literals in place and reports whether anything changed.
fn scrub(entries: &mut [HistoryEntry]) -> bool {
    let mut changed = false;
    for entry in entries {
        let sql = redact::redact_sql_secrets(&entry.sql);
        if sql != entry.sql {
            entry.sql = sql;
            changed = true;
        }
        if let Some(error) = entry.error.as_mut() {
            let redacted = redact::redact_error_secrets(error);
            if redacted != *error {
                *error = redacted;
                changed = true;
            }
        }
    }
    changed
}

fn write_file(path: &Path, entries: &[HistoryEntry]) -> Result<(), String> {
    let raw = serde_json::to_string_pretty(entries)
        .map_err(|error| format!("序列化执行历史失败: {error}"))?;
    let raw = crate::local_crypto::encrypt_optional(&raw)
        .map_err(|error| format!("加密执行历史失败: {error}"))?;
    settings::write_json_atomic(path, &raw, "执行历史")
}

fn save_file(path: &Path, entries: &[HistoryEntry]) -> Result<(), String> {
    // History is written automatically and may contain credential-changing
    // statements. Scrub the persisted copy (including older entries that are
    // rewritten by retention / delete operations) so passwords do not stay in
    // `history.json` in clear text.
    let mut scrubbed = entries.to_vec();
    scrub(&mut scrubbed);
    write_file(path, &scrubbed)
}

fn trim_entries(entries: &mut Vec<HistoryEntry>, limit: usize) {
    if limit > 0 && entries.len() > limit {
        entries.truncate(limit);
    }
}

pub fn load(app: &AppHandle) -> Result<Vec<HistoryEntry>, String> {
    let path = history_path(app)?;
    with_state(|state| {
        let buffer = state.buffer_for(&path);
        buffer.ensure_loaded()?;
        Ok(buffer.entries.clone())
    })
}

/// Reads history and rewrites it once if an entry still contains a credential
/// literal (written before history redaction was introduced).
#[cfg(test)]
fn load_scrubbed(path: &Path) -> Result<Vec<HistoryEntry>, String> {
    with_lock(|| {
        let mut entries = load_file(path)?;
        if scrub(&mut entries) {
            write_file(path, &entries)?;
        }
        Ok(entries)
    })
}

pub fn retention_limit(app: &AppHandle) -> usize {
    settings::load(app).history_retention_limit
}

pub fn clear(app: &AppHandle) -> Result<(), String> {
    let path = history_path(app)?;
    with_state(|state| {
        clear_path(&path)?;
        if let Some(buffer) = state.buffer.as_mut().filter(|buffer| buffer.path == path) {
            buffer.entries.clear();
            buffer.loaded = true;
            buffer.dirty = false;
        }
        Ok(())
    })
}

fn clear_path(path: &Path) -> Result<(), String> {
    if path.exists() {
        fs::remove_file(path).map_err(|error| format!("清空执行历史失败: {error}"))?;
    }
    Ok(())
}

#[cfg(test)]
fn clear_at(path: &Path) -> Result<(), String> {
    with_lock(|| clear_path(path))
}

pub fn delete(app: &AppHandle, id: &str) -> Result<(), String> {
    let path = history_path(app)?;
    with_state(|state| {
        if let Some(buffer) = state.buffer.as_mut().filter(|buffer| buffer.path == path) {
            buffer.ensure_loaded()?;
            let before = buffer.entries.len();
            buffer.entries.retain(|entry| entry.id != id);
            if buffer.entries.len() == before {
                return Ok(());
            }
            save_file(&path, &buffer.entries)?;
            buffer.dirty = false;
            return Ok(());
        }
        delete_path(&path, id)
    })
}

fn delete_path(path: &Path, id: &str) -> Result<(), String> {
    let mut entries = load_file(path)?;
    let before = entries.len();
    entries.retain(|entry| entry.id != id);
    if entries.len() == before {
        return Ok(());
    }
    save_file(path, &entries)
}

#[cfg(test)]
fn delete_at(path: &Path, id: &str) -> Result<(), String> {
    with_lock(|| delete_path(path, id))
}

pub fn clear_for_connection(app: &AppHandle, connection_id: &str) -> Result<(), String> {
    let path = history_path(app)?;
    with_state(|state| {
        if let Some(buffer) = state.buffer.as_mut().filter(|buffer| buffer.path == path) {
            buffer.ensure_loaded()?;
            let before = buffer.entries.len();
            buffer
                .entries
                .retain(|entry| entry.connection_id != connection_id);
            if buffer.entries.len() == before {
                return Ok(());
            }
            save_file(&path, &buffer.entries)?;
            buffer.dirty = false;
            return Ok(());
        }
        clear_for_connection_path(&path, connection_id)
    })
}

fn clear_for_connection_path(path: &Path, connection_id: &str) -> Result<(), String> {
    let mut entries = load_file(path)?;
    let before = entries.len();
    entries.retain(|entry| entry.connection_id != connection_id);
    if entries.len() == before {
        return Ok(());
    }
    save_file(path, &entries)
}

#[cfg(test)]
fn clear_for_connection_at(path: &Path, connection_id: &str) -> Result<(), String> {
    with_lock(|| clear_for_connection_path(path, connection_id))
}

pub fn set_retention_limit(app: &AppHandle, limit: usize) -> Result<(), String> {
    let settings_path = settings::settings_path(app)?;
    let history_path = history_path(app)?;
    set_retention_limit_at(&settings_path, &history_path, limit)
}

fn set_retention_limit_at(
    settings_path: &Path,
    history_path: &Path,
    limit: usize,
) -> Result<(), String> {
    if !settings::is_valid_history_retention(limit) {
        return Err(format!("不支持的历史保留条数：{limit}"));
    }
    settings::save_at(
        settings_path,
        &AppSettings {
            history_retention_limit: limit,
        },
    )?;
    with_state(|state| {
        let buffer = state.buffer_for(history_path);
        buffer.ensure_loaded()?;
        let before = buffer.entries.len();
        trim_entries(&mut buffer.entries, limit);
        if buffer.entries.len() != before {
            save_file(&buffer.path, &buffer.entries)?;
            buffer.dirty = false;
        }
        Ok(())
    })
}

#[allow(clippy::too_many_arguments)]
pub fn record(
    app: &AppHandle,
    connection_id: &str,
    connection_name: &str,
    sql: &str,
    elapsed_ms: u64,
    success: bool,
    error: Option<String>,
) -> Result<(), String> {
    let path = history_path(app)?;
    let limit = retention_limit(app);
    let mut entry = HistoryEntry {
        id: Uuid::new_v4().to_string(),
        connection_id: connection_id.to_string(),
        connection_name: connection_name.to_string(),
        sql: sql.to_string(),
        executed_at: chrono::Utc::now().to_rfc3339(),
        elapsed_ms,
        success,
        error,
    };
    // The in-memory copy is what the history panel reads, so redact it here
    // instead of waiting for the next disk round-trip.
    scrub(std::slice::from_mut(&mut entry));

    with_state(|state| {
        let buffer = state.buffer_for(&path);
        buffer.ensure_loaded()?;
        buffer.entries.insert(0, entry);
        trim_entries(&mut buffer.entries, limit);
        buffer.dirty = true;
        if !buffer.flush_scheduled {
            buffer.flush_scheduled = true;
            std::thread::spawn(flush_loop);
        }
        Ok(())
    })
}

#[cfg(test)]
fn record_at(path: &Path, limit: usize, entry: HistoryEntry) -> Result<(), String> {
    with_lock(|| {
        let mut entries = load_file(path)?;
        entries.insert(0, entry);
        trim_entries(&mut entries, limit);
        save_file(path, &entries)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(id: &str, connection_id: &str) -> HistoryEntry {
        HistoryEntry {
            id: id.to_string(),
            connection_id: connection_id.to_string(),
            connection_name: connection_id.to_string(),
            sql: format!("SELECT {id}"),
            executed_at: "2026-12-01T00:00:00Z".to_string(),
            elapsed_ms: 0,
            success: true,
            error: None,
        }
    }

    fn seed(path: &Path, entries: &[HistoryEntry]) {
        save_file(path, entries).unwrap();
    }

    #[test]
    fn trims_oldest_entries_to_limit() {
        let mut entries = vec![
            entry("a", "c1"),
            entry("b", "c1"),
            entry("c", "c1"),
        ];
        trim_entries(&mut entries, 2);
        assert_eq!(
            entries.iter().map(|item| item.id.as_str()).collect::<Vec<_>>(),
            vec!["a", "b"]
        );

        trim_entries(&mut entries, 0);
        assert_eq!(entries.len(), 2);
    }

    #[test]
    fn record_keeps_only_latest_entries() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("history.json");
        record_at(&path, 2, entry("a", "c1")).unwrap();
        record_at(&path, 2, entry("b", "c1")).unwrap();
        record_at(&path, 2, entry("c", "c1")).unwrap();

        let entries = load_file(&path).unwrap();
        assert_eq!(
            entries.iter().map(|item| item.id.as_str()).collect::<Vec<_>>(),
            vec!["c", "b"]
        );
    }

    #[test]
    fn record_redacts_credential_literals_on_disk() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("history.json");
        let mut secret = entry("a", "c1");
        secret.sql = "CREATE USER 'app'@'%' IDENTIFIED BY 's3cret'".to_string();
        secret.error = Some("Error 1064 near 'IDENTIFIED BY 's3cret'' at line 1".to_string());
        record_at(&path, 10, secret).unwrap();

        let raw = fs::read_to_string(&path).unwrap();
        assert!(!raw.contains("s3cret"));
        let entries = load_file(&path).unwrap();
        assert_eq!(entries[0].sql, "CREATE USER 'app'@'%' IDENTIFIED BY '***'");
        let error = entries[0].error.as_deref().unwrap();
        assert!(!error.contains("s3cret"));
        assert!(error.contains("凭据已隐藏"));
    }

    #[test]
    fn load_scrubs_entries_written_before_redaction() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("history.json");
        let mut legacy = entry("a", "c1");
        legacy.sql = "ALTER ROLE app PASSWORD 's3cret'".to_string();
        // Bypass save_file to simulate a file written by an older version.
        fs::write(&path, serde_json::to_string_pretty(&[legacy]).unwrap()).unwrap();

        let entries = load_scrubbed(&path).unwrap();
        assert_eq!(entries[0].sql, "ALTER ROLE app PASSWORD '***'");
        assert!(!fs::read_to_string(&path).unwrap().contains("s3cret"));
    }

    #[test]
    fn delete_removes_only_the_matching_id() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("history.json");
        seed(&path, &[entry("a", "c1"), entry("b", "c1"), entry("c", "c2")]);

        delete_at(&path, "b").unwrap();
        delete_at(&path, "missing").unwrap();

        let entries = load_file(&path).unwrap();
        assert_eq!(
            entries.iter().map(|item| item.id.as_str()).collect::<Vec<_>>(),
            vec!["a", "c"]
        );
    }

    #[test]
    fn clears_only_the_matching_connection() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("history.json");
        seed(&path, &[entry("a", "c1"), entry("b", "c2"), entry("c", "c1")]);

        clear_for_connection_at(&path, "c1").unwrap();

        let entries = load_file(&path).unwrap();
        assert_eq!(
            entries.iter().map(|item| item.id.as_str()).collect::<Vec<_>>(),
            vec!["b"]
        );
    }

    #[test]
    fn lowering_retention_trims_immediately_and_persists() {
        let dir = tempfile::tempdir().unwrap();
        let settings_path = dir.path().join("settings.json");
        let history_path = dir.path().join("history.json");
        seed(
            &history_path,
            &[
                entry("a", "c1"),
                entry("b", "c1"),
                entry("c", "c1"),
                entry("d", "c1"),
                entry("e", "c1"),
            ],
        );

        set_retention_limit_at(&settings_path, &history_path, 200).unwrap();
        assert_eq!(settings::load_at(&settings_path).history_retention_limit, 200);
        let entries = load_file(&history_path).unwrap();
        assert_eq!(
            entries.iter().map(|item| item.id.as_str()).collect::<Vec<_>>(),
            vec!["a", "b", "c", "d", "e"]
        );

        set_retention_limit_at(&settings_path, &history_path, 0).unwrap();
        assert_eq!(load_file(&history_path).unwrap().len(), 5);

        assert!(set_retention_limit_at(&settings_path, &history_path, 123).is_err());
        assert_eq!(settings::load_at(&settings_path).history_retention_limit, 0);
    }

    #[test]
    fn concurrent_records_do_not_lose_entries() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("history.json");
        let handles: Vec<_> = (0..8)
            .map(|worker| {
                let path = path.clone();
                std::thread::spawn(move || {
                    for index in 0..25 {
                        record_at(&path, 0, entry(&format!("{worker}-{index}"), "c1")).unwrap();
                    }
                })
            })
            .collect();
        for handle in handles {
            handle.join().unwrap();
        }

        let entries = load_file(&path).unwrap();
        assert_eq!(entries.len(), 200);
        let mut ids: Vec<_> = entries.iter().map(|item| item.id.clone()).collect();
        ids.sort();
        ids.dedup();
        assert_eq!(ids.len(), 200);
    }
}
