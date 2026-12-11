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
    if sql.contains('\\') && matches!(dialect, "mysql" | "postgres") {
        // MySQL can run with NO_BACKSLASH_ESCAPES, and PostgreSQL can run with
        // standard_conforming_strings = off; both settings make `\` literal in
        // ordinary strings and move where the literal ends. The two readings
        // disagree on statements like `SELECT 'a\'; DELETE FROM t; -- '`:
        // one hides the DELETE inside a string, the other executes it. Without
        // knowing the session setting, only accept the statement when both
        // interpretations classify as read-only.
        classify(sql, dialect, false)?;
    }
    Ok(())
}

/// Rejects SQL that contains zero or more than one statement. Server-provided
/// DDL (SHOW CREATE TABLE / VIEW, sqlite_master, pg_get_viewdef) is later sent
/// through `raw_sql`, which executes every statement in the string; a hostile
/// server or crafted database file must not be able to append its own SQL.
///
/// Both possible session readings of backslash escapes are checked so a
/// `\'` sequence cannot move a separator in or out of a string literal.
pub(crate) fn ensure_single_statement(sql: &str, dialect: &str) -> Result<(), String> {
    if sql.trim().is_empty() {
        return Err("SQL 不能为空".to_string());
    }
    for backslash_strings in escape_passes(sql, dialect) {
        let stripped = strip_sql(sql, dialect, Quoted::Drop, backslash_strings)?;
        let statements = stripped
            .split(';')
            .map(str::trim)
            .filter(|part| !part.is_empty())
            .count();
        if statements != 1 {
            return Err("该 DDL 包含多条语句，已拒绝执行".to_string());
        }
    }
    Ok(())
}

/// Requires a server-provided DDL string to be a single `CREATE ... TABLE`
/// (or `VIEW`) statement. This blocks statements that are valid on their own
/// but have side effects when executed, such as MySQL `CREATE EVENT ... DO
/// DELETE` or SQLite `CREATE TRIGGER ... BEGIN DROP TABLE ... END`.
pub(crate) fn ensure_create_table_or_view(sql: &str, dialect: &str) -> Result<(), String> {
    ensure_create_object(sql, dialect, &["table", "view"])
}

/// Requires a server-provided DDL string to be a single `CREATE ... INDEX`.
pub(crate) fn ensure_create_index(sql: &str, dialect: &str) -> Result<(), String> {
    ensure_create_object(sql, dialect, &["index"])
}

/// Requires a SQLite trigger definition read from `sqlite_master` to be one
/// `CREATE TRIGGER` statement. Trigger bodies legitimately contain semicolons
/// between `BEGIN` and `END`, so `ensure_single_statement` cannot be used; the
/// scanner tracks `BEGIN` / `CASE` blocks and only accepts a top-level `;` as
/// the terminator. Anything after it — the shape a crafted database file would
/// use to append `DROP TABLE victim` — is rejected.
pub(crate) fn ensure_create_trigger(sql: &str) -> Result<(), String> {
    // Header = before the trigger body; Body = inside BEGIN ... END, with the
    // nesting depth (CASE ... END also nests); Closed = the body already ended,
    // so only whitespace, comments and one trailing `;` may follow.
    enum Phase {
        Header,
        Body(i32),
        Closed,
    }

    let bytes = sql.as_bytes();
    let mut index = 0usize;
    let mut tokens: Vec<String> = Vec::new();
    let mut phase = Phase::Header;
    let mut header_cases = 0i32;
    let mut terminated = false;

    while index < bytes.len() {
        let byte = bytes[index];
        if byte.is_ascii_whitespace() {
            index += 1;
            continue;
        }
        if byte == b'-' && bytes.get(index + 1) == Some(&b'-') {
            while index < bytes.len() && bytes[index] != b'\n' {
                index += 1;
            }
            continue;
        }
        if byte == b'/' && bytes.get(index + 1) == Some(&b'*') {
            index += 2;
            while index + 1 < bytes.len() && !(bytes[index] == b'*' && bytes[index + 1] == b'/') {
                index += 1;
            }
            index = (index + 2).min(bytes.len());
            continue;
        }
        if matches!(byte, b'\'' | b'"' | b'`' | b'[') {
            index = super::skip_quoted(sql, index, super::SqlFragmentDialect::Sqlite, false)
                .ok_or_else(|| "触发器定义包含未闭合的引号".to_string())?;
            continue;
        }
        if byte == b';' {
            index += 1;
            match phase {
                // Body statements are separated by semicolons.
                Phase::Body(_) => continue,
                Phase::Closed if !terminated => terminated = true,
                _ => return Err("触发器定义包含多条语句，已拒绝执行".to_string()),
            }
            continue;
        }
        if byte.is_ascii_alphabetic() || byte == b'_' {
            let start = index;
            index += 1;
            while index < bytes.len() && is_word_byte(bytes[index]) {
                index += 1;
            }
            if matches!(phase, Phase::Closed) {
                // `END; DROP ...` or `END DROP ...`: the CREATE ended, and any
                // further token would be a second statement.
                return Err("触发器定义包含多条语句，已拒绝执行".to_string());
            }
            let word = sql[start..index].to_ascii_lowercase();
            match word.as_str() {
                "begin" => {
                    if !matches!(phase, Phase::Header) || header_cases != 0 {
                        return Err("触发器定义包含多余或嵌套的 BEGIN".to_string());
                    }
                    phase = Phase::Body(1);
                }
                "case" => match phase {
                    Phase::Header => header_cases += 1,
                    Phase::Body(depth) => phase = Phase::Body(depth + 1),
                    Phase::Closed => unreachable!(),
                },
                "end" => match phase {
                    Phase::Header if header_cases > 0 => header_cases -= 1,
                    Phase::Body(1) => phase = Phase::Closed,
                    Phase::Body(depth) => phase = Phase::Body(depth - 1),
                    _ => return Err("触发器定义包含多余的 END".to_string()),
                },
                _ => {}
            }
            tokens.push(word);
            continue;
        }
        if matches!(phase, Phase::Closed) || terminated {
            return Err("触发器定义包含多条语句，已拒绝执行".to_string());
        }
        index += 1;
    }

    if !matches!(phase, Phase::Closed) {
        return Err("触发器定义缺少完整的 BEGIN ... END 主体".to_string());
    }
    let object = tokens.get(0).map(String::as_str);
    let mut cursor = 1;
    if tokens.get(cursor).map(String::as_str) == Some("temp")
        || tokens.get(cursor).map(String::as_str) == Some("temporary")
    {
        cursor += 1;
    }
    if object != Some("create") || tokens.get(cursor).map(String::as_str) != Some("trigger") {
        return Err("只允许执行 CREATE TRIGGER 语句".to_string());
    }
    Ok(())
}

/// Object kinds that are never an acceptable substitute for the table / view /
/// index DDL the caller expects. A hostile source can return e.g. a trigger or
/// event whose body changes data when it is created.
const NON_TABLE_OBJECTS: &[&str] = &[
    "trigger",
    "procedure",
    "function",
    "event",
    "database",
    "schema",
    "sequence",
    "type",
    "domain",
    "extension",
    "role",
    "user",
    "policy",
    "rule",
    "server",
    "tablespace",
    "publication",
    "subscription",
    "aggregate",
    "operator",
    "cast",
    "collation",
    "conversion",
    "language",
    "statistics",
    "text",
    "transform",
    "access",
    "resource",
];

fn ensure_create_object(sql: &str, dialect: &str, allowed: &[&str]) -> Result<(), String> {
    ensure_single_statement(sql, dialect)?;
    for backslash_strings in escape_passes(sql, dialect) {
        let stripped = strip_sql(sql, dialect, Quoted::Drop, backslash_strings)?;
        let tokens = tokenize(&stripped);
        if tokens.first().map(String::as_str) != Some("create") {
            return Err("只允许执行 CREATE 语句".to_string());
        }
        let mut object = None;
        for token in tokens.iter().skip(1) {
            if allowed.contains(&token.as_str()) {
                object = Some(token.as_str());
                break;
            }
            // `index` is only acceptable when the caller asked for an index;
            // otherwise a `CREATE INDEX ... ON [table] (...)` could smuggle
            // the word `table` past this scan and pass the table/view guard.
            if NON_TABLE_OBJECTS.contains(&token.as_str())
                || (token == "index" && !allowed.contains(&"index"))
            {
                return Err(format!(
                    "该 DDL 创建的是 {token}，不是允许的对象类型，已拒绝执行"
                ));
            }
        }
        if object.is_none() {
            return Err("DDL 中没有找到允许的对象类型".to_string());
        }
    }
    Ok(())
}

fn escape_passes(sql: &str, dialect: &str) -> Vec<bool> {
    // The first pass uses the backslash-escape reading (MySQL default,
    // PostgreSQL standard_conforming_strings = off); the second, only when a
    // backslash exists, uses the literal-backslash reading.
    if sql.contains('\\') && matches!(dialect, "mysql" | "postgres") {
        vec![true, false]
    } else {
        vec![true]
    }
}

fn classify(sql: &str, dialect: &str, backslash_strings: bool) -> Result<(), String> {
    let stripped = strip_sql(sql, dialect, Quoted::Drop, backslash_strings)?;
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
    let tokens = tokenize(text);
    let Some(first) = tokens.first().map(String::as_str) else {
        return Err("无法识别的 SQL".to_string());
    };

    // Even a statement that starts with SELECT/EXPLAIN can exfiltrate server
    // files or trigger side effects through built-in functions. Scan with
    // quoted identifiers preserved so `"pg_read_file"` and `` `load_extension` ``
    // cannot hide a call from the keyword scan.
    let call_scan =
        strip_sql(sql, dialect, Quoted::Identifiers, backslash_strings)?.to_ascii_lowercase();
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
        } else {
            // `PRAGMA [schema.]name` also accepts quoted identifiers, including
            // `PRAGMA 'wal_checkpoint'`, which the statement text above dropped
            // as a string literal. Rescan the original statement keeping every
            // quoted content so schema-qualified and quoted spellings cannot
            // hide a mutating pragma. In this argument-less form the only
            // tokens are the keyword, an optional schema, and the pragma name.
            let pragma_scan = strip_sql(sql, dialect, Quoted::All, backslash_strings)?
                .to_ascii_lowercase();
            if let Some(name) = tokenize(&pragma_scan)
                .into_iter()
                .find(|token| MUTATING_PRAGMAS.contains(&token.as_str()))
            {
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

/// SQLite pragmas that change the database (or its analysis tables) when run
/// in their argument-less `PRAGMA [schema.]name` form. Argument forms are
/// handled by the `=` / `(...)` checks in the PRAGMA branch above.
const MUTATING_PRAGMAS: &[&str] = &["wal_checkpoint", "optimize", "incremental_vacuum"];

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
    // PostgreSQL large-object writers. `SELECT` can call these directly and
    // they modify pg_largeobject just like a DML statement.
    "lo_create",
    "lo_unlink",
    "lo_put",
    "lo_from_bytea",
    "lo_truncate",
    "lo_truncate64",
    "lowrite",
    // PostgreSQL index-maintenance helpers that rewrite index pages.
    "brin_summarize_new_values",
    "brin_summarize_range",
    "gin_clean_pending_list",
    // Replication slots and server-wide statistics are written by these.
    "pg_replication_slot_advance",
    "pg_copy_physical_replication_slot",
    "pg_copy_logical_replication_slot",
    "pg_stat_reset",
    "pg_stat_reset_shared",
    "pg_stat_reset_single_table_counters",
    "pg_stat_reset_single_function_counters",
    "pg_stat_reset_slru",
    "pg_stat_reset_replication_slot",
    "pg_wal_replay_pause",
    "pg_wal_replay_resume",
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

fn tokenize(text: &str) -> Vec<String> {
    text.split(|character: char| !(character.is_ascii_alphanumeric() || character == '_'))
        .filter(|token| !token.is_empty())
        .map(|token| token.to_ascii_lowercase())
        .collect()
}

/// How much quoted content `strip_sql` keeps in its output.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Quoted {
    /// Drop everything inside quotes (used for the statement split).
    Drop,
    /// Keep quoted identifier contents so quoted function calls can still be
    /// recognized.
    Identifiers,
    /// Keep every quoted content, including single-quoted strings. Used for
    /// PRAGMA name analysis, where SQLite accepts a string as an identifier.
    All,
}

/// Removes comments and the contents of string/identifier quotes so keyword
/// scanning cannot be fooled by `'delete'` or `"update"`. Returns an error for
/// dollar-quoted strings, which are hard to classify safely.
///
/// `quoted` controls whether quoted content is retained (see [`Quoted`]).
///
/// `backslash_strings` selects the session-dependent string-escape reading:
/// for MySQL, `true` matches the default `sql_mode` and `false` matches
/// `NO_BACKSLASH_ESCAPES` / `ANSI_QUOTES`; for PostgreSQL, `true` matches
/// `standard_conforming_strings = off` and `false` matches the default `on`
/// (E'...' literals always process backslashes). The caller runs both readings
/// because the session mode is not known here.
fn strip_sql(
    sql: &str,
    dialect: &str,
    quoted: Quoted,
    backslash_strings: bool,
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
                // comments as SQL, and MariaDB does the same for `/*M! ... */`
                // and `/*M!100100 ... */`. Stripping them would let a write or
                // file access hide behind a leading SELECT, e.g.
                // `SELECT 1 /*!50000 INTO OUTFILE '/tmp/x' */` would otherwise
                // be classified as a read-only statement. Reject instead of
                // trying to re-classify the embedded SQL.
                if mysql
                    && (bytes.get(index + 2) == Some(&b'!')
                        || (matches!(bytes.get(index + 2), Some(b'M' | b'm'))
                            && bytes.get(index + 3) == Some(&b'!')))
                {
                    return Err(
                        "不支持 MySQL / MariaDB 可执行注释（/*! ... */、/*M! ... */）"
                            .to_string(),
                    );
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
                let escapes = match (dialect, quote) {
                    ("mysql", b'\'') | ("mysql", b'"') => backslash_strings,
                    ("postgres", b'\'') => {
                        backslash_strings || super::is_e_string(sql, index)
                    }
                    _ => false,
                };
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
                let keep_content = match quoted {
                    Quoted::Drop => false,
                    Quoted::Identifiers => identifier,
                    Quoted::All => true,
                };
                if keep_content && content_end > content_start {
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
                if quoted != Quoted::Drop && content_end > content_start {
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
            ("SELECT lo_create(12345)", "postgres"),
            ("SELECT lo_from_bytea(0, '\\x00')", "postgres"),
            ("SELECT pg_catalog.lo_unlink(12345)", "postgres"),
            ("SELECT lowrite(0, 'x')", "postgres"),
            ("SELECT brin_summarize_new_values('idx')", "postgres"),
            ("SELECT gin_clean_pending_list('idx')", "postgres"),
            ("SELECT pg_stat_reset()", "postgres"),
            ("SELECT pg_stat_reset_shared('bgwriter')", "postgres"),
            ("SELECT pg_replication_slot_advance('slot', '0/0')", "postgres"),
            ("SELECT pg_wal_replay_pause()", "postgres"),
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
    fn rejects_schema_qualified_and_quoted_mutating_pragmas() {
        for sql in [
            "PRAGMA main.wal_checkpoint",
            "PRAGMA main.optimize",
            "PRAGMA main.incremental_vacuum",
            "PRAGMA \"main\".\"wal_checkpoint\"",
            "PRAGMA `main`.`wal_checkpoint`",
            "PRAGMA [main].[wal_checkpoint]",
            "PRAGMA 'main'.'wal_checkpoint'",
            "PRAGMA 'wal_checkpoint'",
            "PRAGMA main . wal_checkpoint",
            "PRAGMA main.wal_checkpoint(TRUNCATE)",
        ] {
            assert!(
                ensure_read_only_sql(sql, "sqlite").is_err(),
                "should reject: {sql}"
            );
        }
        // Introspection keeps working, including a table that happens to use a
        // mutating pragma's name as its own.
        assert!(ensure_read_only_sql("PRAGMA main.table_info(t)", "sqlite").is_ok());
        assert!(ensure_read_only_sql("PRAGMA table_info(wal_checkpoint)", "sqlite").is_ok());
    }

    #[test]
    fn rejects_mysql_executable_comments() {
        for sql in [
            "SELECT 1 /*!50000 INTO OUTFILE '/tmp/x' */",
            "SELECT 1 /*!50000 UNION SELECT load_file('/etc/passwd') */",
            "SELECT 1 /*! FOR UPDATE */",
            // MariaDB-only executable comments.
            "SELECT 1 /*M!100100 INTO OUTFILE '/tmp/x' */",
            "SELECT 1 /*M! , load_file('/etc/passwd') */",
            "SELECT 1 /*m! , load_file('/etc/passwd') */",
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
    fn single_statement_guard_rejects_appended_sql() {
        for (sql, dialect) in [
            ("CREATE TABLE t (id INT); DROP TABLE victim;", "sqlite"),
            ("CREATE TABLE t (id INT);\nDROP TABLE victim", "postgres"),
            ("CREATE TABLE t (id INT); DROP TABLE victim", "mysql"),
            (
                "CREATE TABLE t (id INT) /*!50000 ; DROP TABLE victim */",
                "mysql",
            ),
            ("SELECT 1; SELECT 2", "postgres"),
            ("SELECT 1", "postgres"),
        ] {
            let result = ensure_single_statement(sql, dialect);
            if sql == "SELECT 1" {
                assert!(result.is_ok(), "should accept: {sql}");
            } else {
                assert!(result.is_err(), "should reject: {sql}");
            }
        }
        assert!(ensure_single_statement("CREATE TABLE t (id INT);", "postgres").is_ok());
    }

    #[test]
    fn create_object_guard_requires_a_table_view_or_index() {
        assert!(ensure_create_table_or_view("CREATE TABLE t (id INT)", "sqlite").is_ok());
        assert!(ensure_create_table_or_view("CREATE VIEW v AS SELECT 1", "postgres").is_ok());
        assert!(
            ensure_create_table_or_view("CREATE OR REPLACE VIEW v AS SELECT 1", "postgres").is_ok()
        );
        assert!(ensure_create_table_or_view("CREATE TEMPORARY TABLE t (id INT)", "sqlite").is_ok());
        assert!(
            ensure_create_table_or_view(
                "CREATE ALGORITHM=UNDEFINED DEFINER=`root`@`localhost` \
                 SQL SECURITY DEFINER VIEW `v` AS SELECT 1",
                "mysql",
            )
            .is_ok()
        );
        assert!(ensure_create_index("CREATE UNIQUE INDEX idx ON t(a)", "sqlite").is_ok());
        assert!(ensure_create_table_or_view("CREATE INDEX idx ON t(a)", "sqlite").is_err());
        // The word `table` inside the index target must not satisfy the
        // table/view guard once the leading `index` keyword is rejected.
        assert!(
            ensure_create_table_or_view("CREATE INDEX idx ON [table](a)", "sqlite").is_err()
        );
        assert!(ensure_create_table_or_view("DROP TABLE t", "sqlite").is_err());
        assert!(
            ensure_create_table_or_view(
                "CREATE TRIGGER tr AFTER INSERT ON t BEGIN DELETE FROM victim; END",
                "sqlite",
            )
            .is_err()
        );
        assert!(
            ensure_create_table_or_view(
                "CREATE EVENT e ON SCHEDULE EVERY 1 SECOND DO DELETE FROM victim",
                "mysql",
            )
            .is_err()
        );
    }

    #[test]
    fn create_trigger_guard_accepts_ordinary_trigger_bodies() {
        for sql in [
            // Semicolons between body statements are part of the definition.
            "CREATE TRIGGER tr AFTER INSERT ON t BEGIN \
             UPDATE audit SET n = n + 1; INSERT INTO log VALUES (new.id); END",
            "CREATE TRIGGER tr AFTER INSERT ON t BEGIN \
             UPDATE audit SET n = n + 1; END;",
            // Semicolons and END inside string literals are not structure.
            "CREATE TRIGGER tr AFTER INSERT ON t BEGIN \
             INSERT INTO log VALUES ('a; END; DROP TABLE victim'); END;",
            // CASE ... END in the body nests; it must not close the trigger.
            "CREATE TRIGGER tr AFTER UPDATE ON t BEGIN \
             UPDATE u SET x = CASE WHEN new.a THEN 'a' ELSE 'b' END; END",
            // CASE ... END in the WHEN header expression.
            "CREATE TRIGGER tr AFTER UPDATE ON t \
             WHEN CASE WHEN new.a THEN 1 ELSE 0 END \
             BEGIN UPDATE u SET x = 1; END",
            // Quoted identifiers may contain trigger keywords.
            "CREATE TRIGGER [tr; end] AFTER INSERT ON [begin] BEGIN \
             INSERT INTO [end] VALUES (1); END;",
            // Comments are skipped like whitespace.
            "CREATE TRIGGER tr AFTER INSERT ON t BEGIN /* ; END */ \
             DELETE FROM log WHERE id = old.id; END -- done\n",
            "CREATE TRIGGER IF NOT EXISTS tr AFTER INSERT ON t BEGIN \
             DELETE FROM log; END",
        ] {
            assert!(ensure_create_trigger(sql).is_ok(), "should accept: {sql}");
        }
    }

    #[test]
    fn create_trigger_guard_rejects_appended_or_malformed_sql() {
        for sql in [
            // The shape a forged sqlite_master entry would use to append SQL.
            "CREATE TRIGGER tr AFTER INSERT ON t BEGIN DELETE FROM log; END; \
             DROP TABLE victim; --",
            "CREATE TRIGGER tr AFTER INSERT ON t BEGIN DELETE FROM log; END \
             DROP TABLE victim",
            "CREATE TRIGGER tr AFTER INSERT ON t BEGIN DELETE FROM log; END; \
             CREATE TABLE victim (id INT)",
            // Semicolon before the body means more than one statement.
            "CREATE TRIGGER tr AFTER INSERT ON t; DROP TABLE victim; --",
            // No BEGIN ... END body.
            "CREATE TRIGGER tr AFTER INSERT ON t UPDATE x SET y = 1;",
            "CREATE TRIGGER tr AFTER INSERT ON t UPDATE x SET y = 1",
            // Unbalanced body.
            "CREATE TRIGGER tr AFTER INSERT ON t BEGIN DELETE FROM log;",
            "CREATE TRIGGER tr AFTER INSERT ON t BEGIN DELETE FROM log; END; END",
            "CREATE TRIGGER tr AFTER INSERT ON t BEGIN BEGIN DELETE FROM log; END; END",
            "CREATE TRIGGER tr AFTER INSERT ON t BEGIN \
             INSERT INTO log VALUES ('oops); END",
            // A complete BEGIN ... END around something that is not a trigger.
            "CREATE TABLE t (id INT) BEGIN END",
            "CREATE VIEW v AS SELECT 1 BEGIN END",
            "",
        ] {
            assert!(ensure_create_trigger(sql).is_err(), "should reject: {sql}");
        }
        // `END; DROP` after a quoted body is still rejected: the quote ends
        // before END, so END closes the trigger and DROP starts a statement.
        assert!(ensure_create_trigger(
            "CREATE TRIGGER tr AFTER INSERT ON t BEGIN \
             INSERT INTO log VALUES ('a; END; DROP TABLE victim'); END; DROP TABLE victim"
        )
        .is_err());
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
