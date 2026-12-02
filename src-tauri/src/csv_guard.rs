//! Spreadsheet formula-injection (CWE-1236) protection for CSV exports.
//!
//! A malicious value such as `=HYPERLINK("http://evil")` or an old DDE
//! payload (`+cmd|' /C calc'!A0`) is executed when the exported file is
//! opened in Excel / Numbers / LibreOffice. Such text is prefixed with an
//! apostrophe so spreadsheets keep it as text.
//!
//! Only textual values are touched; JSON numbers and numeric-looking text
//! (`+8613800138000`, `-5`, `1.5`) stay unchanged so common phone numbers and
//! negative numbers keep their original form.

use serde_json::Value;

fn is_plain_number(text: &str) -> bool {
    let rest = text.strip_prefix(['+', '-']).unwrap_or(text);
    let (integer, fraction) = match rest.split_once('.') {
        Some((integer, fraction)) => (integer, Some(fraction)),
        None => (rest, None),
    };
    let digits = |part: &str| !part.is_empty() && part.bytes().all(|byte| byte.is_ascii_digit());
    digits(integer) && fraction.map_or(true, digits)
}

fn guard_formula_text(text: &str) -> Option<String> {
    let first = text.chars().next()?;
    if !matches!(first, '=' | '+' | '-' | '@' | '\t' | '\r') {
        return None;
    }
    if is_plain_number(text) {
        return None;
    }
    Some(format!("'{text}"))
}

pub(crate) fn guard_plain_text(text: &str, enabled: bool) -> String {
    if enabled {
        if let Some(guarded) = guard_formula_text(text) {
            return guarded;
        }
    }
    text.to_string()
}

/// Text to write into a CSV cell for one JSON value.
pub(crate) fn csv_text(value: &Value, formula_guard: bool) -> String {
    match value {
        Value::Null => String::new(),
        Value::Bool(flag) => flag.to_string(),
        Value::Number(number) => number.to_string(),
        Value::String(text) => guard_plain_text(text, formula_guard),
        other => other.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn guards_formula_payloads() {
        for payload in [
            "=1+1",
            "=HYPERLINK(\"http://evil\")",
            "@SUM(A1)",
            "+cmd|' /C calc'!A0",
            "-cmd|' /C calc'!A0",
            "\t=1+1",
            "\r=1+1",
        ] {
            assert_eq!(
                guard_plain_text(payload, true),
                format!("'{payload}"),
                "{payload}"
            );
        }
    }

    #[test]
    fn leaves_numbers_and_ordinary_text_alone() {
        for text in [
            "+8613800138000",
            "-5",
            "+1.5",
            "1.5",
            "hello",
            "",
        ] {
            assert_eq!(guard_plain_text(text, true), text, "{text}");
        }
        assert_eq!(guard_plain_text("=1+1", false), "=1+1");
    }

    #[test]
    fn only_guards_string_values() {
        assert_eq!(csv_text(&json!(-5), true), "-5");
        assert_eq!(csv_text(&json!(1.5), true), "1.5");
        assert_eq!(csv_text(&json!(true), true), "true");
        assert_eq!(csv_text(&json!(null), true), "");
        assert_eq!(csv_text(&json!("+8613800138000"), true), "+8613800138000");
        assert_eq!(csv_text(&json!("=1+1"), true), "'=1+1");
        assert_eq!(csv_text(&json!({"a": 1}), true), "{\"a\":1}");
    }
}
