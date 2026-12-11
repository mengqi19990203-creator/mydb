pub mod driver;
pub mod mysql;
pub mod postgres;
pub mod query;
pub mod sql_guard;
pub mod sql_script;
pub mod sqlite;

/// Quoting rules differ per dialect, which matters when deciding whether a
/// metadata-derived fragment stays inside a single SQL token.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum SqlFragmentDialect {
    MySql,
    Postgres,
    Sqlite,
}

/// Skips a quoted string or identifier starting at `start`.
///
/// `backslash_strings` selects the session-dependent string reading: MySQL
/// treats a backslash inside `'...'` / `"..."` as an escape by default but not
/// with `NO_BACKSLASH_ESCAPES`; PostgreSQL does so only with
/// `standard_conforming_strings = off` (plus always for `E'...'`). Callers
/// that cannot know the session setting must run both readings and accept
/// only when both agree, otherwise a `\'` sequence can shift quote parity and
/// hide a statement separator.
fn skip_quoted(
    text: &str,
    start: usize,
    dialect: SqlFragmentDialect,
    backslash_strings: bool,
) -> Option<usize> {
    let bytes = text.as_bytes();
    let quote = *bytes.get(start)?;
    if quote == b'[' {
        if dialect != SqlFragmentDialect::Sqlite {
            return None;
        }
        return text[start..].find(']').map(|offset| start + offset + 1);
    }
    let supported = match quote {
        b'\'' | b'"' => true,
        b'`' => dialect != SqlFragmentDialect::Postgres,
        _ => false,
    };
    if !supported {
        return None;
    }
    let escapes = match (dialect, quote) {
        (SqlFragmentDialect::MySql, b'\'') | (SqlFragmentDialect::MySql, b'"') => {
            backslash_strings
        }
        (SqlFragmentDialect::Postgres, b'\'') => {
            backslash_strings || is_e_string(text, start)
        }
        _ => false,
    };
    let mut index = start + 1;
    while index < bytes.len() {
        if escapes && bytes[index] == b'\\' {
            index += 2;
            continue;
        }
        if bytes[index] == quote {
            if bytes.get(index + 1) == Some(&quote) {
                index += 2;
                continue;
            }
            return Some(index + 1);
        }
        index += 1;
    }
    None
}

/// Returns true when `fragment` can be embedded into a generated statement
/// without escaping it. Metadata from a server (type names, DEFAULT
/// expressions, object names) is otherwise spliced into DDL, so reject
/// statement separators, SQL comments, unterminated quotes/brackets and
/// unbalanced parentheses, and top-level commas (which could append a second
/// column definition). Closing characters that appear inside string or quoted
/// identifiers are fine.
///
/// When the fragment contains a backslash, both possible session readings of
/// ordinary string literals are required to pass, so a hostile metadata value
/// cannot use `\'` to move where a quote ends under the other reading.
pub(crate) fn is_safe_sql_fragment(fragment: &str, dialect: SqlFragmentDialect) -> bool {
    if fragment.is_empty() || fragment.contains('\0') {
        return false;
    }
    if !is_safe_sql_fragment_pass(fragment, dialect, true) {
        return false;
    }
    if fragment.contains('\\') && dialect != SqlFragmentDialect::Sqlite {
        return is_safe_sql_fragment_pass(fragment, dialect, false);
    }
    true
}

fn is_safe_sql_fragment_pass(
    fragment: &str,
    dialect: SqlFragmentDialect,
    backslash_strings: bool,
) -> bool {
    let bytes = fragment.as_bytes();
    let mut parens = 0usize;
    let mut brackets = 0usize;
    let mut index = 0usize;
    while index < bytes.len() {
        if let Some(end) = skip_quoted(fragment, index, dialect, backslash_strings) {
            index = end;
            continue;
        }
        match bytes[index] {
            // Reaching these means skip_quoted above did not find a closing
            // quote. Postgres/MySQL have no bracket identifiers, so `[` is an
            // ordinary character there (Postgres array types use it).
            b'\'' | b'"' => return false,
            b'`' if dialect != SqlFragmentDialect::Postgres => return false,
            b'[' if dialect == SqlFragmentDialect::Sqlite => return false,
            // PostgreSQL array constructors (`ARRAY[1, 2]`) put commas inside
            // brackets. They stay inside the subscript expression, so they
            // cannot append a second column definition.
            b'[' if dialect == SqlFragmentDialect::Postgres => brackets += 1,
            b']' if dialect == SqlFragmentDialect::Postgres => {
                if brackets == 0 {
                    return false;
                }
                brackets -= 1;
            }
            b'(' => parens += 1,
            b')' => {
                if parens == 0 {
                    return false;
                }
                parens -= 1;
            }
            b',' if parens == 0 && brackets == 0 => return false,
            b';' => return false,
            b'-' if bytes.get(index + 1) == Some(&b'-') => return false,
            b'/' if bytes.get(index + 1) == Some(&b'*') => return false,
            b'*' if bytes.get(index + 1) == Some(&b'/') => return false,
            byte if byte.is_ascii_control() && !byte.is_ascii_whitespace() => return false,
            _ => {}
        }
        index += 1;
    }
    parens == 0 && brackets == 0
}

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

/// PostgreSQL string literal that stays inside one token no matter how the
/// server sets `standard_conforming_strings`: `E'...'` always processes
/// backslash escapes, so `\` must be doubled before quotes are doubled.
/// A plain `'...'` literal would let a trailing `\` escape the closing quote
/// on servers that disable standard conforming strings.
pub(crate) fn postgres_string_literal(value: &str) -> String {
    format!("E'{}'", value.replace('\\', "\\\\").replace('\'', "''"))
}

/// Canonical referential action for a foreign key, or `None` when server
/// metadata is not one of the SQL-standard actions. `ON DELETE` / `ON UPDATE`
/// text is spliced into generated DDL / ALTER TABLE statements, so anything
/// else must fail closed instead of being written verbatim.
pub(crate) fn canonical_fk_action(value: &str) -> Option<&'static str> {
    match value.trim().to_ascii_uppercase().as_str() {
        "" | "NO ACTION" => Some("NO ACTION"),
        "RESTRICT" => Some("RESTRICT"),
        "CASCADE" => Some("CASCADE"),
        "SET NULL" => Some("SET NULL"),
        "SET DEFAULT" => Some("SET DEFAULT"),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn postgres_literal_cannot_be_ended_by_backslash_or_quote() {
        assert_eq!(postgres_string_literal("normal"), "E'normal'");
        assert_eq!(postgres_string_literal("O'Reilly"), "E'O''Reilly'");
        // With standard_conforming_strings = off, a plain literal ending in
        // `\` would escape the closing quote; the E-string doubles it.
        assert_eq!(postgres_string_literal("a\\"), "E'a\\\\'");
        assert_eq!(
            postgres_string_literal("a\\'; DROP TABLE victim; --"),
            "E'a\\\\''; DROP TABLE victim; --'"
        );
    }

    #[test]
    fn fragment_rejects_escape_string_quote_parity_injection() {
        // PostgreSQL reads `\'` as an escaped quote, then the next quote ends
        // the E-string, so the trailing DROP is a second statement. A scanner
        // that does not apply E-string escapes mistakes `''` for a doubled
        // quote and classifies the whole payload as one string.
        let hostile = r"E'\''; DROP TABLE victim; --'";
        assert!(!is_safe_sql_fragment(
            hostile,
            SqlFragmentDialect::Postgres
        ));
        // The same parity trick uses a plain literal on servers with
        // standard_conforming_strings = off.
        let hostile_plain = r"'a\''; DROP TABLE victim; --'";
        assert!(!is_safe_sql_fragment(
            hostile_plain,
            SqlFragmentDialect::Postgres
        ));
    }

    #[test]
    fn fragment_rejects_mysql_backslash_quote_parity_injection() {
        // Default sql_mode hides the DROP inside the string, while
        // NO_BACKSLASH_ESCAPES ends the string after `a\` and executes it.
        let hostile = r"'a\'; DROP TABLE victim; --'";
        assert!(!is_safe_sql_fragment(hostile, SqlFragmentDialect::MySql));
    }

    #[test]
    fn fragment_allows_ordinary_escaped_literals() {
        assert!(is_safe_sql_fragment(
            "E'it''s'",
            SqlFragmentDialect::Postgres
        ));
        assert!(is_safe_sql_fragment(
            r"nextval('public.items_id_seq'::regclass)",
            SqlFragmentDialect::Postgres
        ));
        assert!(is_safe_sql_fragment(
            "ARRAY[1, 2]",
            SqlFragmentDialect::Postgres
        ));
        assert!(is_safe_sql_fragment(r"'a\\b'", SqlFragmentDialect::MySql));
    }

    #[test]
    fn fragment_still_rejects_unbalanced_postgres_brackets() {
        assert!(!is_safe_sql_fragment(
            "ARRAY[1, 2",
            SqlFragmentDialect::Postgres
        ));
        assert!(!is_safe_sql_fragment(
            "ARRAY1]",
            SqlFragmentDialect::Postgres
        ));
    }

    #[test]
    fn fk_actions_are_limited_to_the_standard_set() {
        assert_eq!(canonical_fk_action(" cascade "), Some("CASCADE"));
        assert_eq!(canonical_fk_action(""), Some("NO ACTION"));
        assert_eq!(canonical_fk_action("No Action"), Some("NO ACTION"));
        assert_eq!(canonical_fk_action("SET NULL"), Some("SET NULL"));
        assert_eq!(canonical_fk_action("RESTRICT"), Some("RESTRICT"));
        assert_eq!(canonical_fk_action("SET DEFAULT"), Some("SET DEFAULT"));
        assert_eq!(
            canonical_fk_action("CASCADE; DROP TABLE victim; --"),
            None
        );
        assert_eq!(canonical_fk_action("CASCADE ON UPDATE CASCADE"), None);
    }
}

pub use driver::DatabaseDriver;
pub use driver::DatabaseSession;
pub use mysql::MySqlDriver;
pub use postgres::PostgresDriver;
pub use sqlite::SqliteDriver;
