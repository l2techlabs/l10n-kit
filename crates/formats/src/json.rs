//! JSON files for the JSON and Web (i18next) platforms. Both share one layout: `<locale>.json` for
//! the single namespace [`crate::JSON_DEFAULT_NAMESPACE`], otherwise `<locale>/<namespace>.json`
//! (i18next's `locales/<lng>/<ns>.json`). Nested objects are flattened to dotted names on import;
//! export nests or not per [`crate::JsonOptions`]. Non-string JSON values are raw.
//!
//! Only the string syntax differs, the [`Dialect`]: ICU messages for JSON (see `icu`, a plural is
//! one ICU string) and i18next for Web (see `i18next`, a plural is a set of sibling keys
//! `<base>_one`, `<base>_other`, …, all selected by `count`).

use crate::icu::{self, Msg};
use crate::ojson::{self, J};
use crate::{
    Catalog, Cell, Entry, EntryOrder, ExportOptions, InFile, JSON_DEFAULT_NAMESPACE, OutFile,
    Warning, WarningKind, effective_table, export_names, extra_get, extra_set, hint, i18next,
    locales, raw_ok, sorted_locales, split_name, warn,
};
use l10nkit_core::value::{Token, tokens};
use l10nkit_core::{Platform, RawValue, Value, plural_categories};
use serde_json::{Value as SJ, json};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

/// The string syntax of a JSON file.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Dialect {
    /// Plain JSON: ICU MessageFormat strings.
    Icu,
    /// i18next: `{{name}}` interpolation and suffix plurals.
    I18next,
}

impl Dialect {
    /// The `extra` namespace and raw-value format.
    fn fmt(self) -> &'static str {
        match self {
            Dialect::Icu => "json",
            Dialect::I18next => "web",
        }
    }

    fn platform(self) -> Platform {
        match self {
            Dialect::Icu => Platform::Json,
            Dialect::I18next => Platform::Web,
        }
    }
}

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

/// `items_one` → (`items`, `one`).
fn split_plural(name: &str) -> Option<(&str, &str)> {
    let (base, form) = name.rsplit_once('_')?;
    (!base.is_empty() && i18next::PLURAL_SUFFIXES.contains(&form)).then_some((base, form))
}

/// i18next plural groups of a namespace: bases with a `<base>_other` key in some locale. Not a
/// group: ordinal plurals (`<base>_ordinal_one`), a base that is also a key of its own, and groups
/// with a form L10nKit cannot model (those keys stay plain keys, so nothing is lost).
fn plural_bases(docs: &[LocDoc]) -> BTreeSet<String> {
    let all: HashSet<&str> = docs
        .iter()
        .flat_map(|d| d.2.iter().map(|(n, _)| n.as_str()))
        .collect();
    let mut bases: BTreeSet<String> = all
        .iter()
        .filter_map(|n| split_plural(n))
        .filter(|(b, f)| *f == "other" && !b.ends_with("_ordinal") && !all.contains(b))
        .map(|(b, _)| b.to_string())
        .collect();
    for (name, v) in docs.iter().flat_map(|d| d.2.iter()) {
        if let Some((base, _)) = split_plural(name) {
            let ok = matches!(v, J::Str(s) if i18next::parse(s).is_some());
            if !ok {
                bases.remove(base);
            }
        }
    }
    bases
}

fn raw_cell(fmt: &str, data: SJ) -> Cell {
    Cell {
        value: Value::Raw {
            raw: RawValue {
                format: fmt.into(),
                data,
            },
        },
        needs_review: false,
        extra: None,
    }
}

/// One JSON value as a cell, with a verbatim hint when the canonical rendering differs.
fn single_cell(d: Dialect, name: &str, v: &J) -> Cell {
    let fmt = d.fmt();
    let J::Str(s) = v else {
        return raw_cell(fmt, v.to_serde());
    };
    let (value, canonical) = match d {
        Dialect::Icu => match icu::parse(s) {
            Msg::Text(t) => (Value::Text(t), None),
            Msg::Plural { arg, forms } => (Value::Plural { plural: forms, arg }, None),
            Msg::Complex => return raw_cell(fmt, SJ::String(s.clone())),
        },
        Dialect::I18next => match i18next::parse(s) {
            Some(t) => {
                let r = i18next::render(&t);
                (Value::Text(t), Some(r))
            }
            None => return raw_cell(fmt, SJ::String(s.clone())),
        },
    };
    let canonical = canonical.unwrap_or_else(|| icu::render(&value));
    let mut cell = Cell {
        value,
        needs_review: false,
        extra: None,
    };
    if canonical.as_deref() != Some(s.as_str()) {
        let h = hint::hash(name, true, &cell.value, "");
        hint::set(&mut cell.extra, fmt, h, json!(s));
    }
    cell
}

/// The cells of one locale file, in file order. i18next plural forms are gathered into one cell
/// at the position of the first form.
fn cells(
    d: Dialect,
    ns: &str,
    loc: &str,
    flat: &[(String, J)],
    bases: &BTreeSet<String>,
    w: &mut Vec<Warning>,
) -> Vec<(String, Cell)> {
    let mut out: Vec<(String, Cell)> = Vec::new();
    let mut groups: HashMap<&str, (usize, BTreeMap<String, String>)> = HashMap::new();
    for (name, v) in flat {
        if let Some((base, form)) = split_plural(name)
            && bases.contains(base)
            && let J::Str(s) = v
        {
            if !groups.contains_key(base) {
                // Placeholder at the first form's position, filled in below.
                out.push((base.to_string(), raw_cell("", SJ::Null)));
                groups.insert(base, (out.len() - 1, BTreeMap::new()));
            }
            let Some((_, forms)) = groups.get_mut(base) else {
                continue;
            };
            if forms.contains_key(form) {
                warn(
                    w,
                    ns,
                    Some(name),
                    Some(loc),
                    WarningKind::Skipped,
                    "duplicate key; first one kept",
                );
                continue;
            }
            forms.insert(form.to_string(), s.clone());
            continue;
        }
        let cell = single_cell(d, name, v);
        if matches!(cell.value, Value::Raw { .. }) {
            let why = match d {
                Dialect::Icu => "value kept as raw JSON",
                Dialect::I18next => "value kept as raw (i18next syntax L10nKit does not model)",
            };
            warn(w, ns, Some(name), Some(loc), WarningKind::RawValue, why);
        }
        out.push((name.clone(), cell));
    }
    for (base, (i, orig)) in groups {
        let mut plural = BTreeMap::new();
        let mut verbatim = true;
        let zero = zero_form(loc);
        for (form, s) in &orig {
            // `plural_bases` checked every form parses.
            let t = i18next::parse(s).unwrap_or_default();
            verbatim &= i18next::render(&t).as_deref() == Some(s.as_str());
            let form = if form == "zero" { zero } else { form.as_str() };
            plural.insert(form.to_string(), t);
        }
        let mut cell = Cell {
            value: Value::Plural {
                plural,
                arg: "count".into(),
            },
            needs_review: false,
            extra: None,
        };
        if !verbatim {
            let h = hint::hash(base, true, &cell.value, "");
            hint::set(&mut cell.extra, d.fmt(), h, json!(orig));
        }
        out[i].1 = cell;
    }
    out
}

pub fn import(
    d: Dialect,
    files: &[&InFile],
    source: Option<&str>,
    w: &mut Vec<Warning>,
) -> Vec<Catalog> {
    let fmt = d.fmt();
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
            extra_set(&mut cat_extra, fmt, "stems", SJ::Object(stems));
        }
        let bases = match d {
            Dialect::Icu => BTreeSet::new(),
            Dialect::I18next => plural_bases(&docs),
        };
        let mut order = EntryOrder::default();
        let mut found: Vec<BTreeMap<String, Cell>> = Vec::new();
        for (loc, _, flat) in &docs {
            for (name, cell) in cells(d, &ns, loc, flat, &bases, w) {
                let i = order.push(&name);
                if found.len() <= i {
                    found.push(BTreeMap::new());
                }
                if found[i].contains_key(loc) {
                    warn(
                        w,
                        &ns,
                        Some(&name),
                        Some(loc),
                        WarningKind::Skipped,
                        "duplicate key; first one kept",
                    );
                    continue;
                }
                found[i].insert(loc.clone(), cell);
            }
        }
        let mut entries = Vec::new();
        for (name, values) in order.names.iter().zip(found) {
            let mut entry = Entry {
                name: name.clone(),
                desc: None,
                placeholders: Vec::new(),
                translate: true,
                extra: None,
                values,
                names: BTreeMap::new(),
            };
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

/// What i18next's `_zero` suffix means in a locale. i18next picks suffixes with
/// `Intl.PluralRules`, so where CLDR has a `zero` category (ar, lv, cy, …) `_zero` is that
/// category (in Latvian it also covers 10–20, 30, …); elsewhere i18next uses `_zero` only for a
/// count of exactly 0, which is the `=0` selector.
fn zero_form(loc: &str) -> &'static str {
    if plural_categories(loc).contains(&"zero") {
        "zero"
    } else {
        "=0"
    }
}

/// i18next: a plain key named like a plural's expansion (`items_one` next to the plural `items`)
/// would be read back as part of that plural. Neither is written.
fn drop_plural_collisions(cat: &Catalog, names: &mut [Option<String>], w: &mut Vec<Warning>) {
    let mut expansions: HashMap<String, usize> = HashMap::new();
    for (i, (e, n)) in cat.entries.iter().zip(names.iter()).enumerate() {
        if let Some(n) = n
            && e.values
                .values()
                .any(|c| matches!(c.value, Value::Plural { .. }))
        {
            for s in i18next::PLURAL_SUFFIXES {
                expansions.insert(format!("{n}_{s}"), i);
            }
        }
    }
    let mut drop = BTreeSet::new();
    for (i, n) in names.iter().enumerate() {
        if let Some(n) = n
            && let Some(&p) = expansions.get(n)
        {
            drop.insert(i);
            drop.insert(p);
        }
    }
    for i in drop {
        let e = &cat.entries[i];
        warn(
            w,
            &cat.namespace,
            Some(&e.name),
            None,
            WarningKind::NameCollision,
            "a plain key and a plural's `_one`/`_other`/… keys share a name in i18next; neither is written",
        );
        names[i] = None;
    }
}

/// i18next keys and strings for one cell. `None` (with a warning) when it cannot be written.
fn web_pairs(
    ns: &str,
    entry: &Entry,
    name: &str,
    loc: &str,
    cell: &Cell,
    w: &mut Vec<Warning>,
) -> Option<Vec<(String, J)>> {
    let fmt = Dialect::I18next.fmt();
    let h = hint::hash(name, true, &cell.value, "");
    let orig = hint::get(&cell.extra, fmt, &h);
    let mut problem = |msg: String| {
        warn(
            w,
            ns,
            Some(&entry.name),
            Some(loc),
            WarningKind::CannotConvert,
            msg,
        );
    };
    let no_syntax = "has a literal brace next to a placeholder or brace, which i18next reads as \
                     interpolation; skipped";
    match &cell.value {
        Value::Raw { raw } => Some(vec![(name.to_string(), J::from_serde(&raw.data, &[]))]),
        Value::Text(t) => {
            let s = match orig.and_then(SJ::as_str) {
                Some(o) => o.to_string(),
                None => match i18next::render(t) {
                    Some(s) => s,
                    None => {
                        problem(format!("value {no_syntax}"));
                        return None;
                    }
                },
            };
            Some(vec![(name.to_string(), J::Str(s))])
        }
        Value::Plural { plural, arg } => {
            let rename = |s: &str| -> String {
                if arg == "count" {
                    return s.to_string();
                }
                tokens(s)
                    .into_iter()
                    .map(|t| match t {
                        Token::Placeholder(n) if n == arg => "{count}".to_string(),
                        Token::Placeholder(n) => format!("{{{n}}}"),
                        Token::Literal(l) => l.to_string(),
                    })
                    .collect()
            };
            if arg != "count" {
                problem(format!(
                    "i18next selects plurals by `count`; `{{{arg}}}` is written as `{{{{count}}}}`"
                ));
            }
            // `_zero` is the CLDR `zero` form where the locale has one, otherwise `=0`.
            let zero = zero_form(loc);
            let mut forms: BTreeMap<&str, String> = BTreeMap::new();
            for (k, s) in plural {
                let k = match k.as_str() {
                    k if k == zero => "zero",
                    "zero" => {
                        problem(format!(
                            "plural form `zero` is not a CLDR category of {loc}; i18next would \
                             read `_zero` as a count of exactly 0; dropped"
                        ));
                        continue;
                    }
                    "=0" => {
                        problem(format!(
                            "plural form `=0` cannot be written: in {loc} i18next's `_zero` is the \
                             CLDR `zero` category; dropped"
                        ));
                        continue;
                    }
                    k if i18next::PLURAL_SUFFIXES.contains(&k) => k,
                    k => {
                        problem(format!(
                            "plural form `{k}` has no i18next equivalent; dropped"
                        ));
                        continue;
                    }
                };
                forms.insert(k, rename(s));
            }
            let mut out = Vec::new();
            for k in i18next::PLURAL_SUFFIXES {
                let Some(s) = forms.get(k) else { continue };
                let text = match orig.and_then(|o| o.get(k)).and_then(SJ::as_str) {
                    Some(o) => o.to_string(),
                    None => match i18next::render(s) {
                        Some(r) => r,
                        None => {
                            problem(format!("plural form `{k}` {no_syntax}"));
                            return None;
                        }
                    },
                };
                out.push((format!("{name}_{k}"), J::Str(text)));
            }
            if out.is_empty() {
                problem("plural has no forms i18next can express".into());
                return None;
            }
            Some(out)
        }
    }
}

pub fn export(
    d: Dialect,
    catalogs: &[Catalog],
    opts: &ExportOptions,
    w: &mut Vec<Warning>,
) -> Vec<OutFile> {
    let fmt = d.fmt();
    let single = catalogs.len() == 1;
    let mut out = Vec::new();
    for cat in catalogs {
        let mut names = export_names(d.platform(), cat, w);
        if d == Dialect::I18next {
            drop_plural_collisions(cat, &mut names, w);
        }
        for loc in &opts.locales {
            let mut obj: Vec<(String, J)> = Vec::new();
            let mut any = false;
            for (entry, name) in cat.entries.iter().zip(&names) {
                let (Some(name), Some(cell)) = (name, entry.values.get(loc)) else {
                    continue;
                };
                if !raw_ok(fmt, &cat.namespace, &entry.name, loc, &cell.value, w) {
                    continue;
                }
                let pairs = match d {
                    Dialect::Icu => {
                        let h = hint::hash(name, true, &cell.value, "");
                        let v = match (
                            hint::get(&cell.extra, fmt, &h).and_then(SJ::as_str),
                            &cell.value,
                        ) {
                            (Some(orig), _) => J::Str(orig.to_string()),
                            (None, Value::Raw { raw }) => J::from_serde(&raw.data, &[]),
                            (None, v) => J::Str(icu::render(v).unwrap_or_default()),
                        };
                        vec![(name.clone(), v)]
                    }
                    Dialect::I18next => {
                        match web_pairs(&cat.namespace, entry, name, loc, cell, w) {
                            Some(p) => p,
                            None => continue,
                        }
                    }
                };
                for (key, v) in pairs {
                    let ok = if opts.json.nested {
                        let path: Vec<&str> = key.split('.').collect();
                        if path.iter().any(|p| p.is_empty()) {
                            warn(
                                w,
                                &cat.namespace,
                                Some(&entry.name),
                                Some(loc),
                                WarningKind::InvalidName,
                                "empty segment in a nested name",
                            );
                            break;
                        }
                        insert(&mut obj, &path, v)
                    } else {
                        insert(&mut obj, &[key.as_str()], v)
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
                            format!("`{key}` conflicts with another key in the JSON tree; skipped"),
                        );
                    }
                }
            }
            if !any {
                continue;
            }
            let mut text = String::new();
            ojson::write(&J::Obj(obj), opts.json.indent as usize, 0, &mut text);
            text.push('\n');
            let stem = extra_get(&cat.extra, fmt, "stems")
                .and_then(|s| s.get(loc))
                .and_then(SJ::as_str)
                .unwrap_or(loc);
            // `<locale>.json` only for the single default namespace; any other name needs its
            // folder layout to read back under the same name.
            let path = if single && cat.namespace == JSON_DEFAULT_NAMESPACE {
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
