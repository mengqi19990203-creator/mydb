// Portions derived from DBX (Apache-2.0); modified for mydb.
// Reference: crates/dbx-sql-data/src/database_search_sql.rs
// (`is_text_search_column`, `is_numeric_search_column`,
// `build_table_search_conditions`, `build_search_result_where`, `clamp_limit`,
// `like_pattern`) and crates/dbx-sql-data/src/database_structure_search_sql.rs
// (`mysql_family_structure_search_sql`, `postgres_family_structure_search_sql`,
// `table_comment_search_limit`). Only the SQLite / MySQL / PostgreSQL branches
// are kept.

use crate::conditional_update::{qualified_table, quote_identifier, sql_literal};
use crate::models::ColumnInfo;
use serde_json::Value;

pub const DEFAULT_PER_TABLE_LIMIT: usize = 20;
pub const MAX_PER_TABLE_LIMIT: usize = 100;
pub const DEFAULT_STRUCTURE_LIMIT: usize = 200;
pub const MAX_STRUCTURE_LIMIT: usize = 5000;
pub const MAX_SEARCH_TABLES: usize = 500;
pub const MAX_SEARCH_ROWS: usize = 2000;
pub const PREVIEW_COLUMN_LIMIT: usize = 6;

const TEXT_TYPES: &[&str] = &[
    "char",
    "text",
    "clob",
    "varchar",
    "nvarchar",
    "nchar",
    "uuid",
    "uniqueidentifier",
    "enum",
];
const NUMBER_TYPES: &[&str] = &[
    "int", "serial", "number", "numeric", "decimal", "float", "double", "real", "money",
];
const SKIPPED_TYPES: &[&str] = &["blob", "binary", "bytea", "image", "geometry", "geography"];

pub struct TableSearchSql {
    pub sql: String,
    pub result_columns: Vec<String>,
}

pub struct StructureSearchQueries {
    pub columns: String,
    pub table_comments: String,
    pub column_limit: usize,
    pub table_limit: usize,
}

pub fn is_skipped_search_column(data_type: &str) -> bool {
    let data_type = data_type.to_ascii_lowercase();
    SKIPPED_TYPES
        .iter()
        .any(|skipped| data_type.contains(skipped))
}

pub fn is_text_search_column(data_type: &str) -> bool {
    if is_skipped_search_column(data_type) {
        return false;
    }
    let data_type = data_type.to_ascii_lowercase();
    TEXT_TYPES
        .iter()
        .any(|text_type| data_type.contains(text_type))
}

pub fn is_numeric_search_column(data_type: &str) -> bool {
    if is_skipped_search_column(data_type) {
        return false;
    }
    let data_type = data_type.to_ascii_lowercase();
    NUMBER_TYPES
        .iter()
        .any(|number_type| data_type.contains(number_type))
}

pub fn clamp_per_table_limit(limit: Option<usize>) -> usize {
    limit.unwrap_or(DEFAULT_PER_TABLE_LIMIT).clamp(1, MAX_PER_TABLE_LIMIT)
}

pub fn clamp_structure_limit(limit: Option<usize>) -> usize {
    limit
        .unwrap_or(DEFAULT_STRUCTURE_LIMIT)
        .clamp(1, MAX_STRUCTURE_LIMIT)
}

pub fn table_comment_search_limit(limit: usize) -> usize {
    (limit / 4).max(1)
}

pub fn like_pattern(term: &str) -> String {
    let term = term.trim().to_lowercase();
    let mut pattern = String::from("%");
    for ch in term.chars() {
        if matches!(ch, '~' | '%' | '_') {
            pattern.push('~');
        }
        pattern.push(ch);
    }
    pattern.push('%');
    pattern
}

pub fn parse_numeric_term(term: &str) -> Option<String> {
    let trimmed = term.trim();
    if trimmed.is_empty() {
        return None;
    }
    let bytes = trimmed.as_bytes();
    let start = usize::from(matches!(bytes.first(), Some(b'+') | Some(b'-')));
    let number = &trimmed[start..];
    if number.is_empty() {
        return None;
    }
    let mut dot_count = 0;
    let mut digit_count = 0;
    for ch in number.chars() {
        if ch == '.' {
            dot_count += 1;
            if dot_count > 1 {
                return None;
            }
        } else if ch.is_ascii_digit() {
            digit_count += 1;
        } else {
            return None;
        }
    }
    if digit_count == 0 {
        None
    } else {
        Some(trimmed.to_string())
    }
}

fn text_cast_expression(driver: &str, identifier: &str) -> String {
    if driver == "mysql" {
        format!("LOWER(CAST({identifier} AS CHAR))")
    } else {
        format!("LOWER(CAST({identifier} AS TEXT))")
    }
}

/// Text columns use a case-insensitive LIKE; numeric columns get an exact
/// match when the term is a valid number. Binary columns are skipped.
pub fn build_table_search_conditions(
    driver: &str,
    columns: &[ColumnInfo],
    term: &str,
) -> Option<(String, Vec<String>)> {
    let term = term.trim();
    if term.is_empty() {
        return None;
    }
    let pattern_literal = sql_literal(driver, &Value::String(like_pattern(term))).ok()?;
    let numeric_term = parse_numeric_term(term);
    let mut conditions = Vec::new();
    let mut searchable_columns = Vec::new();

    for column in columns {
        if !is_text_search_column(&column.data_type) {
            continue;
        }
        let identifier = quote_identifier(driver, &column.name);
        conditions.push(format!(
            "{} LIKE {} ESCAPE '~'",
            text_cast_expression(driver, &identifier),
            pattern_literal
        ));
        searchable_columns.push(column.name.clone());
    }
    if let Some(numeric_term) = numeric_term {
        for column in columns {
            if !is_numeric_search_column(&column.data_type) {
                continue;
            }
            conditions.push(format!(
                "{} = {numeric_term}",
                quote_identifier(driver, &column.name)
            ));
            searchable_columns.push(column.name.clone());
        }
    }

    if conditions.is_empty() {
        None
    } else {
        Some((conditions.join(" OR "), searchable_columns))
    }
}

/// Builds the per-table data search query. Returns `None` when the table has no
/// searchable text or numeric column.
pub fn build_table_search_sql(
    driver: &str,
    table: &str,
    database: Option<&str>,
    schema: Option<&str>,
    columns: &[ColumnInfo],
    term: &str,
    limit: usize,
) -> Option<TableSearchSql> {
    let (where_clause, _) = build_table_search_conditions(driver, columns, term)?;
    let table = qualified_table(driver, table, database, schema).ok()?;
    let result_columns: Vec<String> = columns
        .iter()
        .filter(|column| !is_skipped_search_column(&column.data_type))
        .map(|column| column.name.clone())
        .collect();
    if result_columns.is_empty() {
        return None;
    }
    let select_list = result_columns
        .iter()
        .map(|name| quote_identifier(driver, name))
        .collect::<Vec<_>>()
        .join(", ");
    let limit = clamp_per_table_limit(Some(limit));
    Some(TableSearchSql {
        sql: format!(
            "SELECT {select_list} FROM {table} WHERE ({where_clause}) LIMIT {}",
            limit + 1
        ),
        result_columns,
    })
}

/// Reconstructs a WHERE clause for one result row. Primary keys win; when the
/// table has no primary key the matched columns are used instead. At most three
/// conditions are emitted.
pub fn build_search_result_where(
    driver: &str,
    columns: &[ColumnInfo],
    result_columns: &[String],
    row: &[Value],
    matched_columns: &[String],
) -> String {
    let mut value_by_column = std::collections::HashMap::new();
    for (index, name) in result_columns.iter().enumerate() {
        if let Some(value) = row.get(index) {
            value_by_column.insert(name.to_ascii_lowercase(), value);
        }
    }

    let primary_columns: Vec<&ColumnInfo> = columns
        .iter()
        .filter(|column| {
            column.primary_key
                && value_by_column.contains_key(&column.name.to_ascii_lowercase())
        })
        .collect();
    let fallback_columns: Vec<&ColumnInfo> = columns
        .iter()
        .filter(|column| {
            matched_columns
                .iter()
                .any(|name| name.eq_ignore_ascii_case(&column.name))
                && value_by_column.contains_key(&column.name.to_ascii_lowercase())
        })
        .collect();
    let selected_columns = if primary_columns.is_empty() {
        fallback_columns
    } else {
        primary_columns
    };

    selected_columns
        .iter()
        .take(3)
        .map(|column| {
            let identifier = quote_identifier(driver, &column.name);
            let value = value_by_column
                .get(&column.name.to_ascii_lowercase())
                .copied()
                .unwrap_or(&Value::Null);
            if value.is_null() {
                format!("{identifier} IS NULL")
            } else {
                format!(
                    "{identifier} = {}",
                    result_value_literal(driver, column, value)
                )
            }
        })
        .collect::<Vec<_>>()
        .join(" AND ")
}

fn result_value_literal(driver: &str, column: &ColumnInfo, value: &Value) -> String {
    if is_numeric_search_column(&column.data_type) {
        if let Value::String(text) = value {
            if parse_numeric_term(text).is_some() {
                return text.trim().to_string();
            }
        }
    }
    sql_literal(driver, value).unwrap_or_else(|_| "NULL".to_string())
}

/// Column names that hit the term in one row, used both for highlighting and as
/// the fallback filter when the table has no primary key.
pub fn matched_columns(
    columns: &[ColumnInfo],
    result_columns: &[String],
    row: &[Value],
    term: &str,
) -> Vec<String> {
    let needle = term.trim().to_lowercase();
    if needle.is_empty() {
        return Vec::new();
    }
    let numeric_term = parse_numeric_term(term);
    let mut matched = Vec::new();
    for (index, name) in result_columns.iter().enumerate() {
        let Some(column) = columns
            .iter()
            .find(|column| column.name.eq_ignore_ascii_case(name))
        else {
            continue;
        };
        let Some(value) = row.get(index) else {
            continue;
        };
        let hit = if is_text_search_column(&column.data_type) {
            value_as_text(value).to_lowercase().contains(&needle)
        } else if is_numeric_search_column(&column.data_type) {
            numeric_term
                .as_deref()
                .is_some_and(|term| numeric_value_matches(value, term))
        } else {
            false
        };
        if hit {
            matched.push(column.name.clone());
        }
    }
    matched
}

fn numeric_value_matches(value: &Value, term: &str) -> bool {
    let term = match term.parse::<f64>() {
        Ok(term) => term,
        Err(_) => return false,
    };
    match value {
        Value::Number(number) => number.as_f64().is_some_and(|value| value == term),
        Value::String(text) => text
            .trim()
            .parse::<f64>()
            .is_ok_and(|value| value == term),
        _ => false,
    }
}

fn value_as_text(value: &Value) -> String {
    match value {
        Value::Null => String::new(),
        Value::String(text) => text.clone(),
        Value::Bool(flag) => flag.to_string(),
        Value::Number(number) => number.to_string(),
        other => other.to_string(),
    }
}

/// Preview projection: the first six result columns plus any matched column so
/// the UI can highlight the hit cell without returning every column.
pub fn preview_projection(result_columns: &[String], matched_columns: &[String]) -> Vec<usize> {
    let mut indices = Vec::new();
    for index in 0..result_columns.len().min(PREVIEW_COLUMN_LIMIT) {
        indices.push(index);
    }
    for matched in matched_columns {
        if let Some(index) = result_columns
            .iter()
            .position(|name| name.eq_ignore_ascii_case(matched))
        {
            if !indices.contains(&index) {
                indices.push(index);
            }
        }
    }
    indices
}

/// MySQL / PostgreSQL structure search SQL. Returns `None` for SQLite (which
/// uses the driver's metadata APIs) and unsupported drivers.
pub fn structure_search_queries(
    driver: &str,
    database: Option<&str>,
    schema: Option<&str>,
    term: &str,
    limit: Option<usize>,
) -> Option<StructureSearchQueries> {
    let term = term.trim();
    if term.is_empty() {
        return None;
    }
    let limit = clamp_structure_limit(limit);
    let table_limit = table_comment_search_limit(limit);
    let column_limit = limit;
    let pattern = like_pattern(term);

    match driver {
        "mysql" => {
            let database = database.map(str::trim).filter(|value| !value.is_empty())?;
            Some(mysql_structure_queries(
                database,
                &pattern,
                column_limit,
                table_limit,
            ))
        }
        "postgres" => Some(postgres_structure_queries(
            schema,
            &pattern,
            column_limit,
            table_limit,
        )),
        _ => None,
    }
}

fn mysql_structure_queries(
    database: &str,
    pattern: &str,
    column_limit: usize,
    table_limit: usize,
) -> StructureSearchQueries {
    let database_literal = sql_literal("mysql", &Value::String(database.to_string()))
        .unwrap_or_else(|_| "''".to_string());
    let pattern_literal = sql_literal("mysql", &Value::String(pattern.to_string()))
        .unwrap_or_else(|_| "''".to_string());
    let system_schemas = "NOT IN ('information_schema', 'mysql', 'performance_schema', 'sys')";

    let columns = format!(
        "SELECT c.TABLE_NAME, \
         CASE WHEN t.TABLE_TYPE IN ('VIEW', 'SYSTEM VIEW') THEN 'VIEW' \
         WHEN t.TABLE_TYPE IN ('MATERIALIZED VIEW', 'MATERIALIZED_VIEW') THEN 'MATERIALIZED_VIEW' \
         ELSE 'TABLE' END, \
         c.COLUMN_NAME, c.COLUMN_COMMENT \
         FROM information_schema.COLUMNS AS c \
         LEFT JOIN information_schema.TABLES AS t \
         ON t.TABLE_SCHEMA = c.TABLE_SCHEMA AND t.TABLE_NAME = c.TABLE_NAME \
         WHERE c.TABLE_SCHEMA = {database_literal} \
         AND c.TABLE_SCHEMA {system_schemas} \
         AND (LOWER(c.COLUMN_NAME) LIKE {pattern_literal} ESCAPE '~' \
         OR LOWER(COALESCE(c.COLUMN_COMMENT, '')) LIKE {pattern_literal} ESCAPE '~') \
         ORDER BY c.TABLE_NAME, c.ORDINAL_POSITION LIMIT {column_limit}"
    );
    let table_comments = format!(
        "SELECT t.TABLE_NAME, \
         CASE WHEN t.TABLE_TYPE IN ('VIEW', 'SYSTEM VIEW') THEN 'VIEW' \
         WHEN t.TABLE_TYPE IN ('MATERIALIZED VIEW', 'MATERIALIZED_VIEW') THEN 'MATERIALIZED_VIEW' \
         ELSE 'TABLE' END, \
         COALESCE(t.TABLE_COMMENT, '') \
         FROM information_schema.TABLES AS t \
         WHERE t.TABLE_SCHEMA = {database_literal} \
         AND t.TABLE_SCHEMA {system_schemas} \
         AND (LOWER(t.TABLE_NAME) LIKE {pattern_literal} ESCAPE '~' \
         OR LOWER(COALESCE(t.TABLE_COMMENT, '')) LIKE {pattern_literal} ESCAPE '~') \
         ORDER BY t.TABLE_NAME LIMIT {table_limit}"
    );

    StructureSearchQueries {
        columns,
        table_comments,
        column_limit,
        table_limit,
    }
}

fn postgres_structure_queries(
    schema: Option<&str>,
    pattern: &str,
    column_limit: usize,
    table_limit: usize,
) -> StructureSearchQueries {
    let schema_filter = match schema.map(str::trim).filter(|value| !value.is_empty()) {
        Some(schema) => format!(
            "n.nspname = {}",
            sql_literal("postgres", &Value::String(schema.to_string()))
                .unwrap_or_else(|_| "current_schema()".to_string())
        ),
        None => "n.nspname = current_schema()".to_string(),
    };
    let pattern_literal = sql_literal("postgres", &Value::String(pattern.to_string()))
        .unwrap_or_else(|_| "''".to_string());

    let columns = format!(
        "SELECT c.relname, \
         CASE c.relkind WHEN 'v' THEN 'VIEW' WHEN 'm' THEN 'MATERIALIZED_VIEW' ELSE 'TABLE' END, \
         a.attname, COALESCE(d.description, '') \
         FROM pg_catalog.pg_attribute AS a \
         JOIN pg_catalog.pg_class AS c ON c.oid = a.attrelid \
         JOIN pg_catalog.pg_namespace AS n ON n.oid = c.relnamespace \
         LEFT JOIN pg_catalog.pg_description AS d \
         ON d.objoid = c.oid AND d.classoid = 'pg_class'::regclass AND d.objsubid = a.attnum \
         WHERE a.attnum > 0 AND NOT a.attisdropped \
         AND c.relkind IN ('r', 'v', 'm', 'f', 'p') \
         AND {schema_filter} \
         AND (LOWER(a.attname::text) LIKE {pattern_literal} ESCAPE '~' \
         OR LOWER(COALESCE(d.description, '')) LIKE {pattern_literal} ESCAPE '~') \
         ORDER BY c.relname, a.attnum LIMIT {column_limit}"
    );
    let table_comments = format!(
        "SELECT c.relname, \
         CASE c.relkind WHEN 'v' THEN 'VIEW' WHEN 'm' THEN 'MATERIALIZED_VIEW' ELSE 'TABLE' END, \
         COALESCE(d.description, '') \
         FROM pg_catalog.pg_class AS c \
         JOIN pg_catalog.pg_namespace AS n ON n.oid = c.relnamespace \
         LEFT JOIN pg_catalog.pg_description AS d \
         ON d.objoid = c.oid AND d.classoid = 'pg_class'::regclass AND d.objsubid = 0 \
         WHERE c.relkind IN ('r', 'v', 'm', 'f', 'p') \
         AND {schema_filter} \
         AND (LOWER(c.relname::text) LIKE {pattern_literal} ESCAPE '~' \
         OR LOWER(COALESCE(d.description, '')) LIKE {pattern_literal} ESCAPE '~') \
         ORDER BY c.relname LIMIT {table_limit}"
    );

    StructureSearchQueries {
        columns,
        table_comments,
        column_limit,
        table_limit,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn column(name: &str, data_type: &str, primary_key: bool) -> ColumnInfo {
        ColumnInfo {
            name: name.to_string(),
            data_type: data_type.to_string(),
            nullable: true,
            primary_key,
            auto_increment: false,
            default_value: None,
            comment: None,
        }
    }

    fn names(values: &[&str]) -> Vec<String> {
        values.iter().map(|value| value.to_string()).collect()
    }

    #[test]
    fn classifies_searchable_columns() {
        assert!(is_text_search_column("varchar(255)"));
        assert!(is_text_search_column("character varying"));
        assert!(is_text_search_column("nvarchar(max)"));
        assert!(is_text_search_column("uuid"));
        assert!(!is_text_search_column("bigint"));
        assert!(!is_text_search_column("bytea"));
        assert!(!is_text_search_column("longblob"));
        assert!(!is_text_search_column("varbinary(255)"));

        assert!(is_numeric_search_column("bigint"));
        assert!(is_numeric_search_column("numeric(10,2)"));
        assert!(is_numeric_search_column("double precision"));
        assert!(!is_numeric_search_column("varchar"));
        assert!(!is_numeric_search_column("geometry"));
    }

    #[test]
    fn escapes_like_wildcards_and_trims() {
        assert_eq!(like_pattern(" 50%_off~ "), "%50~%~_off~~%");
        assert_eq!(like_pattern("Alice"), "%alice%");
    }

    #[test]
    fn validates_numeric_terms() {
        assert_eq!(parse_numeric_term(" +12 "), Some("+12".to_string()));
        assert_eq!(parse_numeric_term("-3.5"), Some("-3.5".to_string()));
        assert_eq!(parse_numeric_term("."), None);
        assert_eq!(parse_numeric_term("1.2.3"), None);
        assert_eq!(parse_numeric_term("12a"), None);
        assert_eq!(parse_numeric_term(""), None);
    }

    #[test]
    fn builds_text_and_numeric_search_conditions() {
        let columns = vec![
            column("id", "bigint", true),
            column("name", "varchar(80)", false),
            column("avatar", "blob", false),
        ];
        let (where_clause, searchable) =
            build_table_search_conditions("postgres", &columns, " 42 ").expect("conditions");

        assert!(
            where_clause.contains(r#"LOWER(CAST("name" AS TEXT)) LIKE E'%42%' ESCAPE '~'"#)
        );
        assert!(where_clause.contains(r#""id" = 42"#));
        assert!(where_clause.contains(" OR "));
        assert_eq!(searchable, names(&["name", "id"]));

        let mysql = build_table_search_conditions("mysql", &columns, "ann").unwrap();
        assert!(mysql.0.contains("CAST(`name` AS CHAR)"));
        assert!(mysql.0.contains("LIKE '%ann%' ESCAPE '~'"));
        assert!(!mysql.0.contains("`id` ="));

        let binary_only = vec![column("payload", "blob", false)];
        assert!(build_table_search_conditions("sqlite", &binary_only, "x").is_none());
        assert!(build_table_search_conditions("sqlite", &columns, "  ").is_none());
    }

    #[test]
    fn builds_limited_select_without_binary_columns() {
        let columns = vec![
            column("id", "integer", true),
            column("name", "text", false),
            column("avatar", "bytea", false),
        ];
        let query = build_table_search_sql(
            "postgres",
            "users",
            Some("shop"),
            Some("public"),
            &columns,
            "alice",
            20,
        )
        .expect("query");

        assert!(query
            .sql
            .starts_with(r#"SELECT "id", "name" FROM "public"."users" WHERE ("#));
        assert!(query.sql.contains("LIMIT 21"));
        assert!(!query.sql.contains("\"avatar\""));
        assert_eq!(query.result_columns, names(&["id", "name"]));
    }

    #[test]
    fn result_where_prefers_primary_keys_and_limits_three() {
        let columns = vec![
            column("id", "bigint", true),
            column("tenant", "bigint", true),
            column("region", "text", true),
            column("slot", "integer", true),
            column("name", "varchar", false),
            column("city", "varchar", false),
        ];
        let result_columns = names(&["id", "tenant", "region", "slot", "name", "city"]);
        let row = vec![
            Value::from(7),
            Value::from(2),
            Value::from("eu"),
            Value::from(9),
            Value::from("Alice"),
            Value::from("SH"),
        ];
        let filter = build_search_result_where(
            "postgres",
            &columns,
            &result_columns,
            &row,
            &names(&["name"]),
        );
        assert_eq!(
            filter,
            r#""id" = 7 AND "tenant" = 2 AND "region" = E'eu'"#
        );

        let no_pk = vec![
            column("name", "varchar", false),
            column("city", "varchar", false),
        ];
        let filter = build_search_result_where(
            "postgres",
            &no_pk,
            &result_columns[4..],
            &row[4..],
            &names(&["name", "city"]),
        );
        assert_eq!(filter, r#""name" = E'Alice' AND "city" = E'SH'"#);

        let null_row = vec![Value::Null];
        let filter = build_search_result_where(
            "postgres",
            &[column("id", "bigint", true)],
            &names(&["id"]),
            &null_row,
            &[],
        );
        assert_eq!(filter, r##""id" IS NULL"##);
    }

    #[test]
    fn result_where_leaves_numeric_strings_unquoted() {
        let columns = vec![column("id", "bigint", true)];
        let row = vec![Value::String("42".to_string())];
        let filter = build_search_result_where(
            "mysql",
            &columns,
            &names(&["id"]),
            &row,
            &names(&["id"]),
        );
        assert_eq!(filter, "`id` = 42");
    }

    #[test]
    fn finds_matched_columns_and_preview_projection() {
        let columns = vec![
            column("id", "bigint", true),
            column("name", "varchar", false),
            column("note", "text", false),
        ];
        let result_columns = names(&["id", "name", "note"]);
        let row = vec![
            Value::from(1),
            Value::from("Alice"),
            Value::from("VIP Alice"),
        ];
        let matched = matched_columns(&columns, &result_columns, &row, "alice");
        assert_eq!(matched, names(&["name", "note"]));

        let narrow = names(&["a", "b", "c", "d", "e", "f", "g"]);
        assert_eq!(
            preview_projection(&narrow, &names(&["g", "c"])),
            vec![0, 1, 2, 3, 4, 5, 6]
        );
        assert_eq!(
            preview_projection(&names(&["a", "b", "c", "d", "e", "f", "g"]), &names(&["z"])),
            vec![0, 1, 2, 3, 4, 5]
        );

        let matched = matched_columns(
            &[column("amount", "numeric", false)],
            &names(&["amount"]),
            &[Value::String("42.0".to_string())],
            "42",
        );
        assert_eq!(matched, names(&["amount"]));
    }

    #[test]
    fn clamps_search_limits() {
        assert_eq!(clamp_per_table_limit(None), 20);
        assert_eq!(clamp_per_table_limit(Some(0)), 1);
        assert_eq!(clamp_per_table_limit(Some(500)), 100);
        assert_eq!(clamp_structure_limit(None), 200);
        assert_eq!(clamp_structure_limit(Some(0)), 1);
        assert_eq!(clamp_structure_limit(Some(99_999)), 5000);
        assert_eq!(table_comment_search_limit(200), 50);
        assert_eq!(table_comment_search_limit(1), 1);
    }

    #[test]
    fn builds_mysql_structure_search_sql() {
        let queries =
            structure_search_queries("mysql", Some("shop"), None, " phone ", Some(200)).unwrap();

        assert!(queries.columns.contains("information_schema.COLUMNS"));
        assert!(queries.columns.contains("LOWER(c.COLUMN_NAME) LIKE"));
        assert!(queries.columns.contains("COALESCE(c.COLUMN_COMMENT"));
        assert!(queries.columns.contains("c.TABLE_SCHEMA = 'shop'"));
        assert!(queries
            .columns
            .contains("c.TABLE_SCHEMA NOT IN ('information_schema', 'mysql', 'performance_schema', 'sys')"));
        assert!(queries.columns.contains("LIMIT 200"));

        assert!(queries.table_comments.contains("LOWER(t.TABLE_NAME) LIKE"));
        assert!(queries
            .table_comments
            .contains("LOWER(COALESCE(t.TABLE_COMMENT, ''))"));
        assert!(queries.table_comments.contains("LIMIT 50"));
        assert_eq!(queries.column_limit, 200);
        assert_eq!(queries.table_limit, 50);
    }

    #[test]
    fn builds_postgres_structure_search_sql() {
        let queries =
            structure_search_queries("postgres", Some("shop"), Some("public"), "mail", Some(100))
                .unwrap();

        assert!(queries.columns.contains("pg_catalog.pg_attribute"));
        assert!(queries.columns.contains("n.nspname = E'public'"));
        assert!(queries.columns.contains("LOWER(a.attname::text) LIKE E'%mail%'"));
        assert!(queries.columns.contains("pg_description"));
        assert!(queries.columns.contains("LIMIT 100"));
        assert!(queries.table_comments.contains("LOWER(c.relname::text) LIKE"));
        assert!(queries.table_comments.contains("LIMIT 25"));

        let fallback =
            structure_search_queries("postgres", None, None, "mail", None).unwrap();
        assert!(fallback.columns.contains("n.nspname = current_schema()"));
    }

    #[test]
    fn rejects_unsupported_structure_search_inputs() {
        assert!(structure_search_queries("sqlite", None, None, "x", None).is_none());
        assert!(structure_search_queries("mysql", None, None, "x", None).is_none());
        assert!(structure_search_queries("mysql", Some("db"), None, "  ", None).is_none());
        assert!(structure_search_queries("redis", None, None, "x", None).is_none());
    }
}
