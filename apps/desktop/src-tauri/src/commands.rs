//! Typed IPC commands. The webview gets no file-system, shell or HTTP access: everything goes through here.

use crate::bridge::{self, ExportPreview, ExportRequest, ImportPreview};
use crate::secrets;
use crate::settings::{AiPreset, AiProfile, ExportPrefs, RecentProject};
use crate::state::{AppState, Open, lock};
use crate::sync;
use l10nkit_core::query::{self, KeyDetail, LocaleStats, NamespaceInfo, RowsPage, RowsQuery};
use l10nkit_core::{GlossaryBody, KeyBody, Platform, Project, Status, Value, canonical_locale};
use serde::{Deserialize, Serialize};
use serde_json::Value as Json;
use specta::Type;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use tauri::{AppHandle, State};

type Res<T> = Result<T, String>;

fn err<E: std::fmt::Display>(e: E) -> String {
    e.to_string()
}

// ------------------------------------------------------------------ app & project

#[derive(Serialize, Type)]
pub struct AppInfo {
    pub version: String,
    pub author: Option<String>,
    pub recent: Vec<RecentProject>,
}

#[tauri::command]
#[specta::specta]
pub fn app_info(state: State<'_, AppState>) -> AppInfo {
    let s = lock(&state.settings);
    AppInfo {
        version: state.app_version.clone(),
        author: s.author.clone(),
        recent: s.recent.clone(),
    }
}

#[tauri::command]
#[specta::specta]
pub fn set_author(state: State<'_, AppState>, name: String) -> Res<()> {
    let name = name.trim().to_string();
    if name.is_empty() || name.len() > 100 {
        return Err("Enter a name between 1 and 100 characters.".into());
    }
    lock(&state.settings).author = Some(name.clone());
    state.save_settings()?;
    if let Ok(open) = state.current() {
        lock(&open.project).author = name;
    }
    Ok(())
}

#[derive(Serialize, Type)]
pub struct ProjectInfo {
    pub id: String,
    pub name: String,
    pub path: String,
    pub source_locale: Option<String>,
    pub locales: Vec<String>,
    pub namespaces: Vec<NamespaceInfo>,
    pub read_only: bool,
    /// More than one device has written to the folder: team sync is in use (experimental).
    pub shared: bool,
    pub can_undo: bool,
    pub can_redo: bool,
    pub ai_instructions: String,
}

fn project_name(folder: &Path) -> String {
    folder
        .file_name()
        .map(|n| n.to_string_lossy().trim_end_matches(".l10nkit").to_string())
        .unwrap_or_default()
}

fn info(open: &Open) -> Res<ProjectInfo> {
    let p = lock(&open.project);
    let conn = p.conn();
    let devices = std::fs::read_dir(p.folder.join("changes"))
        .map(|d| d.flatten().count())
        .unwrap_or(0);
    Ok(ProjectInfo {
        id: p.project_id.clone(),
        name: project_name(&p.folder),
        path: p.folder.to_string_lossy().to_string(),
        source_locale: query::source_locale(conn).map_err(err)?,
        locales: query::locales(conn).map_err(err)?,
        namespaces: query::namespaces(conn).map_err(err)?,
        read_only: p.read_only,
        shared: devices > 1,
        can_undo: p.can_undo(),
        can_redo: p.can_redo(),
        ai_instructions: query::setting(conn, "ai_instructions")
            .map_err(err)?
            .and_then(|v| v.as_str().map(str::to_string))
            .unwrap_or_default(),
    })
}

fn author(state: &AppState) -> Res<String> {
    lock(&state.settings)
        .author
        .clone()
        .ok_or_else(|| "Set your display name first.".to_string())
}

fn activate(app: &AppHandle, state: &AppState, mut project: Project) -> Res<ProjectInfo> {
    // Close the previous project cleanly first.
    if let Some(prev) = lock(&state.open).take() {
        let _ = lock(&prev.project).flush();
    }
    project.flush().map_err(err)?; // anything still pending from a previous session
    let _ = project.coalesce_own_files();
    project.scan().map_err(err)?;
    let reader = l10nkit_core::index::open_reader(project.db_path()).map_err(err)?;
    let path = project.folder.to_string_lossy().to_string();
    let name = project_name(&project.folder);
    let open = Arc::new(Open {
        project: Mutex::new(project),
        reader: Mutex::new(reader),
        pending_import: Mutex::new(None),
    });
    *lock(&state.open) = Some(open.clone());
    lock(&state.settings).remember_project(&path, &name);
    state.save_settings()?;
    sync::watch(app, state, &PathBuf::from(&path));
    info(&open)
}

#[tauri::command]
#[specta::specta]
pub fn create_project(
    app: AppHandle,
    state: State<'_, AppState>,
    parent: String,
    name: String,
    source_locale: String,
) -> Res<ProjectInfo> {
    let author = author(&state)?;
    let src = canonical_locale(&source_locale)
        .ok_or("Enter a valid source locale, for example en or pt-BR.")?;
    let name = name.trim();
    if name.is_empty() {
        return Err("Enter a project name.".into());
    }
    let mut p = Project::create(
        Path::new(&parent),
        name,
        &state.data_dir,
        &state.device,
        &author,
        &state.app_version,
    )
    .map_err(err)?;
    p.set_setting("source_locale", Json::String(src.clone()))
        .map_err(err)?;
    p.set_locale(&src, true).map_err(err)?;
    p.add_namespace(name).map_err(err)?;
    p.flush().map_err(err)?;
    activate(&app, &state, p)
}

#[tauri::command]
#[specta::specta]
pub fn open_project(app: AppHandle, state: State<'_, AppState>, path: String) -> Res<ProjectInfo> {
    let author = author(&state)?;
    let mut folder = PathBuf::from(&path);
    if folder.file_name().is_some_and(|n| n == "project.json") {
        folder.pop();
    }
    let p = Project::open(
        &folder,
        &state.data_dir,
        &state.device,
        &author,
        &state.app_version,
    )
    .map_err(err)?;
    activate(&app, &state, p)
}

#[tauri::command]
#[specta::specta]
pub fn close_project(state: State<'_, AppState>) -> Res<()> {
    if let Some(open) = lock(&state.open).take() {
        lock(&open.project).flush().map_err(err)?;
    }
    *lock(&state.watcher) = None;
    Ok(())
}

#[tauri::command]
#[specta::specta]
pub fn project_info(state: State<'_, AppState>) -> Res<Option<ProjectInfo>> {
    match lock(&state.open).clone() {
        Some(open) => info(&open).map(Some),
        None => Ok(None),
    }
}

// ------------------------------------------------------------------ queries (read connection)

#[tauri::command]
#[specta::specta]
pub async fn query_rows(state: State<'_, AppState>, query: RowsQuery) -> Res<RowsPage> {
    let open = state.current()?;
    let conn = lock(&open.reader);
    query::rows(&conn, &query).map_err(err)
}

#[tauri::command]
#[specta::specta]
pub async fn locale_stats(state: State<'_, AppState>) -> Res<Vec<LocaleStats>> {
    let open = state.current()?;
    let conn = lock(&open.reader);
    query::locale_stats(&conn).map_err(err)
}

#[tauri::command]
#[specta::specta]
pub async fn key_detail(state: State<'_, AppState>, key: String) -> Res<Option<KeyDetail>> {
    let open = state.current()?;
    let conn = lock(&open.reader);
    query::key_detail(&conn, &key).map_err(err)
}

#[derive(Serialize, Type)]
pub struct PluralInfo {
    pub locale: String,
    pub categories: Vec<String>,
}

#[tauri::command]
#[specta::specta]
pub fn plural_categories(locales: Vec<String>) -> Vec<PluralInfo> {
    locales
        .into_iter()
        .map(|l| PluralInfo {
            categories: l10nkit_core::plural_categories(&l)
                .into_iter()
                .map(str::to_string)
                .collect(),
            locale: l,
        })
        .collect()
}

// ------------------------------------------------------------------ edits (writer)

fn edit<T>(
    app: &AppHandle,
    state: &AppState,
    f: impl FnOnce(&mut Project) -> Result<T, l10nkit_core::project::Error>,
) -> Res<T> {
    let open = state.current()?;
    let out = {
        let mut p = lock(&open.project);
        f(&mut p).map_err(err)?
    };
    sync::changed(app);
    Ok(out)
}

#[tauri::command]
#[specta::specta]
pub fn edit_cell(
    app: AppHandle,
    state: State<'_, AppState>,
    key: String,
    loc: String,
    value: Option<Value>,
    status: Status,
) -> Res<()> {
    edit(&app, &state, |p| {
        p.edit_cell(&key, &loc, value, status).map(|_| ())
    })
}

#[tauri::command]
#[specta::specta]
pub fn set_status(
    app: AppHandle,
    state: State<'_, AppState>,
    key: String,
    loc: String,
    status: Status,
) -> Res<()> {
    edit(&app, &state, |p| {
        p.set_status(&key, &loc, status).map(|_| ())
    })
}

#[tauri::command]
#[specta::specta]
pub fn resolve_conflict(
    app: AppHandle,
    state: State<'_, AppState>,
    key: String,
    loc: String,
    version: String,
) -> Res<()> {
    edit(&app, &state, |p| {
        p.resolve_conflict(&key, &loc, &version).map(|_| ())
    })
}

#[tauri::command]
#[specta::specta]
pub fn add_key(
    app: AppHandle,
    state: State<'_, AppState>,
    ns: String,
    name: String,
) -> Res<String> {
    let name = name.trim().to_string();
    if name.is_empty() {
        return Err("Enter a key name.".into());
    }
    edit(&app, &state, |p| p.add_key(&ns, &name))
}

#[tauri::command]
#[specta::specta]
pub fn rename_key(
    app: AppHandle,
    state: State<'_, AppState>,
    key: String,
    name: String,
) -> Res<()> {
    let name = name.trim().to_string();
    if name.is_empty() {
        return Err("Enter a key name.".into());
    }
    edit(&app, &state, |p| p.rename_key(&key, &name).map(|_| ()))
}

#[tauri::command]
#[specta::specta]
pub fn delete_key(app: AppHandle, state: State<'_, AppState>, key: String) -> Res<()> {
    edit(&app, &state, |p| p.delete_key(&key).map(|_| ()))
}

#[tauri::command]
#[specta::specta]
pub fn update_key(app: AppHandle, state: State<'_, AppState>, body: KeyBody) -> Res<()> {
    edit(&app, &state, |p| p.update_key(body).map(|_| ()))
}

#[tauri::command]
#[specta::specta]
pub fn set_locale(
    app: AppHandle,
    state: State<'_, AppState>,
    loc: String,
    present: bool,
) -> Res<()> {
    edit(&app, &state, |p| p.set_locale(&loc, present).map(|_| ()))
}

#[tauri::command]
#[specta::specta]
pub fn add_namespace(app: AppHandle, state: State<'_, AppState>, name: String) -> Res<String> {
    let name = name.trim().to_string();
    if name.is_empty() {
        return Err("Enter a name.".into());
    }
    edit(&app, &state, |p| p.add_namespace(&name))
}

/// Shared project settings with text values: `source_locale`, `ai_instructions`.
#[tauri::command]
#[specta::specta]
pub fn set_project_setting(
    app: AppHandle,
    state: State<'_, AppState>,
    name: String,
    value: String,
) -> Res<()> {
    if !["source_locale", "ai_instructions"].contains(&name.as_str()) {
        return Err(format!("Unknown setting {name}"));
    }
    let value = Json::String(value);
    let value = if name == "source_locale" {
        let loc = value
            .as_str()
            .and_then(canonical_locale)
            .ok_or("Enter a valid locale code.")?;
        Json::String(loc)
    } else {
        value
    };
    edit(&app, &state, |p| {
        if let Some(loc) = value.as_str().filter(|_| name == "source_locale") {
            p.set_locale(loc, true)?;
        }
        p.set_setting(&name, value).map(|_| ())
    })
}

#[tauri::command]
#[specta::specta]
pub fn undo(app: AppHandle, state: State<'_, AppState>) -> Res<()> {
    edit(&app, &state, |p| p.undo().map(|_| ()))
}

#[tauri::command]
#[specta::specta]
pub fn redo(app: AppHandle, state: State<'_, AppState>) -> Res<()> {
    edit(&app, &state, |p| p.redo().map(|_| ()))
}

// ------------------------------------------------------------------ glossary

#[tauri::command]
#[specta::specta]
pub async fn glossary_list(state: State<'_, AppState>) -> Res<Vec<GlossaryBody>> {
    let open = state.current()?;
    let conn = lock(&open.reader);
    query::glossary(&conn).map_err(err)
}

/// Creates (empty `gid`) or updates a glossary entry.
#[tauri::command]
#[specta::specta]
pub fn glossary_save(
    app: AppHandle,
    state: State<'_, AppState>,
    mut entry: GlossaryBody,
) -> Res<String> {
    if entry.source.trim().is_empty() {
        return Err("Enter the source term.".into());
    }
    if entry.gid.is_empty() {
        entry.gid = l10nkit_core::ids::new_random_id();
    }
    let gid = entry.gid.clone();
    edit(&app, &state, |p| {
        p.apply(vec![l10nkit_core::Edit::Glossary(entry)])
            .map(|_| gid)
    })
}

#[tauri::command]
#[specta::specta]
pub fn glossary_delete(
    app: AppHandle,
    state: State<'_, AppState>,
    mut entry: GlossaryBody,
) -> Res<()> {
    entry.del = true;
    edit(&app, &state, |p| {
        p.apply(vec![l10nkit_core::Edit::Glossary(entry)])
            .map(|_| ())
    })
}

// ------------------------------------------------------------------ import

#[tauri::command]
#[specta::specta]
pub async fn import_preview(
    state: State<'_, AppState>,
    platform: Platform,
    folder: String,
    source_locale: Option<String>,
) -> Res<ImportPreview> {
    let open = state.current()?;
    let project_src = {
        let p = lock(&open.project);
        p.source_locale().map_err(err)?
    };
    let src = project_src
        .or(source_locale.and_then(|s| canonical_locale(&s)))
        .ok_or("Enter the source locale of these files.")?;
    let pending = bridge::parse_import(platform, Path::new(&folder), &src)?;
    let preview = {
        let p = lock(&open.project);
        let (_, preview) = bridge::plan_import(&p, p.conn(), &pending)?;
        preview
    };
    *lock(&open.pending_import) = Some(pending);
    let pid = lock(&open.project).project_id.clone();
    lock(&state.settings)
        .import_folders
        .entry(pid)
        .or_default()
        .insert(platform, folder);
    state.save_settings()?;
    Ok(preview)
}

/// Applies the last previewed import as one batch: one change file, one undo group.
#[tauri::command]
#[specta::specta]
pub fn import_apply(app: AppHandle, state: State<'_, AppState>) -> Res<u32> {
    let open = state.current()?;
    let pending = lock(&open.pending_import)
        .take()
        .ok_or("Preview the import first.")?;
    let n = {
        let mut p = lock(&open.project);
        let (edits, _) = bridge::plan_import(&p, p.conn(), &pending)?;
        let n = edits.len() as u32;
        p.apply(edits).map_err(err)?;
        p.flush().map_err(err)?;
        n
    };
    sync::changed(&app);
    Ok(n)
}

#[derive(Serialize, Type)]
pub struct TemplateResult {
    /// The new folder holding the template (choose it in Import to try it).
    pub folder: String,
    pub files: Vec<String>,
}

/// Writes sample files showing the format a platform's import expects, into a new folder under `parent`.
/// Uses the open project's source locale, or English.
#[tauri::command]
#[specta::specta]
pub fn download_template(
    state: State<'_, AppState>,
    platform: Platform,
    parent: String,
) -> Res<TemplateResult> {
    let source = state
        .current()
        .ok()
        .and_then(|open| lock(&open.project).source_locale().ok().flatten())
        .unwrap_or_else(|| "en".to_string());
    let (folder, files) = bridge::write_template(platform, Path::new(&parent), &source)?;
    Ok(TemplateResult {
        folder: folder.to_string_lossy().to_string(),
        files,
    })
}

#[tauri::command]
#[specta::specta]
pub fn import_folders(state: State<'_, AppState>) -> Res<Vec<(Platform, String)>> {
    let open = state.current()?;
    let pid = lock(&open.project).project_id.clone();
    Ok(lock(&state.settings)
        .import_folders
        .get(&pid)
        .map(|m| m.clone().into_iter().collect())
        .unwrap_or_default())
}

// ------------------------------------------------------------------ export

#[tauri::command]
#[specta::specta]
pub fn export_prefs(state: State<'_, AppState>) -> Res<ExportPrefs> {
    let open = state.current()?;
    let (pid, options) = {
        let p = lock(&open.project);
        (
            p.project_id.clone(),
            p.setting("export_options").map_err(err)?,
        )
    };
    let mut prefs = lock(&state.settings)
        .export
        .get(&pid)
        .cloned()
        .unwrap_or_default();
    // Format options come from the shared `export_options` setting.
    if let Some(o) = options {
        prefs.json_nested = o.get("json_nested").and_then(|v| v.as_bool());
        prefs.json_indent = o
            .get("json_indent")
            .and_then(|v| v.as_u64())
            .and_then(|n| u8::try_from(n).ok());
        prefs.sheet_format = o
            .get("sheet_format")
            .and_then(|v| serde_json::from_value(v.clone()).ok());
    }
    Ok(prefs)
}

fn remember_export(state: &AppState, open: &Open, req: &ExportRequest) -> Res<()> {
    let pid = {
        let mut p = lock(&open.project);
        // Format options are shared with the team (never paths): the `export_options` setting.
        let options = serde_json::json!({
            "json_nested": req.json_nested,
            "json_indent": req.json_indent,
            "sheet_format": req.sheet_format,
        });
        if p.setting("export_options").map_err(err)?.as_ref() != Some(&options) && !p.read_only {
            p.set_setting("export_options", options).map_err(err)?;
        }
        p.project_id.clone()
    };
    {
        let mut s = lock(&state.settings);
        let prefs = s.export.entry(pid).or_default();
        prefs.selected = req.platforms.iter().map(|p| p.platform).collect();
        prefs.locales = req.locales.clone();
        for p in &req.platforms {
            prefs.destinations.insert(p.platform, p.destination.clone());
            prefs
                .include_ai_draft
                .insert(p.platform, p.include_ai_draft);
        }
    }
    state.save_settings()
}

#[tauri::command]
#[specta::specta]
pub async fn export_preview(
    state: State<'_, AppState>,
    request: ExportRequest,
) -> Res<ExportPreview> {
    let open = state.current()?;
    if request.platforms.is_empty() {
        return Err("Select at least one platform to export.".into());
    }
    remember_export(&state, &open, &request)?;
    let title = project_name(&lock(&open.project).folder);
    let conn = lock(&open.reader);
    let mut platforms = Vec::new();
    for pe in &request.platforms {
        platforms.push(bridge::plan_export(&conn, &request, pe, &title)?.preview);
    }
    Ok(ExportPreview { platforms })
}

#[derive(Serialize, Type)]
pub struct ExportReport {
    pub written: u32,
    pub unchanged: u32,
}

/// Writes the selected platforms. Stops when a destination has keys the project does not know,
/// unless `overwrite_unknown` is set (PLAN 7.6 step 5).
#[tauri::command]
#[specta::specta]
pub async fn export_apply(
    state: State<'_, AppState>,
    request: ExportRequest,
    overwrite_unknown: bool,
) -> Res<ExportReport> {
    let open = state.current()?;
    let title = {
        let mut p = lock(&open.project);
        p.flush().map_err(err)?;
        project_name(&p.folder)
    };
    let conn = lock(&open.reader);
    let mut plans = Vec::new();
    for pe in &request.platforms {
        let plan = bridge::plan_export(&conn, &request, pe, &title)?;
        if !plan.preview.unknown_keys.is_empty() && !overwrite_unknown {
            return Err(format!(
                "{} files contain keys this project does not know. Import them first, or choose overwrite.",
                bridge::platform_label(pe.platform)
            ));
        }
        plans.push(plan);
    }
    let mut report = ExportReport {
        written: 0,
        unchanged: 0,
    };
    for plan in plans {
        let total = plan.files.len() as u32;
        let written = bridge::write_files(Path::new(&plan.preview.destination), &plan.files)?;
        report.written += written;
        report.unchanged += total - written;
    }
    Ok(report)
}

// ------------------------------------------------------------------ AI profiles and keys

#[derive(Serialize, Deserialize, Type)]
pub struct AiProfileInfo {
    pub profile: AiProfile,
    pub has_key: bool,
}

#[tauri::command]
#[specta::specta]
pub fn ai_profiles(state: State<'_, AppState>) -> Vec<AiProfileInfo> {
    let s = lock(&state.settings);
    s.ai_profiles
        .iter()
        .map(|p| AiProfileInfo {
            profile: p.clone(),
            has_key: s.ai_keys.contains(&p.id),
        })
        .collect()
}

#[tauri::command]
#[specta::specta]
pub fn save_ai_profile(state: State<'_, AppState>, mut profile: AiProfile) -> Res<String> {
    if profile.model.trim().is_empty() {
        return Err("Enter a model name.".into());
    }
    if profile.preset == AiPreset::Custom
        && !(profile.base_url.starts_with("https://") || profile.base_url.starts_with("http://"))
    {
        return Err("The base URL must start with https:// or http://.".into());
    }
    if profile.preset != AiPreset::Custom {
        profile.base_url = crate::ai::preset_url(&profile.preset).to_string();
    }
    if profile.id.is_empty() {
        profile.id = l10nkit_core::ids::new_random_id();
    }
    let id = profile.id.clone();
    {
        let mut s = lock(&state.settings);
        s.ai_profiles.retain(|p| p.id != id);
        s.ai_profiles.push(profile);
    }
    state.save_settings()?;
    Ok(id)
}

#[tauri::command]
#[specta::specta]
pub fn delete_ai_profile(state: State<'_, AppState>, id: String) -> Res<()> {
    secrets::delete_key(&id)?;
    {
        let mut s = lock(&state.settings);
        s.ai_profiles.retain(|p| p.id != id);
        s.ai_keys.retain(|k| k != &id);
    }
    state.save_settings()
}

/// Stores the key in the OS keychain. The webview never reads it back.
#[tauri::command]
#[specta::specta]
pub fn set_ai_key(state: State<'_, AppState>, id: String, key: String) -> Res<()> {
    let key = key.trim();
    if key.is_empty() {
        return Err("Paste the API key.".into());
    }
    secrets::set_key(&id, key)?;
    {
        let mut s = lock(&state.settings);
        if !s.ai_keys.contains(&id) {
            s.ai_keys.push(id);
        }
    }
    state.save_settings()
}

#[tauri::command]
#[specta::specta]
pub fn delete_ai_key(state: State<'_, AppState>, id: String) -> Res<()> {
    secrets::delete_key(&id)?;
    lock(&state.settings).ai_keys.retain(|k| k != &id);
    state.save_settings()
}

// ------------------------------------------------------------------ sync

#[tauri::command]
#[specta::specta]
pub fn sync_now(app: AppHandle, state: State<'_, AppState>) -> Res<sync::SyncStatus> {
    sync::run_once(&app, &state, true)
}

#[tauri::command]
#[specta::specta]
pub fn reveal_project(state: State<'_, AppState>) -> Res<String> {
    let open = state.current()?;
    let path = lock(&open.project).folder.to_string_lossy().to_string();
    Ok(path)
}
