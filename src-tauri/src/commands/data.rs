use super::query::ensure_query_allowed;
use super::{AppState, driver_for, ensure_writable};
use crate::conditional_update;
use crate::db::DatabaseDriver;
use crate::export_mask::{ExportMaskRule, ExportMasks};
use crate::models::{
    ColumnInfo, ColumnValue, ConditionalUpdatePreview, ConditionalUpdateResult, ErDiagram,
    PendingTableChange, ScopeForeignKey, TableChangeResult, TableRows, TableSort, TableStructure,
};
use crate::storage;
use serde_json::Value;
use std::collections::HashSet;
use std::io::Write;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use tauri::{AppHandle, State};

#[tauri::command]
pub async fn list_columns(
    app: AppHandle,
    state: State<'_, AppState>,
    connection_id: String,
    table: String,
) -> Result<Vec<ColumnInfo>, String> {
    ensure_table(&table)?;
    let driver = driver_for(&app, &state, &connection_id).await?;
    driver.list_columns(&table).await
}

#[tauri::command]
pub async fn get_table_structure(
    app: AppHandle,
    state: State<'_, AppState>,
    connection_id: String,
    table: String,
) -> Result<TableStructure, String> {
    ensure_table(&table)?;
    let driver = driver_for(&app, &state, &connection_id).await?;
    driver.table_structure(&table).await
}

#[tauri::command]
pub async fn get_er_diagram(
    app: AppHandle,
    state: State<'_, AppState>,
    connection_id: String,
) -> Result<ErDiagram, String> {
    let driver = driver_for(&app, &state, &connection_id).await?;
    driver.er_diagram().await
}

#[tauri::command]
pub async fn list_scope_foreign_keys(
    app: AppHandle,
    state: State<'_, AppState>,
    connection_id: String,
) -> Result<Vec<ScopeForeignKey>, String> {
    let driver = driver_for(&app, &state, &connection_id).await?;
    driver.scope_foreign_keys().await
}

#[tauri::command]
pub async fn read_table_rows(
    app: AppHandle,
    state: State<'_, AppState>,
    connection_id: String,
    table: String,
    limit: Option<u64>,
    offset: Option<u64>,
    filter: Option<String>,
    order_by: Option<String>,
    order_dir: Option<String>,
    sorts: Option<Vec<TableSort>>,
) -> Result<TableRows, String> {
    ensure_table(&table)?;
    let driver = driver_for(&app, &state, &connection_id).await?;
    let limit = limit.unwrap_or(100).clamp(1, 1000);
    let offset = offset.unwrap_or(0);
    if let Some(sorts) = sorts.filter(|items| !items.is_empty()) {
        return driver
            .read_rows_sorted(&table, limit, offset, filter.as_deref(), &sorts)
            .await;
    }
    driver
        .read_rows(
            &table,
            limit,
            offset,
            filter.as_deref(),
            order_by.as_deref(),
            order_dir.as_deref(),
        )
        .await
}

#[tauri::command]
pub async fn apply_table_changes(
    app: AppHandle,
    state: State<'_, AppState>,
    connection_id: String,
    table: String,
    changes: Vec<PendingTableChange>,
) -> Result<TableChangeResult, String> {
    ensure_table(&table)?;
    ensure_writable(&app, &connection_id)?;
    if changes.is_empty() {
        return Ok(TableChangeResult { applied: 0 });
    }
    let driver = driver_for(&app, &state, &connection_id).await?;
    let applied = driver.apply_table_changes(&table, &changes).await?;
    Ok(TableChangeResult { applied })
}

struct ConditionalUpdatePlan {
    driver: Arc<dyn DatabaseDriver>,
    count_sql: String,
    update_sql: String,
}

#[allow(clippy::too_many_arguments)]
async fn plan_conditional_update(
    app: &AppHandle,
    state: &State<'_, AppState>,
    connection_id: &str,
    table: &str,
    database: Option<&str>,
    schema: Option<&str>,
    column: &str,
    value: &Value,
    use_null: bool,
    where_clause: &str,
) -> Result<ConditionalUpdatePlan, String> {
    ensure_table(table)?;
    ensure_writable(app, connection_id)?;
    let driver_kind = connection_driver(app, connection_id)?;
    let where_clause = conditional_update::validate_where(&driver_kind, where_clause)?;
    let driver = driver_for(app, state, connection_id).await?;
    let columns = driver.list_columns(table).await?;
    conditional_update::ensure_update_column(&columns, column)?;
    let table_ref =
        conditional_update::qualified_table(&driver_kind, table, database, schema)?;
    let literal = if use_null {
        "NULL".to_string()
    } else {
        conditional_update::sql_literal(&driver_kind, value)?
    };
    Ok(ConditionalUpdatePlan {
        driver,
        count_sql: conditional_update::build_count_sql(&table_ref, &where_clause),
        update_sql: conditional_update::build_update_sql(
            &driver_kind,
            &table_ref,
            column,
            &literal,
            &where_clause,
        ),
    })
}

#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub async fn preview_conditional_update(
    app: AppHandle,
    state: State<'_, AppState>,
    connection_id: String,
    table: String,
    database: Option<String>,
    schema: Option<String>,
    column: String,
    value: Value,
    use_null: bool,
    where_clause: String,
) -> Result<ConditionalUpdatePreview, String> {
    let plan = plan_conditional_update(
        &app,
        &state,
        &connection_id,
        &table,
        database.as_deref(),
        schema.as_deref(),
        &column,
        &value,
        use_null,
        &where_clause,
    )
    .await?;
    let result = plan.driver.execute(&plan.count_sql, 1).await?;
    let count = result
        .rows
        .first()
        .and_then(|row| row.first())
        .and_then(json_count)
        .ok_or_else(|| "无法读取影响行数".to_string())?;
    Ok(ConditionalUpdatePreview {
        count,
        sql: plan.update_sql,
    })
}

#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub async fn apply_conditional_update(
    app: AppHandle,
    state: State<'_, AppState>,
    connection_id: String,
    table: String,
    database: Option<String>,
    schema: Option<String>,
    column: String,
    value: Value,
    use_null: bool,
    where_clause: String,
) -> Result<ConditionalUpdateResult, String> {
    let plan = plan_conditional_update(
        &app,
        &state,
        &connection_id,
        &table,
        database.as_deref(),
        schema.as_deref(),
        &column,
        &value,
        use_null,
        &where_clause,
    )
    .await?;
    ensure_query_allowed(&app, &connection_id, &plan.update_sql)?;
    let result = plan.driver.execute(&plan.update_sql, 1).await?;
    Ok(ConditionalUpdateResult {
        affected: result.rows_affected,
        sql: plan.update_sql,
    })
}

fn json_count(value: &Value) -> Option<u64> {
    match value {
        Value::Number(number) => number
            .as_u64()
            .or_else(|| number.as_i64().filter(|value| *value >= 0).map(|value| value as u64)),
        Value::String(text) => text.trim().parse().ok(),
        _ => None,
    }
}

#[tauri::command]
pub async fn update_table_row(
    app: AppHandle,
    state: State<'_, AppState>,
    connection_id: String,
    table: String,
    keys: Vec<ColumnValue>,
    changes: Vec<ColumnValue>,
    single_row: Option<bool>,
) -> Result<u64, String> {
    ensure_table(&table)?;
    ensure_writable(&app, &connection_id)?;
    let driver = driver_for(&app, &state, &connection_id).await?;
    driver
        .update_row(&table, &keys, &changes, single_row.unwrap_or(false))
        .await
}

#[tauri::command]
pub async fn insert_table_row(
    app: AppHandle,
    state: State<'_, AppState>,
    connection_id: String,
    table: String,
    values: Vec<ColumnValue>,
) -> Result<u64, String> {
    ensure_table(&table)?;
    ensure_writable(&app, &connection_id)?;
    let driver = driver_for(&app, &state, &connection_id).await?;
    driver.insert_row(&table, &values).await
}

#[tauri::command]
pub async fn delete_table_row(
    app: AppHandle,
    state: State<'_, AppState>,
    connection_id: String,
    table: String,
    keys: Vec<ColumnValue>,
    single_row: Option<bool>,
) -> Result<u64, String> {
    ensure_table(&table)?;
    ensure_writable(&app, &connection_id)?;
    let driver = driver_for(&app, &state, &connection_id).await?;
    driver
        .delete_row(&table, &keys, single_row.unwrap_or(false))
        .await
}

#[tauri::command]
pub async fn alter_table_column(
    app: AppHandle,
    state: State<'_, AppState>,
    connection_id: String,
    table: String,
    column: String,
    name: String,
    data_type: String,
    nullable: bool,
    default_value: Option<String>,
) -> Result<(), String> {
    ensure_table(&table)?;
    ensure_table(&column)?;
    ensure_table(&name)?;
    if name.trim().is_empty() {
        return Err("字段名不能为空".to_string());
    }
    if data_type.trim().is_empty() {
        return Err("字段类型不能为空".to_string());
    }
    ensure_writable(&app, &connection_id)?;
    let driver = driver_for(&app, &state, &connection_id).await?;
    let default = default_value
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty());
    driver
        .rebuild_column(
            &table,
            &column,
            name.trim(),
            data_type.trim(),
            nullable,
            default,
        )
        .await
}

#[tauri::command]
pub async fn get_object_ddl(
    app: AppHandle,
    state: State<'_, AppState>,
    connection_id: String,
    kind: String,
    name: String,
    identity: Option<String>,
) -> Result<String, String> {
    ensure_table(&name)?;
    let driver = driver_for(&app, &state, &connection_id).await?;
    driver
        .object_ddl_with_identity(&kind, &name, identity.as_deref())
        .await
}

#[tauri::command]
pub async fn list_object_variants(
    app: AppHandle,
    state: State<'_, AppState>,
    connection_id: String,
    kind: String,
    name: String,
) -> Result<Vec<crate::models::ObjectVariant>, String> {
    ensure_table(&name)?;
    let driver = driver_for(&app, &state, &connection_id).await?;
    driver.object_variants(&kind, &name).await
}

#[tauri::command]
pub async fn save_object_definition(
    app: AppHandle,
    state: State<'_, AppState>,
    connection_id: String,
    kind: String,
    name: String,
    definition: String,
) -> Result<(), String> {
    ensure_table(&name)?;
    if definition.len() > 2 * 1024 * 1024 {
        return Err("对象定义不能超过 2 MB".to_string());
    }
    ensure_writable(&app, &connection_id)?;
    let driver = driver_for(&app, &state, &connection_id).await?;
    driver
        .save_object_definition(&kind, &name, &definition)
        .await
}

#[tauri::command]
pub async fn rename_object(
    app: AppHandle,
    state: State<'_, AppState>,
    connection_id: String,
    kind: String,
    name: String,
    new_name: String,
) -> Result<(), String> {
    ensure_table(&name)?;
    let new_name = new_name.trim();
    if new_name.is_empty() {
        return Err("新名称不能为空".to_string());
    }
    if new_name == name {
        return Ok(());
    }
    ensure_writable(&app, &connection_id)?;
    let driver = driver_for(&app, &state, &connection_id).await?;
    driver.rename_object(&kind, &name, new_name).await
}

#[tauri::command]
pub async fn drop_object(
    app: AppHandle,
    state: State<'_, AppState>,
    connection_id: String,
    kind: String,
    name: String,
) -> Result<(), String> {
    ensure_table(&name)?;
    ensure_writable(&app, &connection_id)?;
    let driver = driver_for(&app, &state, &connection_id).await?;
    driver.drop_object(&kind, &name).await
}

/// Exports a table/view to a file. `limit = None` exports every row.
/// Rows are streamed from the driver so large tables are not buffered.
/// Returns the number of exported rows (0 for DDL exports).
#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub async fn export_object(
    app: AppHandle,
    state: State<'_, AppState>,
    connection_id: String,
    kind: String,
    name: String,
    format: String,
    path: String,
    limit: Option<u64>,
    with_header: Option<bool>,
    operation_id: Option<String>,
    formula_guard: Option<bool>,
    mask_rules: Option<Vec<ExportMaskRule>>,
) -> Result<u64, String> {
    ensure_table(&name)?;
    if path.trim().is_empty() {
        return Err("导出路径不能为空".to_string());
    }
    let driver = driver_for(&app, &state, &connection_id).await?;
    let format = format.to_ascii_lowercase();

    if format == "ddl" {
        let ddl = driver.object_ddl(&kind, &name).await?;
        write_text_file_atomic(std::path::Path::new(&path), &ddl)?;
        return Ok(0);
    }

    let database_kind = connection_driver(&app, &connection_id)?;
    let cancel = Arc::new(AtomicBool::new(false));
    if let Some(id) = &operation_id {
        state
            .export_cancels
            .lock()
            .await
            .insert(id.clone(), cancel.clone());
    }

    let result = export_stream(
        driver.as_ref(),
        &database_kind,
        &kind,
        &name,
        &format,
        &path,
        limit,
        with_header.unwrap_or(true),
        formula_guard.unwrap_or(true),
        mask_rules.as_deref(),
        &cancel,
    )
    .await;

    if let Some(id) = &operation_id {
        state.export_cancels.lock().await.remove(id);
    }
    result
}

#[tauri::command]
pub async fn cancel_export(state: State<'_, AppState>, operation_id: String) -> Result<(), String> {
    if let Some(flag) = state.export_cancels.lock().await.get(&operation_id) {
        flag.store(true, Ordering::Relaxed);
    }
    Ok(())
}

/// Writes an export to a random temporary file next to the destination and
/// only renames it over the target after the export finishes. A cancelled or
/// failed export leaves the previous file untouched, and the destination path
/// itself is never opened, so a pre-planted symlink cannot redirect the write.
struct PendingExportFile {
    temp: std::path::PathBuf,
    target: std::path::PathBuf,
    committed: bool,
}

impl PendingExportFile {
    fn new(path: &str) -> Result<Self, String> {
        let target = std::path::PathBuf::from(path);
        let file_name = target
            .file_name()
            .ok_or_else(|| "导出路径缺少文件名".to_string())?
            .to_os_string();
        let parent = target
            .parent()
            .filter(|parent| !parent.as_os_str().is_empty())
            .map(std::path::Path::to_path_buf)
            .unwrap_or_else(|| std::path::PathBuf::from("."));
        let temp = parent.join(format!(
            ".{}.tmp-{}-{}",
            file_name.to_string_lossy(),
            std::process::id(),
            uuid::Uuid::new_v4().simple()
        ));
        Ok(Self {
            temp,
            target,
            committed: false,
        })
    }

    fn create(&self) -> Result<std::fs::File, String> {
        let mut options = std::fs::OpenOptions::new();
        options.write(true).create_new(true);
        // Table data can contain production records; other local users must
        // not be able to read the temporary file while it is being written.
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        options
            .open(&self.temp)
            .map_err(|error| format!("创建文件失败: {error}"))
    }

    fn commit(mut self) -> Result<(), String> {
        if let Err(error) = std::fs::rename(&self.temp, &self.target) {
            #[cfg(windows)]
            {
                if self.target.exists() {
                    let _ = std::fs::remove_file(&self.target);
                    if std::fs::rename(&self.temp, &self.target).is_ok() {
                        self.committed = true;
                        return Ok(());
                    }
                }
            }
            let _ = std::fs::remove_file(&self.temp);
            self.committed = true;
            return Err(format!("写入文件失败: {error}"));
        }
        self.committed = true;
        Ok(())
    }
}

impl Drop for PendingExportFile {
    fn drop(&mut self) {
        if !self.committed {
            let _ = std::fs::remove_file(&self.temp);
        }
    }
}

#[allow(clippy::too_many_arguments)]
async fn export_stream(
    driver: &dyn crate::db::DatabaseDriver,
    database_kind: &str,
    kind: &str,
    name: &str,
    format: &str,
    path: &str,
    limit: Option<u64>,
    with_header: bool,
    formula_guard: bool,
    mask_rules: Option<&[ExportMaskRule]>,
    cancel: &AtomicBool,
) -> Result<u64, String> {
    let columns = driver.list_columns(name).await?;
    let ddl = if format == "sql" && kind == "table" {
        driver.object_ddl("table", name).await.ok()
    } else {
        None
    };
    let column_names: Vec<String> = columns.iter().map(|column| column.name.clone()).collect();
    let masks = ExportMasks::compile(&column_names, mask_rules)?;

    let mysql = database_kind == "mysql";
    let cancelled = || cancel.load(Ordering::Relaxed);

    match format {
        "csv" => {
            let pending = PendingExportFile::new(path)?;
            let file = pending.create()?;
            let out = std::io::BufWriter::new(file);
            let mut writer = csv::WriterBuilder::new().from_writer(out);
            if with_header {
                writer
                    .write_record(columns.iter().map(|column| {
                        crate::csv_guard::guard_plain_text(&column.name, formula_guard)
                    }))
                    .map_err(|error| format!("写入 CSV 表头失败: {error}"))?;
            }
            let count = driver
                .export_rows(name, limit, &mut |row| {
                    if cancelled() {
                        return Err("导出已取消".to_string());
                    }
                    let row = masks.apply_to_owned(row);
                    writer
                        .write_record(
                            row.iter()
                                .map(|value| csv_cell(value, formula_guard)),
                        )
                        .map_err(|error| format!("写入 CSV 行失败: {error}"))?;
                    Ok(())
                })
                .await?;
            writer
                .flush()
                .map_err(|error| format!("写入 CSV 失败: {error}"))?;
            writer
                .get_ref()
                .get_ref()
                .sync_all()
                .map_err(|error| format!("写入 CSV 失败: {error}"))?;
            drop(writer);
            pending.commit()?;
            Ok(count)
        }
        "json" => {
            let pending = PendingExportFile::new(path)?;
            let file = pending.create()?;
            let mut out = std::io::BufWriter::new(file);
            out.write_all(b"{\n  \"table\": ")
                .map_err(|error| format!("写入 JSON 失败: {error}"))?;
            serde_json::to_writer(&mut out, name)
                .map_err(|error| format!("写入 JSON 失败: {error}"))?;
            out.write_all(b",\n  \"columns\": ")
                .map_err(|error| format!("写入 JSON 失败: {error}"))?;
            serde_json::to_writer(&mut out, &columns)
                .map_err(|error| format!("写入 JSON 失败: {error}"))?;
            out.write_all(b",\n  \"rows\": [")
                .map_err(|error| format!("写入 JSON 失败: {error}"))?;
            let mut first = true;
            let count = driver
                .export_rows(name, limit, &mut |row| {
                    if cancelled() {
                        return Err("导出已取消".to_string());
                    }
                    let row = masks.apply_to_owned(row);
                    let separator = if first {
                        first = false;
                        "\n    "
                    } else {
                        ",\n    "
                    };
                    out.write_all(separator.as_bytes())
                        .map_err(|error| format!("写入 JSON 失败: {error}"))?;
                    serde_json::to_writer(&mut out, &row)
                        .map_err(|error| format!("写入 JSON 失败: {error}"))?;
                    Ok(())
                })
                .await?;
            out.write_all(b"\n  ]\n}\n")
                .map_err(|error| format!("写入 JSON 失败: {error}"))?;
            out.flush()
                .map_err(|error| format!("写入 JSON 失败: {error}"))?;
            out.get_ref()
                .sync_all()
                .map_err(|error| format!("写入 JSON 失败: {error}"))?;
            drop(out);
            pending.commit()?;
            Ok(count)
        }
        "sql" => {
            let pending = PendingExportFile::new(path)?;
            let file = pending.create()?;
            let mut out = std::io::BufWriter::new(file);
            let table_ident = export_identifier(name, mysql);
            let column_list = columns
                .iter()
                .map(|column| export_identifier(&column.name, mysql))
                .collect::<Vec<_>>()
                .join(", ");
            writeln!(out, "-- mydb export: {}", super::comment_text(name))
                .map_err(|error| format!("写入 SQL 失败: {error}"))?;
            if kind != "table" {
                writeln!(
                    out,
                    "-- 视图数据导出：INSERT 默认指向视图名，执行前请改为目标表。"
                )
                .map_err(|error| format!("写入 SQL 失败: {error}"))?;
            }
            if let Some(ddl) = &ddl {
                let ddl = ddl.trim().trim_end_matches(';');
                writeln!(out, "{ddl};").map_err(|error| format!("写入 SQL 失败: {error}"))?;
                writeln!(out).map_err(|error| format!("写入 SQL 失败: {error}"))?;
            }
            /// Batch multi-row INSERTs keep the exported script compact for
            /// large tables while staying valid for SQLite / MySQL / Postgres.
            const SQL_ROWS_PER_INSERT: usize = 500;
            const SQL_MAX_INSERT_BYTES: usize = 1_000_000;
            let mut batch: Vec<String> = Vec::new();
            let mut batch_bytes = 0usize;
            let flush_batch = |batch: &mut Vec<String>,
                               batch_bytes: &mut usize,
                               out: &mut std::io::BufWriter<std::fs::File>|
             -> Result<(), String> {
                if batch.is_empty() {
                    return Ok(());
                }
                writeln!(out, "INSERT INTO {table_ident} ({column_list}) VALUES")
                    .map_err(|error| format!("写入 SQL 失败: {error}"))?;
                for (index, values) in batch.iter().enumerate() {
                    let suffix = if index + 1 == batch.len() { ";" } else { "," };
                    writeln!(out, "  ({values}){suffix}")
                        .map_err(|error| format!("写入 SQL 失败: {error}"))?;
                }
                batch.clear();
                *batch_bytes = 0;
                Ok(())
            };
            let count = driver
                .export_rows(name, limit, &mut |row| {
                    if cancelled() {
                        return Err("导出已取消".to_string());
                    }
                    let row = masks.apply_to_owned(row);
                    let values = row
                        .iter()
                        .map(|value| sql_literal(value, database_kind))
                        .collect::<Vec<_>>()
                        .join(", ");
                    batch_bytes += values.len();
                    batch.push(values);
                    if batch.len() >= SQL_ROWS_PER_INSERT
                        || batch_bytes >= SQL_MAX_INSERT_BYTES
                    {
                        flush_batch(&mut batch, &mut batch_bytes, &mut out)?;
                    }
                    Ok(())
                })
                .await?;
            flush_batch(&mut batch, &mut batch_bytes, &mut out)?;
            out.flush()
                .map_err(|error| format!("写入 SQL 失败: {error}"))?;
            out.get_ref()
                .sync_all()
                .map_err(|error| format!("写入 SQL 失败: {error}"))?;
            drop(out);
            pending.commit()?;
            Ok(count)
        }
        "xlsx" => {
            const XLSX_ROW_LIMIT: u64 = 200_000;
            if let Some(limit) = limit {
                if limit > XLSX_ROW_LIMIT {
                    return Err(
                        "XLSX 单文件最多支持 200,000 行，请改用 CSV 导出全部数据".to_string()
                    );
                }
            }
            let mut workbook = rust_xlsxwriter::Workbook::new();
            let count = {
                let worksheet = workbook.add_worksheet();
                worksheet
                    .set_name(&crate::commands::xlsx::safe_sheet_name(name))
                    .map_err(|error| format!("设置工作表名称失败: {error}"))?;
                let bold = rust_xlsxwriter::Format::new().set_bold();
                let data_start = if with_header {
                    crate::commands::xlsx::write_header(worksheet, &column_names, &bold)
                        .map_err(|error| format!("写入 XLSX 表头失败: {error}"))?;
                    1u32
                } else {
                    0
                };
                let mut widths: Vec<usize> = columns
                    .iter()
                    .map(|column| column.name.chars().count())
                    .collect();
                let mut count = 0u64;
                let exported = driver
                    .export_rows(name, limit, &mut |row| {
                        if cancelled() {
                            return Err("导出已取消".to_string());
                        }
                        if count >= XLSX_ROW_LIMIT {
                            return Err("XLSX 单文件最多支持 200,000 行，请改用 CSV 导出全部数据"
                                .to_string());
                        }
                        let row = masks.apply_to_owned(row);
                        let row_number = data_start + count as u32;
                        for (index, value) in row.iter().enumerate() {
                            if index >= columns.len() {
                                break;
                            }
                            crate::commands::xlsx::write_cell(
                                worksheet,
                                row_number,
                                index as u16,
                                value,
                            )
                            .map_err(|error| format!("写入 XLSX 单元格失败: {error}"))?;
                            if widths[index] < 60 {
                                let length = match value {
                                    Value::Null => 0,
                                    Value::String(text) => text.chars().count(),
                                    other => other.to_string().chars().count(),
                                };
                                widths[index] = widths[index].max(length.min(60));
                            }
                        }
                        count += 1;
                        Ok(())
                    })
                    .await?;
                if with_header && exported > 0 {
                    worksheet
                        .set_freeze_panes(1, 0)
                        .map_err(|error| format!("冻结表头失败: {error}"))?;
                    worksheet
                        .autofilter(
                            0,
                            0,
                            exported as u32,
                            (columns.len().saturating_sub(1)) as u16,
                        )
                        .map_err(|error| format!("设置筛选失败: {error}"))?;
                }
                for (index, width) in widths.iter().enumerate() {
                    worksheet
                        .set_column_width(index as u16, (*width as f64 + 2.0).clamp(8.0, 60.0))
                        .map_err(|error| format!("设置列宽失败: {error}"))?;
                }
                exported
            };
            let buffer = workbook
                .save_to_buffer()
                .map_err(|error| format!("生成 XLSX 失败: {error}"))?;
            crate::commands::xlsx::write_bytes_atomic(path, &buffer)?;
            Ok(count)
        }
        _ => Err(format!("不支持的导出格式: {format}")),
    }
}

#[tauri::command]
pub async fn duplicate_object(
    app: AppHandle,
    state: State<'_, AppState>,
    connection_id: String,
    kind: String,
    source: String,
    target: String,
) -> Result<(), String> {
    ensure_table(&source)?;
    let target = target.trim();
    if target.is_empty() {
        return Err("新名称不能为空".to_string());
    }
    if target == source {
        return Err("新名称不能与原名称相同".to_string());
    }
    ensure_writable(&app, &connection_id)?;
    let driver = driver_for(&app, &state, &connection_id).await?;
    match kind.as_str() {
        "table" => driver.duplicate_table(&source, target).await,
        "view" => driver.duplicate_view(&source, target).await,
        _ => Err("当前只支持复制表或视图".to_string()),
    }
}

#[tauri::command]
pub async fn snapshot_view_to_table(
    app: AppHandle,
    state: State<'_, AppState>,
    connection_id: String,
    source: String,
    target: String,
    with_data: Option<bool>,
) -> Result<(), String> {
    ensure_table(&source)?;
    let target = target.trim();
    if target.is_empty() {
        return Err("新表名不能为空".to_string());
    }
    if target == source {
        return Err("新表名不能与视图名相同".to_string());
    }
    ensure_writable(&app, &connection_id)?;
    let driver = driver_for(&app, &state, &connection_id).await?;
    driver
        .snapshot_view(&source, target, with_data.unwrap_or(true))
        .await
}

fn table_maintenance_sql(driver: &str, table: &str, action: &str) -> Result<String, String> {
    if table.trim().is_empty() {
        return Err("表名不能为空".to_string());
    }
    let identifier = export_identifier(table, driver == "mysql");
    match action {
        "empty" => Ok(format!("DELETE FROM {identifier}")),
        // SQLite has no TRUNCATE; DELETE FROM is the equivalent (the command
        // also clears the sqlite_sequence entry).
        "truncate" if driver == "sqlite" => Ok(format!("DELETE FROM {identifier}")),
        // PostgreSQL needs RESTART IDENTITY to reset sequences like Navicat.
        "truncate" if driver == "postgres" => {
            Ok(format!("TRUNCATE TABLE {identifier} RESTART IDENTITY"))
        }
        "truncate" => Ok(format!("TRUNCATE TABLE {identifier}")),
        _ => Err("不支持的表维护操作".to_string()),
    }
}

#[tauri::command]
pub async fn table_maintenance(
    app: AppHandle,
    state: State<'_, AppState>,
    connection_id: String,
    table: String,
    action: String,
) -> Result<u64, String> {
    ensure_table(&table)?;
    ensure_writable(&app, &connection_id)?;
    let driver_kind = connection_driver(&app, &connection_id)?;
    let sql = table_maintenance_sql(&driver_kind, &table, &action)?;
    let driver = driver_for(&app, &state, &connection_id).await?;
    // MySQL / PostgreSQL TRUNCATE reports 0 affected rows even when it removes
    // every row. Count first so the UI can show the real number.
    let before = if action == "truncate" {
        driver
            .read_rows(&table, 1, 0, None, None, None)
            .await
            .ok()
            .map(|rows| rows.total)
    } else {
        None
    };
    let result = driver.execute(&sql, 1).await.map_err(|error| {
        // Distributed MySQL kernels (TDSQL / GoldenDB) reject DELETE without
        // a WHERE clause; point at the truncate action instead of failing
        // with a bare server error.
        let lower = error.to_ascii_lowercase();
        if action == "empty"
            && driver_kind == "mysql"
            && (lower.contains("without where")
                || lower.contains("where condition")
                || lower.contains("unsupported")
                || lower.contains("not support"))
        {
            format!("{error}（该内核不支持不带 WHERE 的 DELETE，请改用「截断表」）")
        } else {
            error
        }
    })?;

    if driver_kind == "sqlite" && action == "truncate" {
        // Reset AUTOINCREMENT counters when sqlite_sequence exists; ignore
        // databases that never used AUTOINCREMENT.
        let literal = table.replace('\'', "''");
        let _ = driver
            .execute(
                &format!("DELETE FROM sqlite_sequence WHERE name = '{literal}'"),
                1,
            )
            .await;
    }
    Ok(if action == "truncate" {
        before.unwrap_or(result.rows_affected)
    } else {
        result.rows_affected
    })
}

fn connection_driver(app: &AppHandle, connection_id: &str) -> Result<String, String> {
    storage::load_connections(app)?
        .into_iter()
        .find(|item| item.id == connection_id)
        .map(|item| item.driver)
        .ok_or_else(|| format!("连接不存在: {connection_id}"))
}

#[tauri::command]
pub async fn read_cell_hex(
    app: AppHandle,
    state: State<'_, AppState>,
    connection_id: String,
    table: String,
    column: String,
    data_type: Option<String>,
    keys: Vec<ColumnValue>,
    offset: Option<u64>,
    length: Option<u64>,
) -> Result<String, String> {
    ensure_table(&table)?;
    if column.trim().is_empty() {
        return Err("字段名不能为空".to_string());
    }
    let driver = driver_for(&app, &state, &connection_id).await?;
    let offset = offset.unwrap_or(0);
    let length = length.unwrap_or(2 * 1024 * 1024).clamp(1, 8 * 1024 * 1024);
    driver
        .read_cell_hex(
            &table,
            &column,
            &data_type.unwrap_or_default(),
            &keys,
            offset,
            length,
        )
        .await
}

#[tauri::command]
pub fn write_text_file(path: String, contents: String) -> Result<(), String> {
    if path.trim().is_empty() {
        return Err("文件路径不能为空".to_string());
    }
    write_text_file_atomic(std::path::Path::new(&path), &contents)
}

const MAX_TEXT_FILE_BYTES: u64 = 5 * 1024 * 1024;
const MAX_BINARY_FILE_BYTES: u64 = 64 * 1024 * 1024;

fn decode_hex_bytes(hex: &str) -> Result<Vec<u8>, String> {
    let trimmed = hex.trim();
    let cleaned = trimmed
        .strip_prefix("0x")
        .or_else(|| trimmed.strip_prefix("0X"))
        .unwrap_or(trimmed);
    if cleaned.is_empty() {
        return Err("二进制内容为空".to_string());
    }
    if cleaned.len() % 2 != 0 {
        return Err("十六进制内容长度必须为偶数".to_string());
    }
    let mut bytes = Vec::with_capacity(cleaned.len() / 2);
    let raw = cleaned.as_bytes();
    for chunk in raw.chunks_exact(2) {
        let digit = |value: u8| -> Result<u8, String> {
            match value {
                b'0'..=b'9' => Ok(value - b'0'),
                b'a'..=b'f' => Ok(value - b'a' + 10),
                b'A'..=b'F' => Ok(value - b'A' + 10),
                _ => Err("十六进制内容包含非法字符".to_string()),
            }
        };
        bytes.push((digit(chunk[0])? << 4) | digit(chunk[1])?);
        if bytes.len() as u64 > MAX_BINARY_FILE_BYTES {
            return Err("二进制内容超过 64 MB 上限".to_string());
        }
    }
    Ok(bytes)
}

#[tauri::command]
pub fn write_binary_file(path: String, hex: String) -> Result<(), String> {
    if path.trim().is_empty() {
        return Err("文件路径不能为空".to_string());
    }
    let bytes = decode_hex_bytes(&hex)?;
    write_binary_file_atomic(std::path::Path::new(&path), &bytes)
}

fn write_binary_file_atomic(
    path: &std::path::Path,
    contents: &[u8],
) -> Result<(), String> {
    let path = path.to_str().ok_or_else(|| "文件路径无效".to_string())?;
    super::xlsx::write_bytes_atomic(path, contents).map(|_| ())
}

#[tauri::command]
pub fn quit_app(app: tauri::AppHandle) {
    app.exit(0);
}

#[tauri::command]
pub fn read_text_file(path: String) -> Result<String, String> {
    if path.trim().is_empty() {
        return Err("文件路径不能为空".to_string());
    }
    let file_path = std::path::Path::new(&path);
    let metadata =
        std::fs::metadata(file_path).map_err(|error| format!("打开文件失败: {error}"))?;
    if !metadata.is_file() {
        return Err("只能打开普通文件".to_string());
    }
    if metadata.len() > MAX_TEXT_FILE_BYTES {
        return Err("文件超过 5 MB，无法在编辑器中打开".to_string());
    }
    let bytes = std::fs::read(file_path).map_err(|error| format!("读取文件失败: {error}"))?;
    if bytes.len() as u64 > MAX_TEXT_FILE_BYTES {
        return Err("文件超过 5 MB，无法在编辑器中打开".to_string());
    }
    let text = String::from_utf8(bytes).map_err(|_| "文件不是 UTF-8 文本".to_string())?;
    Ok(text
        .strip_prefix('\u{feff}')
        .map(str::to_string)
        .unwrap_or(text))
}

/// Writes text through the shared atomic binary writer, so a failed export
/// never leaves a half-written destination file behind.
fn write_text_file_atomic(path: &std::path::Path, contents: &str) -> Result<(), String> {
    write_binary_file_atomic(path, contents.as_bytes())
}

#[tauri::command]
pub async fn import_csv(
    app: AppHandle,
    state: State<'_, AppState>,
    connection_id: String,
    table: String,
    path: String,
    has_header: Option<bool>,
) -> Result<u64, String> {
    ensure_table(&table)?;
    if path.trim().is_empty() {
        return Err("CSV 文件路径不能为空".to_string());
    }

    ensure_writable(&app, &connection_id)?;
    let driver = driver_for(&app, &state, &connection_id).await?;
    let mut reader = csv::ReaderBuilder::new()
        .has_headers(has_header.unwrap_or(true))
        .flexible(true)
        .from_path(&path)
        .map_err(|error| format!("打开 CSV 失败: {error}"))?;

    let headers: Vec<String> = if has_header.unwrap_or(true) {
        reader
            .headers()
            .map_err(|error| format!("读取 CSV 表头失败: {error}"))?
            .iter()
            .map(|value| value.trim().to_string())
            .collect()
    } else {
        driver
            .list_columns(&table)
            .await?
            .into_iter()
            .filter(|column| !column.auto_increment)
            .map(|column| column.name)
            .collect()
    };

    if headers.is_empty() {
        return Err("CSV 没有可导入的列".to_string());
    }

    let mut prepared: Vec<(usize, Vec<ColumnValue>)> = Vec::new();
    for (index, record) in reader.records().enumerate() {
        let record = record.map_err(|error| format!("读取 CSV 行失败: {error}"))?;
        let mut values = Vec::new();

        for (column, header) in headers.iter().enumerate() {
            if header.is_empty() {
                continue;
            }
            let cell = record.get(column).unwrap_or_default();
            let value = if cell.is_empty() {
                Value::Null
            } else {
                Value::String(cell.to_string())
            };
            values.push(ColumnValue {
                column: header.clone(),
                value,
            });
        }

        if values.is_empty() {
            continue;
        }

        prepared.push((index + 1, values));
    }

    insert_rows_batched(driver.as_ref(), &table, prepared).await
}

#[tauri::command]
pub async fn import_json(
    app: AppHandle,
    state: State<'_, AppState>,
    connection_id: String,
    table: String,
    path: String,
) -> Result<u64, String> {
    ensure_table(&table)?;
    if path.trim().is_empty() {
        return Err("JSON 文件路径不能为空".to_string());
    }

    ensure_writable(&app, &connection_id)?;
    let parsed: Value = tokio::task::spawn_blocking(move || {
        let text = std::fs::read_to_string(&path)
            .map_err(|error| format!("读取 JSON 文件失败: {error}"))?;
        serde_json::from_str(&text).map_err(|error| format!("解析 JSON 失败: {error}"))
    })
    .await
    .map_err(|error| format!("读取 JSON 任务失败: {error}"))??;
    let rows = match parsed {
        Value::Array(rows) => rows,
        Value::Object(mut map) => map
            .remove("rows")
            .and_then(|value| value.as_array().cloned())
            .ok_or_else(|| "JSON 需要是对象数组，或包含 rows 数组".to_string())?,
        _ => return Err("JSON 需要是对象数组，或包含 rows 数组".to_string()),
    };

    let driver = driver_for(&app, &state, &connection_id).await?;
    let columns = driver.list_columns(&table).await?;
    let allowed: HashSet<String> = columns.iter().map(|column| column.name.clone()).collect();

    let mut prepared: Vec<(usize, Vec<ColumnValue>)> = Vec::new();
    for (index, row) in rows.into_iter().enumerate() {
        let object = row
            .as_object()
            .ok_or_else(|| format!("第 {} 条记录不是 JSON 对象", index + 1))?;
        let mut values = Vec::new();
        for (column, value) in object {
            if !allowed.contains(column) {
                continue;
            }
            let value = match value {
                Value::Null => Value::Null,
                Value::String(_) | Value::Number(_) | Value::Bool(_) => value.clone(),
                other => Value::String(other.to_string()),
            };
            values.push(ColumnValue {
                column: column.clone(),
                value,
            });
        }
        if values.is_empty() {
            continue;
        }
        prepared.push((index + 1, values));
    }

    insert_rows_batched(driver.as_ref(), &table, prepared).await
}

/// Rows loaded by the tree-level CSV / JSON importer. Each batch runs in one
/// transaction, so a failure rolls back only the current batch while earlier
/// batches stay committed (the documented import behaviour).
const IMPORT_BATCH_ROWS: usize = 500;

async fn insert_rows_batched(
    driver: &dyn DatabaseDriver,
    table: &str,
    rows: Vec<(usize, Vec<ColumnValue>)>,
) -> Result<u64, String> {
    let mut inserted = 0u64;
    for chunk in rows.chunks(IMPORT_BATCH_ROWS) {
        let first = chunk.first().map(|(line, _)| *line).unwrap_or(0);
        let last = chunk.last().map(|(line, _)| *line).unwrap_or(0);
        let changes: Vec<PendingTableChange> = chunk
            .iter()
            .map(|(_, values)| PendingTableChange {
                kind: "insert".to_string(),
                keys: Vec::new(),
                changes: Vec::new(),
                values: values.clone(),
                single_row: false,
            })
            .collect();
        driver
            .apply_table_changes(table, &changes)
            .await
            .map_err(|error| format!("导入第 {first}~{last} 条记录失败: {error}"))?;
        inserted += changes.len() as u64;
    }
    Ok(inserted)
}

fn ensure_table(table: &str) -> Result<(), String> {
    if table.trim().is_empty() {
        return Err("表名不能为空".to_string());
    }
    Ok(())
}

fn csv_cell(value: &Value, formula_guard: bool) -> String {
    crate::csv_guard::csv_text(value, formula_guard)
}

fn export_identifier(name: &str, mysql: bool) -> String {
    if mysql {
        format!("`{}`", name.replace('`', "``"))
    } else {
        format!("\"{}\"", name.replace('"', "\"\""))
    }
}

fn sql_literal(value: &Value, driver: &str) -> String {
    match value {
        Value::Null => "NULL".to_string(),
        Value::Bool(flag) => {
            if *flag {
                "TRUE".to_string()
            } else {
                "FALSE".to_string()
            }
        }
        Value::Number(number) => number.to_string(),
        Value::String(text) => sql_string_literal(text, driver),
        other => sql_string_literal(&other.to_string(), driver),
    }
}

fn sql_string_literal(text: &str, driver: &str) -> String {
    if driver == "postgres" {
        // E-string: a plain literal ending in `\` would escape the closing
        // quote when the server runs with `standard_conforming_strings = off`.
        return crate::db::postgres_string_literal(&text.replace('\0', ""));
    }
    let text = if driver == "mysql" {
        text.replace('\\', "\\\\").replace('\0', "\\0")
    } else {
        text.replace('\0', "")
    };
    format!("'{}'", text.replace('\'', "''"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_sql_literals() {
        assert_eq!(sql_literal(&Value::Null, "sqlite"), "NULL");
        assert_eq!(sql_literal(&Value::Bool(true), "sqlite"), "TRUE");
        assert_eq!(sql_literal(&Value::from(42), "sqlite"), "42");
        assert_eq!(
            sql_literal(&Value::String("O'Reilly".to_string()), "sqlite"),
            "'O''Reilly'"
        );
        assert_eq!(
            sql_literal(&Value::String("a\\b".to_string()), "mysql"),
            "'a\\\\b'"
        );
        assert_eq!(
            sql_literal(&Value::String("O'Reilly".to_string()), "postgres"),
            "E'O''Reilly'"
        );
        assert_eq!(
            sql_literal(
                &Value::String("a\\'; DROP TABLE t; --".to_string()),
                "postgres"
            ),
            "E'a\\\\''; DROP TABLE t; --'"
        );
    }

    #[test]
    fn quotes_export_identifiers() {
        assert_eq!(export_identifier("a`b", true), "`a``b`");
        assert_eq!(export_identifier("a\"b", false), "\"a\"\"b\"");
    }

    #[test]
    fn writes_text_file_atomically() {
        let dir = tempfile::tempdir().expect("temp dir");
        let path = dir.path().join("result.csv");
        write_text_file_atomic(&path, "a,b\n1,2").expect("write");
        assert_eq!(std::fs::read_to_string(&path).expect("read"), "a,b\n1,2");
        write_text_file_atomic(&path, "replaced").expect("overwrite");
        assert_eq!(std::fs::read_to_string(&path).expect("read"), "replaced");
        assert_eq!(
            std::fs::read_dir(dir.path()).expect("read dir").count(),
            1,
            "temporary files should be cleaned up"
        );
    }

    #[test]
    fn reads_utf8_text_files_and_strips_bom() {
        let dir = tempfile::tempdir().expect("temp dir");
        let path = dir.path().join("query.sql");
        std::fs::write(&path, "\u{feff}SELECT 1;").expect("write");
        assert_eq!(
            read_text_file(path.to_string_lossy().into_owned()).expect("read"),
            "SELECT 1;"
        );
        assert!(
            read_text_file(dir.path().to_string_lossy().into_owned()).is_err(),
            "directories should be rejected"
        );
    }

    #[test]
    fn rejects_invalid_utf8_text_files() {
        let dir = tempfile::tempdir().expect("temp dir");
        let path = dir.path().join("binary.sql");
        std::fs::write(&path, [0xff, 0xfe, 0x00, 0x01]).expect("write");
        assert!(
            read_text_file(path.to_string_lossy().into_owned())
                .expect_err("invalid utf-8")
                .contains("UTF-8")
        );
    }

    #[test]
    fn builds_table_maintenance_sql() {
        assert_eq!(
            table_maintenance_sql("mysql", "orders", "truncate").expect("truncate"),
            "TRUNCATE TABLE `orders`"
        );
        assert_eq!(
            table_maintenance_sql("postgres", "orders", "truncate").expect("pg truncate"),
            "TRUNCATE TABLE \"orders\" RESTART IDENTITY"
        );
        assert_eq!(
            table_maintenance_sql("postgres", "orders", "empty").expect("empty"),
            "DELETE FROM \"orders\""
        );
        assert_eq!(
            table_maintenance_sql("sqlite", "orders", "truncate").expect("sqlite truncate"),
            "DELETE FROM \"orders\""
        );
        assert!(table_maintenance_sql("mysql", "orders", "drop").is_err());
    }
}
