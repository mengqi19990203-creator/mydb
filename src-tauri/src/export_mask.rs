//! Column masking for exports. Mirrors `src/lib/export-mask.ts` so a rule
//! behaves the same whether rows are masked in the webview or streamed by Rust
//! (table "all rows" exports and object-tree exports never pass through the
//! frontend, so they must be masked here).

use regex::Regex;
use serde::Deserialize;
use serde_json::Value;

const MAX_STARS: usize = 32;

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExportMaskRule {
    pub column: String,
    pub kind: String,
    #[serde(default)]
    pub keep_start: Option<usize>,
    #[serde(default)]
    pub keep_end: Option<usize>,
    #[serde(default)]
    pub mask_char: Option<String>,
    #[serde(default)]
    pub pattern: Option<String>,
    #[serde(default)]
    pub replacement: Option<String>,
}

#[derive(Debug, Clone, Copy)]
enum MaskKind {
    Full,
    Keep,
    Email,
    Phone,
    IdCard,
    BankCard,
    Name,
    Custom,
}

impl MaskKind {
    fn parse(kind: &str) -> Option<Self> {
        match kind {
            "full" => Some(Self::Full),
            "keep" => Some(Self::Keep),
            "email" => Some(Self::Email),
            "phone" => Some(Self::Phone),
            "idCard" => Some(Self::IdCard),
            "bankCard" => Some(Self::BankCard),
            "name" => Some(Self::Name),
            "custom" => Some(Self::Custom),
            _ => None,
        }
    }
}

#[derive(Debug)]
struct CompiledMask {
    kind: MaskKind,
    keep_start: usize,
    keep_end: usize,
    mask_char: char,
    regex: Option<Regex>,
    replacement: String,
}

fn clamp_keep(value: Option<usize>, fallback: usize) -> usize {
    value.unwrap_or(fallback).min(64)
}

impl CompiledMask {
    fn compile(rule: &ExportMaskRule) -> Result<Self, String> {
        let kind = MaskKind::parse(&rule.kind)
            .ok_or_else(|| format!("不支持的脱敏规则类型: {}", rule.kind))?;
        let mask_char = if rule.mask_char.as_deref() == Some("•") {
            '•'
        } else {
            '*'
        };
        let (regex, replacement) = if matches!(kind, MaskKind::Custom) {
            let pattern = rule.pattern.as_deref().unwrap_or("").trim();
            if pattern.is_empty() {
                return Err(format!("列 {} 的自定义脱敏正则不能为空", rule.column));
            }
            let regex = Regex::new(pattern)
                .map_err(|error| format!("列 {} 的脱敏正则无效: {error}", rule.column))?;
            (
                Some(regex),
                rule.replacement.clone().unwrap_or_else(|| "***".to_string()),
            )
        } else {
            (None, String::new())
        };
        Ok(Self {
            kind,
            keep_start: clamp_keep(rule.keep_start, 0),
            keep_end: clamp_keep(rule.keep_end, 4),
            mask_char,
            regex,
            replacement,
        })
    }

    fn stars(&self, count: usize) -> String {
        self.mask_char
            .to_string()
            .repeat(count.clamp(3, MAX_STARS))
    }

    fn apply_text(&self, text: &str) -> String {
        if text.is_empty() {
            return String::new();
        }
        let chars: Vec<char> = text.chars().collect();
        match self.kind {
            MaskKind::Full => "***".to_string(),
            MaskKind::Keep => {
                if chars.len() <= self.keep_start + self.keep_end {
                    return self.stars(chars.len());
                }
                let head: String = chars[..self.keep_start].iter().collect();
                let tail_len = self.keep_end.min(chars.len());
                let tail: String = chars[chars.len() - tail_len..].iter().collect();
                format!(
                    "{head}{}{tail}",
                    self.stars(chars.len() - self.keep_start - tail_len)
                )
            }
            MaskKind::Email => match text.rfind('@') {
                Some(at) if at > 0 => format!(
                    "{}***{}",
                    chars.first().copied().unwrap_or('*'),
                    &text[at..]
                ),
                _ => self.stars(chars.len()),
            },
            MaskKind::Phone => {
                if chars.len() >= 7 {
                    let head: String = chars[..3].iter().collect();
                    let tail: String = chars[chars.len() - 4..].iter().collect();
                    format!("{head}****{tail}")
                } else {
                    self.stars(chars.len())
                }
            }
            MaskKind::IdCard => {
                if chars.len() >= 8 {
                    let head: String = chars[..3].iter().collect();
                    let tail: String = chars[chars.len() - 4..].iter().collect();
                    format!("{head}********{tail}")
                } else {
                    self.stars(chars.len())
                }
            }
            MaskKind::BankCard => {
                let mut digits_left = 4usize;
                let mut saw_digit = false;
                let mut masked = chars.clone();
                for index in (0..masked.len()).rev() {
                    if !masked[index].is_ascii_digit() {
                        continue;
                    }
                    saw_digit = true;
                    if digits_left > 0 {
                        digits_left -= 1;
                    } else {
                        masked[index] = self.mask_char;
                    }
                }
                if saw_digit {
                    masked.into_iter().collect()
                } else {
                    self.stars(chars.len())
                }
            }
            MaskKind::Name => {
                if chars.len() <= 1 {
                    "***".to_string()
                } else {
                    format!(
                        "{}{}",
                        chars.first().copied().unwrap_or('*'),
                        self.stars(chars.len() - 1)
                    )
                }
            }
            MaskKind::Custom => match self.regex {
                Some(ref regex) => regex
                    .replace_all(text, self.replacement.as_str())
                    .into_owned(),
                None => text.to_string(),
            },
        }
    }

    fn apply_value(&self, value: &Value) -> Value {
        match value {
            Value::Null => Value::Null,
            Value::String(text) if text.is_empty() => Value::String(String::new()),
            Value::String(text) => Value::String(self.apply_text(text)),
            other => {
                let text = other.to_string();
                if text.is_empty() {
                    other.clone()
                } else {
                    Value::String(self.apply_text(&text))
                }
            }
        }
    }
}

/// Compiled rules keyed by the output column position. Rules for columns that
/// are not part of the export are ignored; invalid rules fail the export
/// instead of silently writing raw data.
#[derive(Debug, Default)]
pub struct ExportMasks {
    by_index: Vec<Option<CompiledMask>>,
}

impl ExportMasks {
    pub fn compile(
        columns: &[String],
        rules: Option<&[ExportMaskRule]>,
    ) -> Result<Self, String> {
        let Some(rules) = rules.filter(|rules| !rules.is_empty()) else {
            return Ok(Self::default());
        };
        let mut by_index: Vec<Option<CompiledMask>> = (0..columns.len()).map(|_| None).collect();
        let mut any = false;
        for rule in rules {
            let Some(index) = columns.iter().position(|column| column == &rule.column) else {
                continue;
            };
            by_index[index] = Some(CompiledMask::compile(rule)?);
            any = true;
        }
        if !any {
            return Ok(Self::default());
        }
        Ok(Self { by_index })
    }

    pub fn is_empty(&self) -> bool {
        self.by_index.iter().all(Option::is_none)
    }

    pub fn apply_to_owned(&self, mut row: Vec<Value>) -> Vec<Value> {
        if self.is_empty() {
            return row;
        }
        for (index, mask) in self.by_index.iter().enumerate() {
            let Some(mask) = mask else { continue };
            let Some(value) = row.get_mut(index) else {
                break;
            };
            *value = mask.apply_value(value);
        }
        row
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn rule(kind: &str) -> ExportMaskRule {
        ExportMaskRule {
            column: "value".to_string(),
            kind: kind.to_string(),
            keep_start: None,
            keep_end: None,
            mask_char: None,
            pattern: None,
            replacement: None,
        }
    }

    fn mask(value: Value, rule: &ExportMaskRule) -> Value {
        let columns = vec!["value".to_string()];
        let masks = ExportMasks::compile(&columns, Some(std::slice::from_ref(rule))).unwrap();
        masks.apply_to_owned(vec![value]).remove(0)
    }

    #[test]
    fn masks_whole_values_without_leaking_length() {
        assert_eq!(mask(json!("secret"), &rule("full")), json!("***"));
        assert_eq!(mask(json!(""), &rule("full")), json!(""));
        assert_eq!(mask(Value::Null, &rule("full")), Value::Null);
        assert_eq!(mask(json!(42), &rule("full")), json!("***"));
    }

    #[test]
    fn keeps_leading_and_trailing_characters() {
        let mut keep = rule("keep");
        keep.keep_start = Some(3);
        keep.keep_end = Some(4);
        assert_eq!(mask(json!("13800138000"), &keep), json!("138****8000"));
        keep.keep_start = Some(2);
        keep.keep_end = Some(2);
        assert_eq!(mask(json!("abc"), &keep), json!("***"));
        keep.keep_start = Some(1);
        keep.keep_end = Some(0);
        assert_eq!(mask(json!("秘密值"), &keep), json!("秘***"));
    }

    #[test]
    fn handles_builtin_patterns() {
        assert_eq!(
            mask(json!("alice@example.com"), &rule("email")),
            json!("a***@example.com")
        );
        assert_eq!(
            mask(json!("not-an-email"), &rule("email")),
            json!("************")
        );
        assert_eq!(
            mask(json!("13800138000"), &rule("phone")),
            json!("138****8000")
        );
        assert_eq!(
            mask(json!("110101199001011234"), &rule("idCard")),
            json!("110********1234")
        );
        assert_eq!(
            mask(json!("6222 0202 0000 1234"), &rule("bankCard")),
            json!("**** **** **** 1234")
        );
        assert_eq!(mask(json!("张三"), &rule("name")), json!("张***"));
        assert_eq!(mask(json!("A"), &rule("name")), json!("***"));
    }

    #[test]
    fn applies_custom_regexes() {
        let mut custom = rule("custom");
        custom.pattern = Some("[a-z0-9]{3}$".to_string());
        custom.replacement = Some("***".to_string());
        assert_eq!(mask(json!("key=abc123"), &custom), json!("key=abc***"));
    }

    #[test]
    fn rejects_invalid_custom_regexes() {
        let mut custom = rule("custom");
        custom.pattern = Some("(".to_string());
        let columns = vec!["value".to_string()];
        let error = ExportMasks::compile(&columns, Some(&[custom])).unwrap_err();
        assert!(error.contains("正则无效"), "{error}");
    }

    #[test]
    fn ignores_rules_for_missing_columns() {
        let columns = vec!["value".to_string()];
        let mut missing = rule("full");
        missing.column = "other".to_string();
        let masks = ExportMasks::compile(&columns, Some(&[missing])).unwrap();
        assert!(masks.is_empty());
    }

    #[test]
    fn applies_rules_by_output_position() {
        let columns = vec!["id".to_string(), "email".to_string()];
        let mut email = rule("email");
        email.column = "email".to_string();
        let masks = ExportMasks::compile(&columns, Some(&[email])).unwrap();
        let row = masks.apply_to_owned(vec![json!(1), json!("alice@example.com")]);
        assert_eq!(row, vec![json!(1), json!("a***@example.com")]);
    }
}
