//! Per-platform key names (PLAN 7.4).

use l10nkit_core::Platform;
use std::collections::HashMap;

#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum NameError {
    #[error("`{0}` cannot be made a valid key name for this platform")]
    Invalid(String),
    #[error("`{0}` is used by more than one key")]
    Collision(String),
}

const JAVA_KOTLIN: &[&str] = &[
    "abstract",
    "as",
    "assert",
    "boolean",
    "break",
    "byte",
    "case",
    "catch",
    "char",
    "class",
    "const",
    "continue",
    "default",
    "do",
    "double",
    "else",
    "enum",
    "extends",
    "false",
    "final",
    "finally",
    "float",
    "for",
    "fun",
    "goto",
    "if",
    "implements",
    "import",
    "in",
    "instanceof",
    "int",
    "interface",
    "is",
    "long",
    "native",
    "new",
    "null",
    "object",
    "package",
    "private",
    "protected",
    "public",
    "return",
    "short",
    "static",
    "strictfp",
    "super",
    "switch",
    "synchronized",
    "this",
    "throw",
    "throws",
    "transient",
    "true",
    "try",
    "typealias",
    "typeof",
    "val",
    "var",
    "void",
    "volatile",
    "when",
    "while",
];

const DART: &[&str] = &[
    "assert", "break", "case", "catch", "class", "const", "continue", "default", "do", "else",
    "enum", "extends", "false", "final", "finally", "for", "if", "in", "is", "new", "null",
    "rethrow", "return", "super", "switch", "this", "throw", "true", "try", "var", "void", "while",
    "with",
];

/// Resolves the name each key gets on `platform`. `names[i].1` is the key's override for that
/// platform. iOS, JSON and Web keep names as they are; Android and KMP use a `snake_case`
/// identifier; Flutter a `lowerCamelCase` identifier. Sheet always uses the key's own name (the
/// spreadsheet is matched back by it), so overrides are ignored there. Invalid names and every name involved in a collision are
/// `Err`.
pub fn resolve_names(
    platform: Platform,
    names: &[(&str, Option<&str>)],
) -> Vec<Result<String, NameError>> {
    let mut out: Vec<Result<String, NameError>> = names
        .iter()
        .map(|(name, ovr)| match ovr {
            _ if platform == Platform::Sheet => Ok(name.to_string()),
            Some(o) if valid(platform, o) => Ok(o.to_string()),
            Some(o) => Err(NameError::Invalid(o.to_string())),
            None => transform(platform, name).ok_or_else(|| NameError::Invalid(name.to_string())),
        })
        .collect();
    let mut count: HashMap<String, usize> = HashMap::new();
    for n in out.iter().flatten() {
        *count.entry(n.clone()).or_default() += 1;
    }
    for r in &mut out {
        if let Ok(n) = r
            && count[n.as_str()] > 1
        {
            *r = Err(NameError::Collision(n.clone()));
        }
    }
    out
}

fn valid(platform: Platform, name: &str) -> bool {
    let b = name.as_bytes();
    match platform {
        Platform::Ios | Platform::Json | Platform::Web => !name.is_empty(),
        Platform::Sheet => true,
        Platform::Android | Platform::Kmp => {
            !b.is_empty()
                && (b[0].is_ascii_alphabetic() || b[0] == b'_')
                && b.iter()
                    .all(|c| c.is_ascii_alphanumeric() || *c == b'_' || *c == b'.')
                && !JAVA_KOTLIN.contains(&name)
        }
        Platform::Flutter => {
            !b.is_empty()
                && b[0].is_ascii_alphabetic()
                && b.iter().all(|c| c.is_ascii_alphanumeric() || *c == b'_')
                && !DART.contains(&name)
        }
    }
}

fn transform(platform: Platform, name: &str) -> Option<String> {
    let out = match platform {
        Platform::Ios | Platform::Json | Platform::Web | Platform::Sheet => name.to_string(),
        Platform::Android | Platform::Kmp => words(name)?.join("_"),
        Platform::Flutter => {
            let mut s = String::new();
            for (i, w) in words(name)?.into_iter().enumerate() {
                if i == 0 {
                    s.push_str(&w);
                } else {
                    let mut c = w.chars();
                    if let Some(f) = c.next() {
                        s.push(f.to_ascii_uppercase());
                        s.push_str(c.as_str());
                    }
                }
            }
            s
        }
    };
    valid(platform, &out).then_some(out)
}

/// Lowercase ASCII words: split on non-alphanumerics and camelCase boundaries. `None` when the
/// name has non-ASCII letters or digits, which have no faithful identifier spelling.
fn words(name: &str) -> Option<Vec<String>> {
    let chars: Vec<char> = name.chars().collect();
    let mut out = Vec::new();
    let mut cur = String::new();
    for (i, &c) in chars.iter().enumerate() {
        if !c.is_ascii() && c.is_alphanumeric() {
            return None;
        }
        if !c.is_ascii_alphanumeric() {
            if !cur.is_empty() {
                out.push(std::mem::take(&mut cur));
            }
            continue;
        }
        if c.is_ascii_uppercase() && !cur.is_empty() {
            let prev = chars[i - 1];
            let next_lower = chars.get(i + 1).is_some_and(|n| n.is_ascii_lowercase());
            if prev.is_ascii_lowercase()
                || prev.is_ascii_digit()
                || (prev.is_ascii_uppercase() && next_lower)
            {
                out.push(std::mem::take(&mut cur));
            }
        }
        cur.push(c.to_ascii_lowercase());
    }
    if !cur.is_empty() {
        out.push(cur);
    }
    Some(out)
}
