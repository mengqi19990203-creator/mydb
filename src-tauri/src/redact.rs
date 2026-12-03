//! Redaction of credential literals before SQL is persisted in execution
//! history or shown outside the editor.
//!
//! This is a persistence/display scrub, not an authorization boundary: the
//! statement sent to the database is never modified. Only the copy stored in
//! `history.json` (SQL text and error message) is masked, so a password typed
//! into `CREATE USER ... IDENTIFIED BY '...'` does not stay on disk in clear
//! text.
//!
//! The scanner is deliberately dialect-agnostic: it tokenizes comments,
//! string literals and quoted identifiers, then masks the value that follows
//! `IDENTIFIED BY` / `IDENTIFIED WITH ... AS` and the password literal of
//! `CREATE` / `ALTER` `USER` / `ROLE` and `SET PASSWORD` statements. Ordinary
//! queries such as `SELECT password FROM users` are left untouched.

#[derive(Debug, Clone, PartialEq)]
enum TokenKind {
    Word(String),
    /// Quoted identifier content span within the original SQL.
    QuotedIdent {
        start: usize,
        end: usize,
    },
    /// String literal content span within the original SQL.
    StringLiteral {
        start: usize,
        end: usize,
    },
    Punct(u8),
}

#[derive(Debug, Clone)]
struct Token {
    kind: TokenKind,
}

fn tokenize(sql: &str) -> Vec<Token> {
    let bytes = sql.as_bytes();
    let mut tokens = Vec::new();
    let mut index = 0usize;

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

        match byte {
            b'\'' | b'"' | b'`' => {
                let quote = byte;
                let content_start = index + 1;
                let mut content_end = bytes.len();
                index += 1;
                while index < bytes.len() {
                    // MySQL treats both quote styles as string delimiters and
                    // allows backslash escapes there; PostgreSQL doubles the
                    // quote instead. Accepting both cannot hide a credential
                    // from the scan, it can only make the literal longer.
                    if quote != b'`' && bytes[index] == b'\\' {
                        index += 2;
                        continue;
                    }
                    if bytes[index] == quote {
                        content_end = index;
                        if bytes.get(index + 1) == Some(&quote) {
                            index += 2;
                            continue;
                        }
                        index += 1;
                        break;
                    }
                    index += 1;
                }
                let content_end = content_end.min(bytes.len());
                let kind = if quote == b'\'' {
                    TokenKind::StringLiteral {
                        start: content_start,
                        end: content_end,
                    }
                } else {
                    TokenKind::QuotedIdent {
                        start: content_start,
                        end: content_end,
                    }
                };
                tokens.push(Token { kind });
            }
            b'[' => {
                // SQLite accepts `[name]` as a quoted identifier.
                let content_start = index + 1;
                let mut content_end = bytes.len();
                index += 1;
                while index < bytes.len() {
                    if bytes[index] == b']' {
                        content_end = index;
                        index += 1;
                        break;
                    }
                    index += 1;
                }
                tokens.push(Token {
                    kind: TokenKind::QuotedIdent {
                        start: content_start,
                        end: content_end.min(bytes.len()),
                    },
                });
            }
            b'$' => {
                if let Some((content_start, content_end, end)) = dollar_quote(bytes, index) {
                    tokens.push(Token {
                        kind: TokenKind::StringLiteral {
                            start: content_start,
                            end: content_end,
                        },
                    });
                    index = end;
                } else {
                    tokens.push(Token {
                        kind: TokenKind::Punct(b'$'),
                    });
                    index += 1;
                }
            }
            _ if byte.is_ascii_alphanumeric() || byte == b'_' => {
                let start = index;
                while index < bytes.len()
                    && (bytes[index].is_ascii_alphanumeric() || bytes[index] == b'_')
                {
                    index += 1;
                }
                tokens.push(Token {
                    kind: TokenKind::Word(sql[start..index].to_ascii_lowercase()),
                });
            }
            _ => {
                tokens.push(Token {
                    kind: TokenKind::Punct(byte),
                });
                index += 1;
            }
        }
    }

    tokens
}

/// Returns `(content_start, content_end, token_end)` when `start` opens a
/// PostgreSQL dollar-quoted string such as `$$...$$` or `$tag$...$tag$`.
/// `$1` placeholders are not strings and fall through.
fn dollar_quote(bytes: &[u8], start: usize) -> Option<(usize, usize, usize)> {
    let mut index = start + 1;
    let tag_start = index;
    while index < bytes.len() && (bytes[index].is_ascii_alphanumeric() || bytes[index] == b'_') {
        index += 1;
    }
    if index >= bytes.len() || bytes[index] != b'$' {
        return None;
    }
    if index > tag_start && !(bytes[tag_start].is_ascii_alphabetic() || bytes[tag_start] == b'_') {
        return None;
    }
    let tag = &bytes[tag_start..index];
    let content_start = index + 1;
    let mut cursor = content_start;
    while cursor < bytes.len() {
        if bytes[cursor] == b'$' {
            let mut close = cursor + 1;
            let close_tag_start = close;
            while close < bytes.len()
                && (bytes[close].is_ascii_alphanumeric() || bytes[close] == b'_')
            {
                close += 1;
            }
            if close < bytes.len() && bytes[close] == b'$' && &bytes[close_tag_start..close] == tag
            {
                return Some((content_start, cursor, close + 1));
            }
        }
        cursor += 1;
    }
    None
}

fn word(token: &Token) -> Option<&str> {
    match &token.kind {
        TokenKind::Word(value) => Some(value.as_str()),
        _ => None,
    }
}

fn is_word(token: &Token, expected: &str) -> bool {
    word(token) == Some(expected)
}

/// Returns the content span of the first quoted value, skipping MySQL-style
/// introducers such as `_utf8mb4'...'` or `E'...'`.
fn credential_value(tokens: &[Token], mut index: usize) -> Option<(usize, usize)> {
    for _ in 0..3 {
        let token = tokens.get(index)?;
        match &token.kind {
            TokenKind::Word(value)
                if value.starts_with('_') || matches!(value.as_str(), "n" | "e" | "b" | "x") =>
            {
                index += 1;
            }
            TokenKind::StringLiteral { start, end } | TokenKind::QuotedIdent { start, end } => {
                return Some((*start, *end));
            }
            _ => return None,
        }
    }
    None
}

fn is_credential_statement(tokens: &[Token]) -> bool {
    let mut leading = tokens.iter().filter_map(word);
    let first = leading.next();
    let second = leading.next();
    (matches!(first, Some("create") | Some("alter"))
        && matches!(second, Some("user") | Some("role")))
        || (first == Some("set") && second == Some("password"))
}

fn credential_literals(tokens: &[Token]) -> Vec<(usize, usize)> {
    let mut spans = Vec::new();

    // `IDENTIFIED BY '...'` (MySQL), optionally `IDENTIFIED WITH plugin BY`
    // or `IDENTIFIED WITH plugin AS 'hash'`. The sequence is unambiguous, so
    // it is recognized regardless of the leading statement keyword.
    for (index, token) in tokens.iter().enumerate() {
        if !is_word(token, "identified") {
            continue;
        }
        let mut cursor = index + 1;
        let mut value = None;
        while cursor < tokens.len() && cursor <= index + 6 {
            if is_word(&tokens[cursor], "by") || is_word(&tokens[cursor], "as") {
                value = credential_value(tokens, cursor + 1);
                break;
            }
            if matches!(tokens[cursor].kind, TokenKind::Punct(b';')) {
                break;
            }
            cursor += 1;
        }
        if let Some(span) = value {
            spans.push(span);
        }
    }

    // `PASSWORD '...'`, `PASSWORD = '...'`, `PASSWORD('...')` and the
    // MySQL `PASSWORD FOR user = '...'` form. Only credential-changing
    // statements are considered so a query like
    // `SELECT * FROM users WHERE password = 'x'` keeps its history entry.
    if is_credential_statement(tokens) {
        for (index, token) in tokens.iter().enumerate() {
            if !is_word(token, "password") {
                continue;
            }
            match tokens.get(index + 1).map(|item| &item.kind) {
                Some(TokenKind::Punct(b'=')) | Some(TokenKind::Punct(b'(')) => {
                    if let Some(span) = credential_value(tokens, index + 2) {
                        spans.push(span);
                    }
                }
                Some(TokenKind::Word(value)) if value.as_str() == "for" => {
                    let mut cursor = index + 2;
                    let mut depth = 0usize;
                    while cursor < tokens.len() {
                        match &tokens[cursor].kind {
                            TokenKind::Punct(b'(') => depth += 1,
                            TokenKind::Punct(b')') => depth = depth.saturating_sub(1),
                            TokenKind::Punct(b';') if depth == 0 => break,
                            TokenKind::Punct(b'=') if depth == 0 => {
                                if let Some(span) = credential_value(tokens, cursor + 1) {
                                    spans.push(span);
                                }
                                break;
                            }
                            _ => {}
                        }
                        cursor += 1;
                    }
                }
                _ => {
                    if let Some(span) = credential_value(tokens, index + 1) {
                        spans.push(span);
                    }
                }
            }
        }
    }

    spans
}

/// Masks credential literals in `sql` with `***`, keeping quotes and
/// statement structure intact.
pub fn redact_sql_secrets(sql: &str) -> String {
    let tokens = tokenize(sql);
    let mut spans = credential_literals(&tokens);
    if spans.is_empty() {
        return sql.to_string();
    }
    spans.retain(|(start, end)| start <= end && *end <= sql.len());
    spans.sort_unstable();
    spans.dedup();

    let mut output = String::with_capacity(sql.len());
    let mut cursor = 0usize;
    for (start, end) in spans {
        if start < cursor {
            continue;
        }
        output.push_str(&sql[cursor..start]);
        output.push_str("***");
        cursor = end;
    }
    output.push_str(&sql[cursor..]);
    output
}

/// Error messages from some servers echo the offending SQL fragment, which
/// can include a password. Truncate at the credential keyword instead of
/// trying to parse the driver's nested quoting.
pub fn redact_error_secrets(error: &str) -> String {
    let lower = error.to_ascii_lowercase();
    for marker in ["identified by", "identified with", "set password"] {
        if let Some(index) = lower.find(marker) {
            let prefix = error[..index].trim_end();
            if prefix.is_empty() {
                return "[凭据已隐藏]".to_string();
            }
            return format!("{prefix} [凭据已隐藏]");
        }
    }
    redact_sql_secrets(error)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn masks_mysql_create_user_password() {
        let sql = "CREATE USER 'app'@'%' IDENTIFIED BY 's3cret'";
        let redacted = redact_sql_secrets(sql);
        assert_eq!(redacted, "CREATE USER 'app'@'%' IDENTIFIED BY '***'");
        assert!(!redacted.contains("s3cret"));
    }

    #[test]
    fn masks_alter_user_plugin_password() {
        assert_eq!(
            redact_sql_secrets(
                "ALTER USER 'app'@'%' IDENTIFIED WITH caching_sha2_password BY 'n3w'"
            ),
            "ALTER USER 'app'@'%' IDENTIFIED WITH caching_sha2_password BY '***'"
        );
        assert_eq!(
            redact_sql_secrets(
                "CREATE USER 'app'@'%' IDENTIFIED WITH sha256_password AS '$A$hash'"
            ),
            "CREATE USER 'app'@'%' IDENTIFIED WITH sha256_password AS '***'"
        );
    }

    #[test]
    fn masks_set_password_forms() {
        assert_eq!(
            redact_sql_secrets("SET PASSWORD FOR 'app'@'%' = 's3cret'"),
            "SET PASSWORD FOR 'app'@'%' = '***'"
        );
        assert_eq!(
            redact_sql_secrets("SET PASSWORD = PASSWORD('s3cret')"),
            "SET PASSWORD = PASSWORD('***')"
        );
    }

    #[test]
    fn masks_postgres_role_password_and_dollar_quote() {
        assert_eq!(
            redact_sql_secrets("ALTER ROLE app PASSWORD 's3cret'"),
            "ALTER ROLE app PASSWORD '***'"
        );
        assert_eq!(
            redact_sql_secrets("CREATE ROLE app PASSWORD $$s3cret$$"),
            "CREATE ROLE app PASSWORD $$***$$"
        );
        assert_eq!(
            redact_sql_secrets("CREATE ROLE app PASSWORD $tag$s3cret$tag$"),
            "CREATE ROLE app PASSWORD $tag$***$tag$"
        );
    }

    #[test]
    fn masks_charset_introducer_and_comments_are_ignored() {
        assert_eq!(
            redact_sql_secrets("CREATE USER u IDENTIFIED BY _utf8mb4'p@ss'"),
            "CREATE USER u IDENTIFIED BY _utf8mb4'***'"
        );
        assert_eq!(
            redact_sql_secrets("CREATE USER u IDENTIFIED BY 'p' -- old value"),
            "CREATE USER u IDENTIFIED BY '***' -- old value"
        );
    }

    #[test]
    fn leaves_ordinary_queries_alone() {
        for sql in [
            "SELECT password FROM users",
            "SELECT * FROM users WHERE password = 'x'",
            "SELECT 'CREATE USER x IDENTIFIED BY ''p'''",
            "UPDATE users SET password = 'x' WHERE id = 1",
            "-- IDENTIFIED BY 'secret'\nSELECT 1",
        ] {
            assert_eq!(redact_sql_secrets(sql), sql);
        }
    }

    #[test]
    fn redacts_errors_that_echo_credentials() {
        let error =
            "Error 1064: You have an error in your SQL syntax near 'IDENTIFIED BY 's3cret'' at line 1";
        let redacted = redact_error_secrets(error);
        assert!(!redacted.contains("s3cret"));
        assert!(redacted.contains("凭据已隐藏"));
    }

    #[test]
    fn keeps_unrelated_errors() {
        let error = "Access denied for user 'root'@'localhost' (using password: YES)";
        assert_eq!(redact_error_secrets(error), error);
    }
}
