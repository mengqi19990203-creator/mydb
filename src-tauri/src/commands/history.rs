// Portions derived from DBX (Apache-2.0); modified for mydb.
// Reference: src-tauri/src/commands/history.rs (delete_history_entry,
// clear_history_by_source, history retention commands).

use crate::history::{self, HistoryEntry};
use tauri::AppHandle;

#[tauri::command]
pub fn list_history(app: AppHandle) -> Result<Vec<HistoryEntry>, String> {
    history::load(&app)
}

#[tauri::command]
pub fn clear_history(app: AppHandle) -> Result<(), String> {
    history::clear(&app)
}

#[tauri::command]
pub fn delete_history_entry(app: AppHandle, id: String) -> Result<(), String> {
    history::delete(&app, &id)
}

#[tauri::command]
pub fn clear_history_for_connection(
    app: AppHandle,
    connection_id: String,
) -> Result<(), String> {
    history::clear_for_connection(&app, &connection_id)
}

#[tauri::command]
pub fn get_history_retention_limit(app: AppHandle) -> Result<usize, String> {
    Ok(history::retention_limit(&app))
}

#[tauri::command]
pub fn set_history_retention_limit(app: AppHandle, limit: usize) -> Result<(), String> {
    history::set_retention_limit(&app, limit)
}
