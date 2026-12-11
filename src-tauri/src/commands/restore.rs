use super::connections::ensure_writable;
use super::mongo::{client_for, document_to_json, json_to_bson};
use super::script::{is_transaction_control, preview_text, read_script};
use super::{AppState, driver_for};
use crate::db::sql_script::{ScriptStatement, split_sql_script};
use crate::models::{
    ConnectionConfig, MongoDumpSummary, RestoreOptions, RestoreProgress, RestoreRecord,
    RestoreSourceObject, RestoreSourcePreview, RestoreSummary, SqliteBackupSummary,
};
use crate::navicat_nb3::{Nb3Archive, Nb3SqlReader, ensure_supported_driver, is_nb3_path};
use crate::restore_store;
use crate::storage;
use chrono::Local;
use mongodb::bson::{Bson, Document, doc};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::VecDeque;
use std::fs::{self, File};
use std::io::{BufRead, BufReader, BufWriter, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter, State};
use uuid::Uuid;

const MAX_BATCH_SIZE: u32 = 5_000;
const SQLITE_MAGIC: &[u8] = b"SQLite format 3\0";
const DUMP_FORMAT: &str = "mydb-mongo-dump";
const MAX_MANIFEST_BYTES: u64 = 10 * 1024 * 1024;
const MAX_DUMP_LINE_BYTES: u64 = 16 * 1024 * 1024;

fn load_config(app: &AppHandle, connection_id: &str) -> Result<ConnectionConfig, String> {
    storage::load_connections(app)?
        .into_iter()
        .find(|item| item.id == connection_id)
        .ok_or_else(|| "连接不存在".to_string())
}

fn sqlite_magic(path: &Path) -> bool {
    let Ok(mut file) = File::open(path) else {
        return false;
    };
    let mut header = [0u8; 16];
    std::io::Read::read_exact(&mut file, &mut header).is_ok() && header == SQLITE_MAGIC
}

fn detect_source_kind(config: &ConnectionConfig, path: &Path) -> Result<&'static str, String> {
    if !path.exists() {
        return Err("恢复源不存在".to_string());
    }
    let kind = if path.is_dir() {
        if path.join("manifest.json").is_file() {
            "mongo-dump"
        } else {
            return Err(
                "目录中缺少 manifest.json；mongodump 生成的 bson 目录暂不支持，请使用 mydb 导出的 MongoDB 备份"
                    .to_string(),
            );
        }
    } else if sqlite_magic(path) {
        "sqlite"
    } else if is_nb3_path(path) {
        "nb3"
    } else {
        "sql"
    };
    match (kind, config.driver.as_str()) {
        ("sqlite", "sqlite") => {}
        ("mongo-dump", "mongodb") => {}
        ("nb3", "mysql" | "postgres") => {}
        ("sql", "mysql" | "postgres" | "sqlite") => {}
        ("sqlite", other) => {
            return Err(format!("SQLite 备份只能恢复到 SQLite 连接，当前连接是 {other}"));
        }
        ("mongo-dump", other) => {
            return Err(format!("MongoDB 备份只能恢复到 MongoDB 连接，当前连接是 {other}"));
        }
        ("nb3", other) => {
            return Err(format!("Navicat 备份只能恢复到 MySQL / PostgreSQL 连接，当前连接是 {other}"));
        }
        (_, "redis" | "mongodb") => {
            return Err("当前连接不支持执行 SQL 恢复".to_string());
        }
        _ => {}
    }
    Ok(kind)
}

fn emit_progress(
    app: &AppHandle,
    operation_id: Option<&str>,
    started: Instant,
    stage: &str,
    message: String,
    object: Option<String>,
    index: u64,
    total: Option<u64>,
) {
    let _ = app.emit(
        "restore:progress",
        RestoreProgress {
            operation_id: operation_id.map(str::to_string),
            stage: stage.to_string(),
            message,
            object,
            index,
            total,
            elapsed_ms: started.elapsed().as_millis() as u64,
        },
    );
}

fn save_record(app: &AppHandle, record: &RestoreRecord) {
    let _ = restore_store::upsert_record(app, record.clone());
}

fn new_record(
    config: &ConnectionConfig,
    path: &str,
    kind: &str,
    total: Option<u64>,
    start_index: u64,
) -> RestoreRecord {
    let resume = start_index.min(total.unwrap_or(start_index));
    RestoreRecord {
        id: Uuid::new_v4().to_string(),
        connection_id: config.id.clone(),
        connection_name: config.name.clone(),
        source_path: path.to_string(),
        source_kind: kind.to_string(),
        started_at: Local::now().to_rfc3339(),
        finished_at: None,
        status: "running".to_string(),
        applied: resume,
        total,
        next_index: resume,
        can_resume: false,
        error: None,
        safety_backup: None,
    }
}

fn finish_record(app: &AppHandle, mut record: RestoreRecord) -> RestoreRecord {
    record.finished_at = Some(Local::now().to_rfc3339());
    record.can_resume = record.status != "success"
        && record
            .total
            .map(|total| record.next_index < total)
            .unwrap_or(true);
    save_record(app, &record);
    record
}

#[tauri::command]
pub async fn preview_restore_source(
    app: AppHandle,
    connection_id: String,
    path: String,
) -> Result<RestoreSourcePreview, String> {
    let config = load_config(&app, &connection_id)?;
    let path = path.trim().to_string();
    let target = PathBuf::from(&path);
    let kind = detect_source_kind(&config, &target)?;
    let size_bytes = if target.is_dir() {
        0
    } else {
        fs::metadata(&target).map_err(|error| format!("读取恢复源失败: {error}"))?.len()
    };
    let mut warnings = Vec::new();
    if config.read_only {
        warnings.push("当前连接为只读模式，恢复会被拒绝。".to_string());
    }
    let mut preview = RestoreSourcePreview {
        path: path.clone(),
        kind: kind.to_string(),
        driver: config.driver.clone(),
        size_bytes,
        statement_count: None,
        total_rows: None,
        database: None,
        schema: None,
        source_driver: None,
        objects: Vec::new(),
        warnings: Vec::new(),
    };
    match kind {
        "sql" => {
            let (text, bytes) = read_script(&path)?;
            let statements = split_sql_script(&text, &config.driver)?;
            if statements.is_empty() {
                return Err("SQL 文件没有可执行语句".to_string());
            }
            preview.size_bytes = bytes;
            preview.statement_count = Some(statements.len());
        }
        "nb3" => {
            ensure_supported_driver(&config.driver)?;
            let archive = Nb3Archive::open(&target)?;
            let source_driver = archive.driver_name().to_string();
            if source_driver != config.driver {
                warnings.push(format!(
                    "备份来自 {source_driver}，当前连接是 {}，无法恢复。",
                    config.driver
                ));
            }
            let (database, schema) = archive.source_database_and_schema();
            preview.database = (!database.is_empty()).then_some(database);
            preview.schema = (!schema.is_empty()).then_some(schema);
            preview.source_driver = Some(source_driver);
            let objects = archive.object_summaries();
            preview.total_rows = Some(objects.iter().filter_map(|item| item.2).sum());
            preview.objects = objects
                .into_iter()
                .map(|(name, kind, rows)| RestoreSourceObject { name, kind, rows })
                .collect();
        }
        "sqlite" => {
            if config.file.trim().is_empty() {
                return Err("当前 SQLite 连接没有数据库文件".to_string());
            }
            preview.database = Some(
                Path::new(&config.file)
                    .file_name()
                    .and_then(|name| name.to_str())
                    .unwrap_or(&config.file)
                    .to_string(),
            );
        }
        "mongo-dump" => {
            let manifest = read_dump_manifest(&target)?;
            preview.database = Some(manifest.database.clone());
            preview.total_rows = Some(manifest.collections.iter().map(|item| item.documents).sum());
            preview.objects = manifest
                .collections
                .into_iter()
                .map(|item| RestoreSourceObject {
                    name: item.name,
                    kind: "collection".to_string(),
                    rows: Some(item.documents),
                })
                .collect();
            let target_database = config.database.trim();
            if !target_database.is_empty() && target_database != preview.database.clone().unwrap_or_default() {
                warnings.push(format!(
                    "备份来自数据库 {}，将恢复到当前连接的数据库 {target_database}。",
                    preview.database.clone().unwrap_or_default()
                ));
            }
        }
        _ => return Err("不支持的恢复源".to_string()),
    }
    preview.warnings = warnings;
    Ok(preview)
}

#[tauri::command]
pub async fn execute_restore(
    app: AppHandle,
    state: State<'_, AppState>,
    connection_id: String,
    path: String,
    start_index: Option<u64>,
    options: Option<RestoreOptions>,
    operation_id: Option<String>,
) -> Result<RestoreSummary, String> {
    let config = load_config(&app, &connection_id)?;
    let options = options.unwrap_or_default();
    let start_index = start_index.unwrap_or(0);
    let path = path.trim().to_string();
    let target = PathBuf::from(&path);
    let kind = detect_source_kind(&config, &target)?;
    ensure_writable(&app, &connection_id)?;
    match kind {
        "sql" | "nb3" => {
            run_statement_restore(
                &app,
                &state,
                &config,
                &path,
                kind,
                start_index,
                &options,
                operation_id.as_deref(),
            )
            .await
        }
        "sqlite" => {
            run_sqlite_restore(&app, &state, &config, &path, operation_id.as_deref()).await
        }
        "mongo-dump" => {
            run_mongo_restore(
                &app,
                &state,
                &config,
                &path,
                start_index,
                &options,
                operation_id.as_deref(),
            )
            .await
        }
        _ => Err("不支持的恢复源".to_string()),
    }
}

#[tauri::command]
pub async fn cancel_restore(
    state: State<'_, AppState>,
    operation_id: String,
) -> Result<(), String> {
    if let Some(flag) = state.export_cancels.lock().await.get(&operation_id) {
        flag.store(true, Ordering::Relaxed);
    }
    Ok(())
}

#[tauri::command]
pub fn list_restore_history(app: AppHandle) -> Result<Vec<RestoreRecord>, String> {
    Ok(restore_store::load_records(&app))
}

#[tauri::command]
pub fn delete_restore_history(app: AppHandle, id: String) -> Result<(), String> {
    restore_store::delete_record(&app, &id)
}

#[tauri::command]
pub fn clear_restore_history(app: AppHandle) -> Result<(), String> {
    restore_store::clear_records(&app)
}

enum StatementSource {
    Sql {
        statements: Vec<ScriptStatement>,
        position: usize,
    },
    Nb3 {
        reader: Box<Nb3SqlReader>,
        pending: VecDeque<ScriptStatement>,
        driver: String,
    },
}

impl StatementSource {
    fn next(&mut self) -> Result<Option<ScriptStatement>, String> {
        loop {
            match self {
                Self::Sql { statements, position } => {
                    let statement = statements.get(*position).cloned();
                    *position += 1;
                    return Ok(statement);
                }
                Self::Nb3 {
                    reader,
                    pending,
                    driver,
                } => {
                    if let Some(statement) = pending.pop_front() {
                        return Ok(Some(statement));
                    }
                    match reader.next_statement()? {
                        Some(chunk) => pending.extend(split_sql_script(&chunk, driver)?),
                        None => return Ok(None),
                    }
                }
            }
        }
    }

    fn total(&self) -> Option<u64> {
        match self {
            Self::Sql { statements, .. } => Some(statements.len() as u64),
            Self::Nb3 { .. } => None,
        }
    }

    fn has_transaction_control(&self) -> bool {
        match self {
            Self::Sql { statements, .. } => {
                statements.iter().any(|item| is_transaction_control(&item.sql))
            }
            Self::Nb3 { .. } => false,
        }
    }
}

#[allow(clippy::too_many_arguments)]
async fn run_statement_restore(
    app: &AppHandle,
    state: &AppState,
    config: &ConnectionConfig,
    path: &str,
    kind: &str,
    start_index: u64,
    options: &RestoreOptions,
    operation_id: Option<&str>,
) -> Result<RestoreSummary, String> {
    let mut source = match kind {
        "sql" => {
            let (text, _) = read_script(path)?;
            let statements = split_sql_script(&text, &config.driver)?;
            if statements.is_empty() {
                return Err("SQL 文件没有可执行语句".to_string());
            }
            StatementSource::Sql {
                statements,
                position: 0,
            }
        }
        "nb3" => {
            ensure_supported_driver(&config.driver)?;
            let archive = Nb3Archive::open(Path::new(path))?;
            if archive.driver_name() != config.driver {
                return Err(format!(
                    "备份来自 {}，当前连接是 {}，无法恢复。",
                    archive.driver_name(),
                    config.driver
                ));
            }
            StatementSource::Nb3 {
                reader: Box::new(Nb3SqlReader::open(Path::new(path), None)?),
                pending: VecDeque::new(),
                driver: config.driver.clone(),
            }
        }
        _ => return Err("不支持的 SQL 恢复源".to_string()),
    };

    let total = source.total();
    let started = Instant::now();
    let mut record = new_record(config, path, kind, total, start_index);
    save_record(app, &record);

    let mut warnings = Vec::new();
    if kind == "nb3" && config.driver == "mysql" && config.flavor == "oceanbase" {
        warnings.push(
            "备份文件是 MySQL 格式，当前连接是 OceanBase（MySQL 模式）：\
             排序规则、DDL 选项和存储引擎参数可能不兼容，建议先在测试库验证。"
                .to_string(),
        );
    }
    let mut use_transaction = options.use_transaction;
    if use_transaction && start_index > 0 {
        use_transaction = false;
        warnings.push("从断点继续时不会开启整脚本事务。".to_string());
    }
    if use_transaction && source.has_transaction_control() {
        use_transaction = false;
        warnings.push("脚本包含 BEGIN / COMMIT 等事务控制语句，已关闭外层整脚本事务。".to_string());
    }
    if use_transaction && kind == "nb3" {
        use_transaction = false;
        warnings.push("Navicat 备份按语句流式恢复，未开启整脚本事务。".to_string());
    }
    if use_transaction && config.driver == "mysql" {
        warnings.push("MySQL 的 DDL 会隐式提交，整脚本事务无法保证全部回滚。".to_string());
    }

    let driver = match driver_for(app, state, &config.id).await {
        Ok(driver) => driver,
        Err(error) => {
            record.status = "failed".to_string();
            record.error = Some(error.clone());
            finish_record(app, record);
            return Err(error);
        }
    };
    let mut session = match driver.open_session().await {
        Ok(session) => session,
        Err(error) => {
            record.status = "failed".to_string();
            record.error = Some(error.clone());
            finish_record(app, record);
            return Err(error);
        }
    };

    let cancel = Arc::new(AtomicBool::new(false));
    if let Some(id) = operation_id {
        state
            .export_cancels
            .lock()
            .await
            .insert(id.to_string(), cancel.clone());
    }

    if use_transaction {
        if let Err(error) = session.begin().await {
            if let Some(id) = operation_id {
                state.export_cancels.lock().await.remove(id);
            }
            record.status = "failed".to_string();
            record.error = Some(error.clone());
            finish_record(app, record);
            return Err(error);
        }
    }

    let mut index: u64 = 0;
    let mut applied = start_index.min(total.unwrap_or(start_index));
    let mut next_index = applied;
    let mut status = "success".to_string();
    let mut error_message: Option<String> = None;
    let mut last_checkpoint = Instant::now();

    loop {
        if cancel.load(Ordering::Relaxed) {
            status = "cancelled".to_string();
            break;
        }
        let statement = match source.next() {
            Ok(Some(statement)) => statement,
            Ok(None) => break,
            Err(error) => {
                status = "failed".to_string();
                error_message = Some(error);
                break;
            }
        };
        if index < start_index {
            index += 1;
            continue;
        }
        emit_progress(
            app,
            operation_id,
            started,
            "statement",
            format!("#{} {}", index + 1, preview_text(&statement.sql)),
            None,
            index + 1,
            total,
        );
        let statement_started = Instant::now();
        match session.execute(&statement.sql, 0).await {
            Ok(result) => {
                index += 1;
                applied += 1;
                next_index = index;
                emit_progress(
                    app,
                    operation_id,
                    started,
                    "statement",
                    format!(
                        "#{} 完成，影响 {} 行（{} ms）",
                        index,
                        result.rows_affected,
                        statement_started.elapsed().as_millis()
                    ),
                    None,
                    index,
                    total,
                );
            }
            Err(message) => {
                if options.stop_on_error {
                    status = "failed".to_string();
                    error_message = Some(format!("第 {} 条语句执行失败：{message}", index + 1));
                    emit_progress(
                        app,
                        operation_id,
                        started,
                        "failed",
                        error_message.clone().unwrap_or_default(),
                        None,
                        index + 1,
                        total,
                    );
                    break;
                }
                warnings.push(format!("第 {} 条语句失败并已跳过：{message}", index + 1));
                index += 1;
                next_index = index;
            }
        }
        if last_checkpoint.elapsed() >= Duration::from_secs(1) {
            record.applied = applied;
            record.next_index = next_index;
            save_record(app, &record);
            last_checkpoint = Instant::now();
        }
    }

    if use_transaction {
        if status == "success" {
            if let Err(error) = session.commit().await {
                status = "failed".to_string();
                error_message = Some(format!("提交整脚本事务失败: {error}"));
            }
        } else {
            match session.rollback().await {
                Ok(()) => {
                    applied = 0;
                    next_index = 0;
                    warnings.push("已回滚整脚本事务，未应用任何语句。".to_string());
                }
                Err(error) => warnings.push(format!("回滚整脚本事务失败：{error}")),
            }
        }
    }

    if let Some(id) = operation_id {
        state.export_cancels.lock().await.remove(id);
    }

    if status == "success" && total.is_none() {
        record.total = Some(next_index);
    }
    record.applied = applied;
    record.next_index = next_index;
    record.status = status.clone();
    record.error = error_message.clone();
    let record = finish_record(app, record);

    if status == "success" {
        emit_progress(
            app,
            operation_id,
            started,
            "done",
            format!("恢复完成，共 {} 条语句", record.total.unwrap_or(next_index)),
            None,
            record.total.unwrap_or(next_index),
            record.total,
        );
    }
    Ok(RestoreSummary { record, warnings })
}

#[tauri::command]
pub async fn backup_sqlite_database(
    app: AppHandle,
    state: State<'_, AppState>,
    connection_id: String,
    target_path: String,
    _operation_id: Option<String>,
) -> Result<SqliteBackupSummary, String> {
    let config = load_config(&app, &connection_id)?;
    if config.driver != "sqlite" {
        return Err("只有 SQLite 连接可以执行文件级备份".to_string());
    }
    let target = PathBuf::from(target_path.trim());
    if target_path.trim().is_empty() {
        return Err("备份文件路径不能为空".to_string());
    }
    // `exists()` follows symlinks and reports false for a dangling link, which
    // `VACUUM INTO` would then create through. Reject any existing directory
    // entry, including symlinks.
    if fs::symlink_metadata(&target).is_ok() {
        return Err("目标文件已存在，请换一个文件名".to_string());
    }
    if let Some(parent) = target.parent() {
        fs::create_dir_all(parent).map_err(|error| format!("创建备份目录失败: {error}"))?;
    }
    let driver = driver_for(&app, &state, &connection_id).await?;
    let literal = target.to_string_lossy().replace('\'', "''");
    driver
        .execute(&format!("VACUUM INTO '{literal}'"), 0)
        .await
        .map_err(|error| format!("SQLite 备份失败: {error}"))?;
    if !sqlite_magic(&target) {
        let _ = fs::remove_file(&target);
        return Err("备份文件校验失败：生成的不是有效的 SQLite 数据库".to_string());
    }
    let bytes = fs::metadata(&target)
        .map_err(|error| format!("读取备份文件失败: {error}"))?
        .len();
    Ok(SqliteBackupSummary {
        path: target.to_string_lossy().to_string(),
        bytes,
    })
}

fn replace_database_file(source: &Path, target: &Path) -> Result<(), String> {
    let file_name = target
        .file_name()
        .and_then(|name| name.to_str())
        .ok_or_else(|| "数据库路径无效".to_string())?;
    // A deterministic temp name lets another local process pre-create the file
    // (or a symlink) and receive the database copy. Use a random name and
    // `create_new`, then copy the bytes ourselves so the source permissions are
    // not inherited by the restored database file.
    let temp = target.with_file_name(format!(
        ".{file_name}.mydb-restore-{}-{}.tmp",
        std::process::id(),
        Uuid::new_v4()
    ));
    let result = (|| -> Result<(), String> {
        let mut input = File::open(source).map_err(|error| format!("读取恢复源失败: {error}"))?;
        let mut options = fs::OpenOptions::new();
        options.write(true).create_new(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        let mut output = options
            .open(&temp)
            .map_err(|error| format!("复制数据库文件失败: {error}"))?;
        std::io::copy(&mut input, &mut output)
            .map_err(|error| format!("复制数据库文件失败: {error}"))?;
        output
            .sync_all()
            .map_err(|error| format!("写入数据库文件失败: {error}"))?;
        drop(output);
        #[cfg(windows)]
        let _ = fs::remove_file(target);
        fs::rename(&temp, target).map_err(|error| format!("替换数据库文件失败: {error}"))?;
        Ok(())
    })();
    if result.is_err() {
        let _ = fs::remove_file(&temp);
    }
    result
}

fn remove_sqlite_sidecars(path: &Path) {
    for suffix in ["-wal", "-shm"] {
        let _ = fs::remove_file(PathBuf::from(format!("{}{suffix}", path.display())));
    }
}

/// Restores the safety copy after a failed SQLite swap and records the
/// failure. Returns the summary the frontend shows in the result card.
async fn fail_sqlite_restore(
    app: &AppHandle,
    state: &AppState,
    config: &ConnectionConfig,
    mut record: RestoreRecord,
    safety: &Path,
    live: &Path,
    detail: String,
) -> RestoreSummary {
    let rollback = replace_database_file(safety, live);
    remove_sqlite_sidecars(live);
    let _ = driver_for(app, state, &config.id).await;
    record.status = "failed".to_string();
    record.error = Some(format!(
        "{detail}；{}",
        if rollback.is_ok() {
            "已从安全备份回滚"
        } else {
            "回滚失败，请手工用安全备份恢复"
        }
    ));
    record.safety_backup = Some(safety.to_string_lossy().to_string());
    let record = finish_record(app, record);
    RestoreSummary {
        warnings: vec![record.error.clone().unwrap_or_default()],
        record,
    }
}

async fn run_sqlite_restore(
    app: &AppHandle,
    state: &AppState,
    config: &ConnectionConfig,
    path: &str,
    operation_id: Option<&str>,
) -> Result<RestoreSummary, String> {
    let source = fs::canonicalize(path).map_err(|error| format!("读取恢复源失败: {error}"))?;
    if !sqlite_magic(&source) {
        return Err("所选文件不是有效的 SQLite 数据库".to_string());
    }
    if config.file.trim().is_empty() {
        return Err("当前 SQLite 连接没有数据库文件".to_string());
    }
    let live = PathBuf::from(&config.file);
    let live_canonical = fs::canonicalize(&live).unwrap_or_else(|_| live.clone());
    if source == live_canonical {
        return Err("不能把数据库恢复到它自己".to_string());
    }
    let started = Instant::now();
    let mut record = new_record(config, path, "sqlite", Some(1), 0);
    save_record(app, &record);
    emit_progress(
        app,
        operation_id,
        started,
        "sqlite",
        "正在创建安全备份…".to_string(),
        None,
        0,
        Some(1),
    );

    let file_name = live
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("database.db");
    let stamp = Local::now().format("%Y%m%d-%H%M%S");
    // `VACUUM INTO` follows a symlink that points at a not-yet-existing file,
    // so the safety copy must not use a predictable second-granularity name
    // that another local process could pre-plant in the database directory.
    let safety = live.with_file_name(format!(
        "{file_name}.mydb-safety-{stamp}-{}.db",
        Uuid::new_v4()
    ));

    let driver = match driver_for(app, state, &config.id).await {
        Ok(driver) => driver,
        Err(error) => {
            record.status = "failed".to_string();
            record.error = Some(error.clone());
            finish_record(app, record);
            return Err(error);
        }
    };
    let literal = safety.to_string_lossy().replace('\'', "''");
    if let Err(error) = driver.execute(&format!("VACUUM INTO '{literal}'"), 0).await {
        record.status = "failed".to_string();
        record.error = Some(format!("创建安全备份失败: {error}"));
        return Ok(RestoreSummary {
            record: finish_record(app, record),
            warnings: vec![format!("创建安全备份失败: {error}")],
        });
    }
    if !sqlite_magic(&safety) {
        record.status = "failed".to_string();
        record.error = Some("安全备份校验失败，未修改原数据库".to_string());
        let _ = fs::remove_file(&safety);
        return Ok(RestoreSummary {
            record: finish_record(app, record),
            warnings: vec!["安全备份校验失败，未修改原数据库".to_string()],
        });
    }

    emit_progress(
        app,
        operation_id,
        started,
        "sqlite",
        "正在关闭连接并替换数据库文件…".to_string(),
        None,
        0,
        Some(1),
    );
    super::transaction::close_connection_transactions(state, &config.id).await;
    driver.close().await;
    state.drivers.lock().await.remove(&config.id);

    let result = (|| -> Result<(), String> {
        if live.exists() {
            fs::remove_file(&live).map_err(|error| format!("删除原数据库失败: {error}"))?;
        }
        remove_sqlite_sidecars(&live);
        replace_database_file(&source, &live)
    })();

    if let Err(error) = result {
        return Ok(
            fail_sqlite_restore(app, state, config, record, &safety, &live, error).await,
        );
    }

    let probe = match driver_for(app, state, &config.id).await {
        Ok(probe) => probe,
        Err(error) => {
            return Ok(
                fail_sqlite_restore(
                    app,
                    state,
                    config,
                    record,
                    &safety,
                    &live,
                    format!("恢复后无法打开数据库（{error}）"),
                )
                .await,
            );
        }
    };
    let integrity = probe.execute("PRAGMA integrity_check", 1).await;
    let healthy = matches!(
        &integrity,
        Ok(result)
            if result
                .rows
                .first()
                .and_then(|row| row.first())
                .and_then(Value::as_str)
                == Some("ok")
    );
    if !healthy {
        let detail = match integrity {
            Ok(result) => serde_json::to_string(&result.rows)
                .unwrap_or_else(|_| "未知结果".to_string()),
            Err(error) => error,
        };
        return Ok(
            fail_sqlite_restore(
                app,
                state,
                config,
                record,
                &safety,
                &live,
                format!("恢复后完整性检查失败（{detail}）"),
            )
            .await,
        );
    }

    record.status = "success".to_string();
    record.applied = 1;
    record.next_index = 1;
    record.safety_backup = Some(safety.to_string_lossy().to_string());
    let record = finish_record(app, record);
    emit_progress(
        app,
        operation_id,
        started,
        "done",
        "SQLite 数据库恢复完成".to_string(),
        None,
        1,
        Some(1),
    );
    Ok(RestoreSummary {
        record,
        warnings: vec![format!("原数据库已保留安全备份：{}", safety.display())],
    })
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct DumpCollection {
    name: String,
    file: String,
    documents: u64,
    #[serde(default)]
    indexes: Vec<Value>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct DumpManifest {
    format: String,
    version: u32,
    database: String,
    #[serde(default)]
    created_at: String,
    collections: Vec<DumpCollection>,
}

/// Opens a file for reading without following a symbolic link on Unix.
/// MongoDB backup manifests and collection files come from content the app
/// imports, not from individual file-dialog selections, so a planted symlink
/// must not be able to redirect the reader to another local file (also closes
/// the check-then-open window left by `symlink_metadata`).
#[cfg(unix)]
fn open_read_nofollow(path: &Path) -> std::io::Result<File> {
    use std::os::unix::fs::OpenOptionsExt;
    std::fs::OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW)
        .open(path)
}

#[cfg(not(unix))]
fn open_read_nofollow(path: &Path) -> std::io::Result<File> {
    let metadata = fs::symlink_metadata(path)?;
    if !metadata.file_type().is_file() {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            "不是普通文件",
        ));
    }
    File::open(path)
}

fn read_dump_manifest(directory: &Path) -> Result<DumpManifest, String> {
    let mut raw = String::new();
    let file = open_read_nofollow(&directory.join("manifest.json"))
        .map_err(|error| format!("读取 MongoDB 备份清单失败: {error}"))?;
    file.take(MAX_MANIFEST_BYTES + 1)
        .read_to_string(&mut raw)
        .map_err(|error| format!("读取 MongoDB 备份清单失败: {error}"))?;
    if raw.len() as u64 > MAX_MANIFEST_BYTES {
        return Err("MongoDB 备份清单超过 10 MB 上限".to_string());
    }
    let manifest: DumpManifest =
        serde_json::from_str(&raw).map_err(|error| format!("解析 MongoDB 备份清单失败: {error}"))?;
    if manifest.format != DUMP_FORMAT {
        return Err(format!("不是 mydb 的 MongoDB 备份（format={}）", manifest.format));
    }
    if manifest.version != 1 {
        return Err(format!("不支持的 MongoDB 备份版本 {}", manifest.version));
    }
    if manifest.database.trim().is_empty() {
        return Err("MongoDB 备份清单缺少数据库名".to_string());
    }
    for collection in &manifest.collections {
        if collection.name.trim().is_empty() {
            return Err("MongoDB 备份清单包含空集合名".to_string());
        }
        if collection.file.contains(['/', '\\']) || collection.file.contains("..") {
            return Err("MongoDB 备份清单包含非法文件名".to_string());
        }
        // symlink_metadata does not follow links: a backup downloaded from an
        // untrusted source must not be able to point the restore reader at an
        // arbitrary local file.
        match fs::symlink_metadata(directory.join(&collection.file)) {
            Ok(metadata) if metadata.file_type().is_file() => {}
            Ok(_) => {
                return Err(format!(
                    "MongoDB 备份文件 {} 不是普通文件",
                    collection.file
                ));
            }
            Err(_) => {
                return Err(format!(
                    "MongoDB 备份缺少集合 {} 的数据文件",
                    collection.name
                ));
            }
        }
    }
    Ok(manifest)
}

fn index_is_id(model: &mongodb::IndexModel) -> bool {
    model
        .options
        .as_ref()
        .and_then(|options| options.name.as_deref())
        == Some("_id_")
}

#[tauri::command]
pub async fn dump_mongo_database(
    app: AppHandle,
    state: State<'_, AppState>,
    connection_id: String,
    target_dir: String,
    operation_id: Option<String>,
) -> Result<MongoDumpSummary, String> {
    let config = load_config(&app, &connection_id)?;
    if config.driver != "mongodb" {
        return Err("只有 MongoDB 连接可以导出 MongoDB 备份".to_string());
    }
    let database = config.database.trim().to_string();
    if database.is_empty() {
        return Err("请先在连接中指定要导出的数据库".to_string());
    }
    let directory = PathBuf::from(target_dir.trim());
    if target_dir.trim().is_empty() {
        return Err("备份目录不能为空".to_string());
    }
    if directory.exists() {
        if !directory.is_dir() {
            return Err("备份目录路径不是文件夹".to_string());
        }
        let mut entries = fs::read_dir(&directory)
            .map_err(|error| format!("读取备份目录失败: {error}"))?;
        if entries.next().is_some() {
            return Err("备份目录必须为空".to_string());
        }
    }
    fs::create_dir_all(&directory).map_err(|error| format!("创建备份目录失败: {error}"))?;

    let client = client_for(&app, &state, &connection_id).await?;
    let db = client.database(&database);
    let started = Instant::now();
    let cancel = Arc::new(AtomicBool::new(false));
    if let Some(id) = &operation_id {
        state
            .export_cancels
            .lock()
            .await
            .insert(id.clone(), cancel.clone());
    }

    let mut names = db
        .list_collection_names()
        .await
        .map_err(|error| format!("读取集合列表失败: {error}"))?;
    names.sort();
    names.retain(|name| !name.starts_with("system."));
    let mut collections = Vec::new();
    let mut documents = 0u64;

    for (position, name) in names.iter().enumerate() {
        if cancel.load(Ordering::Relaxed) {
            if let Some(id) = &operation_id {
                state.export_cancels.lock().await.remove(id);
            }
            return Err("导出已取消".to_string());
        }
        let collection = db.collection::<Document>(name);
        let total = collection
            .count_documents(doc! {})
            .await
            .map_err(|error| format!("统计集合 {name} 失败: {error}"))?;
        let mut indexes = Vec::new();
        let mut cursor = collection
            .list_indexes()
            .await
            .map_err(|error| format!("读取集合 {name} 的索引失败: {error}"))?;
        while cursor
            .advance()
            .await
            .map_err(|error| format!("读取集合 {name} 的索引失败: {error}"))?
        {
            let model = cursor
                .deserialize_current()
                .map_err(|error| format!("解析集合 {name} 的索引失败: {error}"))?;
            if index_is_id(&model) {
                continue;
            }
            indexes.push(
                serde_json::to_value(&model)
                    .map_err(|error| format!("序列化集合 {name} 的索引失败: {error}"))?,
            );
        }

        let file_name = format!("collection-{position:04}.jsonl");
        let file_path = directory.join(&file_name);
        // create_new refuses to follow a pre-planted symlink: the backup
        // directory is required to be empty, so a fresh file always works.
        // Dump files contain full collection data, so restrict them to the
        // current user instead of the default umask-derived mode.
        let mut options = fs::OpenOptions::new();
        options.write(true).create_new(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        let mut writer = BufWriter::new(
            options
                .open(&file_path)
                .map_err(|error| format!("创建 {} 失败: {error}", file_path.display()))?,
        );
        let mut written = 0u64;
        let mut cursor = collection
            .find(doc! {})
            .batch_size(500)
            .await
            .map_err(|error| format!("读取集合 {name} 失败: {error}"))?;
        while cursor
            .advance()
            .await
            .map_err(|error| format!("读取集合 {name} 失败: {error}"))?
        {
            if cancel.load(Ordering::Relaxed) {
                if let Some(id) = &operation_id {
                    state.export_cancels.lock().await.remove(id);
                }
                return Err("导出已取消".to_string());
            }
            let document = cursor
                .deserialize_current()
                .map_err(|error| format!("解析集合 {name} 的文档失败: {error}"))?;
            let json = document_to_json(&document)?;
            let line = serde_json::to_string(&json)
                .map_err(|error| format!("序列化集合 {name} 的文档失败: {error}"))?;
            writeln!(writer, "{line}").map_err(|error| format!("写入 {} 失败: {error}", file_path.display()))?;
            written += 1;
            if written % 500 == 0 {
                emit_progress(
                    &app,
                    operation_id.as_deref(),
                    started,
                    "dump",
                    format!("集合 {name} 已导出 {written} 条"),
                    Some(name.clone()),
                    documents + written,
                    Some(documents + total),
                );
            }
        }
        writer
            .flush()
            .map_err(|error| format!("写入 {} 失败: {error}", file_path.display()))?;
        writer
            .get_ref()
            .sync_all()
            .map_err(|error| format!("写入 {} 失败: {error}", file_path.display()))?;
        documents += written;
        collections.push(DumpCollection {
            name: name.clone(),
            file: file_name,
            documents: written,
            indexes,
        });
        emit_progress(
            &app,
            operation_id.as_deref(),
            started,
            "dump",
            format!("集合 {name} 完成，共 {written} 条"),
            Some(name.clone()),
            documents,
            Some(documents),
        );
    }

    let manifest = DumpManifest {
        format: DUMP_FORMAT.to_string(),
        version: 1,
        database: database.clone(),
        created_at: Local::now().to_rfc3339(),
        collections: collections.clone(),
    };
    let raw = serde_json::to_string_pretty(&manifest)
        .map_err(|error| format!("序列化 MongoDB 备份清单失败: {error}"))?;
    let manifest_path = directory.join("manifest.json");
    let temp = directory.join(format!(
        "manifest.json.{}.tmp",
        uuid::Uuid::new_v4().simple()
    ));
    {
        let mut options = fs::OpenOptions::new();
        options.write(true).create_new(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        let mut file = options
            .open(&temp)
            .map_err(|error| format!("写入 MongoDB 备份清单失败: {error}"))?;
        file.write_all(raw.as_bytes())
            .map_err(|error| format!("写入 MongoDB 备份清单失败: {error}"))?;
        // The manifest lists collection names and counts; flush it to disk
        // before the rename so a crash cannot leave an empty manifest behind.
        file.sync_all()
            .map_err(|error| format!("写入 MongoDB 备份清单失败: {error}"))?;
    }
    fs::rename(&temp, &manifest_path)
        .map_err(|error| format!("保存 MongoDB 备份清单失败: {error}"))?;

    if let Some(id) = &operation_id {
        state.export_cancels.lock().await.remove(id);
    }
    let bytes = collections
        .iter()
        .filter_map(|item| fs::metadata(directory.join(&item.file)).ok())
        .map(|metadata| metadata.len())
        .sum::<u64>()
        + fs::metadata(&manifest_path).map(|item| item.len()).unwrap_or(0);
    Ok(MongoDumpSummary {
        path: directory.to_string_lossy().to_string(),
        database,
        collections: collections.len(),
        documents,
        bytes,
    })
}

#[allow(clippy::too_many_arguments)]
async fn run_mongo_restore(
    app: &AppHandle,
    state: &AppState,
    config: &ConnectionConfig,
    path: &str,
    start_index: u64,
    options: &RestoreOptions,
    operation_id: Option<&str>,
) -> Result<RestoreSummary, String> {
    let directory = PathBuf::from(path);
    let manifest = read_dump_manifest(&directory)?;
    let database = config.database.trim().to_string();
    if database.is_empty() {
        return Err("请先在连接中指定要恢复到的数据库".to_string());
    }
    let total = manifest.collections.iter().map(|item| item.documents).sum::<u64>();
    let started = Instant::now();
    let mut record = new_record(config, path, "mongo-dump", Some(total), start_index);
    save_record(app, &record);
    let mut warnings = Vec::new();
    if database != manifest.database {
        warnings.push(format!(
            "备份来自数据库 {}，已恢复到当前连接的数据库 {database}。",
            manifest.database
        ));
    }
    let batch_size = options.batch_size.clamp(1, MAX_BATCH_SIZE) as usize;
    let client = client_for(app, state, &config.id).await?;
    let db = client.database(&database);
    let existing_names: std::collections::HashSet<String> = db
        .list_collection_names()
        .await
        .unwrap_or_default()
        .into_iter()
        .collect();
    let cancel = Arc::new(AtomicBool::new(false));
    if let Some(id) = operation_id {
        state
            .export_cancels
            .lock()
            .await
            .insert(id.to_string(), cancel.clone());
    }

    let mut base = 0u64;
    let mut status = "success".to_string();
    let mut error_message: Option<String> = None;
    let mut applied = start_index.min(total);

    for collection_info in &manifest.collections {
        if status != "success" {
            break;
        }
        if cancel.load(Ordering::Relaxed) {
            status = "cancelled".to_string();
            break;
        }
        let collection = db.collection::<Document>(&collection_info.name);
        let was_existing = existing_names.contains(&collection_info.name);
        let mut skip = start_index
            .saturating_sub(base)
            .min(collection_info.documents);
        if options.drop_existing {
            if was_existing {
                if let Err(error) = collection.drop().await {
                    warnings.push(format!("删除集合 {} 失败：{error}", collection_info.name));
                }
            }
        } else if was_existing {
            if let Ok(existing) = collection.count_documents(doc! {}).await {
                if existing > 0 {
                    skip = skip.max(existing.min(collection_info.documents));
                }
            }
        }
        if skip > 0 {
            warnings.push(format!(
                "集合 {} 已存在 {skip} 条文档，按断点续传跳过。",
                collection_info.name
            ));
        }

        let file_path = directory.join(&collection_info.file);
        let mut reader = BufReader::new(
            open_read_nofollow(&file_path)
                .map_err(|error| format!("打开 {} 失败: {error}", file_path.display()))?,
        );
        let mut batch: Vec<Document> = Vec::new();
        let mut position = 0u64;
        let mut inserted = 0u64;
        let mut line_error: Option<String> = None;
        let mut line_buffer = Vec::new();

        loop {
            if cancel.load(Ordering::Relaxed) {
                status = "cancelled".to_string();
                break;
            }
            // Read a single line with a hard cap instead of `lines()`, which
            // would buffer an arbitrarily long line from an untrusted dump.
            line_buffer.clear();
            let read = match reader
                .by_ref()
                .take(MAX_DUMP_LINE_BYTES + 1)
                .read_until(b'\n', &mut line_buffer)
            {
                Ok(read) => read,
                Err(error) => {
                    line_error = Some(format!("读取 {} 失败: {error}", file_path.display()));
                    break;
                }
            };
            if read == 0 {
                break;
            }
            if line_buffer.len() as u64 > MAX_DUMP_LINE_BYTES {
                line_error = Some(format!(
                    "集合 {} 第 {} 条文档超过 16 MB 上限",
                    collection_info.name,
                    position + 1
                ));
                break;
            }
            let line = match std::str::from_utf8(&line_buffer) {
                Ok(line) => line,
                Err(_) => {
                    line_error = Some(format!(
                        "读取 {} 失败: 文件不是有效的 UTF-8",
                        file_path.display()
                    ));
                    break;
                }
            };
            if line.trim().is_empty() {
                continue;
            }
            if position < skip {
                position += 1;
                continue;
            }
            let value: Value = match serde_json::from_str(line) {
                Ok(value) => value,
                Err(error) => {
                    line_error = Some(format!(
                        "集合 {} 第 {} 条文档不是合法 JSON：{error}",
                        collection_info.name,
                        position + 1
                    ));
                    break;
                }
            };
            let document = match json_to_bson(&value) {
                Ok(Bson::Document(document)) => document,
                Ok(_) => {
                    line_error = Some(format!(
                        "集合 {} 第 {} 条文档不是对象",
                        collection_info.name,
                        position + 1
                    ));
                    break;
                }
                Err(error) => {
                    line_error = Some(error);
                    break;
                }
            };
            batch.push(document);
            position += 1;
            if batch.len() >= batch_size {
                match collection.insert_many(&batch).ordered(true).await {
                    Ok(_) => {
                        inserted += batch.len() as u64;
                        batch.clear();
                        applied = base + position;
                        record.applied = applied;
                        record.next_index = applied;
                        save_record(app, &record);
                        emit_progress(
                            app,
                            operation_id,
                            started,
                            "mongo",
                            format!(
                                "集合 {} 已写入 {} 条",
                                collection_info.name,
                                inserted + skip
                            ),
                            Some(collection_info.name.clone()),
                            applied,
                            Some(total),
                        );
                    }
                    Err(error) => {
                        line_error = Some(format!(
                            "集合 {} 批量写入失败：{error}",
                            collection_info.name
                        ));
                        break;
                    }
                }
            }
        }

        if status == "success" {
            if !batch.is_empty() {
                match collection.insert_many(&batch).ordered(true).await {
                    Ok(_) => {
                        applied = base + position;
                        record.applied = applied;
                        record.next_index = applied;
                    }
                    Err(error) => {
                        line_error = Some(format!(
                            "集合 {} 批量写入失败：{error}",
                            collection_info.name
                        ));
                    }
                }
            }
        }

        if let Some(error) = line_error {
            if options.stop_on_error {
                status = "failed".to_string();
                error_message = Some(error);
            } else {
                warnings.push(format!("{error}（已跳过）"));
                applied = base + collection_info.documents;
                record.applied = applied;
                record.next_index = applied;
            }
        }

        if status == "success" && options.restore_indexes {
            let mut models = Vec::new();
            for value in &collection_info.indexes {
                match serde_json::from_value::<mongodb::IndexModel>(value.clone()) {
                    Ok(model) if !index_is_id(&model) => models.push(model),
                    Ok(_) => {}
                    Err(error) => warnings.push(format!(
                        "集合 {} 的索引定义无法解析：{error}",
                        collection_info.name
                    )),
                }
            }
            if !models.is_empty() {
                if let Err(error) = collection.create_indexes(models).await {
                    if options.stop_on_error {
                        status = "failed".to_string();
                        error_message = Some(format!(
                            "集合 {} 重建索引失败：{error}",
                            collection_info.name
                        ));
                    } else {
                        warnings.push(format!("集合 {} 重建索引失败：{error}", collection_info.name));
                    }
                }
            }
        }
        if status == "success"
            && collection_info.documents == 0
            && (!was_existing || options.drop_existing)
        {
            let _ = db.create_collection(&collection_info.name).await;
        }
        base += collection_info.documents;
        if status == "success" {
            applied = applied.max(base);
            record.applied = applied;
            record.next_index = applied;
        }
    }

    if let Some(id) = operation_id {
        state.export_cancels.lock().await.remove(id);
    }
    if status == "success" {
        record.applied = total;
        record.next_index = total;
    }
    record.status = status.clone();
    record.error = error_message.clone();
    let record = finish_record(app, record);
    if status == "success" {
        emit_progress(
            app,
            operation_id,
            started,
            "done",
            format!("MongoDB 恢复完成，共 {} 条文档", record.applied),
            None,
            record.applied,
            Some(total),
        );
    }
    Ok(RestoreSummary { record, warnings })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn config_for(driver: &str) -> ConnectionConfig {
        ConnectionConfig {
            driver: driver.to_string(),
            ..Default::default()
        }
    }

    #[test]
    fn detects_sqlite_files_by_magic_and_checks_driver() {
        let dir = tempfile::tempdir().expect("temp dir");
        let path = dir.path().join("backup.db");
        let mut file = File::create(&path).expect("create");
        file.write_all(SQLITE_MAGIC).expect("magic");
        file.write_all(&[0u8; 32]).expect("body");
        drop(file);

        assert_eq!(
            detect_source_kind(&config_for("sqlite"), &path).expect("sqlite"),
            "sqlite"
        );
        assert!(detect_source_kind(&config_for("mysql"), &path).is_err());
    }

    #[test]
    fn dump_manifest_rejects_path_traversal() {
        let dir = tempfile::tempdir().expect("temp dir");
        let manifest = serde_json::json!({
            "format": DUMP_FORMAT,
            "version": 1,
            "database": "app",
            "collections": [{
                "name": "users",
                "file": "../users.jsonl",
                "documents": 1,
            }],
        });
        fs::write(
            dir.path().join("manifest.json"),
            serde_json::to_string(&manifest).expect("json"),
        )
        .expect("write");
        assert!(read_dump_manifest(dir.path()).is_err());
    }

    #[cfg(unix)]
    #[test]
    fn dump_manifest_rejects_symlinked_data_files() {
        use std::os::unix::fs::symlink;

        let dir = tempfile::tempdir().expect("temp dir");
        let outside = tempfile::NamedTempFile::new().expect("outside");
        fs::write(outside.path(), "{}\n").expect("seed");
        symlink(outside.path(), dir.path().join("collection-0000.jsonl")).expect("symlink");
        let manifest = serde_json::json!({
            "format": DUMP_FORMAT,
            "version": 1,
            "database": "app",
            "collections": [{
                "name": "users",
                "file": "collection-0000.jsonl",
                "documents": 1,
            }],
        });
        fs::write(
            dir.path().join("manifest.json"),
            serde_json::to_string(&manifest).expect("json"),
        )
        .expect("write");
        assert!(read_dump_manifest(dir.path()).is_err());
    }

    #[test]
    fn replaces_database_file_with_a_copy() {
        let dir = tempfile::tempdir().expect("temp dir");
        let source = dir.path().join("source.db");
        let target = dir.path().join("target.db");
        fs::write(&source, b"new database").expect("source");
        fs::write(&target, b"old database").expect("target");
        replace_database_file(&source, &target).expect("replace");
        assert_eq!(fs::read(&target).expect("read"), b"new database");
        assert_eq!(fs::read(&source).expect("read"), b"new database");
    }
}
