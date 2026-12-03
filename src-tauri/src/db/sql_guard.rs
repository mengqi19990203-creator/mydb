/// Conservative read-only SQL classifier.
///
/// `is_read_query` already returns true for `DELETE ... RETURNING` because of
/// its `contains(" returning ")` heuristic, so it must not be reused here.
/// This classifier strips comments/strings, rejects multiple statements, and
/// only allows SELECT / SHOW / DESCRIBE / EXPLAIN / PRAGMA forms.
pub fn ensure_read_only_sql(sql: &str, dialect: &str) -> Result<(), String> {
    classify(sql, dialect, true)?;
    // Without a backslash in the statement, both escape rules parse every
    // literal identically; the second pass only matters when one exists.
    if dialect == "mysql" && sql.contains('\\') {
        // MySQL can run with NO_BACKSLASH_ESCAPES, which makes `\` literal and
        // moves where string literals end. The two readings disagree on
        // statements like `SELECT 'a\'; DELETE FROM t; -- '`: the default mode
        // hides the DELETE inside a string, while NO_BACKSLASH_ESCAPES executes
        // it. Without knowing the session `sql_mode`, only accept the statement
        // when both interpretations classify as read-only.
        classify(sql, dialect, false)?;
    }
    Ok(())
}

fn classify(sql: &str, dialect: &str, mysql_backslash: bool) -> Result<(), String> {
    let stripped = strip_sql(sql, dialect, false, mysql_backslash)?;
    let statements: Vec<&str> = stripped
        .split(';')
        .map(str::trim)
        .filter(|part| !part.is_empty())
        .collect();
    if statements.is_empty() {
        return Err("SQL 不能为空".to_string());
    }
    if statements.len() > 1 {
        return Err("只读模式不允许执行多条语句".to_string());
    }

    let text = statements[0];
    let tokens = tokens(text);
    let Some(first) = tokens.first().map(String::as_str) else {
        return Err("无法识别的 SQL".to_string());
    };

    // Even a statement that starts with SELECT/EXPLAIN can exfiltrate server
    // files or trigger side effects through built-in functions. Scan with
    // quoted identifiers preserved so `"pg_read_file"` and `` `load_extension` ``
    // cannot hide a call from the keyword scan.
    let call_scan = strip_sql(sql, dialect, true, mysql_backslash)?.to_ascii_lowercase();
    if let Some(name) = DANGEROUS_CALLS
        .iter()
        .find(|name| contains_call(&call_scan, name))
    {
        return Err(format!("只读模式不允许调用该函数：{name}"));
    }

    if matches!(first, "show" | "describe" | "desc") {
        return Ok(());
    }
    if first == "pragma" {
        if text.contains('=') {
            return Err("只读模式不允许修改 PRAGMA".to_string());
        }
        if text.contains('(') {
            // SQLite also accepts `PRAGMA name(value)` as a function-call
            // form. Only introspection pragmas are safe in that shape; for
            // example `PRAGMA journal_mode(WAL)` changes the database.
            const INTROSPECTION: &[&str] = &[
                "table_info",
                "table_xinfo",
                "index_list",
                "index_info",
                "index_xinfo",
                "foreign_key_list",
                "foreign_key_check",
            ];
            if !tokens
                .iter()
                .any(|token| INTROSPECTION.contains(&token.as_str()))
            {
                return Err("只读模式不允许该 PRAGMA 写法".to_string());
            }
        } else if let Some(name) = tokens.get(1).map(String::as_str) {
            if matches!(name, "wal_checkpoint" | "optimize" | "incremental_vacuum") {
                return Err(format!("只读模式不允许该操作：{name}"));
            }
        }
        return Ok(());
    }
    if first == "explain" {
        // PostgreSQL accepts `ANALYSE` as a spelling of `ANALYZE`; either form
        // executes the statement instead of only planning it.
        if tokens
            .iter()
            .any(|token| token == "analyze" || token == "analyse")
        {
            return Err("只读模式不允许 EXPLAIN ANALYZE / ANALYSE".to_string());
        }
    } else if first == "with" {
        if !tokens.iter().any(|token| token == "select") {
            return Err(read_only_message());
        }
    } else if first != "select" {
        return Err(read_only_message());
    }

    const FORBIDDEN: &[&str] = &[
        "insert",
        "update",
        "delete",
        "merge",
        "create",
        "alter",
        "drop",
        "truncate",
        "grant",
        "revoke",
        "call",
        "do",
        "exec",
        "execute",
        "copy",
        "vacuum",
        "reindex",
        "attach",
        "detach",
        "load",
        "outfile",
        "dumpfile",
        // `SELECT ... INTO newtable` creates a table on PostgreSQL-protocol
        // kernels; MySQL uses INTO for OUTFILE/DUMPFILE and session variables.
        "into",
        "nextval",
        "setval",
        "share",
        "pg_terminate_backend",
        "pg_cancel_backend",
    ];
    if let Some(word) = tokens
        .iter()
        .find(|token| FORBIDDEN.contains(&token.as_str()))
    {
        return Err(format!("只读模式不允许该操作：{word}"));
    }

    Ok(())
}

fn read_only_message() -> String {
    "只读模式仅允许 SELECT / SHOW / DESCRIBE / EXPLAIN / PRAGMA 只读语句".to_string()
}

/// Built-in functions that read/write server files, execute commands, or
/// perform administrative side effects. They are legal inside SELECT on
/// several kernels, so they need an explicit call-level block.
const DANGEROUS_CALLS: &[&str] = &[
    // PostgreSQL / openGauss server-side file access and dblink.
    "pg_read_file",
    "pg_read_file_off_len",
    "pg_read_binary_file",
    "pg_ls_dir",
    "pg_ls_waldir",
    "pg_ls_logdir",
    "pg_ls_tmpdir",
    "pg_stat_file",
    "pg_file_write",
    "pg_file_rename",
    "pg_file_unlink",
    "pg_logdir_ls",
    "lo_import",
    "lo_export",
    "dblink",
    "dblink_exec",
    "dblink_connect",
    "dblink_connect_u",
    "dblink_open",
    "dblink_send_query",
    // Administrative / replication operations.
    "pg_reload_conf",
    "pg_rotate_logfile",
    "pg_switch_wal",
    "pg_switch_xlog",
    "pg_create_restore_point",
    "pg_start_backup",
    "pg_stop_backup",
    "pg_backup_start",
    "pg_backup_stop",
    "pg_promote",
    "pg_import_system_collations",
    "pg_create_physical_replication_slot",
    "pg_create_logical_replication_slot",
    "pg_drop_replication_slot",
    "pg_replication_origin_create",
    "pg_replication_origin_drop",
    "pg_replication_origin_advance",
    "pg_logical_emit_message",
    // MySQL / MariaDB file helpers and UDF command execution.
    "load_file",
    "sys_exec",
    "sys_eval",
    // SQLite extension loading and file helpers.
    "load_extension",
    "readfile",
    "writefile",
];

fn is_word_byte(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || byte == b'_' || byte == b'$'
}

/// Returns true when `name` appears as a function call (`name(`, including
/// schema-qualified `schema.name(` and quoted `"name"(` forms). The scan runs
/// on lowercased text whose comments and string literals have been removed,
/// so ordinary text values do not trigger it.
fn contains_call(lower: &str, name: &str) -> bool {
    let bytes = lower.as_bytes();
    let mut start = 0;
    while let Some(offset) = lower[start..].find(name) {
        let index = start + offset;
        let end = index + name.len();
        let boundary_before = index == 0 || !is_word_byte(bytes[index - 1]);
        if boundary_before {
            let mut cursor = end;
            while cursor < bytes.len()
                && (bytes[cursor].is_ascii_whitespace()
                    || matches!(bytes[cursor], b'"' | b'`' | b']'))
            {
                cursor += 1;
            }
            if cursor < bytes.len() && bytes[cursor] == b'(' {
                return true;
            }
        }
        start = end;
    }
    false
}

fn tokens(text: &str) -> Vec<String> {
    text.split(|character: char| !(character.is_ascii_alphanumeric() || character == '_'))
        .filter(|token| !token.is_empty())
        .map(|token| token.to_ascii_lowercase())
        .collect()
}

/// Removes comments and the contents of string/identifier quotes so keyword
/// scanning cannot be fooled by `'delete'` or `"update"`. Returns an error for
/// dollar-quoted strings, which are hard to classify safely.
///
/// With `keep_identifiers`, the contents of quoted identifiers are retained
/// (lowercased) so quoted function calls can still be recognized. Single-quoted
/// strings are always removed.
///
/// `mysql_backslash` selects the MySQL string-escape reading: `true` matches
/// the default `sql_mode`, `false` matches `NO_BACKSLASH_ESCAPES`. The caller
/// runs both because the session mode is not known here.
fn strip_sql(
    sql: &str,
    dialect: &str,
    keep_identifiers: bool,
    mysql_backslash: bool,
) -> Result<String, String> {
    let mysql = dialect == "mysql";
    let bytes = sql.as_bytes();
    let mut output = String::with_capacity(sql.len());
    let mut index = 0usize;

    while index < bytes.len() {
        match bytes[index] {
            b'-'
                if index + 1 < bytes.len()
                    && bytes[index + 1] == b'-'
                    && (!mysql || super::mysql_dash_comment(bytes, index + 2)) =>
            {
                while index < bytes.len() && bytes[index] != b'\n' {
                    index += 1;
                }
                output.push(' ');
            }
            // `#` is a line comment only in MySQL; PostgreSQL-protocol
            // kernels (openGauss included) use it as a bitwise operator.
            b'#' if mysql => {
                while index < bytes.len() && bytes[index] != b'\n' {
                    index += 1;
                }
                output.push(' ');
            }
            b'/' if index + 1 < bytes.len() && bytes[index + 1] == b'*' => {
                // MySQL executes the body of `/*! ... */` and `/*!50000 ... */`
                // comments as SQL. Stripping them would let a write or file
                // access hide behind a leading SELECT, e.g.
                // `SELECT 1 /*!50000 INTO OUTFILE '/tmp/x' */` would otherwise
                // be classified as a read-only statement. Reject instead of
                // trying to re-classify the embedded SQL.
                if mysql && bytes.get(index + 2) == Some(&b'!') {
                    return Err("只读模式不支持 MySQL 可执行注释（/*! ... */）".to_string());
                }
                index += 2;
                while index + 1 < bytes.len() && !(bytes[index] == b'*' && bytes[index + 1] == b'/')
                {
                    index += 1;
                }
                index = (index + 2).min(bytes.len());
                output.push(' ');
            }
            quote @ (b'\'' | b'"' | b'`') => {
                let escapes = (mysql && mysql_backslash && quote != b'`')
                    || (dialect == "postgres"
                        && quote == b'\''
                        && super::is_e_string(sql, index));
                // `"..."` is an identifier on PostgreSQL/SQLite and under
                // MySQL's ANSI_QUOTES; MySQL's default mode reads it as a
                // string. Keeping its content for the call scan can only add
                // rejections (`"load_file"(` is a real call under ANSI_QUOTES),
                // never hide one, so it is retained for MySQL as well.
                let identifier = quote != b'\'';
                let content_start = index + 1;
                let mut content_end = bytes.len();
                index += 1;
                while index < bytes.len() {
                    if escapes && bytes[index] == b'\\' {
                        index += 2;
                        continue;
                    }
                    if bytes[index] == quote {
                        content_end = index;
                        if index + 1 < bytes.len() && bytes[index + 1] == quote {
                            index += 2;
                            continue;
                        }
                        index += 1;
                        break;
                    }
                    index += 1;
                }
                output.push(' ');
                if keep_identifiers && identifier && content_end > content_start {
                    output.push_str(&sql[content_start..content_end].to_ascii_lowercase());
                    output.push(' ');
                }
            }
            b'[' => {
                // SQLite also accepts `[name]` as a quoted identifier, and
                // `[load_extension](...)` is a real function call. Keep the
                // name visible to the call scan just like `"..."` / `` `...` ``.
                let content_start = index + 1;
                index += 1;
                while index < bytes.len() && bytes[index] != b']' {
                    index += 1;
                }
                let content_end = index;
                index = (index + 1).min(bytes.len());
                output.push(' ');
                if keep_identifiers && content_end > content_start {
                    output.push_str(&sql[content_start..content_end].to_ascii_lowercase());
                    output.push(' ');
                }
            }
            b'$' => {
                // Reject $$...$$ and $tag$...$tag$ rather than guess.
                let mut cursor = index + 1;
                while cursor < bytes.len()
                    && (bytes[cursor].is_ascii_alphanumeric() || bytes[cursor] == b'_')
                {
                    cursor += 1;
                }
                if cursor < bytes.len() && bytes[cursor] == b'$' {
                    return Err("只读模式不支持 dollar-quoted 语句".to_string());
                }
                output.push('$');
                index += 1;
            }
            byte => {
                if byte.is_ascii() {
                    output.push(byte as char);
                } else {
                    output.push(' ');
                }
                index += 1;
            }
        }
    }

    Ok(output)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn allows_read_statements() {
        assert!(ensure_read_only_sql("SELECT 1", "sqlite").is_ok());
        assert!(
            ensure_read_only_sql("-- note\nWITH x AS (SELECT 1) SELECT * FROM x", "postgres")
                .is_ok()
        );
        assert!(ensure_read_only_sql("PRAGMA table_info(t)", "sqlite").is_ok());
        assert!(ensure_read_only_sql("SHOW CREATE TABLE t", "mysql").is_ok());
        assert!(ensure_read_only_sql("SELECT 'delete' AS note FROM t", "postgres").is_ok());
        assert!(ensure_read_only_sql("SELECT [note] FROM t", "sqlite").is_ok());
    }

    #[test]
    fn rejects_write_statements() {
        for sql in [
            "DELETE FROM t RETURNING *",
            "WITH x AS (DELETE FROM t RETURNING *) SELECT 1",
            "UPDATE t SET a = 1",
            "INSERT INTO t VALUES (1)",
            "CREATE TABLE x (id int)",
            "SELECT * FROM t FOR UPDATE",
            "SELECT * INTO OUTFILE '/tmp/x' FROM t",
            "SELECT * INTO newtable FROM t",
            "WITH x AS (SELECT 1) SELECT * INTO newtable FROM x",
            "SELECT nextval('s')",
            "EXPLAIN ANALYZE DELETE FROM t",
            "EXPLAIN ANALYSE DELETE FROM t",
            "EXPLAIN ANALYSE SELECT 1",
            "PRAGMA journal_mode=WAL",
            "PRAGMA journal_mode(WAL)",
            "PRAGMA wal_checkpoint",
            "SELECT 1; DROP TABLE t",
            "SELECT $$ delete $$",
        ] {
            assert!(
                ensure_read_only_sql(sql, "postgres").is_err(),
                "should reject: {sql}"
            );
        }
    }

    #[test]
    fn rejects_file_and_administration_functions() {
        for (sql, dialect) in [
            ("SELECT pg_read_file('/etc/passwd')", "postgres"),
            ("SELECT \"pg_read_file\"('/etc/passwd')", "postgres"),
            ("SELECT pg_catalog.pg_read_file('/etc/passwd')", "postgres"),
            ("SELECT pg_read_binary_file('/etc/passwd')", "postgres"),
            ("SELECT lo_import('/etc/passwd')", "postgres"),
            ("SELECT dblink_exec('dbname=x', 'delete from t')", "postgres"),
            ("SELECT pg_switch_wal()", "postgres"),
            ("SELECT load_file('/etc/passwd')", "mysql"),
            ("SELECT `load_file`('/etc/passwd')", "mysql"),
            ("SELECT sys_exec('id')", "mysql"),
            ("SELECT load_extension('/tmp/evil')", "sqlite"),
            ("SELECT [load_extension]('/tmp/evil')", "sqlite"),
            ("SELECT readfile('/etc/passwd')", "sqlite"),
        ] {
            assert!(
                ensure_read_only_sql(sql, dialect).is_err(),
                "should reject: {sql}"
            );
        }
        // Function names inside comments or string literals are not calls.
        assert!(ensure_read_only_sql(
            "-- pg_read_file('/etc/passwd')\nSELECT 1",
            "postgres"
        )
        .is_ok());
        assert!(
            ensure_read_only_sql("SELECT 'pg_read_file(' AS note", "postgres").is_ok()
        );
        assert!(
            ensure_read_only_sql("SELECT 'load_extension(' AS note", "sqlite").is_ok()
        );
        // Introspection pragmas keep working in both syntaxes.
        assert!(ensure_read_only_sql("PRAGMA table_info(t)", "sqlite").is_ok());
        assert!(ensure_read_only_sql("PRAGMA main.table_info(t)", "sqlite").is_ok());
        assert!(ensure_read_only_sql("PRAGMA foreign_key_check(t)", "sqlite").is_ok());
    }

    #[test]
    fn rejects_mysql_executable_comments() {
        for sql in [
            "SELECT 1 /*!50000 INTO OUTFILE '/tmp/x' */",
            "SELECT 1 /*!50000 UNION SELECT load_file('/etc/passwd') */",
            "SELECT 1 /*! FOR UPDATE */",
        ] {
            assert!(
                ensure_read_only_sql(sql, "mysql").is_err(),
                "should reject: {sql}"
            );
        }
        // Ordinary block comments and optimizer hints are not executable.
        assert!(ensure_read_only_sql("SELECT 1 /* note */", "mysql").is_ok());
        assert!(ensure_read_only_sql("SELECT 1 /*+ MAX_EXECUTION_TIME(1000) */", "mysql").is_ok());
    }

    #[test]
    fn applies_dialect_comment_and_escape_rules() {
        assert!(ensure_read_only_sql("SELECT 1 # note", "mysql").is_ok());
        // openGauss and PostgreSQL use `#` as a bitwise operator, not a comment.
        assert!(ensure_read_only_sql("SELECT 17#5", "postgres").is_ok());
        assert!(ensure_read_only_sql("SELECT 1 # nextval('s')", "postgres").is_err());
        // A backslash does not escape a quote in standard-conforming strings,
        // so the call after the literal must stay visible to the scanner.
        assert!(
            ensure_read_only_sql("SELECT 'C:\\' , pg_terminate_backend(123)", "postgres").is_err()
        );
        // E'...' strings are the PostgreSQL exception where `\'` does escape.
        assert!(ensure_read_only_sql("SELECT E'it\\'s'", "postgres").is_ok());
        // MySQL only treats `--` as a comment when whitespace follows it.
        assert!(ensure_read_only_sql("SELECT 1--2; DELETE FROM t", "mysql").is_err());
        assert!(ensure_read_only_sql("SELECT 1 -- note", "mysql").is_ok());
    }

    #[test]
    fn rejects_mysql_sql_mode_escape_ambiguities() {
        // With NO_BACKSLASH_ESCAPES the `\'` ends the string and the DELETE is
        // a second statement; the default-mode parse hides it in a string.
        assert!(
            ensure_read_only_sql("SELECT 'a\\'; DELETE FROM t; -- '", "mysql").is_err()
        );
        // In the default mode the backslash escapes the quote and load_file()
        // becomes a real call; a NO_BACKSLASH_ESCAPES parse hides it inside
        // the second string. Both readings must be read-only.
        assert!(ensure_read_only_sql(
            "SELECT 'a\\'b', load_file('/etc/passwd')",
            "mysql"
        )
        .is_err());
        // ANSI_QUOTES turns double quotes into identifier quotes, so this is a
        // real load_file() call rather than a string literal.
        assert!(
            ensure_read_only_sql("SELECT \"load_file\"('/etc/passwd')", "mysql").is_err()
        );
        // Doubled quotes mean the same thing in both sql_mode readings.
        assert!(ensure_read_only_sql("SELECT 'a''; DELETE FROM t'", "mysql").is_ok());
        // A backslash-escaped quote with nothing dangerous after it stays OK.
        assert!(ensure_read_only_sql("SELECT 'it\\'s fine' AS note", "mysql").is_ok());
    }
}
