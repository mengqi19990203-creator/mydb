// Portions derived from DBX (Apache-2.0); modified for mydb.
// Reference: crates/dbx-sql-data/src/database_search_sql.rs and
// crates/dbx-sql-data/src/database_structure_search_sql.rs, plus
// apps/desktop/src/lib/database/databaseSearch.ts for result mapping.
// Reimplemented on top of mydb's DatabaseDriver commands.

use super::{driver_for, AppState};
use crate::database_search::{self, MAX_SEARCH_ROWS, MAX_SEARCH_TABLES};
use crate::db::DatabaseDriver;
use crate::models::{
    DatabaseSearchError, DatabaseSearchResult, DatabaseSearchRowHit,
    DatabaseSearchTableGroup, StructureSearchHit, TableInfo,
};
use crate::storage;
use serde_json::Value;
use std::collections::HashMap;
use tauri::{AppHandle, State};

fn driver_kind(app: &AppHandle, connection_id: &str) -> Result<String, String> {
    storage::load_connections(app)?
        .into_iter()
        .find(|item| item.id == connection_id)
        .map(|item| item.driver)
        .ok_or_else(|| "连接不存在".to_string())
}

fn cell(row: &[Value], index: usize) -> String {
    match row.get(index) {
        Some(Value::Null) | None => String::new(),
        Some(Value::String(text)) => text.clone(),
        Some(other) => other.to_string(),
    }
}

fn non_empty(value: String) -> Option<String> {
    let value = value.trim().to_string();
    (!value.is_empty()).then_some(value)
}

fn object_type(kind: &str) -> String {
    match kind.trim().to_ascii_lowercase().as_str() {
        "view" | "system view" => "VIEW".to_string(),
        "matview" | "materialized view" | "materialized_view" => {
            "MATERIALIZED_VIEW".to_string()
        }
        "table" | "base table" => "TABLE".to_string(),
        other if other.is_empty() => "TABLE".to_string(),
        other => other.to_ascii_uppercase(),
    }
}

fn matched_in(
    term: &str,
    table_name: &str,
    column_name: Option<&str>,
    column_comment: Option<&str>,
    table_comment: Option<&str>,
) -> Vec<String> {
    let needle = term.to_lowercase();
    let mut matched = Vec::new();
    let name_hit = match column_name {
        Some(column) => column.to_lowercase().contains(&needle),
        None => table_name.to_lowercase().contains(&needle),
    };
    if name_hit {
        matched.push("name".to_string());
    }
    if column_name.is_some() {
        if column_comment.is_some_and(|comment| comment.to_lowercase().contains(&needle)) {
            matched.push("comment".to_string());
        }
    } else if table_comment.is_some_and(|comment| comment.to_lowercase().contains(&needle)) {
        matched.push("tableComment".to_string());
    }
    matched
}

fn supports(kind: &str) -> bool {
    matches!(kind, "sqlite" | "mysql" | "postgres")
}

async fn sqlite_structure_hits(
    driver: &dyn DatabaseDriver,
    term: &str,
    limit: usize,
) -> Result<Vec<StructureSearchHit>, String> {
    let needle = term.to_lowercase();
    let tables: Vec<TableInfo> = driver
        .list_tables()
        .await?
        .into_iter()
        .filter(|table| matches!(table.kind.as_str(), "table" | "view" | "matview"))
        .collect();
    let mut hits = Vec::new();

    for table in &tables {
        if hits.len() >= limit {
            return Ok(hits);
        }
        if table.name.to_lowercase().contains(&needle) {
            hits.push(StructureSearchHit {
                schema: None,
                table_name: table.name.clone(),
                table_type: object_type(&table.kind),
                column_name: None,
                column_comment: None,
                table_comment: None,
                matched_in: vec!["name".to_string()],
            });
        }
    }

    for table in &tables {
        if hits.len() >= limit {
            break;
        }
        let columns = match driver.list_columns(&table.name).await {
            Ok(columns) => columns,
            Err(_) => continue,
        };
        for column in columns {
            if hits.len() >= limit {
                break;
            }
            if !column.name.to_lowercase().contains(&needle) {
                continue;
            }
            hits.push(StructureSearchHit {
                schema: None,
                table_name: table.name.clone(),
                table_type: object_type(&table.kind),
                column_name: Some(column.name),
                column_comment: None,
                table_comment: None,
                matched_in: vec!["name".to_string()],
            });
        }
    }
    Ok(hits)
}

#[tauri::command]
pub async fn search_database_structure(
    app: AppHandle,
    state: State<'_, AppState>,
    connection_id: String,
    database: Option<String>,
    schema: Option<String>,
    term: String,
    limit: Option<usize>,
) -> Result<Vec<StructureSearchHit>, String> {
    let term = term.trim().to_string();
    if term.is_empty() {
        return Ok(Vec::new());
    }
    let kind = driver_kind(&app, &connection_id)?;
    if !supports(&kind) {
        return Err("仅 SQLite / MySQL / PostgreSQL 支持数据库搜索".to_string());
    }
    let database = database.as_deref().map(str::trim).filter(|value| !value.is_empty());
    let schema = schema.as_deref().map(str::trim).filter(|value| !value.is_empty());
    if kind == "mysql" && database.is_none() {
        return Err("请先选择数据库".to_string());
    }

    let driver = driver_for(&app, &state, &connection_id).await?;
    let limit = database_search::clamp_structure_limit(limit);
    if kind == "sqlite" {
        return sqlite_structure_hits(&*driver, &term, limit).await;
    }

    let queries = database_search::structure_search_queries(
        &kind,
        database,
        schema,
        &term,
        Some(limit),
    )
    .ok_or_else(|| "无法生成结构搜索语句".to_string())?;
    let mut hits = Vec::new();

    let columns = driver
        .execute(&queries.columns, queries.column_limit)
        .await?;
    for row in &columns.rows {
        let table_name = cell(row, 0);
        if table_name.is_empty() {
            continue;
        }
        let column_name = non_empty(cell(row, 2));
        let column_comment = non_empty(cell(row, 3));
        hits.push(StructureSearchHit {
            schema: schema.map(str::to_string),
            table_name: table_name.clone(),
            table_type: object_type(&cell(row, 1)),
            matched_in: matched_in(
                &term,
                &table_name,
                column_name.as_deref(),
                column_comment.as_deref(),
                None,
            ),
            column_name,
            column_comment,
            table_comment: None,
        });
    }

    let tables = driver
        .execute(&queries.table_comments, queries.table_limit)
        .await?;
    for row in &tables.rows {
        let table_name = cell(row, 0);
        if table_name.is_empty() {
            continue;
        }
        let table_comment = non_empty(cell(row, 2));
        hits.push(StructureSearchHit {
            schema: schema.map(str::to_string),
            table_name: table_name.clone(),
            table_type: object_type(&cell(row, 1)),
            column_name: None,
            column_comment: None,
            matched_in: matched_in(&term, &table_name, None, None, table_comment.as_deref()),
            table_comment,
        });
    }

    Ok(hits)
}

async fn search_one_table(
    driver: &dyn DatabaseDriver,
    driver_kind: &str,
    table: &str,
    table_type: &str,
    database: Option<&str>,
    schema: Option<&str>,
    term: &str,
    limit: usize,
) -> Result<Option<DatabaseSearchTableGroup>, String> {
    let columns = driver.list_columns(table).await?;
    let Some(query) = database_search::build_table_search_sql(
        driver_kind,
        table,
        database,
        schema,
        &columns,
        term,
        limit,
    ) else {
        return Ok(None);
    };

    let result = driver.execute(&query.sql, limit + 1).await?;
    let mut rows = Vec::new();
    let mut truncated = false;
    for row in &result.rows {
        if rows.len() >= limit {
            truncated = true;
            break;
        }
        let matched = database_search::matched_columns(
            &columns,
            &query.result_columns,
            row,
            term,
        );
        let filter = database_search::build_search_result_where(
            driver_kind,
            &columns,
            &query.result_columns,
            row,
            &matched,
        );
        let projection =
            database_search::preview_projection(&query.result_columns, &matched);
        let columns = projection
            .iter()
            .map(|index| query.result_columns[*index].clone())
            .collect::<Vec<_>>();
        let preview = projection
            .iter()
            .map(|index| row.get(*index).cloned().unwrap_or(Value::Null))
            .collect::<Vec<_>>();
        rows.push(DatabaseSearchRowHit {
            table: table.to_string(),
            columns,
            row: preview,
            matched_columns: matched,
            filter,
        });
    }
    if result.rows.len() > limit {
        truncated = true;
    }

    Ok(Some(DatabaseSearchTableGroup {
        table: table.to_string(),
        table_type: table_type.to_string(),
        rows,
        truncated,
    }))
}

fn table_type_map(tables: Vec<TableInfo>) -> HashMap<String, String> {
    tables
        .into_iter()
        .map(|table| (table.name, object_type(&table.kind)))
        .collect()
}

#[tauri::command]
pub async fn search_database_data(
    app: AppHandle,
    state: State<'_, AppState>,
    connection_id: String,
    database: Option<String>,
    schema: Option<String>,
    tables: Vec<String>,
    term: String,
    per_table_limit: Option<usize>,
    row_budget: Option<usize>,
) -> Result<DatabaseSearchResult, String> {
    let term = term.trim().to_string();
    if term.is_empty() {
        return Ok(DatabaseSearchResult {
            groups: Vec::new(),
            errors: Vec::new(),
            scanned: 0,
            truncated: false,
        });
    }
    if tables.len() > MAX_SEARCH_TABLES {
        return Err(format!(
            "一次最多搜索 {MAX_SEARCH_TABLES} 张表，请缩小范围"
        ));
    }
    let kind = driver_kind(&app, &connection_id)?;
    if !supports(&kind) {
        return Err("仅 SQLite / MySQL / PostgreSQL 支持数据库搜索".to_string());
    }
    let database = database.as_deref().map(str::trim).filter(|value| !value.is_empty());
    let schema = schema.as_deref().map(str::trim).filter(|value| !value.is_empty());
    if kind == "mysql" && database.is_none() {
        return Err("请先选择数据库".to_string());
    }

    let driver = driver_for(&app, &state, &connection_id).await?;
    let types = table_type_map(driver.list_tables().await?);
    let per_table_limit = database_search::clamp_per_table_limit(per_table_limit);
    let row_budget = row_budget
        .unwrap_or(MAX_SEARCH_ROWS)
        .clamp(1, MAX_SEARCH_ROWS);

    let mut groups = Vec::new();
    let mut errors = Vec::new();
    let mut scanned = 0usize;
    let mut total_rows = 0usize;
    let mut truncated = false;

    for table in tables {
        let table = table.trim().to_string();
        if table.is_empty() {
            continue;
        }
        if total_rows >= row_budget {
            truncated = true;
            break;
        }
        scanned += 1;
        let table_type = types
            .get(&table)
            .cloned()
            .unwrap_or_else(|| "TABLE".to_string());
        match search_one_table(
            &*driver,
            &kind,
            &table,
            &table_type,
            database,
            schema,
            &term,
            per_table_limit,
        )
        .await
        {
            Ok(Some(mut group)) => {
                let remaining = row_budget.saturating_sub(total_rows);
                if group.rows.len() > remaining {
                    group.rows.truncate(remaining);
                    group.truncated = true;
                    truncated = true;
                }
                total_rows += group.rows.len();
                if !group.rows.is_empty() {
                    groups.push(group);
                }
                if truncated {
                    break;
                }
            }
            Ok(None) => {}
            Err(message) => errors.push(DatabaseSearchError { table, message }),
        }
    }

    if total_rows >= row_budget {
        truncated = true;
    }

    Ok(DatabaseSearchResult {
        groups,
        errors,
        scanned,
        truncated,
    })
}
