mod ai;
mod backup;
mod connections;
mod context;
mod data;
mod data_sync;
mod database;
mod database_search;
mod docs;
mod explain;
mod export;
mod generate;
mod history;
mod import_wizard;
mod info;
mod mongo;
mod mongo_console;
mod query;
mod query_cancel;
mod redis;
mod restore;
mod script;
mod search;
mod secure_storage;
mod server;
mod sql_files;
mod sync;
mod transaction;
mod transfer;
mod window;
mod xlsx;

pub use self::redis::*;
pub use ai::*;
pub use backup::*;
pub use connections::*;
pub use context::*;
pub use data::*;
pub use data_sync::*;
pub use database::*;
pub use database_search::*;
pub use docs::*;
pub use explain::*;
pub use export::*;
pub use generate::*;
pub use history::*;
pub use import_wizard::*;
pub use info::*;
pub use mongo::*;
pub use mongo_console::*;
pub use query::*;
pub use query_cancel::*;
pub use restore::*;
pub use script::*;
pub use search::*;
pub use secure_storage::*;
pub use server::*;
pub use sql_files::*;
pub use sync::*;
pub use transaction::*;
pub use transfer::*;
pub use window::*;
pub use xlsx::*;

use crate::db::DatabaseDriver;
use crate::db::DatabaseSession;
use crate::ssh::SshTunnel;
use ::redis::aio::MultiplexedConnection;
use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use tokio::sync::Mutex;

#[derive(Clone)]
pub struct TransactionEntry {
    pub connection_id: String,
    pub session: Arc<Mutex<Box<dyn DatabaseSession>>>,
}

/// A statement currently running for a query tab. Kept so the frontend can
/// cancel it through another pooled connection without touching the executing
/// session.
#[derive(Clone)]
pub struct RunningQuery {
    pub connection_id: String,
    pub driver_kind: String,
    pub backend_id: Option<i64>,
    pub cancel_requested: Arc<AtomicBool>,
    pub started_at: std::time::Instant,
}

#[derive(Default)]
pub struct AppState {
    pub drivers: Mutex<HashMap<String, Arc<dyn DatabaseDriver>>>,
    pub redis_clients: Mutex<HashMap<String, MultiplexedConnection>>,
    /// SSH tunnels forwarding Redis traffic, kept alive with the cached client.
    pub redis_tunnels: Mutex<HashMap<String, SshTunnel>>,
    /// Last Redis logical database selected for a connection, reapplied when
    /// the multiplexed connection is recreated.
    pub redis_databases: Mutex<HashMap<String, i64>>,
    /// MongoDB clients keyed by connection id. The client is cloneable and
    /// already owns its connection pool.
    pub mongo_clients: Mutex<HashMap<String, mongodb::Client>>,
    /// Serialises first-time MongoDB client creation so parallel UI requests
    /// cannot create duplicate SSH tunnels or clients.
    pub mongo_connect_lock: Mutex<()>,
    /// SSH tunnels forwarding MongoDB traffic, kept alive with the cached client.
    pub mongo_tunnels: Mutex<HashMap<String, SshTunnel>>,
    pub passwords: Mutex<HashMap<String, String>>,
    /// Full MongoDB connection strings, kept apart from the database password.
    pub mongo_uri_secrets: Mutex<HashMap<String, String>>,
    pub ssh_passwords: Mutex<HashMap<String, String>>,
    pub ssh_key_passphrases: Mutex<HashMap<String, String>>,
    pub export_cancels: Mutex<HashMap<String, Arc<AtomicBool>>>,
    /// Running test-data generation operations.
    pub generate_cancels: Mutex<HashMap<String, Arc<AtomicBool>>>,
    /// Running import wizard operations.
    pub import_cancels: Mutex<HashMap<String, Arc<AtomicBool>>>,
    /// Running AI streaming requests, keyed by frontend request id.
    pub ai_cancels: Mutex<HashMap<String, tokio::sync::watch::Sender<bool>>>,
    /// Statements currently executing, keyed by frontend operation id.
    pub running_queries: Mutex<HashMap<String, RunningQuery>>,
    /// Last QPS counter sample per connection: (taken at, counter value).
    pub server_samples: Mutex<HashMap<String, (std::time::Instant, u64)>>,
    /// Serialises backup jobs: at most one backup runs at a time.
    pub backup_running: Mutex<bool>,
    /// Interactive SQL-editor transactions keyed by query tab id.
    pub transactions: Mutex<HashMap<String, TransactionEntry>>,
    /// Standalone query windows keyed by window label, mapped to the
    /// connection they use. The driver keeps one active database / schema per
    /// connection, so scope changes are blocked while one of these windows is
    /// open to keep every window on the same context.
    pub query_windows: std::sync::Mutex<HashMap<String, String>>,
}

/// Whether a standalone query window currently uses `connection_id`.
pub fn query_window_uses_connection(state: &AppState, connection_id: &str) -> bool {
    state
        .query_windows
        .lock()
        .map(|windows| windows.values().any(|id| id == connection_id))
        .unwrap_or(false)
}

/// Display name for a connection's engine, including protocol-compatible
/// flavors such as OceanBase or KingbaseES.
pub(crate) fn engine_label(driver: &str, flavor: &str) -> String {
    crate::flavor::label(driver, flavor)
}

/// Collapses line breaks in text that is embedded in a generated `--` comment.
/// Object names and file names may contain `\n`; left as-is it would end the
/// comment and turn the remainder into executable SQL.
pub(crate) fn comment_text(value: &str) -> String {
    value.replace(['\r', '\n'], " ")
}

/// One sanitized `-- ...` line, including the trailing newline.
pub(crate) fn comment_line(text: &str) -> String {
    format!("-- {}\n", comment_text(text))
}

/// Shared with `db::postgres`; re-exported here so command modules can keep
/// using `super::canonical_fk_action`.
pub(crate) use crate::db::canonical_fk_action;

/// Warn when two connections share a driver but not a flavor (MySQL ↔ OceanBase).
pub(crate) fn flavor_warning(
    source_driver: &str,
    source_flavor: &str,
    target_driver: &str,
    target_flavor: &str,
) -> Option<String> {
    if source_driver == target_driver && source_flavor != target_flavor {
        Some(format!(
            "源连接是 {}，目标是 {}：两者协议相同但内核不同，DDL、排序规则和函数支持可能有差异，请先审查再执行。",
            engine_label(source_driver, source_flavor),
            engine_label(target_driver, target_flavor),
        ))
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn comment_text_cannot_end_the_comment_line() {
        assert_eq!(comment_text("a\nb\rc"), "a b c");
        let line = comment_line("table\nDROP TABLE victim; --");
        assert_eq!(line, "-- table DROP TABLE victim; --\n");
        assert_eq!(line.matches('\n').count(), 1);
    }

    #[test]
    fn standalone_query_windows_lock_only_their_connection() {
        let state = AppState::default();
        assert!(!query_window_uses_connection(&state, "conn-a"));
        state
            .query_windows
            .lock()
            .unwrap()
            .insert("query-1".to_string(), "conn-a".to_string());
        assert!(query_window_uses_connection(&state, "conn-a"));
        assert!(!query_window_uses_connection(&state, "conn-b"));
        state.query_windows.lock().unwrap().remove("query-1");
        assert!(!query_window_uses_connection(&state, "conn-a"));
    }
}
