//! Background sync: flush pending edits on the timers from PLAN.md section 6, scan the project folder
//! on folder-watch events, on window focus and every 30 s (cloud mounts do not always send events).

use crate::state::{AppState, lock};
use notify::{RecursiveMode, Watcher};
use serde::Serialize;
use specta::Type;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use tauri::{AppHandle, Emitter, Manager};

const SCAN_EVERY: Duration = Duration::from_secs(30);
static SCAN_REQUESTED: AtomicBool = AtomicBool::new(false);

#[derive(Clone, Debug, Default, Serialize, Type)]
pub struct SyncStatus {
    pub pending: bool,
    /// Unix milliseconds of the last completed scan.
    pub last_scan: f64,
    /// Change files that are still syncing (no footer yet).
    pub incomplete: u32,
    pub invalid_files: Vec<String>,
    pub read_only: bool,
    pub error: Option<String>,
}

/// Tells the UI to refetch visible rows.
pub fn changed(app: &AppHandle) {
    let _ = app.emit("project-changed", ());
}

pub fn request_scan() {
    SCAN_REQUESTED.store(true, Ordering::SeqCst);
}

fn now_ms() -> f64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as f64)
        .unwrap_or(0.0)
}

/// Flushes due (or all, with `force`) pending edits, then scans the folder. Emits `sync-status`.
pub fn run_once(app: &AppHandle, state: &AppState, force: bool) -> Result<SyncStatus, String> {
    let Ok(open) = state.current() else {
        return Ok(SyncStatus::default());
    };
    let mut status = SyncStatus::default();
    let mut ingested = false;
    {
        let mut p = lock(&open.project);
        if (force || p.flush_due(Instant::now()))
            && let Err(e) = p.flush()
        {
            status.error = Some(format!("Could not write to the project folder: {e}"));
        }
        match p.scan() {
            Ok(r) => {
                status.incomplete = r.incomplete as u32;
                status.invalid_files = r.invalid_files;
                ingested = r.changed;
            }
            Err(e) => status.error = Some(format!("Could not read the project folder: {e}")),
        }
        status.pending = p.has_pending().unwrap_or(false);
        status.read_only = p.read_only;
    }
    status.last_scan = now_ms();
    let _ = app.emit("sync-status", status.clone());
    if ingested {
        changed(app);
    }
    Ok(status)
}

/// Flushes everything pending (window blur, quit).
pub fn flush_now(app: &AppHandle) {
    let state = app.state::<AppState>();
    if let Ok(open) = state.current() {
        let _ = lock(&open.project).flush();
    }
}

/// Starts the background timer thread.
pub fn start(app: AppHandle) {
    std::thread::spawn(move || {
        let mut last_scan = Instant::now();
        loop {
            std::thread::sleep(Duration::from_millis(500));
            let state = app.state::<AppState>();
            let Ok(open) = state.current() else { continue };
            let scan =
                SCAN_REQUESTED.swap(false, Ordering::SeqCst) || last_scan.elapsed() >= SCAN_EVERY;
            let flush = lock(&open.project).flush_due(Instant::now());
            if scan || flush {
                let _ = run_once(&app, &state, false);
                if scan {
                    last_scan = Instant::now();
                }
            }
        }
    });
}

/// Watches `<project>/changes` for new files.
pub fn watch(_app: &AppHandle, state: &AppState, folder: &Path) {
    let watcher = notify::recommended_watcher(|res: notify::Result<notify::Event>| {
        if let Ok(ev) = res
            && ev
                .paths
                .iter()
                .any(|p| p.extension().is_some_and(|e| e == "jsonl"))
        {
            request_scan();
        }
    });
    let watcher = watcher.ok().and_then(|mut w| {
        w.watch(&folder.join("changes"), RecursiveMode::Recursive)
            .ok()?;
        Some(w)
    });
    *lock(&state.watcher) = watcher;
}
