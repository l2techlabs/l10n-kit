//! The ICU MessageFormat subset shared by ARB and JSON: text with `{name}` placeholders, or one
//! top-level `{n, plural, =0{…} one{…} other{…}}` that is the whole message. Everything else
//! (select, nested plurals, text around a plural, offsets) is "complex" and imported raw.
//!
//! Literal braces are written `'{'` and `'}'` (ICU quoting; Flutter needs `use-escaping: true`).
//! Other apostrophes are literal text. `#` inside a plural form imports as `{arg}`.

use l10nkit_core::Value;
use l10nkit_core::value::{PLURAL_KEYS, Token, tokens, unescape_braces};
use std::collections::BTreeMap;

#[derive(Debug, PartialEq)]
pub enum Msg {
    Text(String),
    Plural {
        arg: String,
        forms: BTreeMap<String, String>,
    },
    Complex,
}

pub fn parse(s: &str) -> Msg {
    let c: Vec<char> = s.chars().collect();
    if c.first() == Some(&'{')
        && let Some((arg, forms, end)) = plural(&c, 0)
        && end == c.len()
    {
        return Msg::Plural { arg, forms };
    }
    match text(&c, 0, None) {
        Some((t, end)) if end == c.len() => Msg::Text(t),
        _ => Msg::Complex,
    }
}

fn ws(c: &[char], mut i: usize) -> usize {
    while i < c.len() && c[i].is_whitespace() {
        i += 1;
    }
    i
}

fn ident(c: &[char], i: usize) -> Option<(String, usize)> {
    let first = *c.get(i)?;
    if !(first.is_ascii_alphabetic() || first == '_') {
        return None;
    }
    let mut j = i + 1;
    while j < c.len() && (c[j].is_ascii_alphanumeric() || c[j] == '_') {
        j += 1;
    }
    Some((c[i..j].iter().collect(), j))
}

/// Neutral text up to the end (`arg` None) or up to a closing `}` (inside a plural form; the
/// returned index points at it).
fn text(c: &[char], mut i: usize, arg: Option<&str>) -> Option<(String, usize)> {
    let mut out = String::new();
    loop {
        let Some(&ch) = c.get(i) else {
            return arg.is_none().then_some((out, i));
        };
        match ch {
            '\'' if matches!(c.get(i + 1), Some('{' | '}' | '#'))
                && c.get(i + 2) == Some(&'\'') =>
            {
                match c[i + 1] {
                    '{' => out.push_str("{{"),
                    '}' => out.push_str("}}"),
                    _ => out.push('#'),
                }
                i += 3;
            }
            '{' => {
                let (name, j) = ident(c, ws(c, i + 1))?;
                let j = ws(c, j);
                if c.get(j) != Some(&'}') {
                    return None;
                }
                out.push('{');
                out.push_str(&name);
                out.push('}');
                i = j + 1;
            }
            '}' => return arg.is_some().then_some((out, i)),
            '#' if arg.is_some() => {
                out.push('{');
                out.push_str(arg.unwrap_or("count"));
                out.push('}');
                i += 1;
            }
            _ => {
                out.push(ch);
                i += 1;
            }
        }
    }
}

type PluralParse = (String, BTreeMap<String, String>, usize);

fn plural(c: &[char], i: usize) -> Option<PluralParse> {
    let (arg, j) = ident(c, ws(c, i + 1))?;
    let mut j = ws(c, j);
    for word in [",", "plural", ","] {
        let w: Vec<char> = word.chars().collect();
        if c.get(j..j + w.len())? != w.as_slice() {
            return None;
        }
        j = ws(c, j + w.len());
    }
    let mut forms = BTreeMap::new();
    loop {
        j = ws(c, j);
        match c.get(j)? {
            '}' if !forms.is_empty() => return Some((arg, forms, j + 1)),
            _ => {
                let start = j;
                if c[j] == '=' {
                    j += 1;
                }
                while j < c.len() && c[j].is_ascii_alphanumeric() {
                    j += 1;
                }
                let sel: String = c[start..j].iter().collect();
                if !PLURAL_KEYS.contains(&sel.as_str()) || forms.contains_key(&sel) {
                    return None;
                }
                j = ws(c, j);
                if c.get(j) != Some(&'{') {
                    return None;
                }
                let (form, k) = text(c, j + 1, Some(&arg))?;
                forms.insert(sel, form);
                j = k + 1;
            }
        }
    }
}

fn literal(s: &str, in_plural: bool, out: &mut String) {
    for ch in unescape_braces(s).chars() {
        match ch {
            '{' => out.push_str("'{'"),
            '}' => out.push_str("'}'"),
            '#' if in_plural => out.push_str("'#'"),
            _ => out.push(ch),
        }
    }
}

fn render_text(neutral: &str, in_plural: bool, out: &mut String) {
    for t in tokens(neutral) {
        match t {
            Token::Literal(l) => literal(l, in_plural, out),
            Token::Placeholder(n) => {
                out.push('{');
                out.push_str(n);
                out.push('}');
            }
        }
    }
}

/// ICU string for a text or plural value; `None` for raw values.
pub fn render(v: &Value) -> Option<String> {
    let mut out = String::new();
    match v {
        Value::Text(s) => render_text(s, false, &mut out),
        Value::Plural { plural, arg } => {
            out.push('{');
            out.push_str(arg);
            out.push_str(", plural,");
            for (k, s) in crate::plural_order(plural) {
                out.push(' ');
                out.push_str(k);
                out.push('{');
                render_text(s, true, &mut out);
                out.push('}');
            }
            out.push('}');
        }
        Value::Raw { .. } => return None,
    }
    Some(out)
}

/// True when the value contains a literal brace (needs ICU quoting).
pub fn has_literal_braces(v: &Value) -> bool {
    let lit = |s: &str| {
        tokens(s)
            .iter()
            .any(|t| matches!(t, Token::Literal(l) if unescape_braces(l).contains(['{', '}'])))
    };
    match v {
        Value::Text(s) => lit(s),
        Value::Plural { plural, .. } => plural.values().any(|s| lit(s)),
        Value::Raw { .. } => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn icu() {
        assert_eq!(parse("Hi {name}!"), Msg::Text("Hi {name}!".into()));
        assert_eq!(parse("a '{'b'}'"), Msg::Text("a {{b}}".into()));
        let p = parse("{count, plural, =0{No items} one{# item} other{{count} items}}");
        let Msg::Plural { arg, forms } = p else {
            panic!()
        };
        assert_eq!(arg, "count");
        assert_eq!(forms["one"], "{count} item");
        assert_eq!(forms["=0"], "No items");
        assert_eq!(parse("{g, select, a{x} other{y}}"), Msg::Complex);
        assert_eq!(
            parse("You have {n, plural, one{# item} other{# items}}"),
            Msg::Complex
        );
        assert_eq!(parse("unbalanced }"), Msg::Complex);
        let v = Value::Plural {
            plural: BTreeMap::from([
                ("=0".into(), "None".into()),
                ("other".into(), "{count} items".into()),
            ]),
            arg: "count".into(),
        };
        assert_eq!(
            render(&v).unwrap(),
            "{count, plural, =0{None} other{{count} items}}"
        );
        assert_eq!(render(&Value::text("{{x}}")).unwrap(), "'{'x'}'");
    }
}
