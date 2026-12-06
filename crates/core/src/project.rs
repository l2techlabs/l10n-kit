//! A project: its shared folder, its local index, local edits with pending-then-flush, scanning and undo.

use crate::changefile::{self, Header, ReadError, is_change_file_name};
use crate::ids::{self, Clock, format_stamp, is_hex_id, new_random_id, parse_stamp};
use crate::index::{self, Heads};
use crate::record::{
    CellBody, FORMAT_VERSION, GlossaryBody, KeyBody, LocaleBody, NsBody, Record, RecordType,
    SettingBody, Status, to_fields, valid_device_dir,
};
use crate::value::{Value, src_hash};
use rusqlite::{Connection, params};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value as Json};
use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

/// Flush after this long without edits.
pub const FLUSH_IDLE: Duration = Duration::from_secs(5);
/// Flush at most this long after the first pending edit.
pub const FLUSH_MAX: Duration = Duration::from_secs(60);
/// Coalesce this device's own change files above this count.
pub const COALESCE_ABOVE: usize = 50;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error(transparent)]
    Io(#[from] std::io::Error),
    #[error(transparent)]
    Db(#[from] rusqlite::Error),
    #[error("not an L10nKit project folder: {0}")]
    NotAProject(String),
    #[error("this project was written by a newer version of L10nKit; it is open read-only")]
    ReadOnly,
    #[error("{0}")]
    Invalid(String),
}

pub type Result<T> = std::result::Result<T, Error>;

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ProjectFile {
    pub l10nkit: u64,
    pub project_id: String,
}

/// The state of one entity to write as a new version.
#[derive(Clone, Debug, PartialEq)]
pub enum Edit {
    Namespace(NsBody),
    Key(KeyBody),
    Cell(CellBody),
    Locale(LocaleBody),
    Glossary(GlossaryBody),
    Setting(SettingBody),
}

impl Edit {
    fn into_parts(self) -> (RecordType, Map<String, Json>) {
        match self {
            Edit::Namespace(b) => (RecordType::Ns, to_fields(&b)),
            Edit::Key(b) => (RecordType::Key, to_fields(&b)),
            Edit::Cell(b) => (RecordType::Cell, to_fields(&b)),
            Edit::Locale(b) => (RecordType::Locale, to_fields(&b)),
            Edit::Glossary(b) => (RecordType::Glossary, to_fields(&b)),
            Edit::Setting(b) => (RecordType::Setting, to_fields(&b)),
        }
    }
}

/// One undoable change to one entity.
#[derive(Clone, Debug)]
struct UndoEntry {
    t: RecordType,
    entity: String,
    /// The version the edit (or the last undo/redo of it) created.
    created: String,
    /// Fields to write on undo: the state before the edit, or a tombstone if the entity was new.
    before: Map<String, Json>,
    /// Fields to write on redo: what the edit wrote.
    after: Map<String, Json>,
}

impl UndoEntry {
    fn new(
        t: RecordType,
        entity: String,
        created: String,
        previous: Option<Map<String, Json>>,
        after: Map<String, Json>,
    ) -> UndoEntry {
        let before = previous.unwrap_or_else(|| tombstone(t, &after));
        UndoEntry {
            t,
            entity,
            created,
            before,
            after,
        }
    }
}

/// Outcome of a folder scan.
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[derive(Clone, Debug, Default, Serialize)]
pub struct ScanReport {
    pub ingested: usize,
    pub incomplete: usize,
    pub invalid_files: Vec<String>,
    pub invalid_records: usize,
    pub changed: bool,
}

pub struct Project {
    pub folder: PathBuf,
    pub project_id: String,
    pub device: String,
    pub author: String,
    pub app_version: String,
    pub read_only: bool,
    conn: Connection,
    db_path: PathBuf,
    clock: Clock,
    undo: Vec<Vec<UndoEntry>>,
    redo: Vec<Vec<UndoEntry>>,
    first_pending: Option<Instant>,
    last_edit: Option<Instant>,
}

/// File-system safe folder name for a new project.
pub fn project_folder_name(name: &str) -> String {
    let cleaned: String = name
        .chars()
        .map(|c| {
            if c.is_alphanumeric() || c == '-' || c == '_' || c == ' ' {
                c
            } else {
                '-'
            }
        })
        .collect();
    let cleaned = cleaned.trim().trim_matches('.').to_string();
    format!(
        "{}.l10nkit",
        if cleaned.is_empty() {
            "Project"
        } else {
            &cleaned
        }
    )
}

pub fn read_project_file(folder: &Path) -> Result<ProjectFile> {
    let path = folder.join("project.json");
    let text =
        fs::read_to_string(&path).map_err(|_| Error::NotAProject(folder.display().to_string()))?;
    let pf: ProjectFile = serde_json::from_str(&text)
        .map_err(|_| Error::NotAProject(folder.display().to_string()))?;
    if !is_hex_id(&pf.project_id) {
        return Err(Error::NotAProject(folder.display().to_string()));
    }
    Ok(pf)
}

impl Project {
    /// Creates `<parent>/<name>.l10nkit/` with `project.json`, then opens it.
    pub fn create(
        parent: &Path,
        name: &str,
        data_dir: &Path,
        device: &str,
        author: &str,
        app: &str,
    ) -> Result<Project> {
        let folder = parent.join(project_folder_name(name));
        if folder.exists() {
            return Err(Error::Invalid(format!(
                "{} already exists",
                folder.display()
            )));
        }
        fs::create_dir_all(folder.join("changes"))?;
        let pf = ProjectFile {
            l10nkit: FORMAT_VERSION,
            project_id: new_random_id(),
        };
        let tmp = folder.join(".project.json.tmp");
        fs::write(
            &tmp,
            format!("{}\n", serde_json::to_string(&pf).expect("serializes")),
        )?;
        fs::rename(&tmp, folder.join("project.json"))?;
        Project::open(&folder, data_dir, device, author, app)
    }

    /// Opens a project folder, building or updating its index in `<data_dir>/projects/<project_id>.sqlite`.
    pub fn open(
        folder: &Path,
        data_dir: &Path,
        device: &str,
        author: &str,
        app: &str,
    ) -> Result<Project> {
        if !ids::is_device_id(device) {
            return Err(Error::Invalid("invalid device id".into()));
        }
        let pf = read_project_file(folder)?;
        let dir = data_dir.join("projects");
        fs::create_dir_all(&dir)?;
        let db_path = dir.join(format!("{}.sqlite", pf.project_id));
        let conn = index::open_writer(&db_path)?;
        let mut greatest = index::meta_get(&conn, "clock")?
            .and_then(|s| s.parse::<u64>().ok())
            .unwrap_or(0);
        if let Ok(entries) = fs::read_dir(folder.join("changes").join(device)) {
            for e in entries.flatten() {
                let name = e.file_name().to_string_lossy().to_string();
                if is_change_file_name(&name) {
                    greatest = greatest.max(parse_stamp(&name[..16]).unwrap_or(0));
                }
            }
        }
        let mut p = Project {
            folder: folder.to_path_buf(),
            project_id: pf.project_id,
            device: device.to_string(),
            author: author.to_string(),
            app_version: app.to_string(),
            read_only: pf.l10nkit > FORMAT_VERSION,
            conn,
            db_path,
            clock: Clock::new(greatest),
            undo: Vec::new(),
            redo: Vec::new(),
            first_pending: None,
            last_edit: None,
        };
        // Pending versions include ids this device has used.
        let max_pending: Option<String> = p.conn.query_row(
            "SELECT max(id) FROM version WHERE device = ?1",
            [device],
            |r| r.get(0),
        )?;
        if let Some(stamp) = max_pending.and_then(|id| parse_stamp(&id[..16])) {
            p.clock = Clock::new(p.clock.last().max(stamp));
        }
        Ok(p)
    }

    pub fn db_path(&self) -> &Path {
        &self.db_path
    }

    pub fn conn(&self) -> &Connection {
        &self.conn
    }

    fn device_dir(&self) -> PathBuf {
        self.folder.join("changes").join(&self.device)
    }

    fn next_id(&mut self) -> String {
        let stamp = self.clock.tick();
        index::meta_set(&self.conn, "clock", &stamp.to_string()).ok();
        format!("{}-{}", format_stamp(stamp), self.device)
    }

    // ---------------------------------------------------------------- scanning

    /// Ingests every complete change file not seen yet (all devices, including this one).
    pub fn scan(&mut self) -> Result<ScanReport> {
        let mut report = ScanReport::default();
        let changes = self.folder.join("changes");
        let Ok(devices) = fs::read_dir(&changes) else {
            return Ok(report);
        };
        let mut device_names: Vec<String> = devices
            .flatten()
            .filter(|e| e.file_type().map(|t| t.is_dir()).unwrap_or(false))
            .map(|e| e.file_name().to_string_lossy().to_string())
            .filter(|n| valid_device_dir(n))
            .collect();
        device_names.sort();
        // Building an empty index is a bulk load: skip fsyncs. A crash mid-build leaves an index
        // with no pending edits, which a re-scan completes (files are recorded per transaction).
        let bulk = !self
            .conn
            .query_row("SELECT EXISTS(SELECT 1 FROM version)", [], |r| {
                r.get::<_, bool>(0)
            })?;
        if bulk {
            self.conn.pragma_update(None, "synchronous", "OFF")?;
        }
        let result = self.scan_devices(&changes, device_names, &mut report);
        if bulk {
            self.conn.pragma_update(None, "synchronous", "NORMAL")?;
            self.conn
                .execute_batch("PRAGMA wal_checkpoint(TRUNCATE);")?;
        }
        result?;
        Ok(report)
    }

    fn scan_devices(
        &mut self,
        changes: &Path,
        device_names: Vec<String>,
        report: &mut ScanReport,
    ) -> Result<()> {
        for device in device_names {
            let dir = changes.join(&device);
            let mut names: Vec<String> = fs::read_dir(&dir)?
                .flatten()
                .map(|e| e.file_name().to_string_lossy().to_string())
                .filter(|n| is_change_file_name(n))
                .collect();
            names.sort();
            for name in names {
                if index::has_change_file(&self.conn, &device, &name)? {
                    continue;
                }
                match changefile::read_change_file(&dir.join(&name), &device) {
                    Ok(cf) => {
                        report.invalid_records += cf.invalid.len();
                        let touched = index::ingest(
                            &mut self.conn,
                            &cf.records,
                            &cf.header.author,
                            false,
                            Some((&device, &name)),
                        )?;
                        report.ingested += 1;
                        report.changed |= !touched.is_empty();
                    }
                    Err(ReadError::Incomplete) => report.incomplete += 1,
                    Err(ReadError::TooNew(_)) => {
                        self.read_only = true;
                        report
                            .invalid_files
                            .push(format!("{device}/{name}: written by a newer version"));
                    }
                    Err(ReadError::Invalid(e)) => {
                        report.invalid_files.push(format!("{device}/{name}: {e}"))
                    }
                    Err(ReadError::Io(e)) => {
                        // Cloud placeholders can fail to read until downloaded; retry next scan.
                        report.incomplete += 1;
                        let _ = e;
                    }
                }
            }
        }
        Ok(())
    }

    // ---------------------------------------------------------------- flushing

    pub fn has_pending(&self) -> Result<bool> {
        Ok(self.conn.query_row(
            "SELECT EXISTS(SELECT 1 FROM version WHERE pending = 1)",
            [],
            |r| r.get(0),
        )?)
    }

    /// True when the flush timers say pending edits should be written now.
    pub fn flush_due(&self, now: Instant) -> bool {
        match (self.first_pending, self.last_edit) {
            (Some(first), Some(last)) => {
                now.duration_since(last) >= FLUSH_IDLE || now.duration_since(first) >= FLUSH_MAX
            }
            _ => false,
        }
    }

    /// Writes all pending versions to one new change file. A crash at any point loses nothing:
    /// pending rows are cleared only after the file is renamed into place, and re-flushing writes duplicates,
    /// which merging ignores.
    pub fn flush(&mut self) -> Result<Option<PathBuf>> {
        if self.read_only {
            return Ok(None);
        }
        let lines: Vec<(String, String)> = {
            let mut stmt = self
                .conn
                .prepare("SELECT id, line FROM version WHERE pending = 1 ORDER BY id")?;
            stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?
                .collect::<std::result::Result<_, _>>()?
        };
        self.first_pending = None;
        self.last_edit = None;
        if lines.is_empty() {
            return Ok(None);
        }
        let stamp = self.clock.tick();
        index::meta_set(&self.conn, "clock", &stamp.to_string())?;
        let header = Header {
            l10nkit: FORMAT_VERSION,
            device: self.device.clone(),
            author: self.author.clone(),
            app: self.app_version.clone(),
        };
        let body: Vec<String> = lines.iter().map(|(_, l)| l.clone()).collect();
        let path = changefile::write_change_file(&self.device_dir(), stamp, &header, &body)?;
        let name = path
            .file_name()
            .expect("file name")
            .to_string_lossy()
            .to_string();
        let tx = self.conn.transaction()?;
        {
            let mut clear = tx.prepare("UPDATE version SET pending = 0 WHERE id = ?1")?;
            for (id, _) in &lines {
                clear.execute([id])?;
            }
        }
        tx.execute(
            "INSERT OR IGNORE INTO change_file(device, name) VALUES (?1, ?2)",
            params![self.device, name],
        )?;
        tx.commit()?;
        Ok(Some(path))
    }

    /// Own-file coalescing (PLAN.md Step 5): when this device has more than [`COALESCE_ABOVE`] change files,
    /// writes one file with all their record lines (byte for byte, duplicates by id removed), then deletes the
    /// originals. Never touches another device's files.
    pub fn coalesce_own_files(&mut self) -> Result<usize> {
        self.coalesce_own_files_above(COALESCE_ABOVE)
    }

    /// [`Project::coalesce_own_files`] with a custom threshold (tests use small ones).
    pub fn coalesce_own_files_above(&mut self, above: usize) -> Result<usize> {
        if self.read_only {
            return Ok(0);
        }
        let dir = self.device_dir();
        let Ok(entries) = fs::read_dir(&dir) else {
            return Ok(0);
        };
        let mut names: Vec<String> = entries
            .flatten()
            .map(|e| e.file_name().to_string_lossy().to_string())
            .filter(|n| is_change_file_name(n))
            .collect();
        if names.len() <= above {
            return Ok(0);
        }
        names.sort();
        let mut lines = Vec::new();
        let mut seen = BTreeSet::new();
        let mut inputs = Vec::new();
        for name in &names {
            let cf = match changefile::read_change_file(&dir.join(name), &self.device) {
                Ok(cf) => cf,
                Err(_) => continue, // leave anything unreadable alone
            };
            for line in cf.lines {
                let id = serde_json::from_str::<Json>(&line)
                    .ok()
                    .and_then(|v| v.get("id").and_then(Json::as_str).map(str::to_string));
                if id.as_ref().is_none_or(|id| seen.insert(id.clone())) {
                    lines.push(line);
                }
            }
            inputs.push(name.clone());
        }
        let stamp = self.clock.tick();
        index::meta_set(&self.conn, "clock", &stamp.to_string())?;
        let header = Header {
            l10nkit: FORMAT_VERSION,
            device: self.device.clone(),
            author: self.author.clone(),
            app: self.app_version.clone(),
        };
        let path = changefile::write_change_file(&dir, stamp, &header, &lines)?;
        let new_name = path
            .file_name()
            .expect("name")
            .to_string_lossy()
            .to_string();
        // Ingest the new file (its records are all known) so it is not re-read later.
        self.conn.execute(
            "INSERT OR IGNORE INTO change_file(device, name) VALUES (?1, ?2)",
            params![self.device, new_name],
        )?;
        for name in &inputs {
            fs::remove_file(dir.join(name))?;
        }
        Ok(inputs.len())
    }

    // ---------------------------------------------------------------- edits

    pub fn heads(&self, entity: &str) -> Result<Heads> {
        Ok(index::heads(&self.conn, entity)?)
    }

    fn current_fields(&self, entity: &str) -> Result<Option<(String, Map<String, Json>)>> {
        let h = self.heads(entity)?;
        Ok(h.current().map(|v| (v.id.clone(), v.record.fields.clone())))
    }

    /// Writes each edit as a new version whose parents are all current heads of its entity.
    /// All edits form one undo group. Returns the changed entities.
    pub fn apply(&mut self, edits: Vec<Edit>) -> Result<BTreeSet<String>> {
        if self.read_only {
            return Err(Error::ReadOnly);
        }
        let mut group: Vec<UndoEntry> = Vec::new();
        let mut touched = BTreeSet::new();
        let mut records = Vec::with_capacity(edits.len());
        // entity -> index in `group`; several edits of one entity in a batch chain onto each other.
        let mut seen: std::collections::HashMap<String, usize> = std::collections::HashMap::new();
        for edit in edits {
            let (t, fields) = edit.into_parts();
            let entity =
                crate::record::entity_of(t, &fields).map_err(|e| Error::Invalid(e.to_string()))?;
            let (parents, previous) = match seen.get(&entity) {
                Some(&i) => (vec![group[i].created.clone()], Some(group[i].after.clone())),
                None => {
                    let heads = self.heads(&entity)?;
                    (
                        heads.ids(),
                        heads.current().map(|v| v.record.fields.clone()),
                    )
                }
            };
            if previous.as_ref() == Some(&fields) && parents.len() == 1 {
                continue; // no change
            }
            let id = self.next_id();
            let record = Record::build(t, id.clone(), parents, fields.clone())
                .map_err(|e| Error::Invalid(e.to_string()))?;
            match seen.get(&entity) {
                Some(&i) => {
                    group[i].created = id;
                    group[i].after = fields;
                }
                None => {
                    seen.insert(entity.clone(), group.len());
                    group.push(UndoEntry::new(t, entity, id, previous, fields));
                }
            }
            records.push(record);
        }
        if records.is_empty() {
            return Ok(touched);
        }
        let tx = self.conn.transaction()?;
        touched.extend(index::ingest_tx(&tx, &records, &self.author, true)?);
        tx.commit()?;
        self.note_edit();
        self.undo.push(group);
        self.redo.clear();
        Ok(touched)
    }

    fn note_edit(&mut self) {
        let now = Instant::now();
        self.first_pending.get_or_insert(now);
        self.last_edit = Some(now);
    }

    pub fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }
    pub fn can_redo(&self) -> bool {
        !self.redo.is_empty()
    }

    /// Undoes the last group. Entries whose entity changed since (someone else's edit) are dropped.
    pub fn undo(&mut self) -> Result<BTreeSet<String>> {
        let Some(group) = self.undo.pop() else {
            return Ok(BTreeSet::new());
        };
        let (touched, redo) = self.replay(group, true)?;
        if !redo.is_empty() {
            self.redo.push(redo);
        }
        Ok(touched)
    }

    pub fn redo(&mut self) -> Result<BTreeSet<String>> {
        let Some(group) = self.redo.pop() else {
            return Ok(BTreeSet::new());
        };
        let (touched, undo) = self.replay(group, false)?;
        if !undo.is_empty() {
            self.undo.push(undo);
        }
        Ok(touched)
    }

    fn replay(
        &mut self,
        group: Vec<UndoEntry>,
        backwards: bool,
    ) -> Result<(BTreeSet<String>, Vec<UndoEntry>)> {
        if self.read_only {
            return Err(Error::ReadOnly);
        }
        let mut records = Vec::new();
        let mut inverse = Vec::new();
        let entries: Vec<UndoEntry> = if backwards {
            group.into_iter().rev().collect()
        } else {
            group
        };
        for e in entries {
            let heads = self.heads(&e.entity)?;
            if heads.current().map(|v| v.id.as_str()) != Some(e.created.as_str()) {
                continue; // changed since by someone else: drop the entry
            }
            let fields = if backwards {
                e.before.clone()
            } else {
                e.after.clone()
            };
            let id = self.next_id();
            records.push(
                Record::build(e.t, id.clone(), heads.ids(), fields)
                    .map_err(|x| Error::Invalid(x.to_string()))?,
            );
            inverse.push(UndoEntry { created: id, ..e });
        }
        if records.is_empty() {
            return Ok((BTreeSet::new(), Vec::new()));
        }
        let tx = self.conn.transaction()?;
        let touched = index::ingest_tx(&tx, &records, &self.author, true)?;
        tx.commit()?;
        self.note_edit();
        // Keep entries in the original edit order.
        if backwards {
            inverse.reverse();
        }
        Ok((touched, inverse))
    }

    // ---------------------------------------------------------------- reads used by edit helpers

    pub fn setting(&self, name: &str) -> Result<Option<Json>> {
        Ok(crate::query::setting(&self.conn, name)?)
    }

    pub fn source_locale(&self) -> Result<Option<String>> {
        Ok(self
            .setting("source_locale")?
            .and_then(|v| v.as_str().map(str::to_string)))
    }

    pub fn key(&self, key: &str) -> Result<Option<KeyBody>> {
        Ok(self
            .current_fields(&format!("key:{key}"))?
            .and_then(|(_, f)| serde_json::from_value(Json::Object(f)).ok()))
    }

    pub fn cell(&self, key: &str, loc: &str) -> Result<Option<CellBody>> {
        Ok(self
            .current_fields(&format!("cell:{key}:{loc}"))?
            .and_then(|(_, f)| serde_json::from_value(Json::Object(f)).ok()))
    }

    pub fn namespace(&self, ns: &str) -> Result<Option<NsBody>> {
        Ok(self
            .current_fields(&format!("ns:{ns}"))?
            .and_then(|(_, f)| serde_json::from_value(Json::Object(f)).ok()))
    }

    /// The `src` hash for a translation of `key` written now: the hash of the current source value.
    pub fn current_src(&self, key: &str) -> Result<Option<String>> {
        let Some(src_loc) = self.source_locale()? else {
            return Ok(None);
        };
        Ok(self
            .cell(key, &src_loc)?
            .and_then(|c| c.value)
            .filter(|v| !v.is_empty())
            .map(|v| src_hash(&v)))
    }

    // ---------------------------------------------------------------- edit helpers

    /// Sets a cell's value and status. Translations get `src` = hash of the current source value.
    pub fn edit_cell(
        &mut self,
        key: &str,
        loc: &str,
        value: Option<Value>,
        status: Status,
    ) -> Result<BTreeSet<String>> {
        let is_source = self.source_locale()?.as_deref() == Some(loc);
        let src = if is_source {
            None
        } else {
            self.current_src(key)?
        };
        let extra = self.cell(key, loc)?.and_then(|c| c.extra);
        let status = if is_source && status == Status::AiDraft {
            Status::Translated
        } else {
            status
        };
        self.apply(vec![Edit::Cell(CellBody {
            key: key.into(),
            loc: loc.into(),
            value,
            status,
            src,
            extra,
        })])
    }

    /// Changes only the status. Marking a translation reviewed also marks it up to date with the source.
    pub fn set_status(&mut self, key: &str, loc: &str, status: Status) -> Result<BTreeSet<String>> {
        let Some(mut cell) = self.cell(key, loc)? else {
            return Ok(BTreeSet::new());
        };
        let is_source = self.source_locale()?.as_deref() == Some(loc);
        cell.status = status;
        if !is_source && status == Status::Reviewed {
            cell.src = self.current_src(key)?;
        }
        self.apply(vec![Edit::Cell(cell)])
    }

    /// "Use this version" in the conflict picker: writes a copy of `version_id` with all heads as parents.
    pub fn resolve_conflict(
        &mut self,
        key: &str,
        loc: &str,
        version_id: &str,
    ) -> Result<BTreeSet<String>> {
        let entity = format!("cell:{key}:{loc}");
        let heads = self.heads(&entity)?;
        let Some(chosen) = heads.heads.iter().find(|h| h.id == version_id) else {
            return Err(Error::Invalid("that version is no longer a head".into()));
        };
        let body: CellBody = serde_json::from_value(Json::Object(chosen.record.fields.clone()))
            .map_err(|e| Error::Invalid(e.to_string()))?;
        // Force a new version even if the fields equal the current one.
        let id = self.next_id();
        let fields = to_fields(&body);
        let record = Record::build(RecordType::Cell, id.clone(), heads.ids(), fields.clone())
            .map_err(|e| Error::Invalid(e.to_string()))?;
        let previous = heads.current().map(|v| v.record.fields.clone());
        let tx = self.conn.transaction()?;
        let touched = index::ingest_tx(&tx, &[record], &self.author, true)?;
        tx.commit()?;
        self.note_edit();
        self.undo.push(vec![UndoEntry::new(
            RecordType::Cell,
            entity,
            id,
            previous,
            fields,
        )]);
        self.redo.clear();
        Ok(touched)
    }

    /// Finds or allocates the key id for `name` in `ns` (PLAN.md 4, "Ids").
    pub fn allocate_key_id(&self, ns: &str, name: &str) -> Result<String> {
        for n in 0..10_000 {
            let id = ids::key_id(ns, name, n);
            match self.key(&id)? {
                None => return Ok(id),
                Some(k) if k.name == name && k.ns == ns => return Ok(id),
                Some(_) => continue, // taken by a key renamed since
            }
        }
        Err(Error::Invalid("could not allocate a key id".into()))
    }

    /// Finds or allocates the namespace id for `name`.
    pub fn allocate_namespace_id(&self, name: &str) -> Result<String> {
        for n in 0..10_000 {
            let id = ids::namespace_id(name, n);
            match self.namespace(&id)? {
                None => return Ok(id),
                Some(b) if b.name == name => return Ok(id),
                Some(_) => continue,
            }
        }
        Err(Error::Invalid("could not allocate a namespace id".into()))
    }

    /// The next `pos` for a new key in a namespace (goes last).
    pub fn next_pos(&self, ns: &str) -> Result<i64> {
        let max: Option<i64> =
            self.conn
                .query_row("SELECT max(pos) FROM key WHERE ns = ?1", [ns], |r| r.get(0))?;
        Ok(max.map(|m| (m / 1024 + 1) * 1024).unwrap_or(0))
    }

    pub fn add_key(&mut self, ns: &str, name: &str) -> Result<String> {
        let id = self.allocate_key_id(ns, name)?;
        let mut body = match self.key(&id)? {
            Some(k) => k,
            None => KeyBody::new(id.clone(), ns.into(), name.into(), self.next_pos(ns)?),
        };
        body.del = false;
        self.apply(vec![Edit::Key(body)])?;
        Ok(id)
    }

    pub fn update_key(&mut self, body: KeyBody) -> Result<BTreeSet<String>> {
        self.apply(vec![Edit::Key(body)])
    }

    pub fn rename_key(&mut self, key: &str, name: &str) -> Result<BTreeSet<String>> {
        let Some(mut body) = self.key(key)? else {
            return Err(Error::Invalid("unknown key".into()));
        };
        body.name = name.to_string();
        self.apply(vec![Edit::Key(body)])
    }

    pub fn delete_key(&mut self, key: &str) -> Result<BTreeSet<String>> {
        let Some(mut body) = self.key(key)? else {
            return Ok(BTreeSet::new());
        };
        body.del = true;
        self.apply(vec![Edit::Key(body)])
    }

    pub fn set_locale(&mut self, loc: &str, present: bool) -> Result<BTreeSet<String>> {
        let loc = crate::canonical_locale(loc)
            .ok_or_else(|| Error::Invalid(format!("invalid locale code {loc}")))?;
        self.apply(vec![Edit::Locale(LocaleBody { loc, del: !present })])
    }

    pub fn add_namespace(&mut self, name: &str) -> Result<String> {
        let id = self.allocate_namespace_id(name)?;
        let mut body = self.namespace(&id)?.unwrap_or(NsBody {
            ns: id.clone(),
            name: name.into(),
            ..Default::default()
        });
        body.del = false;
        self.apply(vec![Edit::Namespace(body)])?;
        Ok(id)
    }

    pub fn set_setting(&mut self, name: &str, value: Json) -> Result<BTreeSet<String>> {
        self.apply(vec![Edit::Setting(SettingBody {
            name: name.into(),
            value,
        })])
    }
}

/// What "this entity did not exist" looks like as a new version.
fn tombstone(t: RecordType, written: &Map<String, Json>) -> Map<String, Json> {
    let mut f = written.clone();
    match t {
        RecordType::Cell => {
            f.insert("value".into(), Json::Null);
            f.insert("status".into(), Json::String("translated".into()));
            f.insert("src".into(), Json::Null);
            f.remove("extra");
        }
        RecordType::Setting => {
            f.insert("value".into(), Json::Null);
        }
        _ => {
            f.insert("del".into(), Json::Bool(true));
        }
    }
    f
}
