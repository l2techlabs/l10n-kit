//! Android `res/values[-qualifier]/<namespace>.xml` and Compose Multiplatform
//! `composeResources/values[-qualifier]/<namespace>.xml`.
//!
//! `<string>` and `<plurals>` are modelled; `<string-array>` and every other element are raw (the
//! element's XML, exported unchanged). A comment directly before an element (no blank line in
//! between) in the source-locale file is the key's `desc`. Layout (header, `<resources>` tag,
//! indentation, blank lines, other comments, attributes) is kept in `extra`, and each element's
//! original XML is a verbatim hint, so canonical files round-trip byte for byte.
//!
//! Text with child elements (`<b>`, `<xliff:g>`) is kept as an XML fragment: tags and entities
//! stay literally in the neutral value, only backslash escapes are decoded. Other text is fully
//! decoded (entities, CDATA, quotes, whitespace collapsing as aapt does).
//!
//! The `compose` dialect follows JetBrains' Compose Multiplatform resources documentation
//! (kotlinlang.org, "Using multiplatform resources") and the Gradle plugin source
//! (`PrepareComposeResources.kt`, `handleSpecialCharacters`; `StringResourcesUtils.kt`), checked
//! 2026-12:
//! - Files are read with a plain XML DOM parser (entities and CDATA decoded, child tags dropped
//!   from the text), not aapt. Only `\n`, `\t`, `\uXXXX` and `\\` are escapes. `'`, `"`, `@` and
//!   `?` need no backslash (one would show literally); quotes do not group, whitespace is kept
//!   as written. Inline markup is still kept as a fragment so files round-trip.
//! - Arguments are only `%<n>$s` and `%<n>$d` (no difference between them, no precision), so
//!   floats export as `%<n>$s` and every argument is positional. `%%` is not special.
//! - Locale qualifiers match Android (`values-pt-rBR`, `values-b+zh+Hans`). The legacy codes
//!   `iw`/`in`/`ji` are accepted on import but `he`/`id`/`yi` are written.

use crate::printf::{self, Src};
use crate::{
    Catalog, Cell, Entry, EntryOrder, ExportOptions, FormatError, InFile, OutFile, Warning,
    WarningKind, effective_table, export_names, extra_get, extra_set, hint, locales, raw_ok,
    sorted_locales, split_name, warn,
};
use l10nkit_core::value::unescape_braces;
use l10nkit_core::{Placeholder, Platform, RawValue, Value};
use quick_xml::Reader;
use quick_xml::events::{BytesStart, Event};
use serde_json::{Value as SJ, json};
use std::collections::BTreeMap;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Dialect {
    Android,
    Compose,
}

impl Dialect {
    fn platform(self) -> Platform {
        match self {
            Dialect::Android => Platform::Android,
            Dialect::Compose => Platform::Kmp,
        }
    }
    fn fmt(self) -> &'static str {
        self.platform().as_str()
    }
    fn printf(self) -> printf::Dialect {
        match self {
            Dialect::Android => printf::Dialect::Android,
            Dialect::Compose => printf::Dialect::Compose,
        }
    }
}

const NOT_STRINGS: &[&str] = &[
    "colors", "dimens", "styles", "themes", "attrs", "ids", "integers", "bools", "public",
];
const HEAD: &str = "<?xml version=\"1.0\" encoding=\"utf-8\"?>\n";
const INDENT: &str = "    ";
const XLIFF_NS: &str = "urn:oasis:names:tc:xliff:document:1.2";

pub fn is_candidate(path: &str, d: Dialect) -> bool {
    let segs: Vec<&str> = path.split('/').collect();
    if segs.len() < 2 {
        return false;
    }
    let (stem, ext) = split_name(path);
    if ext != "xml"
        || NOT_STRINGS.contains(&stem)
        || locales::from_values_dir(segs[segs.len() - 2]).is_none()
    {
        return false;
    }
    let under_compose = segs[..segs.len() - 2].contains(&"composeResources");
    match d {
        Dialect::Android => !under_compose,
        Dialect::Compose => under_compose || segs.len() == 2,
    }
}

// ---------- parsing ----------

struct Item {
    lead: String,
    raw: String,
    tag: String,
    attrs: Vec<(String, String, String)>,
    inner: String,
    markup: bool,
    children: Vec<(Option<String>, String, bool)>,
}

impl Item {
    fn attr(&self, k: &str) -> Option<&str> {
        self.attrs.iter().find(|a| a.0 == k).map(|a| a.1.as_str())
    }
}

struct Doc {
    head: String,
    open: String,
    items: Vec<Item>,
    tail: String,
    end: String,
}

fn attrs_of(e: &BytesStart) -> Result<Vec<(String, String, String)>, String> {
    let mut out = Vec::new();
    for a in e.attributes() {
        let a = a.map_err(|e| e.to_string())?;
        let k = a.key.as_ref().to_string();
        let raw = a.value.into_owned();
        out.push((k, xml_decode(&raw), raw));
    }
    Ok(out)
}

fn parse_doc(text: &str) -> Result<Doc, String> {
    let mut r = Reader::from_str(text);
    let mut pos = 0usize;
    let mut head = None;
    let mut open = String::new();
    let mut items = Vec::new();
    let mut last = 0usize;
    let mut tail = None;
    let mut end_rest = String::new();
    loop {
        let start = pos;
        let ev = r.read_event().map_err(|e| e.to_string())?;
        pos = r.buffer_position() as usize;
        let end = pos;
        match ev {
            Event::Eof => break,
            Event::Start(e) | Event::Empty(e) if tail.is_some() => {
                return Err(format!(
                    "element <{}> after </resources>",
                    e.name().as_ref()
                ));
            }
            Event::Start(e) if head.is_none() => {
                if e.name().as_ref() != "resources" {
                    return Err("root element is not <resources>".into());
                }
                head = Some(text[..start].to_string());
                open = text[start..end].to_string();
                last = end;
            }
            Event::Empty(_) if head.is_none() => {
                return Err("empty or unexpected root element".into());
            }
            Event::Start(e) => {
                let mut item = read_element(&mut r, &e, text, start, &mut pos)?;
                item.lead = text[last..start].to_string();
                last = pos;
                items.push(item);
            }
            Event::Empty(e) => {
                items.push(Item {
                    lead: text[last..start].to_string(),
                    raw: text[start..end].to_string(),
                    tag: e.name().as_ref().to_string(),
                    attrs: attrs_of(&e)?,
                    inner: String::new(),
                    markup: false,
                    children: Vec::new(),
                });
                last = end;
            }
            Event::End(_) if head.is_some() && tail.is_none() => {
                tail = Some(text[last..start].to_string());
                end_rest = text[end..].to_string();
            }
            _ => {}
        }
    }
    match (head, tail) {
        (Some(head), Some(tail)) => Ok(Doc {
            head,
            open,
            items,
            tail,
            end: end_rest,
        }),
        _ => Err("missing <resources> element".into()),
    }
}

fn read_element(
    r: &mut Reader<&[u8]>,
    e: &BytesStart,
    text: &str,
    start: usize,
    pos: &mut usize,
) -> Result<Item, String> {
    let tag = e.name().as_ref().to_string();
    let attrs = attrs_of(e)?;
    let inner_start = *pos;
    let has_items = tag == "plurals" || tag == "string-array";
    let mut depth = 1;
    let mut markup = false;
    let mut children = Vec::new();
    let mut child: Option<(Option<String>, usize, bool)> = None;
    loop {
        let s = *pos;
        let ev = r.read_event().map_err(|e| e.to_string())?;
        *pos = r.buffer_position() as usize;
        match ev {
            Event::Start(c) => {
                depth += 1;
                if depth == 2 && has_items && c.name().as_ref() == "item" {
                    let q = attrs_of(&c)?
                        .into_iter()
                        .find(|a| a.0 == "quantity")
                        .map(|a| a.1);
                    child = Some((q, *pos, false));
                } else {
                    markup = true;
                    if let Some(c) = child.as_mut() {
                        c.2 = true;
                    }
                }
            }
            Event::Empty(c) => {
                if depth == 1 && has_items && c.name().as_ref() == "item" {
                    let q = attrs_of(&c)?
                        .into_iter()
                        .find(|a| a.0 == "quantity")
                        .map(|a| a.1);
                    children.push((q, String::new(), false));
                } else {
                    markup = true;
                    if let Some(c) = child.as_mut() {
                        c.2 = true;
                    }
                }
            }
            Event::End(_) => {
                if depth == 2
                    && let Some((q, cs, m)) = child.take()
                {
                    children.push((q, text[cs..s].to_string(), m));
                }
                depth -= 1;
                if depth == 0 {
                    return Ok(Item {
                        lead: String::new(),
                        raw: text[start..*pos].to_string(),
                        tag,
                        attrs,
                        inner: text[inner_start..s].to_string(),
                        markup,
                        children,
                    });
                }
            }
            Event::Eof => return Err(format!("unclosed <{tag}>")),
            _ => {}
        }
    }
}

// ---------- text codecs ----------

/// XML text → characters: entities, CDATA, comments dropped. Unknown entities stay literal.
fn xml_decode(s: &str) -> String {
    let mut out = String::new();
    let mut rest = s;
    while let Some(i) = rest.find(['&', '<']) {
        out.push_str(&rest[..i]);
        rest = &rest[i..];
        if let Some(r) = rest.strip_prefix("<![CDATA[") {
            let j = r.find("]]>").unwrap_or(r.len());
            out.push_str(&r[..j]);
            rest = r.get(j + 3..).unwrap_or("");
        } else if let Some(r) = rest.strip_prefix("<!--") {
            let j = r.find("-->").map(|j| j + 3).unwrap_or(r.len());
            rest = &r[j..];
        } else if rest.starts_with('&')
            && let Some(j) = rest[..rest.len().min(12)].find(';')
            && let Some(c) = entity(&rest[1..j])
        {
            out.push(c);
            rest = &rest[j + 1..];
        } else {
            out.push_str(&rest[..1]);
            rest = &rest[1..];
        }
    }
    out.push_str(rest);
    out
}

fn entity(name: &str) -> Option<char> {
    match name {
        "lt" => Some('<'),
        "gt" => Some('>'),
        "amp" => Some('&'),
        "quot" => Some('"'),
        "apos" => Some('\''),
        _ => {
            let n = name.strip_prefix('#')?;
            let code = match n.strip_prefix(['x', 'X']) {
                Some(h) => u32::from_str_radix(h, 16).ok()?,
                None => n.parse().ok()?,
            };
            char::from_u32(code)
        }
    }
}

fn hex4(it: &mut std::iter::Peekable<std::str::Chars>) -> Option<char> {
    let mut s = String::new();
    for _ in 0..4 {
        let c = *it.peek()?;
        if !c.is_ascii_hexdigit() {
            return None;
        }
        s.push(c);
        it.next();
    }
    char::from_u32(u32::from_str_radix(&s, 16).ok()?)
}

/// aapt string processing: backslash escapes, `"` quoting, whitespace collapsing and trimming.
/// With `fragment`, only backslash escapes (text between tags of an XML fragment).
fn android_unescape(s: &str, fragment: bool) -> String {
    let mut out = String::new();
    let mut quoted = false;
    let mut ws_run = false;
    let mut it = s.chars().peekable();
    while let Some(c) = it.next() {
        match c {
            '\\' => {
                ws_run = false;
                match it.next() {
                    Some('n') => out.push('\n'),
                    Some('t') => out.push('\t'),
                    Some('u') => match hex4(&mut it) {
                        Some(ch) => out.push(ch),
                        None => out.push('u'),
                    },
                    Some(other) => out.push(other),
                    None => {}
                }
            }
            '"' if !fragment => {
                ws_run = false;
                quoted = !quoted;
            }
            ' ' | '\n' | '\t' | '\r' if !fragment && !quoted => {
                if !ws_run && !out.is_empty() {
                    out.push(' ');
                }
                ws_run = true;
            }
            _ => {
                ws_run = false;
                out.push(c);
            }
        }
    }
    if ws_run && out.ends_with(' ') {
        out.pop();
    }
    out
}

fn compose_unescape(s: &str) -> String {
    let mut out = String::new();
    let mut it = s.chars().peekable();
    while let Some(c) = it.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        match it.peek().copied() {
            Some('n') => {
                it.next();
                out.push('\n');
            }
            Some('t') => {
                it.next();
                out.push('\t');
            }
            Some('\\') => {
                it.next();
                out.push('\\');
            }
            Some('u') => {
                let mut probe = it.clone();
                probe.next();
                match hex4(&mut probe) {
                    Some(ch) => {
                        out.push(ch);
                        it = probe;
                    }
                    None => out.push('\\'),
                }
            }
            _ => out.push('\\'),
        }
    }
    out
}

fn decode(inner: &str, markup: bool, d: Dialect) -> String {
    match (d, markup) {
        (Dialect::Android, false) => android_unescape(&xml_decode(inner), false),
        (Dialect::Android, true) => map_text_segments(inner, |t| android_unescape(t, true)),
        (Dialect::Compose, false) => compose_unescape(&xml_decode(inner)),
        (Dialect::Compose, true) => map_text_segments(inner, compose_unescape),
    }
}

/// Applies `f` to the text between tags (`<…>`) of an XML fragment.
fn map_text_segments(s: &str, f: impl Fn(&str) -> String) -> String {
    let mut out = String::new();
    let mut rest = s;
    loop {
        let tag = rest.find('<').filter(|&i| {
            rest[i + 1..].starts_with(|c: char| c.is_ascii_alphabetic() || c == '/' || c == '!')
        });
        let Some(i) = tag else {
            out.push_str(&f(rest));
            return out;
        };
        out.push_str(&f(&rest[..i]));
        let close = if rest[i..].starts_with("<![CDATA[") {
            rest[i..].find("]]>").map(|j| i + j + 3)
        } else if rest[i..].starts_with("<!--") {
            rest[i..].find("-->").map(|j| i + j + 3)
        } else {
            rest[i..].find('>').map(|j| i + j + 1)
        };
        let j = close.unwrap_or(rest.len());
        out.push_str(&rest[i..j]);
        rest = &rest[j..];
    }
}

fn android_escape(s: &str, fragment: bool) -> String {
    let mut out = String::new();
    for (i, c) in s.chars().enumerate() {
        match c {
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\t' => out.push_str("\\t"),
            '\'' => out.push_str("\\'"),
            '"' => out.push_str("\\\""),
            '@' | '?' if i == 0 => {
                out.push('\\');
                out.push(c);
            }
            '&' if !fragment => out.push_str("&amp;"),
            '<' if !fragment => out.push_str("&lt;"),
            _ => out.push(c),
        }
    }
    let needs_quotes = !fragment && (s.starts_with(' ') || s.ends_with(' ') || s.contains("  "));
    if needs_quotes {
        format!("\"{out}\"")
    } else {
        out
    }
}

fn compose_escape(s: &str, fragment: bool) -> String {
    let mut out = String::new();
    for c in s.chars() {
        match c {
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\t' => out.push_str("\\t"),
            '&' if !fragment => out.push_str("&amp;"),
            '<' if !fragment => out.push_str("&lt;"),
            _ => out.push(c),
        }
    }
    out
}

fn encode(s: &str, markup: bool, d: Dialect) -> String {
    match (d, markup) {
        (Dialect::Android, false) => android_escape(s, false),
        (Dialect::Compose, false) => compose_escape(s, false),
        (Dialect::Android, true) => {
            let first = s.starts_with(['@', '?']);
            let body = map_text_segments(s, |t| {
                android_escape(t, true)
                    .replace("\\@", "@")
                    .replace("\\?", "?")
            });
            if first { format!("\\{body}") } else { body }
        }
        (Dialect::Compose, true) => map_text_segments(s, |t| compose_escape(t, true)),
    }
}

fn attr_escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('"', "&quot;")
}

// ---------- rendering ----------

struct Ctx<'a> {
    d: Dialect,
    indent: &'a str,
}

fn render_el(
    cx: &Ctx,
    name: &str,
    translate: bool,
    cell: &Cell,
    table: &[Placeholder],
    problems: &mut Vec<String>,
) -> Option<String> {
    let fmt = cx.d.fmt();
    let attrs = extra_get(&cell.extra, fmt, "attrs")
        .and_then(SJ::as_str)
        .unwrap_or("");
    let literal = attrs.contains("formatted=\"false\"");
    let markup = extra_get(&cell.extra, fmt, "markup") == Some(&SJ::Bool(true));
    let tr = if translate {
        ""
    } else {
        " translatable=\"false\""
    };
    let enc = |neutral: &str| {
        let s = if literal {
            unescape_braces(neutral)
        } else {
            printf::render(neutral, table, cx.d.printf())
        };
        encode(&s, markup, cx.d)
    };
    let name = attr_escape(name);
    match &cell.value {
        Value::Text(s) => Some(format!(
            "<string name=\"{name}\"{tr}{attrs}>{}</string>",
            enc(s)
        )),
        Value::Plural { plural, .. } => {
            let mut body = String::new();
            for (k, s) in crate::plural_order(plural) {
                if k.starts_with('=') {
                    problems.push(format!(
                        "plural form `{k}` has no Android equivalent; dropped"
                    ));
                    continue;
                }
                body.push_str(&format!(
                    "\n{0}{0}<item quantity=\"{k}\">{1}</item>",
                    cx.indent,
                    enc(s)
                ));
            }
            if body.is_empty() {
                problems.push("plural has no forms Android can express".into());
                return None;
            }
            Some(format!(
                "<plurals name=\"{name}\"{tr}{attrs}>{body}\n{}</plurals>",
                cx.indent
            ))
        }
        Value::Raw { raw } if raw.format == fmt => {
            raw.data.get("xml").and_then(SJ::as_str).map(str::to_string)
        }
        Value::Raw { .. } => None,
    }
}

fn comment(desc: &str) -> String {
    format!("<!-- {} -->", desc.replace("--", "- -"))
}

fn canonical_lead(indent: &str, desc: Option<&str>) -> String {
    match desc {
        Some(d) => format!("\n{indent}{}\n{indent}", comment(d)),
        None => format!("\n{indent}"),
    }
}

/// The comment directly before an element (no blank line in between).
fn lead_desc(lead: &str) -> Option<String> {
    let t = lead.trim_end();
    let between = &lead[t.len()..];
    if between.matches('\n').count() > 1 {
        return None;
    }
    let body = t.strip_suffix("-->")?;
    let start = body.rfind("<!--")?;
    Some(body[start + 4..].trim().to_string()).filter(|s| !s.is_empty())
}

// ---------- import ----------

struct LocDoc {
    loc: String,
    dir: String,
    doc: Doc,
}

pub fn import(
    d: Dialect,
    files: &[&InFile],
    source: Option<&str>,
    w: &mut Vec<Warning>,
) -> Result<Vec<Catalog>, FormatError> {
    let mut groups: BTreeMap<String, Vec<LocDoc>> = BTreeMap::new();
    for f in files {
        let segs: Vec<&str> = f.path.split('/').collect();
        let dir = segs[segs.len() - 2];
        let ns = split_name(&f.path).0.to_string();
        let loc = match locales::from_values_dir(dir) {
            Some(Some(l)) => l,
            Some(None) => source
                .ok_or_else(|| FormatError::MissingSourceLocale(f.path.clone()))?
                .to_string(),
            None => continue,
        };
        let text = match std::str::from_utf8(&f.bytes) {
            Ok(t) => t,
            Err(e) => {
                warn(
                    w,
                    &ns,
                    None,
                    Some(&loc),
                    WarningKind::Parse,
                    format!("{}: {e}", f.path),
                );
                continue;
            }
        };
        let doc = match parse_doc(text) {
            Ok(doc) => doc,
            Err(e) => {
                warn(
                    w,
                    &ns,
                    None,
                    Some(&loc),
                    WarningKind::Parse,
                    format!("{}: {e}", f.path),
                );
                continue;
            }
        };
        if !doc
            .items
            .iter()
            .any(|i| ["string", "plurals", "string-array"].contains(&i.tag.as_str()))
        {
            continue;
        }
        let g = groups.entry(ns.clone()).or_default();
        if g.iter().any(|x| x.loc == loc) {
            warn(
                w,
                &ns,
                None,
                Some(&loc),
                WarningKind::Skipped,
                format!("{}: a file for this locale was already read", f.path),
            );
            continue;
        }
        g.push(LocDoc {
            loc,
            dir: dir.to_string(),
            doc,
        });
    }
    let mut out = Vec::new();
    for (ns, mut docs) in groups {
        docs.sort_by_key(|x| (Some(x.loc.as_str()) != source, x.loc.clone()));
        out.push(import_ns(d, &ns, docs, source, w));
    }
    Ok(out)
}

fn import_ns(
    d: Dialect,
    ns: &str,
    mut docs: Vec<LocDoc>,
    source: Option<&str>,
    w: &mut Vec<Warning>,
) -> Catalog {
    let fmt = d.fmt();
    let mut cat_extra = None;
    let mut files_extra = serde_json::Map::new();
    let mut order = EntryOrder::default();
    let mut slots: Vec<Vec<(usize, usize)>> = Vec::new();
    for (di, ld) in docs.iter_mut().enumerate() {
        let is_source = Some(ld.loc.as_str()) == source;
        let indent = ld
            .doc
            .items
            .first()
            .map(|i| i.lead.rsplit('\n').next().unwrap_or("").to_string())
            .filter(|s| !s.is_empty() && s.trim().is_empty())
            .unwrap_or_else(|| INDENT.into());
        let mut fx = serde_json::Map::new();
        let canon_dir = locales::to_values_dir(
            if is_source { None } else { Some(&ld.loc) },
            d == Dialect::Android,
        );
        for (k, v, c) in [
            ("head", ld.doc.head.as_str(), HEAD),
            ("open", ld.doc.open.as_str(), "<resources>"),
            ("tail", ld.doc.tail.as_str(), "\n"),
            ("end", ld.doc.end.as_str(), "\n"),
            ("indent", indent.as_str(), INDENT),
            ("dir", ld.dir.as_str(), canon_dir.as_str()),
        ] {
            if v != c {
                fx.insert(k.into(), json!(v));
            }
        }
        if !fx.is_empty() {
            files_extra.insert(ld.loc.clone(), SJ::Object(fx));
        }
        // Unnamed and duplicate elements become layout text before the next element.
        let mut seen = std::collections::HashSet::new();
        let mut carry = String::new();
        let mut kept = Vec::new();
        for mut item in std::mem::take(&mut ld.doc.items) {
            item.lead = std::mem::take(&mut carry) + &item.lead;
            let name = item.attr("name").map(str::to_string);
            match name {
                Some(n) if seen.insert(n.clone()) => kept.push(item),
                other => {
                    let what = other
                        .map(|n| format!("duplicate `{n}`"))
                        .unwrap_or_else(|| "element without a name".into());
                    warn(
                        w,
                        ns,
                        None,
                        Some(&ld.loc),
                        WarningKind::Skipped,
                        format!("{what} kept as layout only"),
                    );
                    carry = item.lead + &item.raw;
                }
            }
        }
        ld.doc.tail = carry + &ld.doc.tail;
        if !ld.doc.tail.is_empty() && ld.doc.tail != "\n" {
            let mut fx = files_extra
                .get(&ld.loc)
                .cloned()
                .unwrap_or_else(|| json!({}));
            fx["tail"] = json!(ld.doc.tail);
            files_extra.insert(ld.loc.clone(), fx);
        }
        for (ii, item) in kept.iter().enumerate() {
            let idx = order.push(item.attr("name").unwrap_or_default());
            if slots.len() <= idx {
                slots.push(Vec::new());
            }
            slots[idx].push((di, ii));
        }
        ld.doc.items = kept;
    }
    if !files_extra.is_empty() {
        extra_set(&mut cat_extra, fmt, "files", SJ::Object(files_extra));
    }
    let indent_of = |loc: &str| {
        extra_get(&cat_extra, fmt, "files")
            .and_then(|f| f.get(loc))
            .and_then(|f| f.get("indent"))
            .and_then(SJ::as_str)
            .unwrap_or(INDENT)
            .to_string()
    };
    let mut entries = Vec::new();
    for (name, slot) in order.names.iter().zip(&slots) {
        let first = &docs[slot[0].0].doc.items[slot[0].1];
        let translate = first.attr("translatable") != Some("false");
        let desc = slot
            .iter()
            .find(|(di, _)| Some(docs[*di].loc.as_str()) == source)
            .and_then(|(di, ii)| lead_desc(&docs[*di].doc.items[*ii].lead));
        let mut srcs = Vec::new();
        let mut kinds = Vec::new();
        for &(di, ii) in slot {
            let item = &docs[di].doc.items[ii];
            let literal = item.attr("formatted") == Some("false");
            let src = match item.tag.as_str() {
                "string" if item.markup || !literal => {
                    let text = decode(&item.inner, item.markup, d);
                    Some((
                        if literal {
                            Src::Literal(text)
                        } else {
                            Src::Text(text)
                        },
                        item.markup,
                    ))
                }
                "string" => Some((Src::Literal(decode(&item.inner, false, d)), false)),
                "plurals" => {
                    let mut forms = BTreeMap::new();
                    let mut ok = !item.children.is_empty();
                    let mut markup = false;
                    for (q, inner, m) in &item.children {
                        markup |= *m;
                        match q {
                            Some(q)
                                if ["zero", "one", "two", "few", "many", "other"]
                                    .contains(&q.as_str()) =>
                            {
                                ok &= forms.insert(q.clone(), (inner.clone(), *m)).is_none();
                            }
                            _ => ok = false,
                        }
                    }
                    ok.then(|| {
                        let f = forms
                            .into_iter()
                            .map(|(k, (inner, _))| (k, decode(&inner, markup, d)))
                            .collect();
                        (
                            if literal {
                                Src::Plural(BTreeMap::new())
                            } else {
                                Src::Plural(f)
                            },
                            markup,
                        )
                    })
                    .filter(|(s, _)| !matches!(s, Src::Plural(f) if f.is_empty()))
                }
                _ => None,
            };
            match src {
                Some((s, m)) => {
                    srcs.push(s);
                    kinds.push(Some(m));
                }
                None => kinds.push(None),
            }
        }
        let refs: Vec<&Src> = srcs.iter().collect();
        let (table, values) = printf::build(d.printf(), &refs);
        let mut values = values.into_iter();
        let mut cells = BTreeMap::new();
        for (&(di, ii), kind) in slot.iter().zip(kinds) {
            let ld = &docs[di];
            let item = &ld.doc.items[ii];
            let mut cell = Cell {
                value: Value::Text(String::new()),
                needs_review: false,
                extra: None,
            };
            match kind {
                None => {
                    warn(
                        w,
                        ns,
                        Some(name),
                        Some(&ld.loc),
                        WarningKind::RawValue,
                        format!("<{}> kept as raw XML", item.tag),
                    );
                    cell.value = Value::Raw {
                        raw: RawValue {
                            format: fmt.into(),
                            data: json!({ "xml": item.raw }),
                        },
                    };
                }
                Some(markup) => {
                    cell.value = values.next().unwrap_or_else(|| Value::Text(String::new()));
                    if markup {
                        extra_set(&mut cell.extra, fmt, "markup", SJ::Bool(true));
                    }
                    let attrs: String = item
                        .attrs
                        .iter()
                        .filter(|a| a.0 != "name" && a.0 != "translatable")
                        .map(|a| format!(" {}=\"{}\"", a.0, a.2))
                        .collect();
                    if !attrs.is_empty() {
                        extra_set(&mut cell.extra, fmt, "attrs", json!(attrs));
                    }
                }
            }
            let indent = indent_of(&ld.loc);
            let cx = Ctx { d, indent: &indent };
            if render_el(&cx, name, translate, &cell, &table, &mut Vec::new()).as_deref()
                != Some(item.raw.as_str())
            {
                let h = hint::hash(name, translate, &cell.value, "");
                hint::set(&mut cell.extra, fmt, h, json!(item.raw));
            }
            let is_source = Some(ld.loc.as_str()) == source;
            let canon = canonical_lead(&indent, if is_source { desc.as_deref() } else { None });
            if item.lead != canon {
                extra_set(&mut cell.extra, fmt, "lead", json!(item.lead));
                if is_source {
                    extra_set(&mut cell.extra, fmt, "ld", json!(desc));
                }
            }
            cells.insert(ld.loc.clone(), cell);
        }
        entries.push(Entry {
            name: name.clone(),
            desc,
            placeholders: table,
            translate,
            extra: None,
            values: cells,
            names: BTreeMap::new(),
        });
    }
    Catalog {
        namespace: ns.to_string(),
        source_locale: source.map(str::to_string),
        locales: sorted_locales(docs.iter().map(|x| &x.loc)),
        entries,
        extra: cat_extra,
    }
}

// ---------- export ----------

pub fn export(
    d: Dialect,
    catalogs: &[Catalog],
    opts: &ExportOptions,
    w: &mut Vec<Warning>,
) -> Vec<OutFile> {
    let fmt = d.fmt();
    let mut files = Vec::new();
    for cat in catalogs {
        let names = export_names(d.platform(), cat, w);
        let tables: Vec<Vec<Placeholder>> = cat.entries.iter().map(effective_table).collect();
        for loc in &opts.locales {
            let is_source = *loc == opts.source_locale;
            let fx = extra_get(&cat.extra, fmt, "files").and_then(|f| f.get(loc));
            let get = |k: &str| fx.and_then(|f| f.get(k)).and_then(SJ::as_str);
            let indent = get("indent").unwrap_or(INDENT);
            let cx = Ctx { d, indent };
            let mut body = String::new();
            let mut any = false;
            for ((entry, name), table) in cat.entries.iter().zip(&names).zip(&tables) {
                let (Some(name), Some(cell)) = (name, entry.values.get(loc)) else {
                    continue;
                };
                if !raw_ok(fmt, &cat.namespace, &entry.name, loc, &cell.value, w) {
                    continue;
                }
                let h = hint::hash(name, entry.translate, &cell.value, "");
                let el = match hint::get(&cell.extra, fmt, &h).and_then(SJ::as_str) {
                    Some(orig) => orig.to_string(),
                    None => {
                        let mut problems = Vec::new();
                        let el = render_el(&cx, name, entry.translate, cell, table, &mut problems);
                        for p in problems {
                            warn(
                                w,
                                &cat.namespace,
                                Some(&entry.name),
                                Some(loc),
                                WarningKind::CannotConvert,
                                p,
                            );
                        }
                        match el {
                            Some(el) => el,
                            None => continue,
                        }
                    }
                };
                let stored = extra_get(&cell.extra, fmt, "lead").and_then(SJ::as_str);
                let desc_ok = !is_source
                    || extra_get(&cell.extra, fmt, "ld").and_then(SJ::as_str)
                        == entry.desc.as_deref();
                match stored {
                    Some(lead) if desc_ok => body.push_str(lead),
                    _ => body.push_str(&canonical_lead(
                        indent,
                        if is_source {
                            entry.desc.as_deref()
                        } else {
                            None
                        },
                    )),
                }
                body.push_str(&el);
                any = true;
            }
            if !any {
                continue;
            }
            let open = match get("open") {
                Some(o) => o.to_string(),
                None if body.contains("<xliff:") => {
                    format!("<resources xmlns:xliff=\"{XLIFF_NS}\">")
                }
                None => "<resources>".into(),
            };
            let text = format!(
                "{}{open}{body}{}</resources>{}",
                get("head").unwrap_or(HEAD),
                get("tail").unwrap_or("\n"),
                get("end").unwrap_or("\n")
            );
            let dir = get("dir").map(str::to_string).unwrap_or_else(|| {
                locales::to_values_dir(
                    if is_source { None } else { Some(loc) },
                    d == Dialect::Android,
                )
            });
            files.push(OutFile {
                path: format!("{dir}/{}.xml", cat.namespace),
                bytes: text.into_bytes(),
            });
        }
    }
    files
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn codecs() {
        assert_eq!(
            android_unescape("Don\\'t \\\"x\\\" \\@a", false),
            "Don't \"x\" @a"
        );
        assert_eq!(android_unescape("\"  padded  \"", false), "  padded  ");
        assert_eq!(android_unescape("a\n    b", false), "a b");
        assert_eq!(android_escape("Don't \"x\"", false), "Don\\'t \\\"x\\\"");
        assert_eq!(android_escape("@me & <you>", false), "\\@me &amp; &lt;you>");
        assert_eq!(
            xml_decode("a &amp; &#x41; <![CDATA[<b>]]> &bogus;"),
            "a & A <b> &bogus;"
        );
        assert_eq!(
            compose_unescape("it's \\n\\u2605 \\x \\\\n"),
            "it's \n\u{2605} \\x \\n"
        );
        assert_eq!(compose_escape("a\\n\n", false), "a\\\\n\\n");
        assert_eq!(
            lead_desc("\n    <!-- Hello -->\n    ").as_deref(),
            Some("Hello")
        );
        assert_eq!(lead_desc("\n    <!-- Hello -->\n\n    "), None);
    }
}
