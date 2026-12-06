//! Translation values, placeholders and the helpers every crate shares (PLAN.md section 7).

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;

/// A platform L10nKit imports from and exports to. `Sheet` (CSV/Excel) is a hand-off format for
/// translators, not an app platform: keys' platform scopes and name overrides never apply to it.
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Platform {
    Ios,
    Android,
    Kmp,
    Flutter,
    Json,
    Web,
    Sheet,
}

impl Platform {
    pub const ALL: [Platform; 7] = [
        Platform::Ios,
        Platform::Android,
        Platform::Kmp,
        Platform::Flutter,
        Platform::Json,
        Platform::Web,
        Platform::Sheet,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            Platform::Ios => "ios",
            Platform::Android => "android",
            Platform::Kmp => "kmp",
            Platform::Flutter => "flutter",
            Platform::Json => "json",
            Platform::Web => "web",
            Platform::Sheet => "sheet",
        }
    }

    /// True for the platforms apps load strings from (everything but the spreadsheet).
    pub fn is_app(self) -> bool {
        self != Platform::Sheet
    }

    pub fn parse(s: &str) -> Option<Platform> {
        Platform::ALL.into_iter().find(|p| p.as_str() == s)
    }
}

/// One cell value.
///
/// Serializes exactly as PLAN.md 7.1 describes:
/// - text: a JSON string with neutral `{name}` placeholders,
/// - plural: `{"plural":{"one":"…","other":"…"},"arg":"count"}`,
/// - raw: `{"raw":{"format":"xcstrings","data":…}}`.
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
// The rename only names the type in generated TypeScript; untagged JSON is unaffected.
#[serde(untagged, rename = "CellValue")]
pub enum Value {
    Text(String),
    Plural {
        plural: BTreeMap<String, String>,
        #[serde(default = "default_plural_arg")]
        arg: String,
    },
    Raw {
        raw: RawValue,
    },
}

#[cfg_attr(feature = "specta", derive(specta::Type))]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RawValue {
    pub format: String,
    #[cfg_attr(feature = "specta", specta(type = specta_typescript::Unknown))]
    pub data: serde_json::Value,
}

pub fn default_plural_arg() -> String {
    "count".to_string()
}

/// The CLDR plural categories plus the exact selectors, in display order.
pub const PLURAL_KEYS: [&str; 9] = [
    "=0", "=1", "=2", "zero", "one", "two", "few", "many", "other",
];

impl Value {
    pub fn text(s: impl Into<String>) -> Value {
        Value::Text(s.into())
    }

    /// True for an empty string or a plural whose forms are all empty.
    pub fn is_empty(&self) -> bool {
        match self {
            Value::Text(s) => s.is_empty(),
            Value::Plural { plural, .. } => plural.values().all(|s| s.is_empty()),
            Value::Raw { .. } => false,
        }
    }

    /// The set of neutral placeholder names used anywhere in the value, sorted and deduplicated.
    /// For a plural, the selector argument counts as used. Raw values report none.
    pub fn placeholder_set(&self) -> Vec<String> {
        let mut names: Vec<String> = match self {
            Value::Text(s) => placeholders(s),
            Value::Plural { plural, arg } => {
                let mut v: Vec<String> = plural.values().flat_map(|s| placeholders(s)).collect();
                v.push(arg.clone());
                v
            }
            Value::Raw { .. } => Vec::new(),
        };
        names.sort();
        names.dedup();
        names
    }

    /// Plain text for search and display: the text, or the plural forms joined by newlines.
    pub fn search_text(&self) -> String {
        match self {
            Value::Text(s) => s.clone(),
            Value::Plural { plural, .. } => plural.values().cloned().collect::<Vec<_>>().join("\n"),
            Value::Raw { raw } => format!("[{}]", raw.format),
        }
    }
}

/// Neutral placeholder names in a text, in order of appearance (duplicates kept).
///
/// `{name}` is a placeholder when `name` is an identifier (`[A-Za-z_][A-Za-z0-9_]*`).
/// `{{` and `}}` are literal braces. Any other brace is literal text.
pub fn placeholders(text: &str) -> Vec<String> {
    tokens(text)
        .into_iter()
        .filter_map(|t| match t {
            Token::Placeholder(n) => Some(n.to_string()),
            Token::Literal(_) => None,
        })
        .collect()
}

/// A piece of a neutral text.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Token<'a> {
    /// Literal text with `{{`/`}}` already unescaped is NOT done here: the slice is the raw source.
    Literal(&'a str),
    Placeholder(&'a str),
}

/// Splits a neutral text into literal runs and placeholders. Literal slices keep `{{`/`}}` escapes;
/// use [`unescape_braces`] on them.
pub fn tokens(text: &str) -> Vec<Token<'_>> {
    let bytes = text.as_bytes();
    let mut out = Vec::new();
    let mut lit_start = 0;
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'{' if bytes.get(i + 1) == Some(&b'{') => i += 2,
            b'}' if bytes.get(i + 1) == Some(&b'}') => i += 2,
            b'{' => {
                let start = i + 1;
                let mut j = start;
                while j < bytes.len() && (bytes[j].is_ascii_alphanumeric() || bytes[j] == b'_') {
                    j += 1;
                }
                let valid = j > start
                    && j < bytes.len()
                    && bytes[j] == b'}'
                    && !bytes[start].is_ascii_digit();
                if valid {
                    if lit_start < i {
                        out.push(Token::Literal(&text[lit_start..i]));
                    }
                    out.push(Token::Placeholder(&text[start..j]));
                    i = j + 1;
                    lit_start = i;
                } else {
                    i += 1;
                }
            }
            _ => i += 1,
        }
    }
    if lit_start < bytes.len() {
        out.push(Token::Literal(&text[lit_start..]));
    }
    out
}

/// Turns `{{` into `{` and `}}` into `}`.
pub fn unescape_braces(s: &str) -> String {
    s.replace("{{", "{").replace("}}", "}")
}

/// Turns `{` into `{{` and `}` into `}}`, for literal text going into a neutral value.
pub fn escape_braces(s: &str) -> String {
    s.replace('{', "{{").replace('}', "}}")
}

/// Placeholder type (PLAN.md 7.2).
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum PlaceholderType {
    #[default]
    String,
    Int,
    Float,
    Other,
}

/// One entry of a key's ordered placeholder table. The position in the list is the argument position.
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Placeholder {
    pub name: String,
    #[serde(rename = "type", default)]
    pub ty: PlaceholderType,
    /// Exact original specifier per platform, e.g. `{"ios":"%lld","android":"%1$d"}`.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub spec: BTreeMap<Platform, String>,
    /// Format-specific metadata kept for round trips (for example ARB placeholder attributes).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "specta", specta(type = Option<specta_typescript::Unknown>))]
    pub extra: Option<serde_json::Value>,
}

/// JSON with object keys sorted and no whitespace, independent of serde_json's map ordering features.
pub fn canonical_json(v: &serde_json::Value) -> String {
    let mut out = String::new();
    write_canonical(v, &mut out);
    out
}

fn write_canonical(v: &serde_json::Value, out: &mut String) {
    match v {
        serde_json::Value::Object(map) => {
            let mut entries: Vec<_> = map.iter().collect();
            entries.sort_by(|a, b| a.0.cmp(b.0));
            out.push('{');
            for (i, (k, val)) in entries.into_iter().enumerate() {
                if i > 0 {
                    out.push(',');
                }
                out.push_str(&serde_json::Value::String(k.clone()).to_string());
                out.push(':');
                write_canonical(val, out);
            }
            out.push('}');
        }
        serde_json::Value::Array(items) => {
            out.push('[');
            for (i, item) in items.iter().enumerate() {
                if i > 0 {
                    out.push(',');
                }
                write_canonical(item, out);
            }
            out.push(']');
        }
        other => out.push_str(&other.to_string()),
    }
}

/// `src` hash: first 8 bytes (hex) of SHA-256 over the canonical JSON of the source value.
pub fn src_hash(source: &Value) -> String {
    let json = serde_json::to_value(source).expect("value serializes");
    let digest = Sha256::digest(canonical_json(&json).as_bytes());
    hex::encode(&digest[..8])
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn value_serde_shapes() {
        let t: Value = serde_json::from_value(json!("Hi {name}")).unwrap();
        assert_eq!(t, Value::text("Hi {name}"));
        let p: Value = serde_json::from_value(
            json!({"plural":{"one":"{count} item","other":"{count} items"}}),
        )
        .unwrap();
        assert!(matches!(&p, Value::Plural { arg, .. } if arg == "count"));
        assert_eq!(serde_json::to_value(&p).unwrap()["arg"], "count");
        let r: Value =
            serde_json::from_value(json!({"raw":{"format":"xcstrings","data":{"a":1}}})).unwrap();
        assert!(matches!(r, Value::Raw { .. }));
    }

    #[test]
    fn placeholder_scanning() {
        assert_eq!(
            placeholders("Hi {name}, {{literal}} {count}!"),
            vec!["name", "count"]
        );
        assert_eq!(placeholders("{ not } {1x} {a b} {"), Vec::<String>::new());
        assert_eq!(placeholders("{{{x}}}"), vec!["x"]);
        assert_eq!(placeholders("{a}{b}"), vec!["a", "b"]);
    }

    #[test]
    fn plural_placeholder_set_includes_arg() {
        let v = Value::Plural {
            plural: BTreeMap::from([
                ("one".into(), "One file in {dir}".into()),
                ("other".into(), "{count} files".into()),
            ]),
            arg: "count".into(),
        };
        assert_eq!(v.placeholder_set(), vec!["count", "dir"]);
    }

    #[test]
    fn canonical_json_sorts_keys() {
        assert_eq!(
            canonical_json(&json!({"b":1,"a":{"d":[1,"x"],"c":null}})),
            r#"{"a":{"c":null,"d":[1,"x"]},"b":1}"#
        );
        assert_eq!(src_hash(&Value::text("Home")).len(), 16);
    }
}
