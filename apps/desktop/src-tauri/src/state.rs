//! App state shared by commands and the background sync thread.

use crate::settings::LocalSettings;
use l10nkit_ai::CancellationToken;
use l10nkit_core::Project;
use rusqlite::Connection;
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Mutex, MutexGuard};

/// An open project: the writer (edits, ingest, flush) and a separate read connection for UI queries.
pub struct Open {
    pub project: Mutex<Project>,
    pub reader: Mutex<Connection>,
    pub pending_import: Mutex<Option<crate::bridge::PendingImport>>,
}

pub struct AppState {
    pub data_dir: PathBuf,
    pub device: String,
    pub app_version: String,
    pub settings: Mutex<LocalSettings>,
    pub open: Mutex<Option<std::sync::Arc<Open>>>,
    pub ai_runs: Mutex<HashMap<String, CancellationToken>>,
    pub watcher: Mutex<Option<notify::RecommendedWatcher>>,
}

/// Locks a mutex, recovering from poisoning (a panicked command must not brick the app).
pub fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

impl AppState {
    pub fn current(&self) -> Result<std::sync::Arc<Open>, String> {
        lock(&self.open)
            .clone()
            .ok_or_else(|| "No project is open.".to_string())
    }

    pub fn save_settings(&self) -> Result<(), String> {
        lock(&self.settings)
            .save(&self.data_dir)
            .map_err(|e| e.to_string())
    }
}
