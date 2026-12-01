use super::{AppState, connection_read_only, driver_for, execute_with_cancel, new_operation_id};
use crate::db::sql_guard;
use crate::history;
use crate::models::{
    ColumnInfo, QueryEditColumn, QueryEditability, QueryResult, ScopeTableColumns, TableInfo,
};
use crate::query_editability::{
    EditableQueryInfo, QueryEditabilityReason, analyze_editable_query_editability,
};
use crate::storage;
use std::collections::HashSet;
use std::time::Instant;
use tauri::{AppHandle, State};

#[tauri::command]
pub async fn list_tables(
    app: AppHandle,
    state: State<'_, AppState>,
    connection_id: String,
) -> Result<Vec<TableInfo>, String> {
    let driver = driver_for(&app, &state, &connection_id).await?;
    driver.list_tables().await
}

#[tauri::command]
pub async fn list_scope_columns(
    app: AppHandle,
    state: State<'_, AppState>,
    connection_id: String,
) -> Result<Vec<ScopeTableColumns>, String> {
    let driver = driver_for(&app, &state, &connection_id).await?;
    driver.scope_columns().await
}

#[tauri::command]
pub async fn get_index_table(
    app: AppHandle,
    state: State<'_, AppState>,
    connection_id: String,
    index_name: String,
) -> Result<String, String> {
    let driver = driver_for(&app, &state, &connection_id).await?;
    driver
        .index_table(&index_name)
        .await?
        .ok_or_else(|| format!("未找到索引 {index_name} 对应的表"))
}

#[tauri::command]
pub async fn execute_query(
    app: AppHandle,
    state: State<'_, AppState>,
    connection_id: String,
    sql: String,
    max_rows: Option<usize>,
    operation_id: Option<String>,
    history_sql: Option<String>,
    record_history: Option<bool>,
) -> Result<QueryResult, String> {
    ensure_query_allowed(&app, &connection_id, &sql)?;

    let driver = driver_for(&app, &state, &connection_id).await?;
    let max_rows = max_rows.unwrap_or(1000).clamp(1, 10_000);
    let operation_id = operation_id.unwrap_or_else(new_operation_id);

    let mut session = driver.open_session().await?;
    let started = Instant::now();
    let outcome = execute_with_cancel(
        &app,
        &state,
        &connection_id,
        &operation_id,
        &mut session,
        &sql,
        max_rows,
        driver.as_ref(),
    )
    .await;
    let elapsed_ms = started.elapsed().as_millis() as u64;
    if record_history.unwrap_or(true) {
        record_query_history_timed(
            &app,
            &connection_id,
            history_sql.as_deref().unwrap_or(&sql),
            elapsed_ms,
            &outcome,
        );
    }

    outcome
}

/// Reports whether the last executed SELECT can edit its base table rows.
/// Only single-table queries whose primary key is returned are editable;
/// JOINs, aggregates, CTEs, set operations and computed projections stay
/// read-only with a user-facing reason.
#[tauri::command]
pub async fn get_query_editability(
    app: AppHandle,
    state: State<'_, AppState>,
    connection_id: String,
    sql: String,
    result_columns: Vec<String>,
) -> Result<QueryEditability, String> {
    let analysis = analyze_editable_query_editability(&sql);
    if !analysis.editable {
        return Ok(not_editable(reason_text(analysis.reason)));
    }
    let Some(info) = analysis.analysis else {
        return Ok(not_editable(Some("无法分析查询".to_string())));
    };
    if info.multi_source
        || info
            .sources
            .as_ref()
            .is_some_and(|sources| sources.len() > 1)
    {
        return Ok(not_editable(Some(
            "多表 JOIN 查询暂不支持直接编辑".to_string(),
        )));
    }

    let driver = driver_for(&app, &state, &connection_id).await?;
    let driver_kind = storage::load_connections(&app)?
        .into_iter()
        .find(|item| item.id == connection_id)
        .map(|item| item.driver)
        .unwrap_or_default();
    let (database, schema) = driver.context().await;
    if !query_scope_matches(
        &info,
        &driver_kind,
        database.as_deref(),
        schema.as_deref(),
    ) {
        return Ok(not_editable(Some(
            "跨库 / 跨模式查询暂不支持直接编辑".to_string(),
        )));
    }

    let table_columns = driver
        .list_columns(&info.table_name)
        .await
        .map_err(|error| format!("读取表结构失败：{error}"))?;
    if table_columns.is_empty() {
        return Ok(not_editable(Some("无法读取表结构".to_string())));
    }
    Ok(map_query_editability(
        &info,
        &result_columns,
        &table_columns,
        &driver_kind,
    ))
}

fn reason_text(reason: Option<QueryEditabilityReason>) -> Option<String> {
    use QueryEditabilityReason as Reason;
    let message = match reason? {
        Reason::NotSelect => "不是 SELECT 查询",
        Reason::Cte => "CTE 查询暂不支持直接编辑",
        Reason::SetOperation => "UNION / INTERSECT / EXCEPT 结果暂不支持直接编辑",
        Reason::Aggregation => "聚合 / GROUP BY / DISTINCT 查询暂不支持直接编辑",
        Reason::ExternalSource => "外部数据源暂不支持直接编辑",
        Reason::ComplexSource => "多表 JOIN 或复杂 FROM 暂不支持直接编辑",
        Reason::ComputedColumns => "查询包含计算列或表达式，暂不支持直接编辑",
        Reason::NoTable => "查询没有可编辑的表",
        Reason::NoPrimaryKey => "表没有主键，无法安全编辑",
        Reason::PrimaryKeyNotReturned => "查询结果未包含主键列",
        Reason::AliasedColumns => "列别名不明确，暂不支持直接编辑",
        Reason::MetadataUnavailable => "无法读取表结构",
    };
    Some(message.to_string())
}

fn not_editable(reason: Option<String>) -> QueryEditability {
    QueryEditability {
        editable: false,
        reason,
        table: None,
        columns: Vec::new(),
    }
}

fn query_scope_matches(
    info: &EditableQueryInfo,
    driver_kind: &str,
    database: Option<&str>,
    schema: Option<&str>,
) -> bool {
    match driver_kind {
        "mysql" => {
            if info.catalog.is_some() {
                return false;
            }
            match info.schema.as_deref() {
                Some(value) => {
                    database.is_some_and(|database| names_equal(value, database, driver_kind))
                }
                None => true,
            }
        }
        "postgres" => {
            let schema_ok = info
                .schema
                .as_deref()
                .map(|value| {
                    schema.is_some_and(|schema| names_equal(value, schema, driver_kind))
                })
                .unwrap_or(true);
            let catalog_ok = info
                .catalog
                .as_deref()
                .map(|value| {
                    database.is_some_and(|database| names_equal(value, database, driver_kind))
                })
                .unwrap_or(true);
            schema_ok && catalog_ok
        }
        "sqlite" => {
            info.catalog.is_none()
                && info
                    .schema
                    .as_deref()
                    .map(|value| names_equal(value, "main", driver_kind))
                    .unwrap_or(true)
        }
        _ => info.catalog.is_none() && info.schema.is_none(),
    }
}

fn map_query_editability(
    info: &EditableQueryInfo,
    result_columns: &[String],
    table_columns: &[ColumnInfo],
    driver_kind: &str,
) -> QueryEditability {
    if result_columns.is_empty() {
        return not_editable(Some("查询没有结果列".to_string()));
    }
    let mut seen = HashSet::new();
    let mut mapped: Vec<QueryEditColumn> = Vec::new();

    for result_name in result_columns {
        let dedupe_key = if driver_kind == "postgres" {
            result_name.clone()
        } else {
            result_name.to_ascii_lowercase()
        };
        if !seen.insert(dedupe_key) {
            return not_editable(Some("查询结果包含重复列名，暂不支持直接编辑".to_string()));
        }

        if info.select_star {
            let Some(column) = find_table_column(table_columns, result_name, driver_kind) else {
                return not_editable(Some("查询结果与表字段不一致".to_string()));
            };
            mapped.push(edit_column(result_name.clone(), column));
            continue;
        }

        let Some(query_column) = info
            .columns
            .iter()
            .find(|column| !column.star && names_equal(&column.result_name, result_name, driver_kind))
        else {
            return not_editable(Some(
                "查询包含计算列或表达式，暂不支持直接编辑".to_string(),
            ));
        };
        let Some(source_name) = query_column.source_name.as_deref() else {
            return not_editable(Some(
                "查询包含计算列或表达式，暂不支持直接编辑".to_string(),
            ));
        };
        if let Some(qualifier) = query_column.source_qualifier.as_deref() {
            let expected = info.table_alias.as_deref().unwrap_or(&info.table_name);
            if !names_equal(qualifier, expected, driver_kind) {
                return not_editable(Some("查询引用了其它表的字段".to_string()));
            }
        }

        if let Some(column) = find_table_column(table_columns, source_name, driver_kind) {
            mapped.push(edit_column(result_name.clone(), column));
        } else if driver_kind == "sqlite" && is_rowid_name(source_name) {
            mapped.push(QueryEditColumn {
                result_name: result_name.clone(),
                source_name: source_name.to_string(),
                data_type: "INTEGER".to_string(),
                nullable: false,
                primary_key: true,
                editable: false,
            });
        } else {
            return not_editable(Some(format!("结果列 {source_name} 不是表字段")));
        }
    }

    let primary_keys: Vec<&ColumnInfo> = table_columns
        .iter()
        .filter(|column| column.primary_key)
        .collect();
    if primary_keys.is_empty() {
        if mapped.iter().any(|column| column.primary_key) {
            return QueryEditability {
                editable: true,
                reason: None,
                table: Some(info.table_name.clone()),
                columns: mapped,
            };
        }
        return not_editable(Some("表没有主键，无法安全编辑".to_string()));
    }
    for primary_key in primary_keys {
        if !mapped
            .iter()
            .any(|column| names_equal(&column.source_name, &primary_key.name, driver_kind))
        {
            return not_editable(Some(format!(
                "查询结果未包含主键列 {}",
                primary_key.name
            )));
        }
    }

    QueryEditability {
        editable: true,
        reason: None,
        table: Some(info.table_name.clone()),
        columns: mapped,
    }
}

fn edit_column(result_name: String, column: &ColumnInfo) -> QueryEditColumn {
    QueryEditColumn {
        result_name,
        source_name: column.name.clone(),
        data_type: column.data_type.clone(),
        nullable: column.nullable,
        primary_key: column.primary_key,
        editable: !is_binary_type(&column.data_type),
    }
}

fn find_table_column<'a>(
    columns: &'a [ColumnInfo],
    name: &str,
    driver_kind: &str,
) -> Option<&'a ColumnInfo> {
    let _ = driver_kind;
    columns
        .iter()
        .find(|column| column.name == name)
        .or_else(|| {
            columns
                .iter()
                .find(|column| column.name.eq_ignore_ascii_case(name))
        })
}

fn names_equal(left: &str, right: &str, _driver_kind: &str) -> bool {
    left == right || left.eq_ignore_ascii_case(right)
}

fn is_rowid_name(name: &str) -> bool {
    matches!(
        name.to_ascii_lowercase().as_str(),
        "rowid" | "_rowid_" | "oid"
    )
}

fn is_binary_type(data_type: &str) -> bool {
    let data_type = data_type.to_ascii_lowercase();
    [
        "blob", "bytea", "binary", "varbinary", "image", "raw", "bit", "geometry", "geography",
    ]
    .iter()
    .any(|keyword| data_type.contains(keyword))
}

pub(crate) fn ensure_query_allowed(
    app: &AppHandle,
    connection_id: &str,
    sql: &str,
) -> Result<(), String> {
    if connection_read_only(app, connection_id)? {
        let driver_kind = storage::load_connections(app)?
            .into_iter()
            .find(|item| item.id == connection_id)
            .map(|item| item.driver)
            .unwrap_or_default();
        sql_guard::ensure_read_only_sql(sql, &driver_kind)?;
    }
    Ok(())
}

pub(crate) fn record_query_history(
    app: &AppHandle,
    connection_id: &str,
    sql: &str,
    outcome: &Result<QueryResult, String>,
) {
    let elapsed_ms = match outcome {
        Ok(result) => result.elapsed_ms,
        Err(_) => 0,
    };
    record_query_history_timed(app, connection_id, sql, elapsed_ms, outcome);
}

pub(crate) fn record_query_history_timed(
    app: &AppHandle,
    connection_id: &str,
    sql: &str,
    elapsed_ms: u64,
    outcome: &Result<QueryResult, String>,
) {
    let connection_name = storage::load_connections(app)
        .ok()
        .and_then(|connections| {
            connections
                .into_iter()
                .find(|item| item.id == connection_id)
                .map(|item| item.name)
        })
        .unwrap_or_default();

    match outcome {
        Ok(result) => {
            let _ = history::record(
                app,
                connection_id,
                &connection_name,
                sql,
                result.elapsed_ms,
                true,
                None,
            );
        }
        Err(error) => {
            let _ = history::record(
                app,
                connection_id,
                &connection_name,
                sql,
                elapsed_ms,
                false,
                Some(error.clone()),
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::query_editability::analyze_editable_query_editability;

    fn column(name: &str, data_type: &str, primary_key: bool) -> ColumnInfo {
        ColumnInfo {
            name: name.to_string(),
            data_type: data_type.to_string(),
            nullable: !primary_key,
            primary_key,
            auto_increment: false,
            default_value: None,
            comment: None,
        }
    }

    fn map_for(sql: &str, result: &[&str], table: &[ColumnInfo], driver: &str) -> QueryEditability {
        let analysis = analyze_editable_query_editability(sql);
        assert!(analysis.editable, "analyzer rejected: {:?}", analysis.reason);
        let info = analysis.analysis.expect("analysis payload");
        let result: Vec<String> = result.iter().map(|name| name.to_string()).collect();
        map_query_editability(&info, &result, table, driver)
    }

    #[test]
    fn maps_single_table_primary_key_result() {
        let table = vec![
            column("id", "INTEGER", true),
            column("name", "TEXT", false),
            column("avatar", "BLOB", false),
        ];
        let mapped = map_for(
            "SELECT id, name, avatar FROM users",
            &["id", "name", "avatar"],
            &table,
            "sqlite",
        );
        assert!(mapped.editable);
        assert_eq!(mapped.table.as_deref(), Some("users"));
        assert!(mapped.columns[0].primary_key);
        assert_eq!(mapped.columns[1].source_name, "name");
        assert!(!mapped.columns[2].editable, "binary columns stay read-only");
    }

    #[test]
    fn maps_select_star_against_table_columns() {
        let table = vec![column("id", "integer", true), column("name", "text", false)];
        let mapped = map_for("SELECT * FROM users", &["id", "name"], &table, "sqlite");
        assert!(mapped.editable);
        assert_eq!(mapped.columns.len(), 2);
    }

    #[test]
    fn rejects_result_without_primary_key() {
        let table = vec![column("id", "INTEGER", true), column("name", "TEXT", false)];
        let mapped = map_for("SELECT name FROM users", &["name"], &table, "sqlite");
        assert!(!mapped.editable);
        assert!(mapped.reason.unwrap().contains("主键"));
    }

    #[test]
    fn rejects_duplicate_result_columns() {
        let table = vec![column("id", "INTEGER", true), column("name", "TEXT", false)];
        let mapped = map_for("SELECT id, name FROM users", &["id", "id"], &table, "sqlite");
        assert!(!mapped.editable);
    }

    #[test]
    fn supports_sqlite_rowid_as_key() {
        let table = vec![column("name", "TEXT", false)];
        let mapped = map_for(
            "SELECT rowid, name FROM users",
            &["rowid", "name"],
            &table,
            "sqlite",
        );
        assert!(mapped.editable);
        assert!(mapped.columns[0].primary_key);
        assert!(!mapped.columns[0].editable);
    }

    #[test]
    fn flags_join_queries_as_multi_source() {
        let analysis = analyze_editable_query_editability(
            "SELECT users.id, orders.id FROM users JOIN orders ON orders.user_id = users.id",
        );
        // The analyzer can describe multi-source projections; the command
        // rejects them before loading metadata because this edit path only
        // targets one base table.
        assert!(analysis.editable);
        let info = analysis.analysis.expect("analysis payload");
        assert!(info.multi_source);
        assert!(
            info.sources
                .as_ref()
                .is_some_and(|sources| sources.len() > 1)
        );
    }

    #[test]
    fn rejects_cross_database_scope() {
        let analysis = analyze_editable_query_editability("SELECT id FROM other.users");
        assert!(analysis.editable);
        let info = analysis.analysis.expect("analysis payload");
        assert!(!query_scope_matches(&info, "mysql", Some("main"), None));
        assert!(query_scope_matches(&info, "mysql", Some("other"), None));
    }
}
