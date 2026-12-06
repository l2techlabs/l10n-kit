//! Spreadsheet hand-off for translators (CSV or Excel): one row per key, one column per locale.
//!
//! Columns: `namespace`, `key`, `plural`, `description`, then one column per locale headed by its
//! BCP 47 code (source first, the others sorted). Header names are matched case-insensitively on
//! import; `key` and one locale column are required, everything else is optional and unknown
//! columns are ignored. A plural takes one row per form (`plural` holds the CLDR category); export
//! writes every form any exported locale needs, so translators see Arabic's six rows. Cells hold
//! the neutral text exactly as the app stores it (`{name}` placeholders); an empty cell is no value.
//!
//! The sheet is not an app platform: it carries no layout, so nothing is kept in `extra`, and
//! round trips are by value, not by bytes. A missing or empty `namespace` cell means the file stem
//! (`strings.csv` → `strings`).
//!
//! CSV is UTF-8 with a BOM (so Excel reads it as UTF-8), CRLF line ends and RFC 4180 quoting; on
//! import the delimiter (comma, semicolon or tab) is sniffed from the header line. CSV cells that
//! a spreadsheet would run as a formula get a leading `'` on export, which import removes. XLSX
//! cells are always strings, so they need no guard. `.xls` and `.ods` are read, never written.

use crate::{
    Catalog, Cell, Entry, EntryOrder, ExportOptions, InFile, OutFile, SheetFormat, Warning,
    WarningKind, effective_table, export_names, locales, plural_order, raw_ok, split_name, warn,
};
use l10nkit_core::value::PLURAL_KEYS;
use l10nkit_core::{Platform, Value, plural_categories};
use std::collections::{BTreeMap, BTreeSet};

const FMT: &str = "sheet";
const BOM: &[u8] = b"\xEF\xBB\xBF";
/// Exported file name, without the extension.
pub const FILE_STEM: &str = "strings";
const EXTENSIONS: [&str; 4] = ["csv", "xlsx", "xls", "ods"];
const COLUMNS: [&str; 4] = ["namespace", "key", "plural", "description"];

pub fn is_candidate(path: &str) -> bool {
    let (_, ext) = split_name(path);
    EXTENSIONS.contains(&ext.to_ascii_lowercase().as_str())
}

// ------------------------------------------------------------------ reading

/// Starts with something a spreadsheet runs as a formula.
fn formula_like(s: &str) -> bool {
    s.starts_with(['=', '+', '-', '@', '\t', '\r'])
}

/// CSV formula-injection guard. Values that already start with `'`s before a formula character
/// get one more, so removing one on import always gives the original back.
fn guard(s: &str) -> String {
    if formula_like(s.trim_start_matches('\'')) {
        format!("'{s}")
    } else {
        s.to_string()
    }
}

fn unguard(s: &str) -> &str {
    match s.strip_prefix('\'') {
        Some(rest) if formula_like(rest.trim_start_matches('\'')) => rest,
        _ => s,
    }
}

/// The delimiter used by the header line: the most frequent of `,` `;` and tab outside quotes.
fn sniff(text: &str) -> u8 {
    let mut counts = [(b',', 0usize), (b';', 0), (b'\t', 0)];
    let mut quoted = false;
    for b in text.bytes() {
        match b {
            b'"' => quoted = !quoted,
            b'\n' | b'\r' if !quoted => break,
            _ if !quoted => {
                if let Some(c) = counts.iter_mut().find(|c| c.0 == b) {
                    c.1 += 1;
                }
            }
            _ => {}
        }
    }
    // Ties keep the earlier (comma first).
    counts
        .iter()
        .fold((b',', 0), |best, c| if c.1 > best.1 { *c } else { best })
        .0
}

fn read_csv(bytes: &[u8]) -> Result<Vec<Vec<String>>, String> {
    let bytes = bytes.strip_prefix(BOM).unwrap_or(bytes);
    let text = std::str::from_utf8(bytes)
        .map_err(|_| "not UTF-8 text; save it as \"CSV UTF-8\" and try again".to_string())?;
    let mut reader = csv::ReaderBuilder::new()
        .has_headers(false)
        .flexible(true)
        .delimiter(sniff(text))
        .from_reader(text.as_bytes());
    let mut rows = Vec::new();
    for rec in reader.records() {
        let rec = rec.map_err(|e| e.to_string())?;
        rows.push(rec.iter().map(|c| unguard(c).to_string()).collect());
    }
    Ok(rows)
}

fn read_book(bytes: &[u8]) -> Result<Vec<Vec<String>>, String> {
    use calamine::{Data, Reader};
    let mut book = calamine::open_workbook_auto_from_rs(std::io::Cursor::new(bytes))
        .map_err(|e| e.to_string())?;
    let range = book
        .worksheet_range_at(0)
        .ok_or("the workbook has no worksheet")?
        .map_err(|e| e.to_string())?;
    let text = |d: &Data| match d {
        Data::Empty => String::new(),
        Data::String(s) => s.clone(),
        // Whole numbers typed into a cell come back as floats.
        Data::Float(f) if f.fract() == 0.0 && f.abs() < 1e15 => format!("{}", *f as i64),
        other => other.to_string(),
    };
    Ok(range
        .rows()
        .map(|row| row.iter().map(text).collect())
        .collect())
}

fn read_grid(f: &InFile) -> Result<Vec<Vec<String>>, String> {
    let (_, ext) = split_name(&f.path);
    if ext.eq_ignore_ascii_case("csv") {
        read_csv(&f.bytes)
    } else {
        read_book(&f.bytes)
    }
}

struct Header {
    ns: Option<usize>,
    key: usize,
    plural: Option<usize>,
    desc: Option<usize>,
    locales: Vec<(usize, String)>,
}

/// `pt-XY1`, `en_us_x`: shaped like a locale code (2–3 letter language, then subtags).
fn looks_like_locale(h: &str) -> bool {
    let mut parts = h.split(['-', '_']);
    let lang = parts.next().unwrap_or("");
    (2..=3).contains(&lang.len())
        && lang.bytes().all(|b| b.is_ascii_alphabetic())
        && parts
            .all(|p| !p.is_empty() && p.len() <= 8 && p.bytes().all(|b| b.is_ascii_alphanumeric()))
}

fn header(row: &[String], path: &str, w: &mut Vec<Warning>) -> Option<Header> {
    let mut fixed: [Option<usize>; 4] = [None; 4];
    let mut locs: Vec<(usize, String)> = Vec::new();
    for (i, cell) in row.iter().enumerate() {
        let h = cell.trim();
        if h.is_empty() {
            continue;
        }
        let skip = |w: &mut Vec<Warning>, msg: String| {
            warn(
                w,
                "",
                None,
                None,
                WarningKind::Skipped,
                format!("{path}: {msg}"),
            );
        };
        let lower = h.to_ascii_lowercase();
        if let Some(c) = COLUMNS.iter().position(|c| *c == lower) {
            if fixed[c].is_some() {
                skip(w, format!("second `{h}` column ignored"));
            } else {
                fixed[c] = Some(i);
            }
        } else if let Some(loc) = locales::strict(h) {
            if locs.iter().any(|(_, l)| *l == loc) {
                skip(w, format!("second `{loc}` column (`{h}`) ignored"));
            } else {
                locs.push((i, loc));
            }
        } else if looks_like_locale(h) {
            skip(
                w,
                format!("`{h}` is not a valid locale code; column ignored"),
            );
        } else {
            skip(w, format!("unknown column `{h}` ignored"));
        }
    }
    let [ns, key, plural, desc] = fixed;
    match key {
        Some(key) if !locs.is_empty() => Some(Header {
            ns,
            key,
            plural,
            desc,
            locales: locs,
        }),
        _ => {
            warn(
                w,
                "",
                None,
                None,
                WarningKind::Parse,
                format!(
                    "{path}: the first row needs a `key` column and at least one locale column \
                     (en, fr, pt-BR, …)"
                ),
            );
            None
        }
    }
}

struct Row {
    line: usize,
    form: Option<String>,
    desc: Option<String>,
    cells: Vec<(String, String)>,
}

#[derive(Default)]
struct NsRows {
    locales: BTreeSet<String>,
    order: EntryOrder,
    rows: Vec<Vec<Row>>,
}

fn read_rows(
    grid: &[Vec<String>],
    h: &Header,
    default_ns: &str,
    acc: &mut BTreeMap<String, NsRows>,
    w: &mut Vec<Warning>,
) {
    for (r, row) in grid.iter().enumerate().skip(1) {
        let line = r + 1;
        let get = |i: Option<usize>| i.and_then(|i| row.get(i)).map_or("", String::as_str);
        if row.iter().all(|c| c.trim().is_empty()) {
            continue;
        }
        let ns = match get(h.ns).trim() {
            "" => default_ns,
            n => n,
        };
        let key = get(Some(h.key));
        if key.trim().is_empty() {
            warn(
                w,
                ns,
                None,
                None,
                WarningKind::Skipped,
                format!("row {line} has no key; skipped"),
            );
            continue;
        }
        let form = get(h.plural).trim().to_ascii_lowercase();
        if !form.is_empty() && !PLURAL_KEYS.contains(&form.as_str()) {
            warn(
                w,
                ns,
                Some(key),
                None,
                WarningKind::Skipped,
                format!(
                    "row {line}: `{form}` is not a plural form (zero, one, two, few, many, other); skipped"
                ),
            );
            continue;
        }
        let desc = Some(get(h.desc).trim()).filter(|d| !d.is_empty());
        let g = acc.entry(ns.to_string()).or_default();
        g.locales.extend(h.locales.iter().map(|(_, l)| l.clone()));
        let i = g.order.push(key);
        if g.rows.len() <= i {
            g.rows.push(Vec::new());
        }
        g.rows[i].push(Row {
            line,
            form: Some(form).filter(|f| !f.is_empty()),
            desc: desc.map(str::to_string),
            cells: h
                .locales
                .iter()
                .filter_map(|(c, loc)| {
                    let v = row.get(*c).map_or("", String::as_str);
                    (!v.is_empty()).then(|| (loc.clone(), v.to_string()))
                })
                .collect(),
        });
    }
}

fn entry(ns: &str, name: &str, rows: &[Row], source: Option<&str>, w: &mut Vec<Warning>) -> Entry {
    let mut skipped = |line: usize, loc: Option<&str>, msg: &str| {
        warn(
            w,
            ns,
            Some(name),
            loc,
            WarningKind::Skipped,
            format!("row {line}: {msg}"),
        );
    };
    let mut values: BTreeMap<String, Cell> = BTreeMap::new();
    let cell = |value| Cell {
        value,
        needs_review: false,
        extra: None,
    };
    let plural = rows.iter().any(|r| r.form.is_some());
    if plural {
        let mut forms: BTreeMap<String, BTreeMap<String, String>> = BTreeMap::new();
        for r in rows {
            let Some(form) = &r.form else {
                skipped(
                    r.line,
                    None,
                    "this key has plural rows, so its row without a plural form is ignored",
                );
                continue;
            };
            for (loc, v) in &r.cells {
                let f = forms.entry(loc.clone()).or_default();
                if f.contains_key(form) {
                    skipped(
                        r.line,
                        Some(loc),
                        &format!("second `{form}` row; first one kept"),
                    );
                    continue;
                }
                f.insert(form.clone(), v.clone());
            }
        }
        for (loc, plural) in forms {
            values.insert(
                loc,
                cell(Value::Plural {
                    plural,
                    arg: "count".into(),
                }),
            );
        }
    } else {
        for r in rows {
            for (loc, v) in &r.cells {
                if values.contains_key(loc) {
                    skipped(r.line, Some(loc), "second row for this key; first one kept");
                    continue;
                }
                values.insert(loc.clone(), cell(Value::Text(v.clone())));
            }
        }
    }
    let mut e = Entry {
        name: name.to_string(),
        desc: rows.iter().find_map(|r| r.desc.clone()),
        placeholders: Vec::new(),
        translate: true,
        extra: None,
        values,
        names: BTreeMap::new(),
    };
    let first = source
        .and_then(|s| e.values.get(s))
        .or_else(|| e.values.values().next());
    if let Some(c) = first {
        let mut probe = e.clone();
        probe.values = BTreeMap::from([(String::new(), c.clone())]);
        e.placeholders = effective_table(&probe);
    }
    e
}

pub fn import(files: &[&InFile], source: Option<&str>, w: &mut Vec<Warning>) -> Vec<Catalog> {
    let mut acc: BTreeMap<String, NsRows> = BTreeMap::new();
    for f in files {
        let grid = match read_grid(f) {
            Ok(g) => g,
            Err(e) => {
                warn(
                    w,
                    "",
                    None,
                    None,
                    WarningKind::Parse,
                    format!("{}: {e}", f.path),
                );
                continue;
            }
        };
        let Some(first) = grid.first() else {
            warn(
                w,
                "",
                None,
                None,
                WarningKind::Skipped,
                format!("{}: empty file", f.path),
            );
            continue;
        };
        let Some(h) = header(first, &f.path, w) else {
            continue;
        };
        let (stem, _) = split_name(&f.path);
        read_rows(&grid, &h, stem, &mut acc, w);
    }
    acc.into_iter()
        .map(|(ns, g)| {
            let entries = g
                .order
                .names
                .iter()
                .zip(&g.rows)
                .map(|(name, rows)| entry(&ns, name, rows, source, w))
                .collect();
            Catalog {
                source_locale: source
                    .filter(|s| g.locales.contains(*s))
                    .map(str::to_string),
                locales: g.locales.into_iter().collect(),
                namespace: ns,
                entries,
                extra: None,
            }
        })
        .collect()
}

// ------------------------------------------------------------------ writing

/// Forms in display order (exact selectors, then the CLDR categories).
fn ordered_forms(forms: &BTreeSet<String>) -> Vec<String> {
    let map: BTreeMap<String, String> = forms.iter().map(|f| (f.clone(), String::new())).collect();
    plural_order(&map)
        .into_iter()
        .map(|(k, _)| k.to_string())
        .collect()
}

/// The rows (namespace, key, plural, description, one cell per locale) for every entry.
fn rows(
    catalogs: &[Catalog],
    source: &str,
    locs: &[String],
    w: &mut Vec<Warning>,
) -> Vec<Vec<String>> {
    let mut out = Vec::new();
    for cat in catalogs {
        let names = export_names(Platform::Sheet, cat, w);
        for (e, name) in cat.entries.iter().zip(names) {
            let Some(name) = name else { continue };
            // Non-translatable keys keep only their source cell (the row still lists the key).
            let row_locs: Vec<&String> = locs
                .iter()
                .filter(|l| e.translate || *l == source)
                .collect();
            let mut vals: BTreeMap<&str, &Value> = BTreeMap::new();
            for loc in &row_locs {
                if let Some(c) = e.values.get(*loc)
                    && raw_ok(FMT, &cat.namespace, &e.name, loc, &c.value, w)
                {
                    vals.insert(loc.as_str(), &c.value);
                }
            }
            let desc = e.desc.clone().unwrap_or_default();
            let row = |form: &str, cell: &dyn Fn(&Value) -> Option<String>| {
                let mut r = vec![
                    cat.namespace.clone(),
                    name.clone(),
                    form.to_string(),
                    desc.clone(),
                ];
                r.extend(locs.iter().map(|l| {
                    vals.get(l.as_str())
                        .and_then(|v| cell(v))
                        .unwrap_or_default()
                }));
                r
            };
            if !vals.values().any(|v| matches!(v, Value::Plural { .. })) {
                out.push(row("", &|v| match v {
                    Value::Text(s) => Some(s.clone()),
                    _ => None,
                }));
                continue;
            }
            let mut forms: BTreeSet<String> = BTreeSet::new();
            for (loc, v) in &vals {
                match v {
                    Value::Plural { plural, .. } => forms.extend(plural.keys().cloned()),
                    _ => warn(
                        w,
                        &cat.namespace,
                        Some(&e.name),
                        Some(loc),
                        WarningKind::CannotConvert,
                        "plain value in a plural key cannot be written as plural rows; skipped",
                    ),
                }
            }
            for loc in &row_locs {
                forms.extend(plural_categories(loc).into_iter().map(str::to_string));
            }
            for form in ordered_forms(&forms) {
                out.push(row(&form, &|v| match v {
                    Value::Plural { plural, .. } => plural.get(&form).cloned(),
                    _ => None,
                }));
            }
        }
    }
    out
}

fn write_csv(header: &[String], rows: &[Vec<String>]) -> Result<Vec<u8>, String> {
    let mut wr = csv::WriterBuilder::new()
        .terminator(csv::Terminator::CRLF)
        .from_writer(BOM.to_vec());
    for r in std::iter::once(header).chain(rows.iter().map(Vec::as_slice)) {
        wr.write_record(r.iter().map(|c| guard(c)))
            .map_err(|e| e.to_string())?;
    }
    wr.into_inner().map_err(|e| e.to_string())
}

/// Excel worksheet names: at most 31 characters, none of `[]:*?/\`, no leading or trailing `'`.
fn sheet_name(title: &str) -> String {
    let clean: String = title
        .chars()
        .filter(|c| !"[]:*?/\\".contains(*c) && !c.is_control())
        .take(31)
        .collect();
    let clean = clean.trim().trim_matches('\'').trim();
    if clean.is_empty() {
        "Strings".into()
    } else {
        clean.to_string()
    }
}

fn write_xlsx(
    title: &str,
    header: &[String],
    rows: &[Vec<String>],
    w: &mut Vec<Warning>,
) -> Result<Vec<u8>, String> {
    use rust_xlsxwriter::{DocProperties, ExcelDateTime, Format, FormatAlign, Workbook};
    let e = |x: rust_xlsxwriter::XlsxError| x.to_string();
    let mut book = Workbook::new();
    // A fixed creation date keeps the bytes stable, so an unchanged export is seen as unchanged.
    let created = ExcelDateTime::from_ymd(2000, 1, 1).map_err(e)?;
    book.set_properties(&DocProperties::new().set_creation_datetime(&created));
    let sheet = book.add_worksheet();
    sheet.set_name(sheet_name(title)).map_err(e)?;
    let bold = Format::new().set_bold();
    let wrap = Format::new().set_text_wrap().set_align(FormatAlign::Top);
    for (c, h) in header.iter().enumerate() {
        sheet
            .write_string_with_format(0, c as u16, h, &bold)
            .map_err(e)?;
        let width = match c {
            0 => 14,
            1 => 32,
            2 => 8,
            _ => 40,
        };
        sheet.set_column_width(c as u16, width).map_err(e)?;
    }
    sheet.set_freeze_panes(1, 0).map_err(e)?;
    for (r, row) in rows.iter().enumerate() {
        for (c, v) in row.iter().enumerate() {
            if v.is_empty() {
                continue;
            }
            if let Err(x) = sheet.write_string_with_format(r as u32 + 1, c as u16, v, &wrap) {
                warn(
                    w,
                    &row[0],
                    Some(&row[1]),
                    header.get(c).map(String::as_str),
                    WarningKind::CannotConvert,
                    format!("cell not written: {x}"),
                );
            }
        }
    }
    book.save_to_buffer().map_err(e)
}

pub fn export(catalogs: &[Catalog], opts: &ExportOptions, w: &mut Vec<Warning>) -> Vec<OutFile> {
    let source = opts.source_locale.clone();
    let mut locs: Vec<String> = opts
        .locales
        .iter()
        .filter(|l| **l != source)
        .cloned()
        .collect();
    locs.sort();
    locs.insert(0, source.clone());
    let rows = rows(catalogs, &source, &locs, w);
    let header: Vec<String> = COLUMNS
        .iter()
        .map(|c| c.to_string())
        .chain(locs.iter().cloned())
        .collect();
    let (ext, bytes) = match opts.sheet.format {
        SheetFormat::Csv => ("csv", write_csv(&header, &rows)),
        SheetFormat::Xlsx => ("xlsx", write_xlsx(&opts.sheet.title, &header, &rows, w)),
    };
    match bytes {
        Ok(bytes) => vec![OutFile {
            path: format!("{FILE_STEM}.{ext}"),
            bytes,
        }],
        Err(e) => {
            warn(
                w,
                "",
                None,
                None,
                WarningKind::Skipped,
                format!("{FILE_STEM}.{ext} could not be written: {e}"),
            );
            Vec::new()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formula_guard_round_trips() {
        for s in [
            "=1+1", "+x", "-5", "@me", "\tx", "\rx", "'=x", "''+x", "'abc", "abc", "", "'",
        ] {
            let g = guard(s);
            assert!(!formula_like(&g), "{s:?} → {g:?}");
            assert_eq!(unguard(&g), s, "{s:?} → {g:?}");
        }
        assert_eq!(guard("=SUM(A1)"), "'=SUM(A1)");
        assert_eq!(guard("hello"), "hello");
    }

    #[test]
    fn sniffs_the_delimiter() {
        assert_eq!(sniff("key,en,fr\r\na;b;c;d;e"), b',');
        assert_eq!(sniff("key;en;fr\n"), b';');
        assert_eq!(sniff("key\ten\tfr"), b'\t');
        assert_eq!(sniff("\"a,b,c\";en;fr"), b';');
        assert_eq!(sniff("key"), b',');
    }

    #[test]
    fn worksheet_names() {
        assert_eq!(sheet_name("My [App]: v2?"), "My App v2");
        assert_eq!(sheet_name("''"), "Strings");
        assert_eq!(sheet_name(&"x".repeat(40)).len(), 31);
    }

    #[test]
    fn plural_rows_follow_cldr_order() {
        let forms: BTreeSet<String> = ["other", "one", "=0", "few"]
            .iter()
            .map(|s| s.to_string())
            .collect();
        assert_eq!(ordered_forms(&forms), ["=0", "one", "few", "other"]);
    }
}
