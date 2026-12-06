//! Flutter ARB (`<namespace>_<locale>.arb`, locale written `pt_BR`).
//!
//! `@@locale` names the locale (the file name is used when it is missing). `@key` metadata
//! (description, placeholders) is read from and written to the source-locale file only; metadata
//! found in other files is kept per cell. ARB placeholder attributes are kept in
//! `Placeholder.extra.arb`. Placeholder attributes are written `type` first, then sorted, and
//! `@key` objects as `description`, other attributes (sorted), `placeholders`; other `@@` globals
//! are written right after `@@locale`.

use crate::icu::{self, Msg};
use crate::ojson::{self, J};
use crate::{
    Catalog, Cell, Entry, EntryOrder, ExportOptions, InFile, OutFile, Warning, WarningKind,
    effective_table, export_names, extra_get, extra_set, hint, locales, raw_ok, sorted_locales,
    split_name, warn,
};
use l10nkit_core::{Placeholder, PlaceholderType, Platform, RawValue, Value};
use serde_json::{Value as SJ, json};
use std::collections::BTreeMap;

const FMT: &str = "arb";

pub fn is_candidate(path: &str) -> bool {
    split_name(path).1 == "arb"
}

/// `app_pt_BR` → (`app`, `pt-BR`).
fn split_stem(stem: &str) -> Option<(String, String)> {
    let parts: Vec<&str> = stem.split('_').collect();
    let mut j = parts.len();
    let region = |p: &str| {
        (p.len() == 2 && p.bytes().all(|b| b.is_ascii_uppercase()))
            || (p.len() == 3 && p.bytes().all(|b| b.is_ascii_digit()))
    };
    let script = |p: &str| {
        p.len() == 4
            && p.as_bytes()[0].is_ascii_uppercase()
            && p.bytes().skip(1).all(|b| b.is_ascii_lowercase())
    };
    if j > 1 && region(parts[j - 1]) {
        j -= 1;
    }
    if j > 1 && script(parts[j - 1]) {
        j -= 1;
    }
    if j > 1
        && (2..=3).contains(&parts[j - 1].len())
        && parts[j - 1].bytes().all(|b| b.is_ascii_lowercase())
    {
        j -= 1;
    } else {
        return None;
    }
    let loc = locales::strict(&parts[j..].join("-"))?;
    Some((parts[..j].join("_"), loc))
}

struct Doc {
    loc: String,
    file: String,
    obj: Vec<(String, J)>,
    indent: usize,
    newline: bool,
}

fn meta_count(d: &Doc) -> usize {
    d.obj
        .iter()
        .filter(|(k, _)| k.starts_with('@') && !k.starts_with("@@"))
        .count()
}

pub fn import(files: &[&InFile], source: Option<&str>, w: &mut Vec<Warning>) -> Vec<Catalog> {
    let mut groups: BTreeMap<String, Vec<Doc>> = BTreeMap::new();
    for f in files {
        let (stem, _) = split_name(&f.path);
        let obj = match ojson::parse(&f.bytes) {
            Ok(J::Obj(o)) => o,
            Ok(_) => {
                warn(
                    w,
                    stem,
                    None,
                    None,
                    WarningKind::Parse,
                    format!("{}: not a JSON object", f.path),
                );
                continue;
            }
            Err(e) => {
                warn(
                    w,
                    stem,
                    None,
                    None,
                    WarningKind::Parse,
                    format!("{}: {e}", f.path),
                );
                continue;
            }
        };
        let tag = obj
            .iter()
            .find(|(k, _)| k == "@@locale")
            .and_then(|(_, v)| match v {
                J::Str(s) => locales::strict(s),
                _ => None,
            });
        let from_name = split_stem(stem);
        let (ns, loc) = match (tag, from_name) {
            (Some(t), Some((ns, l))) if l == t => (ns, t),
            (Some(t), _) => {
                let suffix = format!("_{}", locales::underscore(&t));
                (stem.strip_suffix(&suffix).unwrap_or(stem).to_string(), t)
            }
            (None, Some(x)) => x,
            (None, None) => {
                warn(
                    w,
                    stem,
                    None,
                    None,
                    WarningKind::Parse,
                    format!("{}: no @@locale and no locale in the file name", f.path),
                );
                continue;
            }
        };
        let text = String::from_utf8_lossy(&f.bytes);
        let g = groups.entry(ns.clone()).or_default();
        if g.iter().any(|d| d.loc == loc) {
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
        let file = f.path.rsplit('/').next().unwrap_or(&f.path).to_string();
        g.push(Doc {
            loc,
            file,
            obj,
            indent: ojson::detect_indent(&text),
            newline: text.ends_with('\n'),
        });
    }
    groups
        .into_iter()
        .map(|(ns, docs)| import_ns(&ns, docs, source, w))
        .collect()
}

fn ty_from(v: Option<&J>) -> PlaceholderType {
    match v {
        Some(J::Str(t)) => match t.as_str() {
            "int" => PlaceholderType::Int,
            "double" | "num" => PlaceholderType::Float,
            "String" | "Object" => PlaceholderType::String,
            _ => PlaceholderType::Other,
        },
        _ => PlaceholderType::String,
    }
}

fn ty_name(t: PlaceholderType) -> &'static str {
    match t {
        PlaceholderType::String => "String",
        PlaceholderType::Int => "int",
        PlaceholderType::Float => "double",
        PlaceholderType::Other => "Object",
    }
}

fn value_of(v: &J) -> Value {
    match v {
        J::Str(s) => match icu::parse(s) {
            Msg::Text(t) => Value::Text(t),
            Msg::Plural { arg, forms } => Value::Plural { plural: forms, arg },
            Msg::Complex => Value::Raw {
                raw: RawValue {
                    format: FMT.into(),
                    data: SJ::String(s.clone()),
                },
            },
        },
        other => Value::Raw {
            raw: RawValue {
                format: FMT.into(),
                data: other.to_serde(),
            },
        },
    }
}

fn import_ns(ns: &str, mut docs: Vec<Doc>, source: Option<&str>, w: &mut Vec<Warning>) -> Catalog {
    let source: Option<String> = match source {
        Some(s) if docs.iter().any(|d| d.loc == s) => Some(s.to_string()),
        Some(s) => Some(s.to_string()),
        None => docs
            .iter()
            .filter(|d| meta_count(d) > 0)
            .max_by_key(|d| meta_count(d))
            .map(|d| d.loc.clone()),
    };
    docs.sort_by_key(|d| (Some(&d.loc) != source.as_ref(), d.loc.clone()));
    let mut cat_extra = None;
    let mut files = serde_json::Map::new();
    let mut order = EntryOrder::default();
    // per entry: per doc index → (message, own @meta)
    let mut found: Vec<BTreeMap<usize, (J, Option<J>)>> = Vec::new();
    for (di, d) in docs.iter().enumerate() {
        let mut fx = serde_json::Map::new();
        let mut globals = Vec::new();
        let mut orphans = Vec::new();
        let msgs: Vec<&String> = d
            .obj
            .iter()
            .map(|(k, _)| k)
            .filter(|k| !k.starts_with('@'))
            .collect();
        match d.obj.iter().find(|(k, _)| k == "@@locale") {
            Some((_, J::Str(s))) if *s == locales::underscore(&d.loc) => {}
            Some((_, v)) => {
                fx.insert("locale".into(), v.to_serde());
            }
            None => {
                fx.insert("nolocale".into(), SJ::Bool(true));
            }
        }
        for (k, v) in &d.obj {
            if k == "@@locale" {
                continue;
            } else if k.starts_with("@@") {
                globals.push(json!([k, v.to_serde()]));
            } else if let Some(name) = k.strip_prefix('@') {
                if !msgs.iter().any(|m| *m == name) {
                    orphans.push(json!([k, v.to_serde()]));
                }
            } else {
                let i = order.push(k);
                if found.len() <= i {
                    found.push(BTreeMap::new());
                }
                if found[i].contains_key(&di) {
                    warn(
                        w,
                        ns,
                        Some(k),
                        Some(&d.loc),
                        WarningKind::Skipped,
                        "duplicate key; first one kept",
                    );
                    continue;
                }
                let meta = d
                    .obj
                    .iter()
                    .find(|(m, _)| m.strip_prefix('@') == Some(k.as_str()))
                    .map(|(_, m)| m.clone());
                found[i].insert(di, (v.clone(), meta));
            }
        }
        if !globals.is_empty() {
            fx.insert("globals".into(), SJ::Array(globals));
        }
        if !orphans.is_empty() {
            fx.insert("orphans".into(), SJ::Array(orphans));
        }
        if d.indent != 2 {
            fx.insert("indent".into(), json!(d.indent));
        }
        if !d.newline {
            fx.insert("newline".into(), SJ::Bool(false));
        }
        let canon_file = format!("{ns}_{}.arb", locales::underscore(&d.loc));
        if d.file != canon_file {
            fx.insert("file".into(), json!(d.file));
        }
        if !fx.is_empty() {
            files.insert(d.loc.clone(), SJ::Object(fx));
        }
    }
    if !files.is_empty() {
        extra_set(&mut cat_extra, FMT, "files", SJ::Object(files));
    }
    let mut entries = Vec::new();
    for (name, per_doc) in order.names.iter().zip(found) {
        let src_meta = per_doc
            .iter()
            .find(|(di, _)| Some(&docs[**di].loc) == source.as_ref())
            .and_then(|(_, (_, m))| m.clone());
        let mut desc = None;
        let mut table: Vec<Placeholder> = Vec::new();
        let mut other_meta = serde_json::Map::new();
        if let Some(J::Obj(m)) = &src_meta {
            for (k, v) in m {
                match (k.as_str(), v) {
                    ("description", J::Str(s)) => desc = Some(s.clone()),
                    ("placeholders", J::Obj(ps)) => {
                        for (pn, pv) in ps {
                            table.push(Placeholder {
                                name: pn.clone(),
                                ty: ty_from(pv.get("type")),
                                spec: BTreeMap::new(),
                                extra: Some(json!({ FMT: pv.to_serde() })),
                            });
                        }
                    }
                    _ => {
                        other_meta.insert(k.clone(), v.to_serde());
                    }
                }
            }
        } else if let Some(m) = &src_meta {
            other_meta.insert("".into(), m.to_serde());
        }
        let mut extra = None;
        extra_set(&mut extra, FMT, "at", SJ::Bool(src_meta.is_some()));
        if !other_meta.is_empty() {
            extra_set(&mut extra, FMT, "meta", SJ::Object(other_meta));
        }
        let mut entry = Entry {
            name: name.clone(),
            desc,
            placeholders: table,
            translate: true,
            extra,
            values: BTreeMap::new(),
            names: BTreeMap::new(),
        };
        for (di, (msg, meta)) in per_doc {
            let loc = docs[di].loc.clone();
            let is_source = Some(&loc) == source.as_ref();
            let mut cell = Cell {
                value: value_of(&msg),
                needs_review: false,
                extra: None,
            };
            match (&cell.value, &msg) {
                (Value::Raw { .. }, _) => {
                    warn(
                        w,
                        ns,
                        Some(name),
                        Some(&loc),
                        WarningKind::RawValue,
                        "complex ICU message kept as raw",
                    );
                }
                (v, J::Str(s)) if icu::render(v).as_deref() != Some(s.as_str()) => {
                    let h = hint::hash(name, true, v, "");
                    hint::set(&mut cell.extra, FMT, h, json!(s));
                }
                _ => {}
            }
            if !is_source && let Some(m) = meta {
                extra_set(&mut cell.extra, FMT, "meta", m.to_serde());
            }
            entry.values.insert(loc, cell);
        }
        // Placeholders used by the source value but not declared.
        let first = source
            .as_ref()
            .and_then(|s| entry.values.get(s))
            .or_else(|| entry.values.values().next());
        if let Some(c) = first {
            let mut probe = entry.clone();
            probe.values = BTreeMap::from([(String::new(), c.clone())]);
            entry.placeholders = effective_table(&probe);
        }
        entries.push(entry);
    }
    Catalog {
        namespace: ns.to_string(),
        source_locale: source,
        locales: sorted_locales(docs.iter().map(|d| &d.loc)),
        entries,
        extra: cat_extra,
    }
}

fn source_meta(entry: &Entry) -> Option<J> {
    let arb_origin = extra_get(&entry.extra, FMT, "at");
    let mut m: Vec<(String, J)> = Vec::new();
    if let Some(d) = &entry.desc {
        m.push(("description".into(), J::Str(d.clone())));
    }
    if let Some(SJ::Object(other)) = extra_get(&entry.extra, FMT, "meta") {
        if let Some(whole) = other.get("") {
            return Some(J::from_serde(whole, &["description", "placeholders"]));
        }
        if let J::Obj(o) = J::from_serde(&SJ::Object(other.clone()), &[]) {
            m.extend(o);
        }
    }
    let mut ps = Vec::new();
    let table = if arb_origin.is_some() {
        entry.placeholders.clone()
    } else {
        effective_table(entry)
    };
    for p in &table {
        match p.extra.as_ref().and_then(|e| e.get(FMT)) {
            Some(x) => ps.push((p.name.clone(), J::from_serde(x, &["type"]))),
            None if arb_origin.is_none() => ps.push((
                p.name.clone(),
                J::Obj(vec![("type".into(), J::Str(ty_name(p.ty).into()))]),
            )),
            None => {}
        }
    }
    if !ps.is_empty() {
        m.push(("placeholders".into(), J::Obj(ps)));
    }
    (!m.is_empty() || arb_origin == Some(&SJ::Bool(true))).then_some(J::Obj(m))
}

pub fn export(catalogs: &[Catalog], opts: &ExportOptions, w: &mut Vec<Warning>) -> Vec<OutFile> {
    let mut out = Vec::new();
    for cat in catalogs {
        let names = export_names(Platform::Flutter, cat, w);
        for loc in &opts.locales {
            let is_source = *loc == opts.source_locale;
            let fx = extra_get(&cat.extra, FMT, "files").and_then(|f| f.get(loc));
            let get = |k: &str| fx.and_then(|f| f.get(k));
            let mut obj: Vec<(String, J)> = Vec::new();
            if get("nolocale").is_none() {
                let tag = get("locale")
                    .map(|v| J::from_serde(v, &[]))
                    .unwrap_or_else(|| J::Str(locales::underscore(loc)));
                obj.push(("@@locale".into(), tag));
            }
            let pairs = |k: &str| -> Vec<(String, J)> {
                get(k)
                    .and_then(SJ::as_array)
                    .map(|a| {
                        a.iter()
                            .filter_map(|p| {
                                Some((
                                    p.get(0)?.as_str()?.to_string(),
                                    J::from_serde(p.get(1)?, &[]),
                                ))
                            })
                            .collect()
                    })
                    .unwrap_or_default()
            };
            obj.extend(pairs("globals"));
            let mut any = false;
            for (entry, name) in cat.entries.iter().zip(&names) {
                let (Some(name), Some(cell)) = (name, entry.values.get(loc)) else {
                    continue;
                };
                if !raw_ok(FMT, &cat.namespace, &entry.name, loc, &cell.value, w) {
                    continue;
                }
                let h = hint::hash(name, true, &cell.value, "");
                let msg = match (
                    hint::get(&cell.extra, FMT, &h).and_then(SJ::as_str),
                    &cell.value,
                ) {
                    (Some(orig), _) => J::Str(orig.to_string()),
                    (None, Value::Raw { raw }) => J::from_serde(&raw.data, &[]),
                    (None, v) => {
                        if icu::has_literal_braces(v) {
                            warn(
                                w,
                                &cat.namespace,
                                Some(&entry.name),
                                Some(loc),
                                WarningKind::CannotConvert,
                                "literal braces written as '{' and '}' need `use-escaping: true` in l10n.yaml",
                            );
                        }
                        J::Str(icu::render(v).unwrap_or_default())
                    }
                };
                obj.push((name.clone(), msg));
                any = true;
                let meta = if is_source {
                    source_meta(entry)
                } else {
                    extra_get(&cell.extra, FMT, "meta")
                        .map(|m| J::from_serde(m, &["description", "placeholders", "type"]))
                };
                if let Some(m) = meta {
                    obj.push((format!("@{name}"), m));
                }
            }
            if !any {
                continue;
            }
            obj.extend(pairs("orphans"));
            let indent = get("indent").and_then(SJ::as_u64).unwrap_or(2) as usize;
            let mut text = String::new();
            ojson::write(&J::Obj(obj), indent, 0, &mut text);
            if get("newline") != Some(&SJ::Bool(false)) {
                text.push('\n');
            }
            let file = get("file")
                .and_then(SJ::as_str)
                .map(str::to_string)
                .unwrap_or_else(|| format!("{}_{}.arb", cat.namespace, locales::underscore(loc)));
            out.push(OutFile {
                path: file,
                bytes: text.into_bytes(),
            });
        }
    }
    out
}
