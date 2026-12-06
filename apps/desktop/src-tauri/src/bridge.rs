//! Import and export: maps between the project store (core) and platform files (formats).
//! All file access happens here, only under folders the user picked (PLAN.md 7.5, 7.6).

use l10nkit_core::query::{self, KeySnapshot, NamespaceInfo};
use l10nkit_core::{
    CellBody, Edit, KeyBody, LocaleBody, NsBody, Platform, Project, SettingBody, Status, Value,
    src_hash,
};
use l10nkit_formats as formats;
use rusqlite::Connection;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value as Json};
use specta::Type;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::fs;
use std::path::{Component, Path, PathBuf};

const MAX_FILES: usize = 5_000;
const MAX_FILE_BYTES: u64 = 64 << 20;
const SKIP_DIRS: [&str; 8] = [
    "node_modules",
    "build",
    "Pods",
    "DerivedData",
    ".gradle",
    ".dart_tool",
    "target",
    ".git",
];

#[derive(Clone, Debug, Serialize, Type)]
pub struct WarningDto {
    pub namespace: String,
    pub key: Option<String>,
    pub locale: Option<String>,
    pub kind: String,
    pub message: String,
}

impl From<&formats::Warning> for WarningDto {
    fn from(w: &formats::Warning) -> Self {
        WarningDto {
            namespace: w.namespace.clone(),
            key: w.key.clone(),
            locale: w.locale.clone(),
            kind: serde_json::to_value(w.kind)
                .ok()
                .and_then(|v| v.as_str().map(str::to_string))
                .unwrap_or_default(),
            message: w.message.clone(),
        }
    }
}

fn warn(namespace: &str, key: Option<&str>, kind: &str, message: String) -> WarningDto {
    WarningDto {
        namespace: namespace.into(),
        key: key.map(str::to_string),
        locale: None,
        kind: kind.into(),
        message,
    }
}

/// Reads candidate files of a platform under `root` (recursively, skipping build and dependency
/// folders). `root` may also be a single file (the spreadsheet the user picked).
pub fn read_folder(platform: Platform, root: &Path) -> Result<Vec<formats::InFile>, String> {
    if root.is_file() {
        let name = root
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_default();
        let len = fs::metadata(root).map(|m| m.len()).unwrap_or(0);
        if !formats::is_candidate(platform, &name) || len > MAX_FILE_BYTES {
            return Ok(Vec::new());
        }
        return Ok(vec![formats::InFile {
            bytes: fs::read(root).map_err(|e| format!("{}: {e}", root.display()))?,
            path: name,
        }]);
    }
    let mut out = Vec::new();
    let mut stack = vec![(root.to_path_buf(), 0usize)];
    while let Some((dir, depth)) = stack.pop() {
        let entries = fs::read_dir(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;
        for e in entries.flatten() {
            let name = e.file_name().to_string_lossy().to_string();
            let Ok(ft) = e.file_type() else { continue };
            if ft.is_dir() {
                if depth < 10 && !name.starts_with('.') && !SKIP_DIRS.contains(&name.as_str()) {
                    stack.push((e.path(), depth + 1));
                }
                continue;
            }
            if !ft.is_file() {
                continue;
            }
            let rel = e
                .path()
                .strip_prefix(root)
                .map(|p| p.to_string_lossy().replace('\\', "/"))
                .unwrap_or(name);
            if !formats::is_candidate(platform, &rel) {
                continue;
            }
            if e.metadata().map(|m| m.len()).unwrap_or(0) > MAX_FILE_BYTES {
                continue;
            }
            out.push(formats::InFile {
                path: rel,
                bytes: fs::read(e.path()).map_err(|x| x.to_string())?,
            });
            if out.len() > MAX_FILES {
                return Err(
                    "Too many files in that folder. Pick the folder that holds the string files."
                        .into(),
                );
            }
        }
    }
    out.sort_by(|a, b| a.path.cmp(&b.path));
    Ok(out)
}

// ------------------------------------------------------------------ import

pub struct PendingImport {
    pub platform: Platform,
    pub catalogs: Vec<formats::Catalog>,
    pub source_locale: String,
    pub warnings: Vec<WarningDto>,
    pub files: usize,
}

#[derive(Clone, Debug, Serialize, Type)]
pub struct NsImportPreview {
    pub file: String,
    pub namespace: String,
    pub new_namespace: bool,
    pub keys: u32,
    pub new_keys: u32,
    pub new_values: u32,
    pub changed_values: u32,
    pub unchanged_values: u32,
}

#[derive(Clone, Debug, Serialize, Type)]
pub struct ImportPreview {
    pub platform: Platform,
    pub files: u32,
    pub source_locale: String,
    pub new_locales: Vec<String>,
    pub namespaces: Vec<NsImportPreview>,
    pub warnings: Vec<WarningDto>,
}

/// Parses a folder for import. The source locale is the project's, or the one the user gave.
pub fn parse_import(
    platform: Platform,
    folder: &Path,
    source_locale: &str,
) -> Result<PendingImport, String> {
    let files = read_folder(platform, folder)?;
    if files.is_empty() {
        return Err(if platform == Platform::Sheet {
            "Choose a spreadsheet file: .csv, .xlsx, .xls or .ods.".to_string()
        } else {
            format!(
                "No {} string files were found in that folder.",
                platform_label(platform)
            )
        });
    }
    let opts = formats::ImportOptions {
        source_locale: Some(source_locale.to_string()),
    };
    let result = formats::import(platform, &files, &opts).map_err(|e| e.to_string())?;
    // A file that states its own source locale (xcstrings) wins when the project has none yet.
    let source = result
        .catalogs
        .iter()
        .find_map(|c| c.source_locale.clone())
        .unwrap_or_else(|| source_locale.to_string());
    Ok(PendingImport {
        platform,
        warnings: result.warnings.iter().map(WarningDto::from).collect(),
        catalogs: result.catalogs,
        source_locale: source,
        files: files.len(),
    })
}

pub fn platform_label(p: Platform) -> &'static str {
    match p {
        Platform::Ios => "iOS",
        Platform::Android => "Android",
        Platform::Kmp => "Kotlin Multiplatform",
        Platform::Flutter => "Flutter",
        Platform::Json => "JSON",
        Platform::Web => "Web (i18next)",
        Platform::Sheet => "Spreadsheet (CSV/Excel)",
    }
}

fn merge_extra(base: Option<Json>, add: Option<Json>) -> Option<Json> {
    match (base, add) {
        (Some(Json::Object(mut a)), Some(Json::Object(b))) => {
            a.extend(b);
            Some(Json::Object(a))
        }
        (a, None) => a,
        (_, b) => b,
    }
}

/// Placeholder tables: when the neutral names agree, keep ours and add this platform's specifiers;
/// otherwise the imported table wins (its values use its names).
fn merge_placeholders(
    ours: &[l10nkit_core::Placeholder],
    theirs: &[l10nkit_core::Placeholder],
    platform: Platform,
) -> Vec<l10nkit_core::Placeholder> {
    let same_names =
        ours.len() == theirs.len() && ours.iter().zip(theirs).all(|(a, b)| a.name == b.name);
    if ours.is_empty() || !same_names {
        let mut out = theirs.to_vec();
        if same_names || ours.is_empty() {
            return out;
        }
        // Keep other platforms' specifiers where positions line up and types agree.
        for (o, t) in out.iter_mut().zip(ours) {
            for (p, spec) in &t.spec {
                if *p != platform && o.ty == t.ty {
                    o.spec.entry(*p).or_insert_with(|| spec.clone());
                }
            }
        }
        return out;
    }
    let mut out = ours.to_vec();
    for (o, t) in out.iter_mut().zip(theirs) {
        if let Some(spec) = t.spec.get(&platform) {
            o.spec.insert(platform, spec.clone());
        }
        if t.extra.is_some() {
            o.extra = merge_extra(o.extra.clone(), t.extra.clone());
        }
    }
    out
}

/// Computes the edits an import makes and a preview of them. Pure with respect to the project.
pub fn plan_import(
    p: &Project,
    conn: &Connection,
    imp: &PendingImport,
) -> Result<(Vec<Edit>, ImportPreview), String> {
    let e = |x: l10nkit_core::project::Error| x.to_string();
    let q = |x: rusqlite::Error| x.to_string();
    let platform = imp.platform;
    let plat = platform.as_str().to_string();
    // The spreadsheet is a hand-off, not an app platform: it records no file names or layout,
    // never changes a key's platform scope, translate flag or placeholder table.
    let sheet = !platform.is_app();
    let mut warnings = imp.warnings.clone();
    let mut edits = Vec::new();
    let src = match p.source_locale().map_err(e)? {
        Some(s) => s,
        None => {
            edits.push(Edit::Setting(SettingBody {
                name: "source_locale".into(),
                value: Json::String(imp.source_locale.clone()),
            }));
            imp.source_locale.clone()
        }
    };
    let existing_locales: BTreeSet<String> = query::locales(conn).map_err(q)?.into_iter().collect();
    let mut wanted: BTreeSet<String> = imp
        .catalogs
        .iter()
        .flat_map(|c| c.locales.iter().cloned())
        .collect();
    wanted.insert(src.clone());
    let new_locales: Vec<String> = wanted.difference(&existing_locales).cloned().collect();
    for loc in &new_locales {
        edits.push(Edit::Locale(LocaleBody {
            loc: loc.clone(),
            del: false,
        }));
    }
    let namespaces: Vec<NamespaceInfo> = query::namespaces(conn).map_err(q)?;
    let mut previews = Vec::new();
    let single_catalog = imp.catalogs.len() == 1;
    for cat in &imp.catalogs {
        let found = namespaces
            .iter()
            .find(|n| n.files.get(&plat) == Some(&cat.namespace))
            .or_else(|| namespaces.iter().find(|n| n.name == cat.namespace))
            .or_else(|| {
                (single_catalog
                    && namespaces.len() == 1
                    && !namespaces[0].files.contains_key(&plat))
                .then(|| &namespaces[0])
            });
        let (ns_id, mut ns_body, new_ns) = match found {
            Some(n) => (
                n.id.clone(),
                p.namespace(&n.id).map_err(e)?.unwrap_or_default(),
                false,
            ),
            None => {
                let id = p.allocate_namespace_id(&cat.namespace).map_err(e)?;
                let body = p.namespace(&id).map_err(e)?.unwrap_or(NsBody {
                    ns: id.clone(),
                    name: cat.namespace.clone(),
                    ..Default::default()
                });
                (id, body, true)
            }
        };
        let before = ns_body.clone();
        ns_body.del = false;
        if !sheet {
            ns_body.files.insert(plat.clone(), cat.namespace.clone());
        }
        if let Some(extra) = cat.extra.as_ref().filter(|_| !sheet) {
            let mut m = match ns_body.extra.take() {
                Some(Json::Object(m)) => m,
                _ => Map::new(),
            };
            m.insert(plat.clone(), extra.clone());
            ns_body.extra = Some(Json::Object(m));
        }
        if new_ns || ns_body != before {
            edits.push(Edit::Namespace(ns_body));
        }

        let snapshot: Vec<KeySnapshot> = if new_ns {
            Vec::new()
        } else {
            query::namespace_snapshot(conn, &ns_id).map_err(q)?
        };
        let mut by_platform_name: HashMap<String, usize> = HashMap::new();
        let mut by_name: HashMap<String, usize> = HashMap::new();
        let mut by_transformed: HashMap<String, usize> = HashMap::new();
        let names: Vec<(String, Option<String>)> = snapshot
            .iter()
            .map(|k| (k.key.name.clone(), k.key.names.get(&plat).cloned()))
            .collect();
        let refs: Vec<(&str, Option<&str>)> = names
            .iter()
            .map(|(n, o)| (n.as_str(), o.as_deref()))
            .collect();
        let transformed = formats::resolve_names(platform, &refs);
        for (i, k) in snapshot.iter().enumerate() {
            if let Some(n) = k.key.names.get(&plat) {
                by_platform_name.entry(n.clone()).or_insert(i);
            }
            by_name.entry(k.key.name.clone()).or_insert(i);
            if let Ok(t) = &transformed[i] {
                by_transformed.entry(t.clone()).or_insert(i);
            }
        }
        let mut next_pos = snapshot
            .iter()
            .map(|k| k.key.pos)
            .max()
            .map(|m| (m / 1024 + 1) * 1024)
            .unwrap_or(0);
        let mut pv = NsImportPreview {
            file: cat.namespace.clone(),
            namespace: ns_body_name(&ns_id, &namespaces, &cat.namespace),
            new_namespace: new_ns,
            keys: cat.entries.len() as u32,
            new_keys: 0,
            new_values: 0,
            changed_values: 0,
            unchanged_values: 0,
        };
        let mut used_ids = BTreeSet::new();
        for entry in &cat.entries {
            let matched = by_platform_name
                .get(&entry.name)
                .or_else(|| by_name.get(&entry.name))
                .or_else(|| by_transformed.get(&entry.name))
                .map(|&i| &snapshot[i]);
            let (mut key, existing_cells, is_new) = match matched {
                Some(k) => (k.key.clone(), Some(&k.cells), false),
                None => {
                    let id = p.allocate_key_id(&ns_id, &entry.name).map_err(e)?;
                    let key = match p.key(&id).map_err(e)? {
                        Some(k) => k, // previously deleted: bring it back
                        None => {
                            let k = KeyBody::new(id, ns_id.clone(), entry.name.clone(), next_pos);
                            next_pos += 1024;
                            k
                        }
                    };
                    (key, None, true)
                }
            };
            if !used_ids.insert(key.key.clone()) {
                continue; // two entries matched one key: keep the first
            }
            let before = key.clone();
            key.del = false;
            if entry.desc.is_some() {
                key.desc = entry.desc.clone();
            }
            if !sheet || key.placeholders.is_empty() {
                key.placeholders =
                    merge_placeholders(&key.placeholders, &entry.placeholders, platform);
            }
            if let Some(list) = key.platforms.as_mut()
                && !list.contains(&plat)
                && !sheet
            {
                list.push(plat.clone());
            }
            if let Some(n) = entry.names.get(&platform) {
                key.names.insert(plat.clone(), n.clone());
            }
            if !sheet {
                key.translate = entry.translate;
            }
            key.extra = merge_extra(key.extra.take(), entry.extra.clone());
            if is_new {
                pv.new_keys += 1;
            }
            if is_new || key != before {
                edits.push(Edit::Key(key.clone()));
            }
            // A sheet's plurals always say `count`; keep the argument the key already selects by.
            let mut values = entry.values.clone();
            let existing_arg = existing_cells.filter(|_| sheet).and_then(|cells| {
                cells.values().find_map(|c| match &c.value {
                    Some(Value::Plural { arg, .. }) => Some(arg.clone()),
                    _ => None,
                })
            });
            if let Some(keep) = &existing_arg {
                for c in values.values_mut() {
                    if let Value::Plural { arg, .. } = &mut c.value {
                        arg.clone_from(keep);
                    }
                }
            }
            // An empty sheet cell is no value, also for one plural form: forms the sheet leaves
            // empty keep what the project has.
            if sheet {
                for (loc, c) in values.iter_mut() {
                    let old = existing_cells
                        .and_then(|cells| cells.get(loc))
                        .and_then(|o| o.value.as_ref());
                    if let (Value::Plural { plural, .. }, Some(Value::Plural { plural: had, .. })) =
                        (&mut c.value, old)
                    {
                        for (form, text) in had {
                            plural.entry(form.clone()).or_insert_with(|| text.clone());
                        }
                    }
                }
            }
            let source_value = values.get(&src).map(|c| c.value.clone()).or_else(|| {
                existing_cells
                    .and_then(|c| c.get(&src))
                    .and_then(|c| c.value.clone())
            });
            let source_hash = source_value
                .as_ref()
                .filter(|v| !v.is_empty())
                .map(src_hash);
            for (loc, cell) in &values {
                if sheet && !key.translate && *loc != src {
                    warnings.push(WarningDto {
                        namespace: cat.namespace.clone(),
                        key: Some(entry.name.clone()),
                        locale: Some(loc.clone()),
                        kind: "skipped".into(),
                        message: "the key is marked \"do not translate\"; translation ignored"
                            .into(),
                    });
                    continue;
                }
                let old = existing_cells.and_then(|c| c.get(loc));
                let old_value = old.and_then(|c| c.value.clone()).filter(|v| !v.is_empty());
                let extra = merge_extra(old.and_then(|c| c.extra.clone()), cell.extra.clone());
                let review_same = !cell.needs_review || old.is_some_and(|c| c.src.is_none());
                if old_value.as_ref() == Some(&cell.value)
                    && old.map(|c| &c.extra) == Some(&extra)
                    && review_same
                {
                    pv.unchanged_values += 1;
                    continue;
                }
                if old_value.is_some() {
                    pv.changed_values += 1;
                } else {
                    pv.new_values += 1;
                }
                let src_field = if *loc == src || cell.needs_review {
                    None
                } else {
                    source_hash.clone()
                };
                let status = match old {
                    // Same text re-imported (only layout changed): keep the review state.
                    Some(o) if old_value.as_ref() == Some(&cell.value) && !cell.needs_review => {
                        o.status
                    }
                    _ => Status::Translated,
                };
                edits.push(Edit::Cell(CellBody {
                    key: key.key.clone(),
                    loc: loc.clone(),
                    value: Some(cell.value.clone()),
                    status,
                    src: src_field,
                    extra,
                }));
            }
        }
        previews.push(pv);
    }
    let preview = ImportPreview {
        platform,
        files: imp.files as u32,
        source_locale: src,
        new_locales,
        namespaces: previews,
        warnings,
    };
    Ok((edits, preview))
}

fn ns_body_name(id: &str, namespaces: &[NamespaceInfo], fallback: &str) -> String {
    namespaces
        .iter()
        .find(|n| n.id == id)
        .map(|n| n.name.clone())
        .unwrap_or_else(|| fallback.to_string())
}

// ------------------------------------------------------------------ export

#[derive(Clone, Debug, Serialize, Deserialize, Type)]
pub struct PlatformExport {
    pub platform: Platform,
    pub destination: String,
    pub include_ai_draft: bool,
}

/// The file a spreadsheet export writes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "lowercase")]
pub enum SheetFormat {
    Csv,
    #[default]
    Xlsx,
}

impl From<SheetFormat> for formats::SheetFormat {
    fn from(f: SheetFormat) -> Self {
        match f {
            SheetFormat::Csv => formats::SheetFormat::Csv,
            SheetFormat::Xlsx => formats::SheetFormat::Xlsx,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, Type)]
pub struct ExportRequest {
    pub platforms: Vec<PlatformExport>,
    /// Empty means all project locales. The source locale is always written.
    pub locales: Vec<String>,
    /// JSON and Web layout.
    pub json_nested: bool,
    pub json_indent: u8,
    pub sheet_format: SheetFormat,
}

#[derive(Clone, Debug, Serialize, Type)]
pub struct FilePreview {
    pub path: String,
    /// `new`, `changed` or `unchanged`.
    pub state: String,
}

#[derive(Clone, Debug, Serialize, Type)]
pub struct UnknownKeys {
    pub namespace: String,
    pub keys: Vec<String>,
}

#[derive(Clone, Debug, Serialize, Type)]
pub struct PlatformPreview {
    pub platform: Platform,
    pub destination: String,
    pub files: Vec<FilePreview>,
    pub warnings: Vec<WarningDto>,
    /// Keys in the destination files that the project does not know (PLAN 7.6 step 5).
    pub unknown_keys: Vec<UnknownKeys>,
}

#[derive(Clone, Debug, Serialize, Type)]
pub struct ExportPreview {
    pub platforms: Vec<PlatformPreview>,
}

/// Default file stem for a namespace on a platform (the sheet's `namespace` column is always the
/// namespace's name).
fn default_stem(platform: Platform, ns: &NamespaceInfo, single: bool) -> String {
    if !single {
        return ns.name.clone();
    }
    match platform {
        Platform::Ios => "Localizable".into(),
        Platform::Android | Platform::Kmp => "strings".into(),
        Platform::Flutter => "app".into(),
        Platform::Json => formats::JSON_DEFAULT_NAMESPACE.into(),
        Platform::Web => formats::WEB_DEFAULT_NAMESPACE.into(),
        Platform::Sheet => ns.name.clone(),
    }
}

/// Builds the catalogs for one platform from the project.
pub fn build_catalogs(
    conn: &Connection,
    platform: Platform,
    locales: &[String],
    include_ai_draft: bool,
) -> Result<(Vec<formats::Catalog>, Vec<WarningDto>), String> {
    let q = |x: rusqlite::Error| x.to_string();
    let plat = platform.as_str();
    let src = query::source_locale(conn).map_err(q)?.unwrap_or_default();
    let namespaces = query::namespaces(conn).map_err(q)?;
    let single = namespaces.len() == 1;
    let mut warnings = Vec::new();
    let mut catalogs = Vec::new();
    // The sheet hands every key to translators under its own name, whatever its platform scope.
    let sheet = !platform.is_app();
    for ns in &namespaces {
        let stem = ns
            .files
            .get(plat)
            .filter(|_| !sheet)
            .cloned()
            .unwrap_or_else(|| default_stem(platform, ns, single));
        let body: Option<NsBody> = conn
            .query_row("SELECT body FROM namespace WHERE id = ?1", [&ns.id], |r| {
                r.get::<_, String>(0)
            })
            .ok()
            .and_then(|b| serde_json::from_str(&b).ok());
        let extra = body
            .and_then(|b| b.extra)
            .and_then(|x| x.get(plat).cloned())
            .filter(|_| !sheet);
        let keys = query::namespace_snapshot(conn, &ns.id).map_err(q)?;
        // Duplicate names (concurrent rename + create): export the smaller id, skip the other.
        let mut by_name: BTreeMap<&str, &str> = BTreeMap::new();
        for k in &keys {
            let e = by_name
                .entry(k.key.name.as_str())
                .or_insert(k.key.key.as_str());
            if k.key.key.as_str() < *e {
                *e = k.key.key.as_str();
            }
        }
        let mut entries = Vec::new();
        for k in &keys {
            if !sheet
                && k.key
                    .platforms
                    .as_ref()
                    .is_some_and(|ps| !ps.iter().any(|p| p == plat))
            {
                continue;
            }
            if by_name.get(k.key.name.as_str()) != Some(&k.key.key.as_str()) {
                warnings.push(warn(
                    &stem,
                    Some(&k.key.name),
                    "skipped",
                    format!(
                        "`{}` has a duplicate name; only one of them is exported",
                        k.key.name
                    ),
                ));
                continue;
            }
            let mut values = BTreeMap::new();
            for (loc, c) in &k.cells {
                if !locales.contains(loc) {
                    continue;
                }
                let Some(value) = c.value.clone().filter(|v| !v.is_empty()) else {
                    continue;
                };
                if c.status == Status::AiDraft && !include_ai_draft && *loc != src {
                    continue;
                }
                values.insert(
                    loc.clone(),
                    formats::Cell {
                        value,
                        needs_review: c.status == Status::AiDraft || c.outdated,
                        extra: c.extra.clone(),
                    },
                );
            }
            entries.push(formats::Entry {
                name: k.key.name.clone(),
                desc: k.key.desc.clone(),
                placeholders: k.key.placeholders.clone(),
                translate: k.key.translate,
                extra: k.key.extra.clone(),
                values,
                names: k
                    .key
                    .names
                    .iter()
                    .filter_map(|(p, n)| Some((Platform::parse(p)?, n.clone())))
                    .filter(|_| !sheet)
                    .collect(),
            });
        }
        let mut locs: Vec<String> = locales.to_vec();
        locs.sort();
        catalogs.push(formats::Catalog {
            namespace: stem,
            source_locale: Some(src.clone()),
            locales: locs,
            entries,
            extra,
        });
    }
    Ok((catalogs, warnings))
}

/// Rejects paths that could escape the destination folder.
fn safe_relative(path: &str) -> Option<PathBuf> {
    if path.is_empty() || path.contains('\\') || path.contains('\0') {
        return None;
    }
    let p = Path::new(path);
    p.components()
        .all(|c| matches!(c, Component::Normal(_)))
        .then(|| p.to_path_buf())
}

pub struct PlannedExport {
    pub preview: PlatformPreview,
    pub files: Vec<formats::OutFile>,
}

/// Plans one platform's export. `title` names the worksheet of an XLSX export (the project name).
pub fn plan_export(
    conn: &Connection,
    req: &ExportRequest,
    pe: &PlatformExport,
    title: &str,
) -> Result<PlannedExport, String> {
    let q = |x: rusqlite::Error| x.to_string();
    let src = query::source_locale(conn)
        .map_err(q)?
        .ok_or("Set the project's source locale first.")?;
    let mut locales = if req.locales.is_empty() {
        query::locales(conn).map_err(q)?
    } else {
        req.locales.clone()
    };
    if !locales.contains(&src) {
        locales.push(src.clone());
    }
    let dest = PathBuf::from(&pe.destination);
    if pe.destination.is_empty() || !dest.is_absolute() {
        return Err(format!(
            "Choose a destination folder for {}.",
            platform_label(pe.platform)
        ));
    }
    let (catalogs, mut warnings) =
        build_catalogs(conn, pe.platform, &locales, pe.include_ai_draft)?;
    let opts = formats::ExportOptions {
        source_locale: src.clone(),
        locales,
        json: formats::JsonOptions {
            nested: req.json_nested,
            indent: req.json_indent,
        },
        sheet: formats::SheetOptions {
            format: req.sheet_format.into(),
            title: title.to_string(),
        },
    };
    let result = formats::export(pe.platform, &catalogs, &opts);
    warnings.extend(result.warnings.iter().map(WarningDto::from));
    let mut files = Vec::new();
    let mut previews = Vec::new();
    for f in result.files {
        let Some(rel) = safe_relative(&f.path) else {
            warnings.push(warn(
                "",
                None,
                "skipped",
                format!("unsafe output path `{}`", f.path),
            ));
            continue;
        };
        let target = dest.join(rel);
        let state = match fs::read(&target) {
            Ok(old) if old == f.bytes => "unchanged",
            Ok(_) => "changed",
            Err(_) => "new",
        };
        previews.push(FilePreview {
            path: f.path.clone(),
            state: state.into(),
        });
        files.push(f);
    }
    // Keys in the destination that the project does not know.
    let mut unknown_keys = Vec::new();
    if dest.is_dir() {
        // Only the files this export replaces matter.
        let existing: Vec<formats::InFile> = files
            .iter()
            .filter_map(|f| {
                let target = dest.join(safe_relative(&f.path)?);
                let small = fs::metadata(&target).ok()?.len() <= MAX_FILE_BYTES;
                Some(formats::InFile {
                    path: f.path.clone(),
                    bytes: fs::read(&target).ok().filter(|_| small)?,
                })
            })
            .collect();
        if !existing.is_empty() {
            let opts = formats::ImportOptions {
                source_locale: Some(src.clone()),
            };
            let ours_in: Vec<formats::InFile> = files
                .iter()
                .map(|f| formats::InFile {
                    path: f.path.clone(),
                    bytes: f.bytes.clone(),
                })
                .collect();
            if let (Ok(theirs), Ok(ours)) = (
                formats::import(pe.platform, &existing, &opts),
                formats::import(pe.platform, &ours_in, &opts),
            ) {
                for cat in &theirs.catalogs {
                    let known: BTreeSet<&str> = ours
                        .catalogs
                        .iter()
                        .filter(|c| c.namespace == cat.namespace)
                        .flat_map(|c| c.entries.iter().map(|e| e.name.as_str()))
                        .collect();
                    let missing: Vec<String> = cat
                        .entries
                        .iter()
                        .map(|e| e.name.clone())
                        .filter(|n| !known.contains(n.as_str()))
                        .collect();
                    if !missing.is_empty() {
                        unknown_keys.push(UnknownKeys {
                            namespace: cat.namespace.clone(),
                            keys: missing,
                        });
                    }
                }
            }
        }
    }
    Ok(PlannedExport {
        preview: PlatformPreview {
            platform: pe.platform,
            destination: pe.destination.clone(),
            files: previews,
            warnings,
            unknown_keys,
        },
        files,
    })
}

/// Writes files with temp-file-then-rename. Returns the number of files written.
pub fn write_files(dest: &Path, files: &[formats::OutFile]) -> Result<u32, String> {
    let mut n = 0;
    for f in files {
        let rel =
            safe_relative(&f.path).ok_or_else(|| format!("unsafe output path `{}`", f.path))?;
        let target = dest.join(rel);
        if fs::read(&target).ok().as_deref() == Some(f.bytes.as_slice()) {
            continue;
        }
        let parent = target.parent().ok_or("bad path")?;
        fs::create_dir_all(parent).map_err(|e| format!("{}: {e}", parent.display()))?;
        let tmp = parent.join(format!(
            ".{}.l10nkit-tmp",
            target.file_name().unwrap_or_default().to_string_lossy()
        ));
        fs::write(&tmp, &f.bytes).map_err(|e| format!("{}: {e}", tmp.display()))?;
        fs::rename(&tmp, &target).map_err(|e| format!("{}: {e}", target.display()))?;
        n += 1;
    }
    Ok(n)
}

// ------------------------------------------------------------------ templates

/// Where a platform's files live in a real project, for the template's README.
fn template_location(platform: Platform) -> (&'static str, &'static str) {
    match platform {
        Platform::Ios => (
            "the folder that contains Localizable.xcstrings (in Xcode: File > New > File > String Catalog)",
            "Localizable.xcstrings holds every language in one file. Xcode fills it in as you build.",
        ),
        Platform::Android => (
            "your module's res folder, for example app/src/main/res",
            "values/ holds the source language; values-<lang>/ holds each translation (pt-BR is values-pt-rBR).",
        ),
        Platform::Kmp => (
            "your composeResources folder, for example composeApp/src/commonMain/composeResources",
            "values/ holds the source language; values-<lang>/ holds each translation. Arguments are positional (%1$s, %1$d).",
        ),
        Platform::Flutter => (
            "the folder set as arb-dir in l10n.yaml, for example lib/l10n",
            "One <namespace>_<locale>.arb file per language. Descriptions and placeholder types go in the source-language file only.",
        ),
        Platform::Json => (
            "the folder that contains <locale>.json files (or <locale>/<namespace>.json for several namespaces)",
            "One file per language. Nested objects become dotted key names; plurals are ICU strings.",
        ),
        Platform::Web => (
            "your i18next locales folder, for example public/locales",
            "One folder per language holding translation.json (i18next's default namespace); more namespaces are more files.\n\
             Placeholders are {{name}}; a plural is a set of keys selected by count: items_one, items_other (and _zero, _two, _few, _many where the language needs them).",
        ),
        Platform::Sheet => (
            "anywhere: the spreadsheet is for translators, your app does not load it",
            "strings.xlsx and strings.csv hold the same sheet: one row per key, one column per language (source first).\n\
             A plural has one row per form, named in the plural column (zero, one, two, few, many, other).\n\
             Placeholders are {name}. An empty cell is no translation: importing never deletes anything.",
        ),
    }
}

/// Sample files for a platform, written by the real exporter so they always match what import accepts.
/// Shows a plain string, a description, a placeholder, a plural and a non-translatable string.
pub fn template_files(platform: Platform, source: &str) -> Result<Vec<formats::OutFile>, String> {
    use l10nkit_core::{Placeholder, PlaceholderType};
    let target = if source.starts_with("fr") { "de" } else { "fr" };
    let tr = |s: &str, t: &str| -> BTreeMap<String, formats::Cell> {
        [(source, s), (target, t)]
            .into_iter()
            .map(|(l, v)| {
                (
                    l.to_string(),
                    formats::Cell {
                        value: Value::text(v),
                        needs_review: false,
                        extra: None,
                    },
                )
            })
            .collect()
    };
    let plural = |one: &str, other: &str| Value::Plural {
        plural: BTreeMap::from([("one".into(), one.into()), ("other".into(), other.into())]),
        arg: "count".into(),
    };
    let ph = |name: &str, ty| Placeholder {
        name: name.into(),
        ty,
        spec: BTreeMap::new(),
        extra: None,
    };
    let (fr, de) = (target == "fr", target == "de");
    let pick = |f: &'static str, d: &'static str, e: &'static str| {
        if fr {
            f
        } else if de {
            d
        } else {
            e
        }
    };
    let entry = |name: &str, desc: &str, placeholders, translate, values| formats::Entry {
        name: name.into(),
        desc: Some(desc.into()),
        placeholders,
        translate,
        extra: None,
        values,
        names: BTreeMap::new(),
    };
    let entries = vec![
        entry(
            "home.title",
            "Title of the home screen.",
            vec![],
            true,
            tr("Welcome", pick("Bienvenue", "Willkommen", "Welcome")),
        ),
        entry(
            "home.greeting",
            "Greets the signed-in user by first name.",
            vec![ph("name", PlaceholderType::String)],
            true,
            tr(
                "Hello, {name}!",
                pick("Bonjour, {name} !", "Hallo, {name}!", "Hello, {name}!"),
            ),
        ),
        entry(
            "cart.items_count",
            "Number of items in the cart.",
            vec![ph("count", PlaceholderType::Int)],
            true,
            BTreeMap::from([
                (
                    source.to_string(),
                    formats::Cell {
                        value: plural("{count} item", "{count} items"),
                        needs_review: false,
                        extra: None,
                    },
                ),
                (
                    target.to_string(),
                    formats::Cell {
                        value: plural(
                            pick("{count} article", "{count} Artikel", "{count} item"),
                            pick("{count} articles", "{count} Artikel", "{count} items"),
                        ),
                        needs_review: false,
                        extra: None,
                    },
                ),
            ]),
        ),
        entry(
            "app.name",
            "The app's name. Never translated.",
            vec![],
            false,
            BTreeMap::from([(
                source.to_string(),
                formats::Cell {
                    value: Value::text("MyApp"),
                    needs_review: false,
                    extra: None,
                },
            )]),
        ),
    ];
    let namespace = match platform {
        Platform::Ios => "Localizable",
        Platform::Android | Platform::Kmp | Platform::Sheet => "strings",
        Platform::Flutter => "app",
        Platform::Json => formats::JSON_DEFAULT_NAMESPACE,
        Platform::Web => formats::WEB_DEFAULT_NAMESPACE,
    };
    let mut locales = vec![source.to_string(), target.to_string()];
    locales.sort();
    let catalog = formats::Catalog {
        namespace: namespace.into(),
        source_locale: Some(source.into()),
        locales: locales.clone(),
        entries,
        extra: None,
    };
    let mut opts = formats::ExportOptions {
        source_locale: source.into(),
        locales,
        json: formats::JsonOptions {
            nested: true,
            indent: 2,
        },
        sheet: formats::SheetOptions {
            format: formats::SheetFormat::Xlsx,
            title: "Strings".into(),
        },
    };
    let catalogs = [catalog];
    let mut result = formats::export(platform, &catalogs, &opts);
    if platform == Platform::Sheet {
        // The same sheet as CSV, for tools other than Excel.
        opts.sheet.format = formats::SheetFormat::Csv;
        result
            .files
            .extend(formats::export(platform, &catalogs, &opts).files);
    }
    if result.files.is_empty() {
        return Err("Could not build the template.".into());
    }
    let (where_, layout) = template_location(platform);
    let mut readme = format!(
        "L10nKit import template: {label}\n\n\
         These files show the format L10nKit imports for {label}.\n\n\
         Where the files go in your project: {where_}.\n\
         {layout}\n\n\
         To import: Import > {label} > {choose}.\n\
         Source language: {source}. Example translation: {target}.\n\n\
         The samples show a plain string (home.title), a placeholder (home.greeting), a plural\n\
         (cart.items_count) and a string that is never translated (app.name). Key names follow\n\
         each platform's rules, so they may look different from the names above.\n\nFiles:\n",
        label = platform_label(platform),
        choose = if platform == Platform::Sheet {
            "choose strings.xlsx or strings.csv"
        } else {
            "choose this folder (the one that contains this README)"
        },
    );
    for f in &result.files {
        readme.push_str(&format!("  {}\n", f.path));
    }
    let mut files = result.files;
    files.push(formats::OutFile {
        path: "README.txt".into(),
        bytes: readme.into_bytes(),
    });
    Ok(files)
}

/// Writes a template into a new folder under `parent` and returns that folder.
pub fn write_template(
    platform: Platform,
    parent: &Path,
    source: &str,
) -> Result<(PathBuf, Vec<String>), String> {
    if !parent.is_dir() {
        return Err("Choose an existing folder.".into());
    }
    let files = template_files(platform, source)?;
    let base = format!("L10nKit {} template", platform_label(platform));
    let mut dest = parent.join(&base);
    let mut n = 2;
    while dest.exists() {
        dest = parent.join(format!("{base} {n}"));
        n += 1;
    }
    write_files(&dest, &files)?;
    Ok((dest, files.into_iter().map(|f| f.path).collect()))
}

/// Every value that can be sent for AI translation: not raw, not empty.
pub fn translatable(v: &Value) -> bool {
    !v.is_empty() && !matches!(v, Value::Raw { .. })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_escaping_paths() {
        assert!(safe_relative("values-fr/strings.xml").is_some());
        assert!(safe_relative("../x").is_none());
        assert!(safe_relative("/etc/passwd").is_none());
        assert!(safe_relative("a\\..\\b").is_none());
        assert!(safe_relative("").is_none());
    }
}

#[cfg(test)]
mod roundtrip {
    use super::*;

    fn fixtures() -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../fixtures")
    }

    fn fixture_root(p: Platform) -> PathBuf {
        let f = fixtures();
        match p {
            Platform::Ios => f.join("ios/App/Resources"),
            Platform::Android => f.join("android/res"),
            Platform::Kmp => f.join("kmp/composeApp/src/commonMain/composeResources"),
            Platform::Flutter => f.join("flutter/lib/l10n"),
            Platform::Json => f.join("json/nested/locales"),
            Platform::Web => f.join("web/public/locales"),
            // A spreadsheet is picked as a file. Written by the exporter (see
            // `sheet_fixtures_match_the_exporter`).
            Platform::Sheet => f.join("sheet/strings.csv"),
        }
    }

    fn new_project(tmp: &Path) -> Project {
        let dev = l10nkit_core::ids::new_device_id();
        Project::create(tmp, "Test", &tmp.join("data"), &dev, "Tester", "0.1.0").unwrap()
    }

    fn import(p: &mut Project, platform: Platform) -> ImportPreview {
        import_from(p, platform, &fixture_root(platform))
    }

    fn import_from(p: &mut Project, platform: Platform, root: &Path) -> ImportPreview {
        let src = p.source_locale().unwrap().unwrap_or_else(|| "en".into());
        let pending = parse_import(platform, root, &src).unwrap();
        let (edits, preview) = plan_import(p, p.conn(), &pending).unwrap();
        p.apply(edits).unwrap();
        p.flush().unwrap();
        // Importing the same files again changes nothing.
        let (again, _) = plan_import(p, p.conn(), &pending).unwrap();
        assert!(
            again.is_empty(),
            "re-import of {platform:?} produced {} edits: {:?}",
            again.len(),
            again.first()
        );
        preview
    }

    fn export(p: &Project, platform: Platform, dest: &Path) -> PlatformPreview {
        export_as(p, platform, dest, SheetFormat::Csv)
    }

    fn export_as(
        p: &Project,
        platform: Platform,
        dest: &Path,
        sheet_format: SheetFormat,
    ) -> PlatformPreview {
        let req = ExportRequest {
            platforms: vec![],
            locales: vec![],
            json_nested: true,
            json_indent: 2,
            sheet_format,
        };
        let pe = PlatformExport {
            platform,
            destination: dest.to_string_lossy().to_string(),
            include_ai_draft: true,
        };
        let plan = plan_export(p.conn(), &req, &pe, "Demo").unwrap();
        write_files(dest, &plan.files).unwrap();
        plan.preview
    }

    /// Import a fixture into a project, export it to the same platform: the files are byte-identical.
    /// Then export to every other platform without errors.
    #[test]
    fn import_export_every_platform() {
        for platform in Platform::ALL {
            let tmp = tempfile::tempdir().unwrap();
            let mut p = new_project(tmp.path());
            let preview = import(&mut p, platform);
            assert!(
                preview.namespaces.iter().all(|n| n.keys > 0),
                "{platform:?}"
            );
            let out = tmp.path().join("out");
            let pv = export(&p, platform, &out);
            assert!(pv.unknown_keys.is_empty());
            for f in read_folder(platform, &fixture_root(platform)).unwrap() {
                let written = fs::read(out.join(&f.path))
                    .unwrap_or_else(|_| panic!("{platform:?}: {} not written", f.path));
                assert!(
                    written == f.bytes,
                    "{platform:?}: {} differs\n--- expected\n{}\n--- got\n{}",
                    f.path,
                    String::from_utf8_lossy(&f.bytes),
                    String::from_utf8_lossy(&written)
                );
            }
            for other in Platform::ALL.into_iter().filter(|o| *o != platform) {
                let dest = tmp.path().join(format!("to-{}", other.as_str()));
                let pv = export(&p, other, &dest);
                assert!(
                    !pv.files.is_empty(),
                    "{platform:?} -> {other:?} wrote nothing"
                );
            }
        }
    }

    /// Every template imports cleanly: four keys, two locales, no warnings, and the plural survives.
    #[test]
    fn templates_import_cleanly() {
        for platform in Platform::ALL {
            for source in ["en", "fr"] {
                let tmp = tempfile::tempdir().unwrap();
                let (dir, files) = write_template(platform, tmp.path(), source).unwrap();
                assert!(files.contains(&"README.txt".to_string()));
                // A spreadsheet template holds the same sheet twice; each file imports alone.
                let picks = if platform == Platform::Sheet {
                    assert_eq!(files.len(), 3, "{files:?}");
                    vec![dir.join("strings.csv"), dir.join("strings.xlsx")]
                } else {
                    vec![dir.clone()]
                };
                for pick in picks {
                    let pending = parse_import(platform, &pick, source).unwrap();
                    assert!(
                        pending.warnings.is_empty(),
                        "{platform:?} {source}: {:?}",
                        pending.warnings
                    );
                    assert_eq!(pending.catalogs.len(), 1, "{platform:?}");
                    let cat = &pending.catalogs[0];
                    assert_eq!(cat.entries.len(), 4, "{platform:?}");
                    assert_eq!(cat.locales.len(), 2, "{platform:?}");
                    assert!(
                        cat.entries.iter().any(|e| e
                            .values
                            .values()
                            .any(|c| matches!(c.value, Value::Plural { .. }))),
                        "{platform:?}: plural lost"
                    );
                    let home = tmp
                        .path()
                        .join(format!("project-{}", pick.display().to_string().len()));
                    let p = new_project(&home);
                    let (_, preview) = plan_import(&p, p.conn(), &pending).unwrap();
                    assert_eq!(preview.namespaces[0].new_keys, 4);
                }
                // A second template does not overwrite the first.
                let (again, _) = write_template(platform, tmp.path(), source).unwrap();
                assert_ne!(again, dir);
            }
        }
    }

    /// Unknown keys in the destination stop the export.
    #[test]
    fn unknown_destination_keys_are_reported() {
        let tmp = tempfile::tempdir().unwrap();
        let mut p = new_project(tmp.path());
        import(&mut p, Platform::Flutter);
        let dest = tmp.path().join("dest");
        export(&p, Platform::Flutter, &dest);
        let en = dest.join("app_en.arb");
        let text =
            fs::read_to_string(&en)
                .unwrap()
                .replacen('{', "{\n  \"strangerKey\": \"Hi\",", 1);
        fs::write(&en, text).unwrap();
        let req = ExportRequest {
            platforms: vec![],
            locales: vec![],
            json_nested: true,
            json_indent: 2,
            sheet_format: SheetFormat::Xlsx,
        };
        let pe = PlatformExport {
            platform: Platform::Flutter,
            destination: dest.to_string_lossy().to_string(),
            include_ai_draft: true,
        };
        let plan = plan_export(p.conn(), &req, &pe, "Demo").unwrap();
        assert_eq!(plan.preview.unknown_keys.len(), 1);
        assert_eq!(
            plan.preview.unknown_keys[0].keys,
            vec!["strangerKey".to_string()]
        );
    }

    /// Whether two exported sheets are the same. CSV compares bytes. XLSX compares the files inside
    /// the zip: its headers record the OS that wrote it (Unix or DOS), so the bytes differ between
    /// macOS/Linux and Windows while the workbook is identical.
    fn same_sheet(a: &Path, b: &Path) -> bool {
        let (Ok(x), Ok(y)) = (fs::read(a), fs::read(b)) else {
            return false;
        };
        if a.extension().is_none_or(|e| e != "xlsx") {
            return x == y;
        }
        fn entries(bytes: Vec<u8>) -> Option<Vec<(String, Vec<u8>)>> {
            let mut z = zip::ZipArchive::new(std::io::Cursor::new(bytes)).ok()?;
            (0..z.len())
                .map(|i| {
                    let mut f = z.by_index(i).ok()?;
                    let mut data = Vec::new();
                    std::io::Read::read_to_end(&mut f, &mut data).ok()?;
                    Some((f.name().ok()?.to_string(), data))
                })
                .collect()
        }
        let (x, y) = (entries(x), entries(y));
        x.is_some() && x == y
    }

    /// The spreadsheet fixtures are what the exporter writes for the Android fixture, so the round
    /// trip below can compare bytes. `L10NKIT_UPDATE_FIXTURES=1` rewrites them.
    #[test]
    fn sheet_fixtures_match_the_exporter() {
        let tmp = tempfile::tempdir().unwrap();
        let mut p = new_project(tmp.path());
        import(&mut p, Platform::Android);
        let dir = fixtures().join("sheet");
        for format in [SheetFormat::Csv, SheetFormat::Xlsx] {
            let out = tmp.path().join(format!("{format:?}"));
            let pv = export_as(&p, Platform::Sheet, &out, format);
            assert_eq!(pv.files.len(), 1);
            let name = &pv.files[0].path;
            let bytes = fs::read(out.join(name)).unwrap();
            if std::env::var_os("L10NKIT_UPDATE_FIXTURES").is_some() {
                fs::create_dir_all(&dir).unwrap();
                fs::write(dir.join(name), &bytes).unwrap();
            }
            assert!(
                same_sheet(&dir.join(name), &out.join(name)),
                "fixtures/sheet/{name} is stale: run with L10NKIT_UPDATE_FIXTURES=1"
            );
        }
    }

    /// Import the Excel fixture, export it as Excel again (byte-identical), and as CSV; importing
    /// either export changes nothing.
    #[test]
    fn sheet_xlsx_round_trip() {
        let tmp = tempfile::tempdir().unwrap();
        let mut p = new_project(tmp.path());
        let xlsx = fixtures().join("sheet/strings.xlsx");
        let preview = import_from(&mut p, Platform::Sheet, &xlsx);
        assert!(preview.namespaces[0].keys > 0);
        assert!(preview.warnings.is_empty(), "{:?}", preview.warnings);
        let out = tmp.path().join("out");
        export_as(&p, Platform::Sheet, &out, SheetFormat::Xlsx);
        assert!(same_sheet(&out.join("strings.xlsx"), &xlsx));
        export_as(&p, Platform::Sheet, &out, SheetFormat::Csv);
        for file in ["strings.xlsx", "strings.csv"] {
            let pending = parse_import(Platform::Sheet, &out.join(file), "en").unwrap();
            let (edits, _) = plan_import(&p, p.conn(), &pending).unwrap();
            assert!(edits.is_empty(), "{file}: {:?}", edits.first());
        }
    }

    /// A sheet never changes what belongs to the key: its plural argument, its placeholder table,
    /// its translate flag, its platform scope. Translations of a "do not translate" key are ignored.
    #[test]
    fn sheet_import_keeps_key_settings() {
        let tmp = tempfile::tempdir().unwrap();
        let mut p = new_project(tmp.path());
        import(&mut p, Platform::Web);
        let ns = query::namespaces(p.conn()).unwrap()[0].id.clone();
        let snap = query::namespace_snapshot(p.conn(), &ns).unwrap();
        let find = |name: &str| snap.iter().find(|k| k.key.name == name).unwrap().clone();
        let mut title = find("app.title").key;
        title.translate = false;
        title.platforms = Some(vec!["web".into()]);
        let items = find("cart.items");
        let renamed = |v: &Value| match v {
            Value::Plural { plural, .. } => Value::Plural {
                plural: plural
                    .iter()
                    .map(|(k, s)| (k.clone(), s.replace("{count}", "{n}")))
                    .collect(),
                arg: "n".into(),
            },
            other => other.clone(),
        };
        let mut edits = vec![Edit::Key(title)];
        for (loc, c) in &items.cells {
            edits.push(Edit::Cell(CellBody {
                key: items.key.key.clone(),
                loc: loc.clone(),
                value: c.value.as_ref().map(renamed),
                status: Status::Translated,
                src: None,
                extra: None,
            }));
        }
        p.apply(edits).unwrap();
        let sheet = tmp.path().join("in.csv");
        fs::write(
            &sheet,
            "namespace,key,plural,en,pl\n\
             translation,app.title,,L10nKit Demo,Zmieniony tytuł\n\
             translation,cart.items,one,{n} item,{n} produkt\n\
             translation,cart.items,other,{n} items,{n} rzeczy\n",
        )
        .unwrap();
        let pending = parse_import(Platform::Sheet, &sheet, "en").unwrap();
        let (edits, preview) = plan_import(&p, p.conn(), &pending).unwrap();
        assert!(
            preview
                .warnings
                .iter()
                .any(|w| w.key.as_deref() == Some("app.title") && w.locale.as_deref() == Some("pl")),
            "{:?}",
            preview.warnings
        );
        // Only the changed Polish `other` form is an edit; the key itself is untouched.
        assert_eq!(edits.len(), 1, "{edits:?}");
        let Edit::Cell(c) = &edits[0] else {
            panic!("{:?}", edits[0])
        };
        assert_eq!(c.loc, "pl");
        assert!(
            matches!(&c.value, Some(Value::Plural { arg, plural }) if arg == "n" && plural["other"] == "{n} rzeczy")
        );
        // The source cell is unchanged, so the edited translation is current, not outdated.
        assert!(c.src.is_some());
    }
}
