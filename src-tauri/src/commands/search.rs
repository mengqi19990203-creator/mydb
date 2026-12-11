use super::{AppState, driver_for};
use crate::models::{QueryResult, ScopeSearchHit};
use crate::storage;
use serde_json::Value;
use tauri::{AppHandle, State};

const LIMIT: usize = 200;

fn text(value: &Value) -> String {
    match value {
        Value::Null => String::new(),
        Value::String(text) => text.clone(),
        Value::Number(number) => number.to_string(),
        Value::Bool(value) => value.to_string(),
        other => other.to_string(),
    }
}

fn cell(result: &QueryResult, row: usize, column: usize) -> String {
    result
        .rows
        .get(row)
        .and_then(|values| values.get(column))
        .map(text)
        .unwrap_or_default()
}

/// Escape a search term for a MySQL single-quoted literal. MySQL treats
/// backslash as an escape character by default, so a raw `\'` would terminate
/// the literal early and let the rest of the term become SQL; doubling
/// backslashes first keeps the term inside the string.
fn escape(pattern: &str) -> String {
    pattern
        .replace('\0', "")
        .replace('\\', "\\\\")
        .replace('\'', "''")
}

/// Full literal for a `%term%` LIKE pattern. PostgreSQL uses an E-string,
/// whose backslash handling does not depend on `standard_conforming_strings`.
fn like_literal(query: &str, driver: &str) -> String {
    let pattern = format!("%{query}%");
    if driver == "postgres" {
        crate::db::postgres_string_literal(&pattern.replace('\0', ""))
    } else {
        format!("'{}'", escape(&pattern))
    }
}

#[cfg(test)]
mod tests {
    use super::{escape, like_literal};

    #[test]
    fn escapes_quotes_and_backslashes() {
        assert_eq!(escape("users"), "users");
        assert_eq!(escape("o'brien"), "o''brien");
        assert_eq!(escape("\\' OR 1=1 -- "), "\\\\'' OR 1=1 -- ");
        assert_eq!(escape("a\0b"), "ab");
    }

    #[test]
    fn postgres_like_literal_cannot_be_escaped_by_backslash() {
        assert_eq!(like_literal("users", "postgres"), "E'%users%'");
        assert_eq!(
            like_literal("a\\'; DROP TABLE t; --", "postgres"),
            "E'%a\\\\''; DROP TABLE t; --%'"
        );
        assert_eq!(like_literal("o'brien", "mysql"), "'%o''brien%'");
    }
}

#[tauri::command]
pub async fn search_scope_objects(
    app: AppHandle,
    state: State<'_, AppState>,
    connection_id: String,
    query: String,
) -> Result<Vec<ScopeSearchHit>, String> {
    let query = query.trim();
    if query.len() < 2 {
        return Ok(Vec::new());
    }
    let config = storage::load_connections(&app)?
        .into_iter()
        .find(|item| item.id == connection_id)
        .ok_or_else(|| "连接不存在".to_string())?;
    if config.driver == "redis" {
        return Err("Redis 不支持对象搜索".to_string());
    }
    let driver = driver_for(&app, &state, &connection_id).await?;
    let pattern = like_literal(query, &config.driver);
    let mut hits = Vec::new();

    // Vendor-internal schemas are not user data; hide them from global object
    // search the same way MySQL system schemas are hidden.
    let mut excluded_schemas =
        "'information_schema','mysql','performance_schema','sys'".to_string();
    if config.flavor == "oceanbase" {
        excluded_schemas.push_str(",'oceanbase','__recyclebin'");
    } else if config.flavor == "tidb" {
        excluded_schemas.push_str(",'metrics_schema','inspection_schema'");
    }
    // openGauss- and KingbaseES-derived kernels expose their catalogs as
    // regular schemas that do not start with `pg_`.
    let vendor_schemas = crate::db::postgres::vendor_system_schemas(&config.flavor);
    let pg_schema_filter = if vendor_schemas.is_empty() {
        "AND n.nspname NOT LIKE 'pg_%' AND n.nspname <> 'information_schema'".to_string()
    } else {
        let names = vendor_schemas
            .iter()
            .map(|name| format!("'{name}'"))
            .collect::<Vec<_>>()
            .join(",");
        format!(
            "AND n.nspname NOT LIKE 'pg_%' AND n.nspname <> 'information_schema' AND n.nspname NOT IN ({names})"
        )
    };

    if config.driver == "mysql" {
        let objects = driver
            .execute(
                &format!(
                    "SELECT table_schema, table_name, table_type \
                     FROM information_schema.tables \
                     WHERE table_name LIKE {pattern} \
                       AND table_schema NOT IN ({excluded_schemas}) \
                     ORDER BY table_schema, table_name LIMIT 120"
                ),
                120,
            )
            .await?;
        for row in 0..objects.rows.len() {
            let raw_kind = cell(&objects, row, 2);
            hits.push(ScopeSearchHit {
                database: Some(cell(&objects, row, 0)),
                schema: None,
                name: cell(&objects, row, 1),
                kind: if raw_kind.eq_ignore_ascii_case("VIEW") {
                    "view".to_string()
                } else {
                    "table".to_string()
                },
                column: None,
                owner: None,
            });
        }
        // Routines and columns are optional parts of the search; some
        // compatible servers (e.g. OceanBase) do not expose every
        // information_schema table. A failure here must not drop table hits.
        if let Ok(routines) = driver
            .execute(
                &format!(
                    "SELECT routine_schema, routine_name, routine_type \
                     FROM information_schema.routines \
                     WHERE routine_name LIKE {pattern} \
                       AND routine_schema NOT IN ({excluded_schemas}) \
                     LIMIT 60"
                ),
                60,
            )
            .await
        {
            for row in 0..routines.rows.len() {
                hits.push(ScopeSearchHit {
                    database: Some(cell(&routines, row, 0)),
                    schema: None,
                    name: cell(&routines, row, 1),
                    kind: if cell(&routines, row, 2).eq_ignore_ascii_case("PROCEDURE") {
                        "procedure".to_string()
                    } else {
                        "function".to_string()
                    },
                    column: None,
                    owner: None,
                });
            }
        }
        if let Ok(columns) = driver
            .execute(
                &format!(
                    "SELECT table_schema, table_name, column_name \
                     FROM information_schema.columns \
                     WHERE column_name LIKE {pattern} \
                       AND table_schema NOT IN ({excluded_schemas}) \
                     ORDER BY table_schema, table_name, ordinal_position LIMIT 120"
                ),
                120,
            )
            .await
        {
            for row in 0..columns.rows.len() {
                hits.push(ScopeSearchHit {
                    database: Some(cell(&columns, row, 0)),
                    schema: None,
                    name: cell(&columns, row, 2),
                    kind: "column".to_string(),
                    column: Some(cell(&columns, row, 2)),
                    owner: Some(cell(&columns, row, 1)),
                });
            }
        }
    } else if config.driver == "postgres" {
        let objects = driver
            .execute(
                &format!(
                    "SELECT n.nspname, c.relname, c.relkind::text \
                     FROM pg_class c JOIN pg_namespace n ON n.oid = c.relnamespace \
                     WHERE c.relname ILIKE {pattern} \
                       {pg_schema_filter} \
                     ORDER BY n.nspname, c.relname LIMIT 120"
                ),
                120,
            )
            .await?;
        for row in 0..objects.rows.len() {
            let kind = match cell(&objects, row, 2).as_str() {
                "v" => "view",
                "m" => "matview",
                "S" => "sequence",
                _ => "table",
            };
            hits.push(ScopeSearchHit {
                database: None,
                schema: Some(cell(&objects, row, 0)),
                name: cell(&objects, row, 1),
                kind: kind.to_string(),
                column: None,
                owner: None,
            });
        }
        let routines = match driver
            .execute(
                &format!(
                    "SELECT n.nspname, p.proname, p.prokind::text \
                     FROM pg_proc p JOIN pg_namespace n ON n.oid = p.pronamespace \
                     WHERE p.proname ILIKE {pattern} \
                       {pg_schema_filter} \
                     LIMIT 60"
                ),
                60,
            )
            .await
        {
            Ok(result) => result,
            // PostgreSQL 11+ catalog; older compatible kernels lack prokind.
            Err(_) => driver
                .execute(
                    &format!(
                        "SELECT n.nspname, p.proname, 'f' AS prokind \
                         FROM pg_proc p JOIN pg_namespace n ON n.oid = p.pronamespace \
                         WHERE p.proname ILIKE {pattern} \
                           {pg_schema_filter} \
                         LIMIT 60"
                    ),
                    60,
                )
                .await?,
        };
        for row in 0..routines.rows.len() {
            hits.push(ScopeSearchHit {
                database: None,
                schema: Some(cell(&routines, row, 0)),
                name: cell(&routines, row, 1),
                kind: if cell(&routines, row, 2) == "p" {
                    "procedure".to_string()
                } else {
                    "function".to_string()
                },
                column: None,
                owner: None,
            });
        }
        let columns = driver
            .execute(
                &format!(
                    "SELECT n.nspname, c.relname, a.attname \
                     FROM pg_attribute a \
                     JOIN pg_class c ON c.oid = a.attrelid \
                     JOIN pg_namespace n ON n.oid = c.relnamespace \
                     WHERE a.attname ILIKE {pattern} AND a.attnum > 0 AND NOT a.attisdropped \
                       {pg_schema_filter} \
                     ORDER BY n.nspname, c.relname, a.attnum LIMIT 120"
                ),
                120,
            )
            .await?;
        for row in 0..columns.rows.len() {
            hits.push(ScopeSearchHit {
                database: None,
                schema: Some(cell(&columns, row, 0)),
                name: cell(&columns, row, 2),
                kind: "column".to_string(),
                column: Some(cell(&columns, row, 2)),
                owner: Some(cell(&columns, row, 1)),
            });
        }
    } else {
        let tables = driver.list_tables().await?;
        for table in tables
            .iter()
            .filter(|table| table.name.to_lowercase().contains(&query.to_lowercase()))
            .take(60)
        {
            hits.push(ScopeSearchHit {
                database: None,
                schema: None,
                name: table.name.clone(),
                kind: table.kind.clone(),
                column: None,
                owner: None,
            });
        }
        for table in tables
            .iter()
            .filter(|table| matches!(table.kind.as_str(), "table" | "view"))
            .take(40)
        {
            let Ok(columns) = driver.list_columns(&table.name).await else {
                continue;
            };
            for column in columns
                .into_iter()
                .filter(|column| column.name.to_lowercase().contains(&query.to_lowercase()))
            {
                hits.push(ScopeSearchHit {
                    database: None,
                    schema: None,
                    name: column.name.clone(),
                    kind: "column".to_string(),
                    column: Some(column.name),
                    owner: Some(table.name.clone()),
                });
            }
        }
    }

    hits.truncate(LIMIT);
    Ok(hits)
}
