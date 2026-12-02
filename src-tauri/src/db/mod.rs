pub mod driver;
pub mod mysql;
pub mod postgres;
pub mod query;
pub mod sql_guard;
pub mod sql_script;
pub mod sqlite;

/// MySQL only treats `--` as a comment when the second dash is followed by
/// whitespace or a control character; otherwise it is arithmetic.
pub(crate) fn mysql_dash_comment(bytes: &[u8], after_second_dash: usize) -> bool {
    bytes
        .get(after_second_dash)
        .map_or(true, |byte| byte.is_ascii_whitespace() || *byte < 0x20)
}

/// `E'...'` is a PostgreSQL escape string: backslash escapes are active there
/// even when `standard_conforming_strings` is on.
pub(crate) fn is_e_string(input: &str, quote_index: usize) -> bool {
    let bytes = input.as_bytes();
    if quote_index == 0 || !matches!(bytes[quote_index - 1], b'e' | b'E') {
        return false;
    }
    // The `E` must stand alone, not be the tail of an identifier.
    quote_index < 2
        || !(bytes[quote_index - 2].is_ascii_alphanumeric() || bytes[quote_index - 2] == b'_')
}

pub use driver::DatabaseDriver;
pub use driver::DatabaseSession;
pub use mysql::MySqlDriver;
pub use postgres::PostgresDriver;
pub use sqlite::SqliteDriver;
