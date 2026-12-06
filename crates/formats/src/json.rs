//! Plain JSON: `<locale>.json` for one namespace (namespace [`crate::JSON_DEFAULT_NAMESPACE`]) or
//! `<locale>/<namespace>.json` for several. Nested objects are flattened to dotted names on import;
//! export nests or not per [`crate::JsonOptions`]. Strings are ICU messages (see `icu`); other JSON
//! values are raw.

use crate::icu::{self, Msg};
use crate::ojson::{self, J};
use crate::{
    Catalog, Cell, Entry, EntryOrder, ExportOptions, InFile, JSON_DEFAULT_NAMESPACE, OutFile,
    Warning, WarningKind, effective_table, export_names, extra_get, extra_set, hint, locales,
    raw_ok, sorted_locales, split_name, warn,
};
use l10nkit_core::{Platform, RawValue, Value};
use serde_json::{Value as SJ, json};
use std::collections::BTreeMap;

const FMT: &str = "json";

/// (namespace, locale, locale as spelled in the path).
fn classify(path: &str) -> Option<(String, String, String)> {
    let (stem, ext) = split_name(path);
    if ext != "json" {
        return None;
    }
    let segs: Vec<&str> = path.split('/').collect();
    if segs.len() >= 2
        && let Some(loc) = locales::strict(segs[segs.len() - 2])
    {
        return Some((stem.to_string(), loc, segs[segs.len() - 2].to_string()));
    }
    locales::strict(stem).map(|loc| (JSON_DEFAULT_NAMESPACE.to_string(), loc, stem.to_string()))
}

/// (locale, locale as spelled, flattened entries).
type LocDoc = (String, String, Vec<(String, J)>);

pub fn is_candidate(path: &str) -> bool {
    classify(path).is_some()
}

fn flatten(prefix: &str, v: J, out: &mut Vec<(String, J)>) {
    match v {
        J::Obj(o) if !o.is_empty() => {
            for (k, x) in o {
                let name = if prefix.is_empty() {
                    k
                } else {
                    format!("{prefix}.{k}")
                };
                flatten(&name, x, out);
            }
        }
        other => out.push((prefix.to_string(), other)),
    }
}

pub fn import(files: &[&InFile], source: Option<&str>, w: &mut Vec<Warning>) -> Vec<Catalog> {
    let mut groups: BTreeMap<String, Vec<LocDoc>> = BTreeMap::new();
    for f in files {
        let Some((ns, loc, spelled)) = classify(&f.path) else {
            continue;
        };
        let obj = match ojson::parse(&f.bytes) {
            Ok(v @ J::Obj(_)) => v,
            Ok(_) => {
                warn(
                    w,
                    &ns,
                    None,
                    Some(&loc),
                    WarningKind::Parse,
                    format!("{}: not a JSON object", f.path),
                );
                continue;
            }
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
        let g = groups.entry(ns.clone()).or_default();
        if g.iter().any(|x| x.0 == loc) {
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
        let mut flat = Vec::new();
        flatten("", obj, &mut flat);
        g.push((loc, spelled, flat));
    }
    let mut out = Vec::new();
    for (ns, mut docs) in groups {
        docs.sort_by_key(|d| (Some(d.0.as_str()) != source, d.0.clone()));
        let mut cat_extra = None;
        let stems: serde_json::Map<String, SJ> = docs
            .iter()
            .filter(|d| d.0 != d.1)
            .map(|d| (d.0.clone(), json!(d.1)))
            .collect();
        if !stems.is_empty() {
            extra_set(&mut cat_extra, FMT, "stems", SJ::Object(stems));
        }
        let mut order = EntryOrder::default();
        let mut found: Vec<BTreeMap<String, J>> = Vec::new();
        for (loc, _, flat) in &docs {
            for (name, v) in flat {
                let i = order.push(name);
                if found.len() <= i {
                    found.push(BTreeMap::new());
                }
                if found[i].contains_key(loc) {
                    warn(
                        w,
                        &ns,
                        Some(name),
                        Some(loc),
                        WarningKind::Skipped,
                        "duplicate key; first one kept",
                    );
                    continue;
                }
                found[i].insert(loc.clone(), v.clone());
            }
        }
        let mut entries = Vec::new();
        for (name, per_loc) in order.names.iter().zip(found) {
            let mut entry = Entry {
                name: name.clone(),
                desc: None,
                placeholders: Vec::new(),
                translate: true,
                extra: None,
                values: BTreeMap::new(),
                names: BTreeMap::new(),
            };
            for (loc, v) in per_loc {
                let value = match &v {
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
                };
                let mut cell = Cell {
                    value,
                    needs_review: false,
                    extra: None,
                };
                match (&cell.value, &v) {
                    (Value::Raw { .. }, _) => {
                        warn(
                            w,
                            &ns,
                            Some(name),
                            Some(&loc),
                            WarningKind::RawValue,
                            "value kept as raw JSON",
                        );
                    }
                    (val, J::Str(s)) if icu::render(val).as_deref() != Some(s.as_str()) => {
                        let h = hint::hash(name, true, val, "");
                        hint::set(&mut cell.extra, FMT, h, json!(s));
                    }
                    _ => {}
                }
                entry.values.insert(loc, cell);
            }
            let first = source
                .and_then(|s| entry.values.get(s))
                .or_else(|| entry.values.values().next());
            if let Some(c) = first {
                let mut probe = entry.clone();
                probe.values = BTreeMap::from([(String::new(), c.clone())]);
                entry.placeholders = effective_table(&probe);
            }
            entries.push(entry);
        }
        out.push(Catalog {
            namespace: ns,
            source_locale: source
                .filter(|s| docs.iter().any(|d| d.0 == *s))
                .map(str::to_string),
            locales: sorted_locales(docs.iter().map(|d| &d.0)),
            entries,
            extra: cat_extra,
        });
    }
    out
}

/// Inserts `v` at a dotted path; false when the path conflicts with an existing value.
fn insert(obj: &mut Vec<(String, J)>, path: &[&str], v: J) -> bool {
    let Some((head, rest)) = path.split_first() else {
        return false;
    };
    let pos = obj.iter().position(|(k, _)| k == head);
    if rest.is_empty() {
        if pos.is_some() {
            return false;
        }
        obj.push((head.to_string(), v));
        return true;
    }
    let i = match pos {
        Some(i) => i,
        None => {
            obj.push((head.to_string(), J::Obj(Vec::new())));
            obj.len() - 1
        }
    };
    match &mut obj[i].1 {
        J::Obj(child) => insert(child, rest, v),
        _ => false,
    }
}

pub fn export(catalogs: &[Catalog], opts: &ExportOptions, w: &mut Vec<Warning>) -> Vec<OutFile> {
    let single = catalogs.len() == 1;
    let mut out = Vec::new();
    for cat in catalogs {
        let names = export_names(Platform::Json, cat, w);
        for loc in &opts.locales {
            let mut obj: Vec<(String, J)> = Vec::new();
            let mut any = false;
            for (entry, name) in cat.entries.iter().zip(&names) {
                let (Some(name), Some(cell)) = (name, entry.values.get(loc)) else {
                    continue;
                };
                if !raw_ok(FMT, &cat.namespace, &entry.name, loc, &cell.value, w) {
                    continue;
                }
                let h = hint::hash(name, true, &cell.value, "");
                let v = match (
                    hint::get(&cell.extra, FMT, &h).and_then(SJ::as_str),
                    &cell.value,
                ) {
                    (Some(orig), _) => J::Str(orig.to_string()),
                    (None, Value::Raw { raw }) => J::from_serde(&raw.data, &[]),
                    (None, v) => J::Str(icu::render(v).unwrap_or_default()),
                };
                let ok = if opts.json.nested {
                    let path: Vec<&str> = name.split('.').collect();
                    if path.iter().any(|p| p.is_empty()) {
                        warn(
                            w,
                            &cat.namespace,
                            Some(&entry.name),
                            Some(loc),
                            WarningKind::InvalidName,
                            "empty segment in a nested name",
                        );
                        continue;
                    }
                    insert(&mut obj, &path, v)
                } else {
                    insert(&mut obj, &[name.as_str()], v)
                };
                if ok {
                    any = true;
                } else {
                    warn(
                        w,
                        &cat.namespace,
                        Some(&entry.name),
                        Some(loc),
                        WarningKind::NameCollision,
                        format!("`{name}` conflicts with another key in the JSON tree; skipped"),
                    );
                }
            }
            if !any {
                continue;
            }
            let mut text = String::new();
            ojson::write(&J::Obj(obj), opts.json.indent as usize, 0, &mut text);
            text.push('\n');
            let stem = extra_get(&cat.extra, FMT, "stems")
                .and_then(|s| s.get(loc))
                .and_then(SJ::as_str)
                .unwrap_or(loc);
            let path = if single {
                format!("{stem}.json")
            } else {
                format!("{stem}/{}.json", cat.namespace)
            };
            out.push(OutFile {
                path,
                bytes: text.into_bytes(),
            });
        }
    }
    out
}
