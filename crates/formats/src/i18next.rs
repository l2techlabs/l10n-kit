//! i18next string syntax (the Web platform): `{{name}}` interpolation, every other brace literal.
//! Plurals are sibling keys (`<base>_one`, `<base>_other`), handled by the JSON layout in `json`.
//!
//! Formatted interpolation (`{{n, number}}`), unescaped interpolation (`{{- html}}`), dotted paths
//! (`{{user.name}}`) and unclosed `{{` are not modelled: such strings are imported raw. Nesting
//! (`$t(other.key)`) is plain text to L10nKit and is kept as written.

use l10nkit_core::value::{Token, escape_braces, tokens, unescape_braces};

/// The i18next plural suffixes, in CLDR order (i18next v21+, JSON format v4).
pub const PLURAL_SUFFIXES: [&str; 6] = ["zero", "one", "two", "few", "many", "other"];

fn is_ident(s: &str) -> bool {
    let b = s.as_bytes();
    !b.is_empty()
        && (b[0].is_ascii_alphabetic() || b[0] == b'_')
        && b.iter().all(|c| c.is_ascii_alphanumeric() || *c == b'_')
}

/// Neutral text for an i18next string; `None` when it uses syntax L10nKit does not model.
pub fn parse(s: &str) -> Option<String> {
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(i) = rest.find(['{', '}']) {
        out.push_str(&rest[..i]);
        let r = &rest[i..];
        if let Some(after) = r.strip_prefix("{{") {
            let end = after.find("}}")?;
            let name = after[..end].trim();
            if !is_ident(name) {
                return None;
            }
            out.push('{');
            out.push_str(name);
            out.push('}');
            rest = &after[end + 2..];
        } else {
            // A lone brace is literal text in i18next.
            out.push_str(if r.starts_with('{') { "{{" } else { "}}" });
            rest = &r[1..];
        }
    }
    out.push_str(rest);
    Some(out)
}

/// The neutral text with literal runs re-escaped, so equal meanings compare equal (a lone `{` in
/// a neutral value is literal, the same as `{{`).
fn normalized(neutral: &str) -> String {
    tokens(neutral)
        .into_iter()
        .map(|t| match t {
            Token::Literal(l) => escape_braces(&unescape_braces(l)),
            Token::Placeholder(n) => format!("{{{n}}}"),
        })
        .collect()
}

/// i18next string for a neutral text; `None` when i18next cannot say it (a literal brace right
/// next to a placeholder or another brace reads back as interpolation).
pub fn render(neutral: &str) -> Option<String> {
    let mut out = String::with_capacity(neutral.len() + 8);
    for t in tokens(neutral) {
        match t {
            Token::Literal(l) => out.push_str(&unescape_braces(l)),
            Token::Placeholder(n) => {
                out.push_str("{{");
                out.push_str(n);
                out.push_str("}}");
            }
        }
    }
    (parse(&out)? == normalized(neutral)).then_some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn i18next() {
        assert_eq!(parse("Hi {{name}}!").as_deref(), Some("Hi {name}!"));
        assert_eq!(parse("Hi {{ name }}").as_deref(), Some("Hi {name}"));
        assert_eq!(parse("a {b} c").as_deref(), Some("a {{b}} c"));
        assert_eq!(
            parse("$t(app.name) rocks").as_deref(),
            Some("$t(app.name) rocks")
        );
        assert_eq!(parse("{{n, number}}"), None);
        assert_eq!(parse("{{- html}}"), None);
        assert_eq!(parse("{{user.name}}"), None);
        assert_eq!(parse("open {{"), None);
        assert_eq!(render("Hi {name}!").as_deref(), Some("Hi {{name}}!"));
        assert_eq!(render("a {{b}} c").as_deref(), Some("a {b} c"));
        assert_eq!(render("a {b").as_deref(), Some("a {b"));
        // `{` before a placeholder would read back as `{{{name}}`.
        assert_eq!(render("{{{name}"), None);
        // A literal `{{` reads back as interpolation.
        assert_eq!(render("{{{{x}}}}"), None);
        for s in [
            "Hi {{name}}!",
            "a {b} c",
            "100% sure",
            "}} {",
            "{{count}} items",
        ] {
            let n = parse(s).unwrap();
            assert_eq!(render(&n).as_deref(), Some(s), "{s}");
        }
    }
}
