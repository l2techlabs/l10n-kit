//! The local SQLite index (PLAN.md section 6) and the merge rules (section 5).
//!
//! The index is disposable: it is a pure function of the set of records ingested.

use crate::record::{
    CellBody, GlossaryBody, KeyBody, LocaleBody, NsBody, Record, RecordType, SettingBody,
};
use crate::value::{canonical_json, src_hash};
use rusqlite::{Connection, OpenFlags, OptionalExtension, Transaction, params};
use serde_json::{Map, Value as Json};
use std::collections::{BTreeSet, HashSet};
use std::path::Path;

pub type Result<T> = std::result::Result<T, rusqlite::Error>;

const SCHEMA_VERSION: i64 = 1;

const SCHEMA: &str = r#"
CREATE TABLE IF NOT EXISTS meta(name TEXT PRIMARY KEY, value TEXT NOT NULL) WITHOUT ROWID;
CREATE TABLE IF NOT EXISTS version(
  rid INTEGER PRIMARY KEY,
  id TEXT NOT NULL UNIQUE,
  entity TEXT NOT NULL,
  t TEXT NOT NULL,
  device TEXT NOT NULL,
  author TEXT NOT NULL DEFAULT '',
  pending INTEGER NOT NULL DEFAULT 0,
  line TEXT NOT NULL
);
CREATE INDEX IF NOT EXISTS version_entity ON version(entity);
CREATE INDEX IF NOT EXISTS version_pending ON version(pending) WHERE pending = 1;
CREATE TABLE IF NOT EXISTS change_file(device TEXT NOT NULL, name TEXT NOT NULL, PRIMARY KEY(device, name)) WITHOUT ROWID;

CREATE TABLE IF NOT EXISTS namespace(id TEXT PRIMARY KEY, name TEXT NOT NULL, del INTEGER NOT NULL, head TEXT NOT NULL, body TEXT NOT NULL) WITHOUT ROWID;
CREATE TABLE IF NOT EXISTS key(
  rid INTEGER PRIMARY KEY,
  id TEXT NOT NULL UNIQUE,
  ns TEXT NOT NULL,
  name TEXT NOT NULL,
  descr TEXT NOT NULL,
  pos INTEGER NOT NULL,
  translate INTEGER NOT NULL,
  del INTEGER NOT NULL,
  head TEXT NOT NULL,
  body TEXT NOT NULL
);
CREATE INDEX IF NOT EXISTS key_ns_pos ON key(ns, pos, id);
CREATE INDEX IF NOT EXISTS key_ns_name ON key(ns, name);
CREATE TABLE IF NOT EXISTS cell(
  rid INTEGER PRIMARY KEY,
  key TEXT NOT NULL,
  loc TEXT NOT NULL,
  value TEXT,
  text TEXT NOT NULL,
  empty INTEGER NOT NULL,
  status TEXT NOT NULL,
  src TEXT,
  hash TEXT,
  conflict INTEGER NOT NULL,
  head TEXT NOT NULL,
  UNIQUE(key, loc)
);
CREATE INDEX IF NOT EXISTS cell_loc ON cell(loc, status);
CREATE TABLE IF NOT EXISTS locale(code TEXT PRIMARY KEY, del INTEGER NOT NULL, head TEXT NOT NULL) WITHOUT ROWID;
CREATE TABLE IF NOT EXISTS glossary(gid TEXT PRIMARY KEY, source TEXT NOT NULL, del INTEGER NOT NULL, head TEXT NOT NULL, body TEXT NOT NULL) WITHOUT ROWID;
CREATE TABLE IF NOT EXISTS setting(name TEXT PRIMARY KEY, value TEXT NOT NULL, head TEXT NOT NULL) WITHOUT ROWID;

-- Search uses LIKE over the source and target text; see the decision log for the FTS5 measurements.
"#;

/// One version of an entity as stored in the index.
#[derive(Clone, Debug, PartialEq)]
pub struct StoredVersion {
    pub id: String,
    pub author: String,
    pub pending: bool,
    pub record: Record,
}

/// The heads of an entity; `current` is the head with the greatest id.
#[derive(Clone, Debug, PartialEq)]
pub struct Heads {
    pub heads: Vec<StoredVersion>,
}

impl Heads {
    pub fn current(&self) -> Option<&StoredVersion> {
        self.heads.iter().max_by(|a, b| a.id.cmp(&b.id))
    }
    pub fn ids(&self) -> Vec<String> {
        let mut ids: Vec<String> = self.heads.iter().map(|h| h.id.clone()).collect();
        ids.sort();
        ids
    }
}

/// Opens (or creates) the index database for writing.
pub fn open_writer(path: &Path) -> Result<Connection> {
    let conn = Connection::open(path)?;
    conn.pragma_update(None, "journal_mode", "WAL")?;
    conn.pragma_update(None, "synchronous", "NORMAL")?;
    conn.pragma_update(None, "temp_store", "MEMORY")?;
    conn.pragma_update(None, "cache_size", -200_000)?;
    conn.execute_batch(SCHEMA)?;
    let v: Option<String> = conn
        .query_row("SELECT value FROM meta WHERE name = 'schema'", [], |r| {
            r.get(0)
        })
        .optional()?;
    if v.is_none() {
        conn.execute(
            "INSERT INTO meta(name, value) VALUES ('schema', ?1)",
            [SCHEMA_VERSION.to_string()],
        )?;
    }
    Ok(conn)
}

/// Opens a read-only connection to an existing index.
pub fn open_reader(path: &Path) -> Result<Connection> {
    let conn = Connection::open_with_flags(
        path,
        OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )?;
    conn.pragma_update(None, "cache_size", -32_000)?;
    Ok(conn)
}

pub fn meta_get(conn: &Connection, name: &str) -> Result<Option<String>> {
    conn.query_row("SELECT value FROM meta WHERE name = ?1", [name], |r| {
        r.get(0)
    })
    .optional()
}

pub fn meta_set(conn: &Connection, name: &str, value: &str) -> Result<()> {
    conn.execute(
        "INSERT INTO meta(name, value) VALUES (?1, ?2) ON CONFLICT(name) DO UPDATE SET value = excluded.value",
        params![name, value],
    )?;
    Ok(())
}

/// Ingests records in one transaction. Returns the entities whose state may have changed.
///
/// `file` is `(device, name)` of the change file the records came from, recorded in the same transaction.
pub fn ingest(
    conn: &mut Connection,
    records: &[Record],
    author: &str,
    pending: bool,
    file: Option<(&str, &str)>,
) -> Result<BTreeSet<String>> {
    let tx = conn.transaction()?;
    let touched = ingest_tx(&tx, records, author, pending)?;
    if let Some((device, name)) = file {
        tx.execute(
            "INSERT OR IGNORE INTO change_file(device, name) VALUES (?1, ?2)",
            params![device, name],
        )?;
    }
    tx.commit()?;
    Ok(touched)
}

pub(crate) fn ingest_tx(
    tx: &Transaction,
    records: &[Record],
    author: &str,
    pending: bool,
) -> Result<BTreeSet<String>> {
    // Group by entity; within the batch, the first record with an id wins (duplicates are ignored).
    let mut by_entity: std::collections::BTreeMap<&str, Vec<&Record>> =
        std::collections::BTreeMap::new();
    let mut batch_ids = HashSet::new();
    for r in records {
        if batch_ids.insert(r.id.as_str()) {
            by_entity.entry(r.entity.as_str()).or_default().push(r);
        }
    }
    let mut touched = BTreeSet::new();
    let mut insert = tx.prepare_cached(
        "INSERT OR IGNORE INTO version(id, entity, t, device, author, pending, line) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
    )?;
    for (entity, new) in by_entity {
        let mut all = versions(tx, entity)?;
        let known: HashSet<String> = all.iter().map(|v| v.id.clone()).collect();
        let mut changed = false;
        for r in new {
            if known.contains(&r.id) {
                continue;
            }
            let device = crate::ids::version_device(&r.id);
            insert.execute(params![
                r.id,
                r.entity,
                r.t.as_str(),
                device,
                author,
                pending as i64,
                r.line
            ])?;
            all.push(StoredVersion {
                id: r.id.clone(),
                author: author.to_string(),
                pending,
                record: r.clone(),
            });
            changed = true;
        }
        if changed {
            write_current(tx, &heads_of(all))?;
            touched.insert(entity.to_string());
        }
    }
    Ok(touched)
}

/// All versions of an entity.
pub fn versions(conn: &Connection, entity: &str) -> Result<Vec<StoredVersion>> {
    let mut stmt =
        conn.prepare_cached("SELECT id, author, pending, line FROM version WHERE entity = ?1")?;
    let rows = stmt.query_map([entity], |r| {
        Ok((
            r.get::<_, String>(0)?,
            r.get::<_, String>(1)?,
            r.get::<_, i64>(2)?,
            r.get::<_, String>(3)?,
        ))
    })?;
    let mut out = Vec::new();
    for row in rows {
        let (id, author, pending, line) = row?;
        // Lines were validated before they were stored.
        if let Some(record) = Record::parse_trusted(&line) {
            out.push(StoredVersion {
                id,
                author,
                pending: pending != 0,
                record,
            });
        }
    }
    Ok(out)
}

/// Rule 1: heads are the versions no other known version of the same entity lists in `parents`.
pub fn heads_of(all: Vec<StoredVersion>) -> Heads {
    let replaced: HashSet<&str> = all
        .iter()
        .flat_map(|v| v.record.parents.iter().map(String::as_str))
        .collect();
    let replaced: HashSet<String> = replaced.into_iter().map(str::to_string).collect();
    let heads = all
        .into_iter()
        .filter(|v| !replaced.contains(&v.id))
        .collect();
    Heads { heads }
}

pub fn heads(conn: &Connection, entity: &str) -> Result<Heads> {
    Ok(heads_of(versions(conn, entity)?))
}

fn body<T: serde::de::DeserializeOwned>(fields: &Map<String, Json>) -> Option<T> {
    serde_json::from_value(Json::Object(fields.clone())).ok()
}

/// Writes the current-version row of one entity from its heads.
fn write_current(tx: &Transaction, heads: &Heads) -> Result<()> {
    let Some(cur) = heads.current() else {
        return Ok(());
    };
    let f = &cur.record.fields;
    let head = &cur.id;
    match cur.record.t {
        RecordType::Ns => {
            if let Some(b) = body::<NsBody>(f) {
                tx.prepare_cached(
                    "INSERT INTO namespace(id, name, del, head, body) VALUES (?1, ?2, ?3, ?4, ?5)
                     ON CONFLICT(id) DO UPDATE SET name = excluded.name, del = excluded.del, head = excluded.head, body = excluded.body",
                )?
                .execute(params![b.ns, b.name, b.del, head, canonical_json(&Json::Object(f.clone()))])?;
            }
        }
        RecordType::Key => {
            if let Some(b) = body::<KeyBody>(f) {
                tx.prepare_cached(
                    "INSERT INTO key(id, ns, name, descr, pos, translate, del, head, body) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)
                     ON CONFLICT(id) DO UPDATE SET ns = excluded.ns, name = excluded.name, descr = excluded.descr, pos = excluded.pos,
                       translate = excluded.translate, del = excluded.del, head = excluded.head, body = excluded.body",
                )?
                .execute(params![
                        b.key,
                        b.ns,
                        b.name,
                        b.desc.clone().unwrap_or_default(),
                        b.pos,
                        b.translate,
                        b.del,
                        head,
                        canonical_json(&Json::Object(f.clone()))
                    ])?;
            }
        }
        RecordType::Cell => {
            if let Some(b) = body::<CellBody>(f) {
                // Rule 3: conflict when the heads hold more than one distinct value.
                let distinct: HashSet<String> = heads
                    .heads
                    .iter()
                    .map(|h| canonical_json(h.record.fields.get("value").unwrap_or(&Json::Null)))
                    .collect();
                let conflict = distinct.len() > 1;
                let value = b
                    .value
                    .as_ref()
                    .map(|v| canonical_json(&serde_json::to_value(v).expect("value")));
                let text = b
                    .value
                    .as_ref()
                    .map(|v| v.search_text())
                    .unwrap_or_default();
                let empty = b.value.as_ref().is_none_or(|v| v.is_empty());
                let hash = b.value.as_ref().filter(|v| !v.is_empty()).map(src_hash);
                tx.prepare_cached(
                    "INSERT INTO cell(key, loc, value, text, empty, status, src, hash, conflict, head) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)
                     ON CONFLICT(key, loc) DO UPDATE SET value = excluded.value, text = excluded.text, empty = excluded.empty,
                       status = excluded.status, src = excluded.src, hash = excluded.hash, conflict = excluded.conflict, head = excluded.head",
                )?
                .execute(params![b.key, b.loc, value, text, empty, b.status.as_str(), b.src, hash, conflict, head])?;
            }
        }
        RecordType::Locale => {
            if let Some(b) = body::<LocaleBody>(f) {
                tx.prepare_cached(
                    "INSERT INTO locale(code, del, head) VALUES (?1, ?2, ?3)
                     ON CONFLICT(code) DO UPDATE SET del = excluded.del, head = excluded.head",
                )?
                .execute(params![b.loc, b.del, head])?;
            }
        }
        RecordType::Glossary => {
            if let Some(b) = body::<GlossaryBody>(f) {
                tx.prepare_cached(
                    "INSERT INTO glossary(gid, source, del, head, body) VALUES (?1, ?2, ?3, ?4, ?5)
                     ON CONFLICT(gid) DO UPDATE SET source = excluded.source, del = excluded.del, head = excluded.head, body = excluded.body",
                )?
                .execute(params![b.gid, b.source, b.del, head, canonical_json(&Json::Object(f.clone()))])?;
            }
        }
        RecordType::Setting => {
            if let Some(b) = body::<SettingBody>(f) {
                tx.prepare_cached(
                    "INSERT INTO setting(name, value, head) VALUES (?1, ?2, ?3)
                     ON CONFLICT(name) DO UPDATE SET value = excluded.value, head = excluded.head",
                )?
                .execute(params![b.name, canonical_json(&b.value), head])?;
            }
        }
    }
    Ok(())
}

/// Whether a change file has been ingested.
pub fn has_change_file(conn: &Connection, device: &str, name: &str) -> Result<bool> {
    conn.query_row(
        "SELECT 1 FROM change_file WHERE device = ?1 AND name = ?2",
        params![device, name],
        |_| Ok(()),
    )
    .optional()
    .map(|o| o.is_some())
}

/// A deterministic dump of the whole merged state, for tests and debugging.
pub fn state_dump(conn: &Connection) -> Result<Vec<String>> {
    let queries = [
        "SELECT 'ns|' || id || '|' || head || '|' || body FROM namespace ORDER BY id",
        "SELECT 'key|' || id || '|' || head || '|' || body FROM key ORDER BY id",
        "SELECT 'cell|' || key || '|' || loc || '|' || head || '|' || coalesce(value, 'null') || '|' || status || '|' || coalesce(src, '-') || '|' || conflict FROM cell ORDER BY key, loc",
        "SELECT 'locale|' || code || '|' || head || '|' || del FROM locale ORDER BY code",
        "SELECT 'glossary|' || gid || '|' || head || '|' || body FROM glossary ORDER BY gid",
        "SELECT 'setting|' || name || '|' || head || '|' || value FROM setting ORDER BY name",
    ];
    let mut out = Vec::new();
    for q in queries {
        let mut stmt = conn.prepare(q)?;
        for row in stmt.query_map([], |r| r.get::<_, String>(0))? {
            out.push(row?);
        }
    }
    Ok(out)
}
