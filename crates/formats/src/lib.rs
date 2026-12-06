//! L10nKit file formats: import and export of iOS `.xcstrings`, Android and Compose Multiplatform
//! XML, Flutter ARB, JSON, i18next JSON (Web) and translator spreadsheets (CSV/Excel) (PLAN.md
//! section 7). Pure functions over bytes, no file system access.
//!
//! Values are neutral (`{name}` placeholders, `{{`/`}}` literal braces). Anything a format can say
//! that the model cannot becomes a raw value or a passthrough `extra`, so a round trip through the
//! same platform reproduces the input bytes. Cells keep a "verbatim hint" in `extra`: the original
//! text plus a hash of the neutral value it was imported as. While the value is unchanged the
//! original text is written back; once edited, the canonical rendering is used.

mod android;
mod arb;
mod hint;
mod i18next;
mod icu;
mod json;
mod locales;
mod names;
mod ojson;
mod printf;
mod sheet;
mod xcstrings;

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

pub use l10nkit_core::{Placeholder, PlaceholderType, Platform, RawValue, Value};
pub use names::{NameError, resolve_names};

/// A file read from the folder the user picked. `path` is relative to that folder, `/`-separated.
#[derive(Clone, Debug, PartialEq)]
pub struct InFile {
    pub path: String,
    pub bytes: Vec<u8>,
}

/// A file to write. `path` is relative to the export destination folder, `/`-separated:
/// iOS `<Namespace>.xcstrings`; Android and KMP `values[-qualifier]/<namespace>.xml` (the
/// destination is the `res` or `composeResources` folder); Flutter `<namespace>_<locale>.arb`;
/// JSON and Web `<locale>.json` (namespace [`JSON_DEFAULT_NAMESPACE`]) or
/// `<locale>/<namespace>.json`; Sheet `strings.csv` or `strings.xlsx`.
#[derive(Clone, Debug, PartialEq)]
pub struct OutFile {
    pub path: String,
    pub bytes: Vec<u8>,
}

/// One string table (namespace) for one platform, all locales.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Catalog {
    /// File stem: `Localizable` (iOS), `strings` (Android/KMP), `app` (`app_en.arb`). JSON and Web
    /// with the single-file layout (`<locale>.json`) use [`JSON_DEFAULT_NAMESPACE`]. Sheet: the
    /// `namespace` column (the file stem when it is missing or empty).
    pub namespace: String,
    /// Canonical BCP 47 source locale when the file states it (or the import options give it).
    pub source_locale: Option<String>,
    /// Canonical BCP 47 locales present, sorted.
    pub locales: Vec<String>,
    /// Entries in file order.
    pub entries: Vec<Entry>,
    /// File-level passthrough, namespaced by format (for example `{"xcstrings":{"version":"1.0"}}`).
    pub extra: Option<serde_json::Value>,
}

/// One key.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Entry {
    /// Key name exactly as in the file. On export the platform's name transform (PLAN 7.4) is
    /// applied to it unless `names` has an entry for that platform.
    pub name: String,
    pub desc: Option<String>,
    /// Ordered placeholder table (PLAN 7.2).
    pub placeholders: Vec<Placeholder>,
    pub translate: bool,
    /// Key-level passthrough, namespaced by format, e.g. `{"xcstrings":{"extractionState":"manual"}}`.
    pub extra: Option<serde_json::Value>,
    /// Locale → cell.
    pub values: BTreeMap<String, Cell>,
    /// Per-platform name overrides (the key's `names`); used by [`export`]. Empty after import.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub names: BTreeMap<Platform, String>,
}

/// One translation.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Cell {
    pub value: Value,
    /// iOS `needs_review` on import; written as `needs_review` on iOS export.
    pub needs_review: bool,
    /// Cell-level passthrough, namespaced by format (layout and verbatim hints).
    pub extra: Option<serde_json::Value>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ImportOptions {
    /// The locale of Android's and KMP's default `values/` folder (required when one exists), and
    /// the source locale for ARB, JSON, Web and Sheet, which do not state it.
    pub source_locale: Option<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ImportResult {
    pub catalogs: Vec<Catalog>,
    pub warnings: Vec<Warning>,
}

/// JSON and Web export options. `indent` is the number of spaces per level; `0` writes minified
/// JSON. Files always end with a newline.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct JsonOptions {
    pub nested: bool,
    pub indent: u8,
}

impl Default for JsonOptions {
    fn default() -> Self {
        JsonOptions {
            nested: true,
            indent: 2,
        }
    }
}

/// The file type a spreadsheet export writes. Import reads `.csv`, `.xlsx`, `.xls` and `.ods`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SheetFormat {
    Csv,
    #[default]
    Xlsx,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct SheetOptions {
    pub format: SheetFormat,
    /// Worksheet name in an XLSX file (the project's name); `Strings` when empty.
    pub title: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ExportOptions {
    pub source_locale: String,
    /// Locales to write; cells of other locales are ignored. Missing cells are not written.
    pub locales: Vec<String>,
    pub json: JsonOptions,
    pub sheet: SheetOptions,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ExportResult {
    pub files: Vec<OutFile>,
    pub warnings: Vec<Warning>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Warning {
    pub namespace: String,
    pub key: Option<String>,
    pub locale: Option<String>,
    pub kind: WarningKind,
    pub message: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WarningKind {
    /// A modelled value (or part of it) cannot be expressed in the target format.
    CannotConvert,
    /// A raw value: kept as raw on import, or skipped when exporting to another platform.
    RawValue,
    /// The key name cannot be made valid for the platform; the key is not written.
    InvalidName,
    /// Two keys map to the same name on the platform; neither is written.
    NameCollision,
    /// Something was ignored (duplicate file or key, file without strings).
    Skipped,
    /// A file could not be parsed and was skipped.
    Parse,
}

#[derive(Debug, thiserror::Error, PartialEq)]
pub enum FormatError {
    #[error("{0}: the default `values` folder needs a source locale")]
    MissingSourceLocale(String),
    #[error("invalid locale code `{0}`")]
    InvalidLocale(String),
}

/// Namespace given to a JSON or Web catalog that uses the single-file layout (`<locale>.json`).
pub const JSON_DEFAULT_NAMESPACE: &str = "messages";

/// i18next's default namespace, used for Web files when a project has a single namespace
/// (`<locale>/translation.json`).
pub const WEB_DEFAULT_NAMESPACE: &str = "translation";

/// File name (without extension) of a spreadsheet export.
pub const SHEET_FILE_STEM: &str = sheet::FILE_STEM;

/// Whether the shell should read `path` (relative to the picked folder) when importing `platform`.
pub fn is_candidate(platform: Platform, path: &str) -> bool {
    match platform {
        Platform::Ios => xcstrings::is_candidate(path),
        Platform::Android => android::is_candidate(path, android::Dialect::Android),
        Platform::Kmp => android::is_candidate(path, android::Dialect::Compose),
        Platform::Flutter => arb::is_candidate(path),
        Platform::Json | Platform::Web => json::is_candidate(path),
        Platform::Sheet => sheet::is_candidate(path),
    }
}

/// Parses the files of one platform into catalogs. Files that cannot be parsed are skipped with a
/// [`WarningKind::Parse`] warning; only missing or invalid options are errors.
pub fn import(
    platform: Platform,
    files: &[InFile],
    opts: &ImportOptions,
) -> Result<ImportResult, FormatError> {
    let source = match &opts.source_locale {
        Some(s) => Some(locales::strict(s).ok_or_else(|| FormatError::InvalidLocale(s.clone()))?),
        None => None,
    };
    let files: Vec<&InFile> = files
        .iter()
        .filter(|f| is_candidate(platform, &f.path))
        .collect();
    let mut w = Vec::new();
    let mut catalogs = match platform {
        Platform::Ios => xcstrings::import(&files, &mut w),
        Platform::Android => {
            android::import(android::Dialect::Android, &files, source.as_deref(), &mut w)?
        }
        Platform::Kmp => {
            android::import(android::Dialect::Compose, &files, source.as_deref(), &mut w)?
        }
        Platform::Flutter => arb::import(&files, source.as_deref(), &mut w),
        Platform::Json => json::import(json::Dialect::Icu, &files, source.as_deref(), &mut w),
        Platform::Web => json::import(json::Dialect::I18next, &files, source.as_deref(), &mut w),
        Platform::Sheet => sheet::import(&files, source.as_deref(), &mut w),
    };
    catalogs.sort_by(|a, b| a.namespace.cmp(&b.namespace));
    // Keep the file's own name when the platform's default transform would change it.
    for e in catalogs.iter_mut().flat_map(|c| c.entries.iter_mut()) {
        if resolve_names(platform, &[(&e.name, None)])[0].as_ref() != Ok(&e.name) {
            e.names.insert(platform, e.name.clone());
        }
    }
    Ok(ImportResult {
        catalogs,
        warnings: w,
    })
}

/// Writes the catalogs for one platform. Never fails: everything that cannot be written is
/// reported as a warning.
pub fn export(platform: Platform, catalogs: &[Catalog], opts: &ExportOptions) -> ExportResult {
    let mut w = Vec::new();
    let mut opts = opts.clone();
    opts.source_locale = locales::strict(&opts.source_locale).unwrap_or(opts.source_locale);
    let mut seen = Vec::new();
    opts.locales = opts
        .locales
        .iter()
        .filter_map(|l| {
            let c = locales::strict(l);
            if c.is_none() {
                w.push(Warning {
                    namespace: String::new(),
                    key: None,
                    locale: Some(l.clone()),
                    kind: WarningKind::Skipped,
                    message: format!("invalid locale code `{l}`"),
                });
            }
            c
        })
        .filter(|l| {
            let new = !seen.contains(l);
            seen.push(l.clone());
            new
        })
        .collect();
    let files = match platform {
        Platform::Ios => xcstrings::export(catalogs, &opts, &mut w),
        Platform::Android => android::export(android::Dialect::Android, catalogs, &opts, &mut w),
        Platform::Kmp => android::export(android::Dialect::Compose, catalogs, &opts, &mut w),
        Platform::Flutter => arb::export(catalogs, &opts, &mut w),
        Platform::Json => json::export(json::Dialect::Icu, catalogs, &opts, &mut w),
        Platform::Web => json::export(json::Dialect::I18next, catalogs, &opts, &mut w),
        Platform::Sheet => sheet::export(catalogs, &opts, &mut w),
    };
    ExportResult { files, warnings: w }
}

// ---------- shared helpers ----------

pub(crate) fn warn(
    w: &mut Vec<Warning>,
    ns: &str,
    key: Option<&str>,
    loc: Option<&str>,
    kind: WarningKind,
    message: impl Into<String>,
) {
    w.push(Warning {
        namespace: ns.to_string(),
        key: key.map(str::to_string),
        locale: loc.map(str::to_string),
        kind,
        message: message.into(),
    });
}

/// Stem of the last path segment, and the extension.
pub(crate) fn split_name(path: &str) -> (&str, &str) {
    let file = path.rsplit('/').next().unwrap_or(path);
    match file.rfind('.') {
        Some(i) => (&file[..i], &file[i + 1..]),
        None => (file, ""),
    }
}

/// The placeholder table plus every placeholder a value uses that the table lacks (appended; a
/// plural's selector as `int`, others as `string`).
pub(crate) fn effective_table(entry: &Entry) -> Vec<Placeholder> {
    let mut table = entry.placeholders.clone();
    let mut add = |name: &str, ty: PlaceholderType| {
        if !table.iter().any(|p| p.name == name) {
            table.push(Placeholder {
                name: name.to_string(),
                ty,
                spec: BTreeMap::new(),
                extra: None,
            });
        }
    };
    for cell in entry.values.values() {
        match &cell.value {
            Value::Text(s) => l10nkit_core::placeholders(s)
                .iter()
                .for_each(|n| add(n, PlaceholderType::String)),
            Value::Plural { plural, arg } => {
                add(arg, PlaceholderType::Int);
                for s in plural.values() {
                    l10nkit_core::placeholders(s)
                        .iter()
                        .for_each(|n| add(n, PlaceholderType::String));
                }
            }
            Value::Raw { .. } => {}
        }
    }
    table
}

/// The names to write for each entry of a catalog. Invalid or colliding names are reported and
/// come back as `None`.
pub(crate) fn export_names(
    platform: Platform,
    cat: &Catalog,
    w: &mut Vec<Warning>,
) -> Vec<Option<String>> {
    let input: Vec<(&str, Option<&str>)> = cat
        .entries
        .iter()
        .map(|e| (e.name.as_str(), e.names.get(&platform).map(String::as_str)))
        .collect();
    resolve_names(platform, &input)
        .into_iter()
        .zip(&cat.entries)
        .map(|(r, e)| match r {
            Ok(n) => Some(n),
            Err(err) => {
                let kind = match err {
                    NameError::Collision(_) => WarningKind::NameCollision,
                    NameError::Invalid(_) => WarningKind::InvalidName,
                };
                warn(
                    w,
                    &cat.namespace,
                    Some(&e.name),
                    None,
                    kind,
                    err.to_string(),
                );
                None
            }
        })
        .collect()
}

/// Returns false (and warns) when a raw value belongs to another format.
pub(crate) fn raw_ok(
    fmt: &str,
    ns: &str,
    key: &str,
    loc: &str,
    value: &Value,
    w: &mut Vec<Warning>,
) -> bool {
    match value {
        Value::Raw { raw } if raw.format != fmt => {
            warn(
                w,
                ns,
                Some(key),
                Some(loc),
                WarningKind::RawValue,
                format!(
                    "raw {} value cannot be exported as {fmt}; skipped",
                    raw.format
                ),
            );
            false
        }
        _ => true,
    }
}

/// Reads `extra[fmt][field]`.
pub(crate) fn extra_get<'a>(
    extra: &'a Option<serde_json::Value>,
    fmt: &str,
    field: &str,
) -> Option<&'a serde_json::Value> {
    extra.as_ref()?.get(fmt)?.get(field)
}

/// Sets `extra[fmt][field] = v`.
pub(crate) fn extra_set(
    extra: &mut Option<serde_json::Value>,
    fmt: &str,
    field: &str,
    v: serde_json::Value,
) {
    let root = extra.get_or_insert_with(|| serde_json::json!({}));
    if !root.is_object() {
        *root = serde_json::json!({});
    }
    let Some(map) = root.as_object_mut() else {
        return;
    };
    let inner = map
        .entry(fmt.to_string())
        .or_insert_with(|| serde_json::json!({}));
    if !inner.is_object() {
        *inner = serde_json::json!({});
    }
    if let Some(m) = inner.as_object_mut() {
        m.insert(field.to_string(), v);
    }
}

/// Sorted, deduplicated locales.
pub(crate) fn sorted_locales<'a>(it: impl IntoIterator<Item = &'a String>) -> Vec<String> {
    let mut v: Vec<String> = it.into_iter().cloned().collect();
    v.sort();
    v.dedup();
    v
}

/// Collects entries across locale files in first-seen order.
#[derive(Default)]
pub(crate) struct EntryOrder {
    pub names: Vec<String>,
    index: std::collections::HashMap<String, usize>,
}

impl EntryOrder {
    pub fn push(&mut self, name: &str) -> usize {
        if let Some(&i) = self.index.get(name) {
            return i;
        }
        self.names.push(name.to_string());
        self.index.insert(name.to_string(), self.names.len() - 1);
        self.names.len() - 1
    }
}

/// Plural forms in display/write order.
pub(crate) fn plural_order(forms: &BTreeMap<String, String>) -> Vec<(&str, &str)> {
    let mut v: Vec<(&str, &str)> = Vec::new();
    for k in l10nkit_core::value::PLURAL_KEYS {
        if let Some(s) = forms.get(k) {
            v.push((k, s));
        }
    }
    for (k, s) in forms {
        if !l10nkit_core::value::PLURAL_KEYS.contains(&k.as_str()) {
            v.push((k, s));
        }
    }
    v
}
