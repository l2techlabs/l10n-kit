//! printf-style placeholders (iOS, Android, Compose) ↔ neutral `{name}` placeholders.
//!
//! Import names arguments `arg1`, `arg2`, … by position and a plural's count `count`; the exact
//! specifier goes into `Placeholder.spec`. A literal `%` is written `%%` only in strings that have
//! at least one specifier, matching Xcode and Android (strings without arguments are not
//! formatted). Compose never treats `%%` specially.

use l10nkit_core::value::{Token, escape_braces, tokens, unescape_braces};
use l10nkit_core::{Placeholder, PlaceholderType, Platform, Value};
use std::collections::BTreeMap;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Dialect {
    Ios,
    Android,
    /// Compose Multiplatform: only `%<n>$s` and `%<n>$d`, always positional.
    Compose,
}

impl Dialect {
    pub fn platform(self) -> Platform {
        match self {
            Dialect::Ios => Platform::Ios,
            Dialect::Android => Platform::Android,
            Dialect::Compose => Platform::Kmp,
        }
    }
    fn escapes_percent(self) -> bool {
        self != Dialect::Compose
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Spec {
    pub pos: usize,
    pub text: String,
    pub explicit: bool,
    pub ty: PlaceholderType,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Piece {
    Lit(String),
    Spec(Spec),
}

/// Splits a format string. Literal pieces keep `%%` as written.
pub fn parse(s: &str, d: Dialect) -> Vec<Piece> {
    let mut out = Vec::new();
    let mut lit_start = 0;
    let mut seq = 0;
    let b = s.as_bytes();
    let mut i = 0;
    while i < b.len() {
        if b[i] != b'%' {
            i += 1;
            continue;
        }
        if let Some((len, pos, ty)) = scan(&s[i..], d) {
            if lit_start < i {
                out.push(Piece::Lit(s[lit_start..i].to_string()));
            }
            let explicit = pos.is_some();
            let pos = pos.unwrap_or_else(|| {
                seq += 1;
                seq
            });
            out.push(Piece::Spec(Spec {
                pos,
                text: s[i..i + len].to_string(),
                explicit,
                ty,
            }));
            i += len;
            lit_start = i;
        } else if b.get(i + 1) == Some(&b'%') {
            i += 2;
        } else {
            i += 1;
        }
    }
    if lit_start < b.len() {
        out.push(Piece::Lit(s[lit_start..].to_string()));
    }
    out
}

/// Length, explicit position and type of the specifier at the start of `s` (which starts with `%`).
fn scan(s: &str, d: Dialect) -> Option<(usize, Option<usize>, PlaceholderType)> {
    let b = s.as_bytes();
    let mut j = 1;
    let digits = |mut k: usize| {
        while k < b.len() && b[k].is_ascii_digit() {
            k += 1;
        }
        k
    };
    let mut pos = None;
    let k = digits(j);
    if k > j && k - j <= 3 && b.get(k) == Some(&b'$') {
        pos = s[j..k].parse::<usize>().ok().filter(|p| *p > 0);
        pos?;
        j = k + 1;
    }
    if d == Dialect::Compose {
        pos?;
        return match b.get(j) {
            Some(b's') => Some((j + 1, pos, PlaceholderType::String)),
            Some(b'd') => Some((j + 1, pos, PlaceholderType::Int)),
            _ => None,
        };
    }
    let flags: &[u8] = if d == Dialect::Ios {
        b"-+#0'"
    } else {
        b"-+#0,("
    };
    while j < b.len() && flags.contains(&b[j]) {
        j += 1;
    }
    j = digits(j);
    if b.get(j) == Some(&b'.') {
        j = digits(j + 1);
    }
    if d == Dialect::Ios {
        for m in ["hh", "ll", "h", "l", "q", "L", "z", "t", "j"] {
            if s[j..].starts_with(m) {
                j += m.len();
                break;
            }
        }
    }
    let c = *b.get(j)?;
    let ty = match (d, c) {
        (Dialect::Ios, b'@') => PlaceholderType::String,
        (_, b's' | b'S') => {
            if d == Dialect::Ios {
                PlaceholderType::Other
            } else {
                PlaceholderType::String
            }
        }
        (Dialect::Ios, b'd' | b'D' | b'i' | b'u' | b'U' | b'x' | b'X' | b'o' | b'O') => {
            PlaceholderType::Int
        }
        (Dialect::Android, b'd' | b'x' | b'X' | b'o') => PlaceholderType::Int,
        (Dialect::Ios, b'f' | b'F' | b'e' | b'E' | b'g' | b'G' | b'a' | b'A') => {
            PlaceholderType::Float
        }
        (Dialect::Android, b'f' | b'e' | b'E' | b'g' | b'G' | b'a' | b'A') => {
            PlaceholderType::Float
        }
        (Dialect::Ios, b'c' | b'C' | b'p') => PlaceholderType::Other,
        (Dialect::Android, b'c' | b'C' | b'b' | b'B' | b'h' | b'H') => PlaceholderType::Other,
        (Dialect::Android, b't' | b'T') => {
            let n = *b.get(j + 1)?;
            if !b"HIklMSLNpzZsQBbhAaCYyjmdeRTrDFc".contains(&n) {
                return None;
            }
            j += 1;
            PlaceholderType::Other
        }
        _ => return None,
    };
    Some((j + 1, pos, ty))
}

fn has_spec(pieces: &[Piece]) -> bool {
    pieces.iter().any(|p| matches!(p, Piece::Spec(_)))
}

/// Neutral text for parsed pieces; `name(pos)` names each argument.
pub fn to_neutral(pieces: &[Piece], d: Dialect, name: &dyn Fn(usize) -> String) -> String {
    let fmt = has_spec(pieces) && d.escapes_percent();
    let mut out = String::new();
    for p in pieces {
        match p {
            Piece::Lit(s) if fmt => out.push_str(&escape_braces(&s.replace("%%", "%"))),
            Piece::Lit(s) => out.push_str(&escape_braces(s)),
            Piece::Spec(s) => {
                out.push('{');
                out.push_str(&name(s.pos));
                out.push('}');
            }
        }
    }
    out
}

/// Format string for a neutral text. `table` must contain every placeholder the text uses (see
/// `effective_table`); unknown names are written literally.
pub fn render(text: &str, table: &[Placeholder], d: Dialect) -> String {
    let platform = d.platform();
    let toks = tokens(text);
    let idx = |n: &str| table.iter().position(|p| p.name == n);
    let used: Vec<usize> = toks
        .iter()
        .filter_map(|t| match t {
            Token::Placeholder(n) => idx(n),
            Token::Literal(_) => None,
        })
        .collect();
    let sequential = used.iter().enumerate().all(|(i, p)| *p == i);
    let own = |p: usize| table[p].spec.get(&platform);
    let all_own = used.iter().all(|&p| own(p).is_some());
    let any_explicit = used.iter().any(|&p| own(p).is_some_and(|s| bare(s).1));
    let positional =
        d == Dialect::Compose || !sequential || any_explicit || (!all_own && table.len() >= 2);
    let escape = !used.is_empty() && d.escapes_percent();
    let mut out = String::new();
    for t in toks {
        match t {
            Token::Literal(l) => {
                let l = unescape_braces(l);
                if escape {
                    out.push_str(&l.replace('%', "%%"));
                } else {
                    out.push_str(&l);
                }
            }
            Token::Placeholder(n) => match idx(n) {
                Some(p) => out.push_str(&spec_for(&table[p], p + 1, d, positional)),
                None => {
                    out.push('{');
                    out.push_str(n);
                    out.push('}');
                }
            },
        }
    }
    out
}

/// `%1$@` → (`%@`, true).
fn bare(spec: &str) -> (String, bool) {
    let b = spec.as_bytes();
    let mut k = 1;
    while k < b.len() && b[k].is_ascii_digit() {
        k += 1;
    }
    if k > 1 && b.get(k) == Some(&b'$') {
        (format!("%{}", &spec[k + 1..]), true)
    } else {
        (spec.to_string(), false)
    }
}

fn spec_for(ph: &Placeholder, pos: usize, d: Dialect, positional: bool) -> String {
    let platform = d.platform();
    let b = match ph.spec.get(&platform) {
        Some(s) if s.len() >= 2 && s.starts_with('%') => bare(s).0,
        _ => default_spec(ph, d),
    };
    if positional {
        format!("%{pos}${}", &b[1..])
    } else {
        b
    }
}

/// PLAN 7.2 defaults. Floats borrow flags, width and precision (`%.2f`) from another printf
/// platform's specifier when there is one.
fn default_spec(ph: &Placeholder, d: Dialect) -> String {
    match (d, ph.ty) {
        (Dialect::Compose, PlaceholderType::Int) => "%d".into(),
        (Dialect::Compose, _) => "%s".into(),
        (Dialect::Ios, PlaceholderType::Int) => "%lld".into(),
        (Dialect::Android, PlaceholderType::Int) => "%d".into(),
        (Dialect::Ios, PlaceholderType::String | PlaceholderType::Other) => "%@".into(),
        (Dialect::Android, PlaceholderType::String | PlaceholderType::Other) => "%s".into(),
        (_, PlaceholderType::Float) => {
            for p in [Platform::Ios, Platform::Android] {
                if let Some(s) = ph
                    .spec
                    .get(&p)
                    .filter(|s| s.len() >= 2 && s.starts_with('%'))
                {
                    let b = bare(s).0;
                    if b.len() < 2 {
                        continue;
                    }
                    let last = b.chars().last().unwrap_or('f');
                    let body = &b[1..b.len() - last.len_utf8()];
                    if "fFeEgGaA".contains(last)
                        && body
                            .bytes()
                            .all(|c| c.is_ascii_digit() || b"-+#0.".contains(&c))
                    {
                        return b;
                    }
                }
            }
            "%f".into()
        }
    }
}

/// An original string from a printf file, before conversion.
pub enum Src {
    Text(String),
    /// Not a format string (Android `formatted="false"`): braces escaped, nothing else.
    Literal(String),
    Plural(BTreeMap<String, String>),
}

/// Builds the placeholder table from `cells` (source locale first) and converts every cell.
pub fn build(d: Dialect, cells: &[&Src]) -> (Vec<Placeholder>, Vec<Value>) {
    let platform = d.platform();
    let parsed: Vec<Vec<Vec<Piece>>> = cells
        .iter()
        .map(|c| match c {
            Src::Text(s) => vec![parse(s, d)],
            Src::Literal(_) => vec![],
            Src::Plural(f) => f.values().map(|s| parse(s, d)).collect(),
        })
        .collect();
    let mut table: Vec<Option<Placeholder>> = Vec::new();
    let ensure = |table: &mut Vec<Option<Placeholder>>, pos: usize, name: String, spec: &Spec| {
        if pos > 99 {
            return;
        }
        if table.len() < pos {
            table.resize(pos, None);
        }
        let slot = &mut table[pos - 1];
        match slot {
            None => {
                *slot = Some(Placeholder {
                    name,
                    ty: spec.ty,
                    spec: BTreeMap::from([(platform, spec.text.clone())]),
                    extra: None,
                })
            }
            Some(p) => {
                p.spec.entry(platform).or_insert_with(|| spec.text.clone());
            }
        }
    };
    let mut selectors = Vec::new();
    for (cell, forms) in cells.iter().zip(&parsed) {
        let sel = match cell {
            Src::Plural(f) => selector(f, d),
            _ => None,
        };
        if let Some(s) = &sel {
            ensure(&mut table, s.pos, "count".into(), s);
        }
        selectors.push(sel);
        for pieces in forms {
            for p in pieces {
                if let Piece::Spec(s) = p {
                    ensure(&mut table, s.pos, format!("arg{}", s.pos), s);
                }
            }
        }
    }
    let table: Vec<Placeholder> = table
        .into_iter()
        .enumerate()
        .map(|(i, p)| {
            p.unwrap_or_else(|| Placeholder {
                name: format!("arg{}", i + 1),
                ty: PlaceholderType::String,
                spec: BTreeMap::new(),
                extra: None,
            })
        })
        .collect();
    let name = |pos: usize| {
        table
            .get(pos - 1)
            .map(|p| p.name.clone())
            .unwrap_or_else(|| format!("arg{pos}"))
    };
    let values = cells
        .iter()
        .zip(selectors)
        .map(|(c, sel)| match c {
            Src::Text(s) => Value::Text(to_neutral(&parse(s, d), d, &name)),
            Src::Literal(s) => Value::Text(escape_braces(s)),
            Src::Plural(f) => Value::Plural {
                plural: f
                    .iter()
                    .map(|(k, s)| (k.clone(), to_neutral(&parse(s, d), d, &name)))
                    .collect(),
                arg: sel.map(|s| name(s.pos)).unwrap_or_else(|| "count".into()),
            },
        })
        .collect();
    (table, values)
}

/// The plural's count: the first integer specifier, looking at `other` first.
fn selector(forms: &BTreeMap<String, String>, d: Dialect) -> Option<Spec> {
    let mut order: Vec<&String> = forms.get("other").into_iter().collect();
    order.extend(forms.iter().filter(|(k, _)| *k != "other").map(|(_, v)| v));
    order.into_iter().find_map(|s| {
        parse(s, d).into_iter().find_map(|p| match p {
            Piece::Spec(s) if s.ty == PlaceholderType::Int => Some(s),
            _ => None,
        })
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ph(name: &str, ty: PlaceholderType, spec: &[(Platform, &str)]) -> Placeholder {
        Placeholder {
            name: name.into(),
            ty,
            spec: spec.iter().map(|(p, s)| (*p, s.to_string())).collect(),
            extra: None,
        }
    }

    #[test]
    fn parses_and_renders() {
        let (t, v) = build(
            Dialect::Ios,
            &[
                &Src::Text("%1$@ shared %2$@".into()),
                &Src::Text("%2$@ par %1$@".into()),
            ],
        );
        assert_eq!(v[0], Value::text("{arg1} shared {arg2}"));
        assert_eq!(v[1], Value::text("{arg2} par {arg1}"));
        assert_eq!(
            render("{arg2} par {arg1}", &t, Dialect::Ios),
            "%2$@ par %1$@"
        );
        assert_eq!(
            render("{arg2} par {arg1}", &t, Dialect::Android),
            "%2$s par %1$s"
        );
        let (t, v) = build(Dialect::Ios, &[&Src::Text("%lld%% done {x}".into())]);
        assert_eq!(v[0], Value::text("{arg1}% done {{x}}"));
        assert_eq!(
            render("{arg1}% done {{x}}", &t, Dialect::Ios),
            "%lld%% done {x}"
        );
        assert_eq!(render("{arg1}% done", &t, Dialect::Android), "%d%% done");
        assert_eq!(render("{arg1}% done", &t, Dialect::Compose), "%1$d% done");
        let (_, v) = build(Dialect::Ios, &[&Src::Text("Save 50% today".into())]);
        assert_eq!(v[0], Value::text("Save 50% today"));
        let t = vec![ph(
            "price",
            PlaceholderType::Float,
            &[(Platform::Ios, "%.2f")],
        )];
        assert_eq!(render("{price}", &t, Dialect::Android), "%.2f");
        assert_eq!(render("{price}", &t, Dialect::Compose), "%1$s");
    }

    #[test]
    fn plural_count() {
        let f = BTreeMap::from([
            ("one".to_string(), "One file".to_string()),
            ("other".into(), "%d files".into()),
        ]);
        let (t, v) = build(Dialect::Android, &[&Src::Plural(f)]);
        assert_eq!(t[0].name, "count");
        assert!(
            matches!(&v[0], Value::Plural { arg, plural } if arg == "count" && plural["other"] == "{count} files")
        );
    }
}
