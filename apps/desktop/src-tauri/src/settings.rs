//! Machine-local settings in `<app-data>/settings.json`. Never synced (PLAN.md section 3).

use crate::bridge::SheetFormat;
use l10nkit_core::Platform;
use serde::{Deserialize, Serialize};
use specta::Type;
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Clone, Debug, Default, Serialize, Deserialize, Type)]
pub struct RecentProject {
    pub path: String,
    pub name: String,
}

#[derive(Clone, Debug, Serialize, Deserialize, Type, PartialEq)]
#[serde(rename_all = "lowercase")]
pub enum AiPreset {
    Openai,
    Openrouter,
    Ollama,
    Custom,
}

/// An AI provider profile. The API key is not here: it lives in the OS keychain.
#[derive(Clone, Debug, Serialize, Deserialize, Type)]
pub struct AiProfile {
    pub id: String,
    pub name: String,
    pub preset: AiPreset,
    pub base_url: String,
    pub model: String,
}

/// Per-project, per-machine export choices.
#[derive(Clone, Debug, Default, Serialize, Deserialize, Type)]
pub struct ExportPrefs {
    /// Last ticked platforms. Empty for a new project.
    #[serde(default)]
    pub selected: Vec<Platform>,
    /// Destination folder per platform.
    #[serde(default)]
    pub destinations: BTreeMap<Platform, String>,
    #[serde(default)]
    pub include_ai_draft: BTreeMap<Platform, bool>,
    /// Locales to export; empty means all.
    #[serde(default)]
    pub locales: Vec<String>,
    /// Format options (JSON and Web layout, spreadsheet file type), read from and written to the
    /// shared `export_options` project setting.
    #[serde(default)]
    pub json_nested: Option<bool>,
    #[serde(default)]
    pub json_indent: Option<u8>,
    #[serde(default)]
    pub sheet_format: Option<SheetFormat>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct LocalSettings {
    #[serde(default)]
    pub author: Option<String>,
    #[serde(default)]
    pub recent: Vec<RecentProject>,
    #[serde(default)]
    pub ai_profiles: Vec<AiProfile>,
    /// Profiles that have a key in the keychain (so listing profiles never reads the keychain).
    #[serde(default)]
    pub ai_keys: Vec<String>,
    /// project_id -> export choices.
    #[serde(default)]
    pub export: BTreeMap<String, ExportPrefs>,
    /// project_id -> last import folder per platform.
    #[serde(default)]
    pub import_folders: BTreeMap<String, BTreeMap<Platform, String>>,
}

impl LocalSettings {
    pub fn path(data_dir: &Path) -> PathBuf {
        data_dir.join("settings.json")
    }

    pub fn load(data_dir: &Path) -> LocalSettings {
        fs::read_to_string(Self::path(data_dir))
            .ok()
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default()
    }

    pub fn save(&self, data_dir: &Path) -> std::io::Result<()> {
        fs::create_dir_all(data_dir)?;
        let tmp = data_dir.join(".settings.json.tmp");
        fs::write(
            &tmp,
            serde_json::to_vec_pretty(self).expect("settings serialize"),
        )?;
        fs::rename(tmp, Self::path(data_dir))
    }

    pub fn remember_project(&mut self, path: &str, name: &str) {
        self.recent.retain(|r| r.path != path);
        self.recent.insert(
            0,
            RecentProject {
                path: path.into(),
                name: name.into(),
            },
        );
        self.recent.truncate(10);
    }
}

/// This installation's device id, generated once (PLAN.md section 4).
pub fn device_id(data_dir: &Path) -> std::io::Result<String> {
    let path = data_dir.join("device-id");
    if let Ok(id) = fs::read_to_string(&path) {
        let id = id.trim().to_string();
        if l10nkit_core::ids::is_device_id(&id) {
            return Ok(id);
        }
    }
    fs::create_dir_all(data_dir)?;
    let id = l10nkit_core::ids::new_device_id();
    fs::write(&path, &id)?;
    Ok(id)
}
