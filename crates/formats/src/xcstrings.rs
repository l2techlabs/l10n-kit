//! iOS String Catalogs (`<Namespace>.xcstrings`).
//!
//! Layout as written by Xcode 16 (checked against `xcstringstool sync` output): 2-space indent,
//! `"key" : value`, object keys sorted by code point, empty objects as `{` + blank line + `}`,
//! `/` not escaped, control characters as `\u00XX`, no trailing newline (a trailing newline in the
//! input is remembered). A key without a source-locale localization uses the key as its source
//! text; that implicit cell round-trips as "no localization" while unchanged.
//!
//! Modelled: `stringUnit` text and `variations.plural` made only of string units. Device
//! variations, substitutions and anything else are raw. Unknown key fields go to `extra`.

use crate::printf::{self, Dialect, Src};
use crate::{
    Catalog, Cell, Entry, ExportOptions, InFile, OutFile, Warning, WarningKind, effective_table,
    export_names, extra_get, extra_set, hint, locales, raw_ok, sorted_locales, split_name, warn,
};
use l10nkit_core::{Placeholder, Platform, RawValue, Value};
use serde_json::{Map, Value as SJ, json};
use std::collections::BTreeMap;

const FMT: &str = "xcstrings";

pub fn is_candidate(path: &str) -> bool {
    split_name(path).1 == "xcstrings"
}

enum Class {
    Text(String, String),
    Plural(BTreeMap<String, (String, String)>),
    Raw,
}

fn string_unit(v: &SJ) -> Option<(String, String)> {
    let su = v.get("stringUnit")?.as_object()?;
    let value = su.get("value")?.as_str()?.to_string();
    let state = su
        .get("state")
        .and_then(SJ::as_str)
        .unwrap_or("")
        .to_string();
    Some((value, state))
}

fn classify(l: &SJ) -> Class {
    let Some(o) = l.as_object() else {
        return Class::Raw;
    };
    if o.len() == 1 && o.contains_key("stringUnit") {
        return string_unit(l)
            .map(|(v, s)| Class::Text(v, s))
            .unwrap_or(Class::Raw);
    }
    let plural = o
        .get("variations")
        .and_then(SJ::as_object)
        .filter(|v| o.len() == 1 && v.len() == 1)
        .and_then(|v| v.get("plural"))
        .and_then(SJ::as_object);
    let Some(p) = plural else { return Class::Raw };
    let mut forms = BTreeMap::new();
    for (k, f) in p {
        let ok = ["zero", "one", "two", "few", "many", "other"].contains(&k.as_str())
            && f.as_object().is_some_and(|f| f.len() == 1);
        match string_unit(f) {
            Some(su) if ok => forms.insert(k.clone(), su),
            _ => return Class::Raw,
        };
    }
    if forms.is_empty() {
        Class::Raw
    } else {
        Class::Plural(forms)
    }
}

pub fn import(files: &[&InFile], w: &mut Vec<Warning>) -> Vec<Catalog> {
    let mut out: Vec<Catalog> = Vec::new();
    for f in files {
        let ns = split_name(&f.path).0.to_string();
        if out.iter().any(|c| c.namespace == ns) {
            warn(
                w,
                &ns,
                None,
                None,
                WarningKind::Skipped,
                format!("{}: duplicate table name", f.path),
            );
            continue;
        }
        let root: SJ = match serde_json::from_slice(&f.bytes) {
            Ok(v) => v,
            Err(e) => {
                warn(
                    w,
                    &ns,
                    None,
                    None,
                    WarningKind::Parse,
                    format!("{}: {e}", f.path),
                );
                continue;
            }
        };
        let Some(obj) = root.as_object() else {
            warn(
                w,
                &ns,
                None,
                None,
                WarningKind::Parse,
                format!("{}: not a JSON object", f.path),
            );
            continue;
        };
        let Some(source) = obj
            .get("sourceLanguage")
            .and_then(SJ::as_str)
            .and_then(locales::strict)
        else {
            warn(
                w,
                &ns,
                None,
                None,
                WarningKind::Parse,
                format!("{}: missing or invalid sourceLanguage", f.path),
            );
            continue;
        };
        let mut fields = obj.clone();
        fields.remove("sourceLanguage");
        let strings = match fields.remove("strings") {
            Some(SJ::Object(m)) => m,
            Some(other) => {
                fields.insert("strings".into(), other);
                Map::new()
            }
            None => Map::new(),
        };
        let mut cat_extra = None;
        extra_set(&mut cat_extra, FMT, "fields", SJ::Object(fields));
        if f.bytes.ends_with(b"\n") {
            extra_set(&mut cat_extra, FMT, "newline", SJ::Bool(true));
        }
        let mut keys: Vec<&String> = strings.keys().collect();
        keys.sort();
        let mut entries = Vec::new();
        let mut all_locs = vec![source.clone()];
        for key in keys {
            if let Some(e) = import_key(&ns, key, &strings[key.as_str()], &source, w) {
                all_locs.extend(e.values.keys().cloned());
                entries.push(e);
            }
        }
        out.push(Catalog {
            namespace: ns,
            source_locale: Some(source),
            locales: sorted_locales(&all_locs),
            entries,
            extra: cat_extra,
        });
    }
    out
}

fn import_key(ns: &str, key: &str, v: &SJ, source: &str, w: &mut Vec<Warning>) -> Option<Entry> {
    let Some(kobj) = v.as_object() else {
        warn(
            w,
            ns,
            Some(key),
            None,
            WarningKind::Skipped,
            "string entry is not an object",
        );
        return None;
    };
    let mut fields = kobj.clone();
    let desc = match fields.remove("comment") {
        Some(SJ::String(s)) => Some(s),
        Some(other) => {
            fields.insert("comment".into(), other);
            None
        }
        None => None,
    };
    let translate = match fields.remove("shouldTranslate") {
        Some(SJ::Bool(false)) => false,
        Some(other) => {
            fields.insert("shouldTranslate".into(), other);
            true
        }
        None => true,
    };
    let mut locs: BTreeMap<String, SJ> = BTreeMap::new();
    if let Some(SJ::Object(l)) = fields.remove("localizations") {
        let mut bad = Map::new();
        for (code, lv) in l {
            match locales::strict(&code) {
                Some(c) if !locs.contains_key(&c) => {
                    locs.insert(c, lv);
                }
                _ => {
                    bad.insert(code, lv);
                }
            }
        }
        if !bad.is_empty() {
            warn(
                w,
                ns,
                Some(key),
                None,
                WarningKind::Skipped,
                "localizations with invalid locale codes kept as is",
            );
            fields.insert("localizations".into(), SJ::Object(bad));
        }
    }
    // Source first, then the other locales; implicit source text is the key.
    let mut order: Vec<(String, Option<SJ>)> = Vec::new();
    order.push((source.to_string(), locs.remove(source)));
    order.extend(locs.into_iter().map(|(k, v)| (k, Some(v))));
    let classes: Vec<Class> = order
        .iter()
        .map(|(_, l)| match l {
            Some(l) => classify(l),
            None => Class::Text(key.to_string(), String::new()),
        })
        .collect();
    let srcs: Vec<Src> = classes
        .iter()
        .filter_map(|c| match c {
            Class::Text(v, _) => Some(Src::Text(v.clone())),
            Class::Plural(f) => Some(Src::Plural(
                f.iter().map(|(k, (v, _))| (k.clone(), v.clone())).collect(),
            )),
            Class::Raw => None,
        })
        .collect();
    let refs: Vec<&Src> = srcs.iter().collect();
    let (table, values) = printf::build(Dialect::Ios, &refs);
    let mut values = values.into_iter();
    let mut cells = BTreeMap::new();
    for ((loc, orig), class) in order.into_iter().zip(classes) {
        let (value, needs_review) = match class {
            Class::Raw => {
                warn(
                    w,
                    ns,
                    Some(key),
                    Some(&loc),
                    WarningKind::RawValue,
                    "variation or substitution kept as raw xcstrings data",
                );
                let data = orig.clone().unwrap_or(SJ::Null);
                (
                    Value::Raw {
                        raw: RawValue {
                            format: FMT.into(),
                            data,
                        },
                    },
                    false,
                )
            }
            Class::Text(_, s) => (values.next()?, s == "needs_review"),
            Class::Plural(f) => (values.next()?, f.values().any(|(_, s)| s == "needs_review")),
        };
        let mut cell = Cell {
            value,
            needs_review,
            extra: None,
        };
        if !matches!(cell.value, Value::Raw { .. }) {
            let rendered = render_loc(&cell.value, needs_review, &table, &mut Vec::new());
            if rendered != orig {
                let h = hint::hash(key, translate, &cell.value, &needs_review.to_string());
                hint::set(&mut cell.extra, FMT, h, orig.unwrap_or(SJ::Null));
            }
        }
        cells.insert(loc, cell);
    }
    let extra = (!fields.is_empty()).then(|| json!({ FMT: SJ::Object(fields) }));
    Some(Entry {
        name: key.to_string(),
        desc,
        placeholders: table,
        translate,
        extra,
        values: cells,
        names: BTreeMap::new(),
    })
}

fn render_loc(
    v: &Value,
    needs_review: bool,
    table: &[Placeholder],
    problems: &mut Vec<String>,
) -> Option<SJ> {
    let state = if needs_review {
        "needs_review"
    } else {
        "translated"
    };
    let unit = |s: &str| json!({"stringUnit": {"state": state, "value": printf::render(s, table, Dialect::Ios)}});
    match v {
        Value::Text(s) => Some(unit(s)),
        Value::Plural { plural, .. } => {
            let mut forms = Map::new();
            for (k, s) in plural {
                let k = match k.as_str() {
                    "=0" if !plural.contains_key("zero") => "zero",
                    "=0" | "=1" | "=2" => {
                        problems.push(format!(
                            "plural form `{k}` has no xcstrings equivalent; dropped"
                        ));
                        continue;
                    }
                    k => k,
                };
                forms.insert(k.to_string(), unit(s));
            }
            if forms.is_empty() {
                problems.push("plural has no forms xcstrings can express".into());
                return None;
            }
            Some(json!({"variations": {"plural": SJ::Object(forms)}}))
        }
        Value::Raw { raw } => (raw.format == FMT).then(|| raw.data.clone()),
    }
}

pub fn export(catalogs: &[Catalog], opts: &ExportOptions, w: &mut Vec<Warning>) -> Vec<OutFile> {
    let mut files = Vec::new();
    for cat in catalogs {
        let names = export_names(Platform::Ios, cat, w);
        let mut strings = Map::new();
        for (entry, name) in cat.entries.iter().zip(names) {
            let Some(name) = name else { continue };
            let table = effective_table(entry);
            let mut kobj = entry
                .extra
                .as_ref()
                .and_then(|e| e.get(FMT))
                .and_then(SJ::as_object)
                .cloned()
                .unwrap_or_default();
            let mut locs = match kobj.remove("localizations") {
                Some(SJ::Object(m)) => m,
                _ => Map::new(),
            };
            if let Some(d) = &entry.desc {
                kobj.insert("comment".into(), SJ::String(d.clone()));
            }
            if !entry.translate {
                kobj.insert("shouldTranslate".into(), SJ::Bool(false));
            }
            for loc in &opts.locales {
                let Some(cell) = entry.values.get(loc) else {
                    continue;
                };
                if !raw_ok(FMT, &cat.namespace, &entry.name, loc, &cell.value, w) {
                    continue;
                }
                let h = hint::hash(
                    &name,
                    entry.translate,
                    &cell.value,
                    &cell.needs_review.to_string(),
                );
                if let Some(orig) = hint::get(&cell.extra, FMT, &h) {
                    if !orig.is_null() {
                        locs.insert(loc.clone(), orig.clone());
                    }
                    continue;
                }
                let mut problems = Vec::new();
                if let Some(v) = render_loc(&cell.value, cell.needs_review, &table, &mut problems) {
                    locs.insert(loc.clone(), v);
                }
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
            }
            if !locs.is_empty() {
                kobj.insert("localizations".into(), SJ::Object(locs));
            }
            strings.insert(name, SJ::Object(kobj));
        }
        let mut root = match extra_get(&cat.extra, FMT, "fields") {
            Some(SJ::Object(m)) => m.clone(),
            _ => Map::new(),
        };
        root.entry("version").or_insert_with(|| json!("1.0"));
        root.insert(
            "sourceLanguage".into(),
            SJ::String(opts.source_locale.clone()),
        );
        root.insert("strings".into(), SJ::Object(strings));
        let mut text = String::new();
        write_xcode(&SJ::Object(root), 0, &mut text);
        if extra_get(&cat.extra, FMT, "newline") == Some(&SJ::Bool(true)) {
            text.push('\n');
        }
        files.push(OutFile {
            path: format!("{}.xcstrings", cat.namespace),
            bytes: text.into_bytes(),
        });
    }
    files
}

/// Xcode's JSON layout.
fn write_xcode(v: &SJ, level: usize, out: &mut String) {
    let pad = |out: &mut String, l: usize| out.push_str(&"  ".repeat(l));
    match v {
        SJ::Object(m) => {
            let mut keys: Vec<&String> = m.keys().collect();
            keys.sort();
            out.push_str("{\n");
            if keys.is_empty() {
                out.push('\n');
            }
            for (i, k) in keys.iter().enumerate() {
                if i > 0 {
                    out.push_str(",\n");
                }
                pad(out, level + 1);
                out.push_str(&crate::ojson::quote(k));
                out.push_str(" : ");
                write_xcode(&m[k.as_str()], level + 1, out);
            }
            if !keys.is_empty() {
                out.push('\n');
            }
            pad(out, level);
            out.push('}');
        }
        SJ::Array(a) => {
            out.push_str("[\n");
            if a.is_empty() {
                out.push('\n');
            }
            for (i, x) in a.iter().enumerate() {
                if i > 0 {
                    out.push_str(",\n");
                }
                pad(out, level + 1);
                write_xcode(x, level + 1, out);
            }
            if !a.is_empty() {
                out.push('\n');
            }
            pad(out, level);
            out.push(']');
        }
        other => out.push_str(&other.to_string()),
    }
}
