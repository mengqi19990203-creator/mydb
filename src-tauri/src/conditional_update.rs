// Portions derived from DBX (Apache-2.0); modified for mydb.
// Reference: https://github.com/t8y2/dbx — crates/dbx-sql-data/src/data_grid_sql.rs
// (`build_data_grid_conditional_update_sql`, `build_data_grid_count_sql`).
// The MySQL-only logic was reimplemented for MySQL / PostgreSQL / SQLite.

use crate::models::ColumnInfo;
use serde_json::Value;

/// Quotes one identifier for the target driver.
pub fn quote_identifier(driver: &str, name: &str) -> String {
    if driver == "mysql" {
        format!("`{}`", name.replace('`', "``"))
    } else {
        format!("\"{}\"", name.replace('"', "\"\""))
    }
}

/// Fully qualified table reference. MySQL uses the database, PostgreSQL the
/// schema, SQLite stays unqualified.
pub fn qualified_table(
    driver: &str,
    table: &str,
    database: Option<&str>,
    schema: Option<&str>,
) -> Result<String, String> {
    let table = table.trim();
    if table.is_empty() {
        return Err("表名不能为空".to_string());
    }
    let quote = |name: &str| quote_identifier(driver, name);
    Ok(match driver {
        "mysql" => match database.map(str::trim).filter(|value| !value.is_empty()) {
            Some(database) => format!("{}.{}", quote(database), quote(table)),
            None => quote(table),
        },
        "postgres" => match schema.map(str::trim).filter(|value| !value.is_empty()) {
            Some(schema) => format!("{}.{}", quote(schema), quote(table)),
            None => quote(table),
        },
        _ => quote(table),
    })
}

/// Rejects empty predicates, stacked statements, and comments that could hide
/// the rest of the generated statement. A single trailing `;` is tolerated and
/// removed.
pub fn validate_where(driver: &str, where_clause: &str) -> Result<String, String> {
    let mut text = where_clause.trim();
    if let Some(stripped) = text.strip_suffix(';') {
        text = stripped.trim_end();
    }
    if text.is_empty() {
        return Err("WHERE 条件不能为空".to_string());
    }
    let bytes = text.as_bytes();
    let mut index = 0;
    while index < bytes.len() {
        match bytes[index] {
            b'\'' => {
                // PostgreSQL only enables backslash escapes inside E'...'.
                let escapes = driver == "mysql"
                    || (driver == "postgres" && crate::db::is_e_string(text, index));
                index = skip_quoted(bytes, index, b'\'', escapes)?;
            }
            b'"' => index = skip_quoted(bytes, index, b'"', driver == "mysql")?,
            b'`' => index = skip_quoted(bytes, index, b'`', false)?,
            b'-' if bytes.get(index + 1) == Some(&b'-') => {
                return Err("WHERE 条件不能包含 -- 注释".to_string());
            }
            b'/' if bytes.get(index + 1) == Some(&b'*') => {
                return Err("WHERE 条件不能包含 /* */ 注释".to_string());
            }
            b';' => return Err("WHERE 条件不能包含分号".to_string()),
            _ => index += 1,
        }
    }
    Ok(text.to_string())
}

fn skip_quoted(
    bytes: &[u8],
    start: usize,
    quote: u8,
    backslash_escapes: bool,
) -> Result<usize, String> {
    let mut index = start + 1;
    while index < bytes.len() {
        if backslash_escapes && bytes[index] == b'\\' {
            index += 2;
            continue;
        }
        if bytes[index] == quote {
            if bytes.get(index + 1) == Some(&quote) {
                index += 2;
                continue;
            }
            return Ok(index + 1);
        }
        index += 1;
    }
    Err("WHERE 条件中的引号未闭合".to_string())
}

/// SQL literal for a JSON value. SQLite writes booleans as 1 / 0; MySQL and
/// PostgreSQL use TRUE / FALSE.
pub fn sql_literal(driver: &str, value: &Value) -> Result<String, String> {
    Ok(match value {
        Value::Null => "NULL".to_string(),
        Value::Bool(flag) => {
            if driver == "sqlite" {
                if *flag { "1" } else { "0" }.to_string()
            } else if *flag {
                "TRUE".to_string()
            } else {
                "FALSE".to_string()
            }
        }
        Value::Number(number) => number.to_string(),
        Value::String(text) => string_literal(text, driver),
        Value::Array(_) | Value::Object(_) => {
            return Err("条件批量更新只支持标量值".to_string());
        }
    })
}

fn string_literal(text: &str, driver: &str) -> String {
    if driver == "postgres" {
        // E-string: unlike a plain literal it is not affected by
        // `standard_conforming_strings = off`, where `\'` would escape the
        // closing quote.
        return crate::db::postgres_string_literal(&text.replace('\0', ""));
    }
    let text = if driver == "mysql" {
        text.replace('\\', "\\\\").replace('\0', "\\0")
    } else {
        text.replace('\0', "")
    };
    format!("'{}'", text.replace('\'', "''"))
}

/// SET targets must exist, must not be primary keys / identity columns, and
/// must not be binary.
pub fn ensure_update_column<'a>(
    columns: &'a [ColumnInfo],
    column: &str,
) -> Result<&'a ColumnInfo, String> {
    let found = columns
        .iter()
        .find(|item| item.name == column)
        .ok_or_else(|| format!("字段不存在: {column}"))?;
    if found.primary_key {
        return Err("主键字段不能作为条件批量更新的目标".to_string());
    }
    if found.auto_increment {
        return Err("自增字段不能作为条件批量更新的目标".to_string());
    }
    if is_binary_type(&found.data_type) {
        return Err("二进制字段不能作为条件批量更新的目标".to_string());
    }
    Ok(found)
}

fn is_binary_type(data_type: &str) -> bool {
    data_type
        .to_uppercase()
        .split(|character: char| !character.is_ascii_alphanumeric())
        .any(|word| {
            matches!(
                word,
                "BLOB" | "BINARY" | "VARBINARY" | "BYTEA" | "BIT" | "IMAGE" | "RAW"
            ) || word.ends_with("BLOB")
        })
}

pub fn build_count_sql(table: &str, where_clause: &str) -> String {
    format!("SELECT COUNT(*) AS cnt FROM {table} WHERE ({where_clause})")
}

pub fn build_update_sql(
    driver: &str,
    table: &str,
    column: &str,
    literal: &str,
    where_clause: &str,
) -> String {
    format!(
        "UPDATE {table} SET {} = {literal} WHERE ({where_clause})",
        quote_identifier(driver, column)
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn column(name: &str, data_type: &str, primary_key: bool, auto_increment: bool) -> ColumnInfo {
        ColumnInfo {
            name: name.to_string(),
            data_type: data_type.to_string(),
            nullable: true,
            primary_key,
            auto_increment,
            default_value: None,
            comment: None,
        }
    }

    #[test]
    fn quotes_identifiers_per_driver() {
        assert_eq!(quote_identifier("mysql", "a`b"), "`a``b`");
        assert_eq!(quote_identifier("postgres", "a\"b"), "\"a\"\"b\"");
        assert_eq!(quote_identifier("sqlite", "a\"b"), "\"a\"\"b\"");
    }

    #[test]
    fn qualifies_tables_per_driver() {
        assert_eq!(
            qualified_table("mysql", "orders", Some("shop"), None).expect("mysql"),
            "`shop`.`orders`"
        );
        assert_eq!(
            qualified_table("postgres", "orders", Some("shop"), Some("public")).expect("postgres"),
            "\"public\".\"orders\""
        );
        assert_eq!(
            qualified_table("sqlite", "orders", Some("main"), Some("public")).expect("sqlite"),
            "\"orders\""
        );
        assert!(qualified_table("sqlite", " ", None, None).is_err());
    }

    #[test]
    fn validates_where_guards() {
        assert_eq!(
            validate_where("sqlite", " status = 'paid' ").expect("trim"),
            "status = 'paid'"
        );
        assert_eq!(
            validate_where("sqlite", "status = 'paid';").expect("trailing semicolon"),
            "status = 'paid'"
        );
        assert_eq!(
            validate_where("sqlite", "name = 'a;b'").expect("semicolon in string"),
            "name = 'a;b'"
        );
        assert!(validate_where("sqlite", "   ").is_err());
        assert!(validate_where("sqlite", "1=1; DROP TABLE users").is_err());
        assert!(validate_where("sqlite", "1=1 -- comment").is_err());
        assert!(validate_where("sqlite", "1=1 /* comment */").is_err());
        assert!(validate_where("sqlite", "name = 'unclosed").is_err());
    }

    #[test]
    fn accepts_mysql_backslash_escaped_quotes() {
        assert_eq!(
            validate_where("mysql", "name = 'O\\'Reilly'").expect("mysql escape"),
            "name = 'O\\'Reilly'"
        );
        assert!(validate_where("postgres", "name = 'O\\'Reilly'").is_err());
    }

    #[test]
    fn accepts_dialect_specific_escapes() {
        assert_eq!(
            validate_where("postgres", "name = E'O\\'Reilly'").expect("pg e-string"),
            "name = E'O\\'Reilly'"
        );
        assert_eq!(
            validate_where("mysql", "name = \"O\\\"Reilly\"").expect("mysql double quote"),
            "name = \"O\\\"Reilly\""
        );
        // SQLite has no backslash escapes in double-quoted identifiers.
        assert!(validate_where("sqlite", "name = \"O\\\"Reilly\"").is_err());
    }

    #[test]
    fn formats_literals_per_driver() {
        assert_eq!(sql_literal("sqlite", &Value::Null).expect("null"), "NULL");
        assert_eq!(
            sql_literal("mysql", &Value::Bool(true)).expect("mysql bool"),
            "TRUE"
        );
        assert_eq!(
            sql_literal("postgres", &Value::Bool(false)).expect("pg bool"),
            "FALSE"
        );
        assert_eq!(
            sql_literal("sqlite", &Value::Bool(true)).expect("sqlite bool"),
            "1"
        );
        assert_eq!(sql_literal("sqlite", &Value::from(42)).expect("number"), "42");
        assert_eq!(
            sql_literal("postgres", &Value::String("O'Reilly".into())).expect("escape"),
            "E'O''Reilly'"
        );
        // A trailing backslash must not escape the closing quote on servers
        // running with `standard_conforming_strings = off`.
        assert_eq!(
            sql_literal("postgres", &Value::String("a\\'; DROP TABLE t; --".into()))
                .expect("pg escape"),
            "E'a\\\\''; DROP TABLE t; --'"
        );
        assert_eq!(
            sql_literal("mysql", &Value::String("a\\b".into())).expect("mysql escape"),
            "'a\\\\b'"
        );
        assert!(sql_literal("sqlite", &Value::Array(Vec::new())).is_err());
    }

    #[test]
    fn rejects_uneditable_targets() {
        let columns = vec![
            column("id", "INTEGER", true, true),
            column("serial", "INTEGER", false, true),
            column("avatar", "BLOB", false, false),
            column("status", "TEXT", false, false),
        ];
        assert!(ensure_update_column(&columns, "missing").is_err());
        assert!(ensure_update_column(&columns, "id").is_err());
        assert!(ensure_update_column(&columns, "serial").is_err());
        assert!(ensure_update_column(&columns, "avatar").is_err());
        assert_eq!(
            ensure_update_column(&columns, "status").expect("status").name,
            "status"
        );
    }

    #[test]
    fn builds_count_and_update_sql() {
        let table = qualified_table("mysql", "orders", Some("shop"), None).expect("table");
        assert_eq!(
            build_count_sql(&table, "status = 'paid'"),
            "SELECT COUNT(*) AS cnt FROM `shop`.`orders` WHERE (status = 'paid')"
        );
        assert_eq!(
            build_update_sql("mysql", &table, "status", "'closed'", "status = 'paid'"),
            "UPDATE `shop`.`orders` SET `status` = 'closed' WHERE (status = 'paid')"
        );
    }
}
