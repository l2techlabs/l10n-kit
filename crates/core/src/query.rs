//! Read queries for the UI and for export. They run on any connection, including read-only ones.

use crate::index::{self, Result};
use crate::record::{CellBody, GlossaryBody, KeyBody, NsBody, Status};
use crate::value::Value;
use rusqlite::types::Value as Sql;
use rusqlite::{Connection, OptionalExtension, params, params_from_iter};
use serde::{Deserialize, Serialize};
use serde_json::Value as Json;
use std::collections::BTreeMap;

pub fn setting(conn: &Connection, name: &str) -> Result<Option<Json>> {
    let v: Option<String> = conn
        .query_row("SELECT value FROM setting WHERE name = ?1", [name], |r| {
            r.get(0)
        })
        .optional()?;
    Ok(v.and_then(|s| serde_json::from_str(&s).ok())
        .filter(|v: &Json| !v.is_null()))
}

pub fn source_locale(conn: &Connection) -> Result<Option<String>> {
    Ok(setting(conn, "source_locale")?.and_then(|v| v.as_str().map(str::to_string)))
}

#[cfg_attr(feature = "specta", derive(specta::Type))]
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct NamespaceInfo {
    pub id: String,
    pub name: String,
    pub files: BTreeMap<String, String>,
    #[cfg_attr(feature = "specta", specta(type = f64))]
    pub keys: i64,
}

pub fn namespaces(conn: &Connection) -> Result<Vec<NamespaceInfo>> {
    let mut stmt = conn.prepare(
        "SELECT n.body, (SELECT count(*) FROM key k WHERE k.ns = n.id AND k.del = 0) FROM namespace n WHERE n.del = 0 ORDER BY n.name, n.id",
    )?;
    let rows = stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?)))?;
    let mut out = Vec::new();
    for row in rows {
        let (body, keys) = row?;
        if let Ok(b) = serde_json::from_str::<NsBody>(&body) {
            out.push(NamespaceInfo {
                id: b.ns,
                name: b.name,
                files: b.files,
                keys,
            });
        }
    }
    Ok(out)
}

pub fn locales(conn: &Connection) -> Result<Vec<String>> {
    let mut stmt = conn.prepare("SELECT code FROM locale WHERE del = 0 ORDER BY code")?;
    stmt.query_map([], |r| r.get(0))?.collect()
}

#[cfg_attr(feature = "specta", derive(specta::Type))]
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
pub struct LocaleStats {
    pub code: String,
    /// Keys that should be translated (not deleted, `translate` true).
    #[cfg_attr(feature = "specta", specta(type = f64))]
    pub total: i64,
    #[cfg_attr(feature = "specta", specta(type = f64))]
    pub filled: i64,
    #[cfg_attr(feature = "specta", specta(type = f64))]
    pub reviewed: i64,
    #[cfg_attr(feature = "specta", specta(type = f64))]
    pub ai_draft: i64,
    #[cfg_attr(feature = "specta", specta(type = f64))]
    pub outdated: i64,
    #[cfg_attr(feature = "specta", specta(type = f64))]
    pub conflict: i64,
}

/// Progress per project locale over all namespaces.
pub fn locale_stats(conn: &Connection) -> Result<Vec<LocaleStats>> {
    let src = source_locale(conn)?.unwrap_or_default();
    let total: i64 = conn.query_row(
        "SELECT count(*) FROM key WHERE del = 0 AND translate = 1",
        [],
        |r| r.get(0),
    )?;
    let mut stmt = conn.prepare(
        "SELECT t.loc,
                count(*),
                sum(t.status = 'reviewed'),
                sum(t.status = 'ai_draft'),
                sum(t.loc <> ?1 AND t.src IS NOT s.hash),
                sum(t.conflict)
         FROM cell t JOIN key k ON k.id = t.key
         LEFT JOIN cell s ON s.key = t.key AND s.loc = ?1
         WHERE k.del = 0 AND k.translate = 1 AND t.empty = 0
         GROUP BY t.loc",
    )?;
    let mut by_loc: BTreeMap<String, LocaleStats> = BTreeMap::new();
    for row in stmt.query_map([&src], |r| {
        Ok(LocaleStats {
            code: r.get(0)?,
            total,
            filled: r.get(1)?,
            reviewed: r.get(2)?,
            ai_draft: r.get(3)?,
            outdated: r.get(4)?,
            conflict: r.get(5)?,
        })
    })? {
        let s = row?;
        by_loc.insert(s.code.clone(), s);
    }
    Ok(locales(conn)?
        .into_iter()
        .map(|code| {
            by_loc.remove(&code).unwrap_or(LocaleStats {
                code,
                total,
                ..Default::default()
            })
        })
        .collect())
}

#[cfg_attr(feature = "specta", derive(specta::Type))]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Filter {
    Missing,
    AiDraft,
    Outdated,
    Conflict,
    Reviewed,
}

#[cfg_attr(feature = "specta", derive(specta::Type))]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Sort {
    #[default]
    Position,
    Name,
    NameDesc,
}

#[cfg_attr(feature = "specta", derive(specta::Type))]
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct RowsQuery {
    /// Limit to one namespace; `None` means all.
    pub ns: Option<String>,
    pub target: String,
    /// Rows matching ANY of the filters; empty means all rows.
    #[serde(default)]
    pub filters: Vec<Filter>,
    #[serde(default)]
    pub search: Option<String>,
    #[serde(default)]
    pub sort: Sort,
    #[cfg_attr(feature = "specta", specta(type = f64))]
    #[serde(default)]
    pub offset: i64,
    #[cfg_attr(feature = "specta", specta(type = f64))]
    #[serde(default = "default_limit")]
    pub limit: i64,
}

fn default_limit() -> i64 {
    200
}

#[cfg_attr(feature = "specta", derive(specta::Type))]
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Row {
    pub key: String,
    pub ns: String,
    pub name: String,
    pub source: Option<Value>,
    pub target: Option<Value>,
    pub status: Option<Status>,
    pub missing: bool,
    pub outdated: bool,
    pub conflict: bool,
    pub translate: bool,
    pub duplicate_name: bool,
}

#[cfg_attr(feature = "specta", derive(specta::Type))]
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct RowsPage {
    pub rows: Vec<Row>,
    #[cfg_attr(feature = "specta", specta(type = f64))]
    pub total: i64,
}

fn like_pattern(s: &str) -> String {
    let mut p = String::from("%");
    for c in s.chars() {
        if matches!(c, '%' | '_' | '\\') {
            p.push('\\');
        }
        p.push(c);
    }
    p.push('%');
    p
}

/// The grid query: SQLite filters, searches, sorts and pages; the UI gets visible rows only.
pub fn rows(conn: &Connection, q: &RowsQuery) -> Result<RowsPage> {
    let src = source_locale(conn)?.unwrap_or_default();
    let mut args: Vec<Sql> = vec![Sql::Text(src.clone()), Sql::Text(q.target.clone())];
    let mut where_ = vec!["k.del = 0".to_string()];
    if let Some(ns) = &q.ns {
        args.push(Sql::Text(ns.clone()));
        where_.push(format!("k.ns = ?{}", args.len()));
    }
    let missing = "(k.translate = 1 AND (t.rid IS NULL OR t.empty = 1))";
    let outdated = "(?2 <> ?1 AND t.empty = 0 AND t.src IS NOT s.hash)";
    if !q.filters.is_empty() {
        let parts: Vec<&str> = q
            .filters
            .iter()
            .map(|f| match f {
                Filter::Missing => missing,
                Filter::AiDraft => "(t.empty = 0 AND t.status = 'ai_draft')",
                Filter::Outdated => outdated,
                Filter::Conflict => "(t.conflict = 1)",
                Filter::Reviewed => "(t.empty = 0 AND t.status = 'reviewed')",
            })
            .collect();
        where_.push(format!("({})", parts.join(" OR ")));
    }
    if let Some(search) = q.search.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        args.push(Sql::Text(like_pattern(search)));
        let like = args.len();
        where_.push(format!(
            "(k.name LIKE ?{like} ESCAPE '\\' OR k.descr LIKE ?{like} ESCAPE '\\' OR s.text LIKE ?{like} ESCAPE '\\' OR t.text LIKE ?{like} ESCAPE '\\')"
        ));
    }
    let joins = "LEFT JOIN cell s ON s.key = k.id AND s.loc = ?1 LEFT JOIN cell t ON t.key = k.id AND t.loc = ?2";
    // Without filters or search the matching set needs no cell lookups.
    let m_joins = if q.filters.is_empty() && q.search.as_deref().is_none_or(|s| s.trim().is_empty())
    {
        ""
    } else {
        joins
    };
    let where_sql = where_.join(" AND ");
    let (order, k_order) = match q.sort {
        Sort::Position => ("ns, pos, id", "k.ns, k.pos, k.id"),
        Sort::Name => ("name, id", "k.name, k.id"),
        Sort::NameDesc => ("name DESC, id DESC", "k.name DESC, k.id DESC"),
    };
    args.push(Sql::Integer(q.limit.clamp(0, 5000)));
    let lim = args.len();
    args.push(Sql::Integer(q.offset.max(0)));
    let off = args.len();
    // One pass: materialize the matching keys once, count them, then join cells for the visible page only.
    let sql = format!(
        "WITH m AS MATERIALIZED (SELECT k.rid, k.ns, k.pos, k.id, k.name FROM key k {m_joins} WHERE {where_sql}),
              p AS (SELECT rid FROM m ORDER BY {order} LIMIT ?{lim} OFFSET ?{off})
         SELECT k.id, k.ns, k.name, s.value, t.value, t.status, {missing}, coalesce({outdated}, 0), coalesce(t.conflict, 0), k.translate,
                EXISTS(SELECT 1 FROM key d WHERE d.ns = k.ns AND d.name = k.name AND d.id <> k.id AND d.del = 0),
                (SELECT count(*) FROM m)
         FROM p JOIN key k ON k.rid = p.rid {joins}
         ORDER BY {k_order}"
    );
    let mut stmt = conn.prepare_cached(&sql)?;
    let rows = stmt
        .query_map(params_from_iter(args.iter()), |r| {
            let parse = |s: Option<String>| s.and_then(|s| serde_json::from_str::<Value>(&s).ok());
            let row = Row {
                key: r.get(0)?,
                ns: r.get(1)?,
                name: r.get(2)?,
                source: parse(r.get(3)?),
                target: parse(r.get(4)?),
                status: r
                    .get::<_, Option<String>>(5)?
                    .and_then(|s| Status::parse(&s)),
                missing: r.get(6)?,
                outdated: r.get(7)?,
                conflict: r.get(8)?,
                translate: r.get(9)?,
                duplicate_name: r.get(10)?,
            };
            Ok((row, r.get::<_, i64>(11)?))
        })?
        .collect::<Result<Vec<_>>>()?;
    let total = match rows.first() {
        Some((_, t)) => *t,
        // An empty page (offset past the end) still needs the count.
        None => conn.query_row(
            &format!("SELECT count(*) FROM key k {joins} WHERE {where_sql}"),
            params_from_iter(args[..lim - 1].iter()),
            |r| r.get(0),
        )?,
    };
    Ok(RowsPage {
        rows: rows.into_iter().map(|(r, _)| r).collect(),
        total,
    })
}

#[cfg_attr(feature = "specta", derive(specta::Type))]
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct HeadInfo {
    pub id: String,
    pub value: Option<Value>,
    pub status: Status,
    pub author: String,
    /// Unix milliseconds.
    #[cfg_attr(feature = "specta", specta(type = f64))]
    pub time: u64,
}

#[cfg_attr(feature = "specta", derive(specta::Type))]
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct CellInfo {
    pub loc: String,
    pub value: Option<Value>,
    pub status: Status,
    pub src: Option<String>,
    pub outdated: bool,
    pub conflict: bool,
    /// All heads when the cell is in conflict (newest first), otherwise empty.
    pub heads: Vec<HeadInfo>,
}

#[cfg_attr(feature = "specta", derive(specta::Type))]
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct HistoryEntry {
    pub id: String,
    /// `None` for key metadata, otherwise the cell's locale.
    pub loc: Option<String>,
    pub author: String,
    #[cfg_attr(feature = "specta", specta(type = f64))]
    pub time: u64,
    pub summary: String,
    pub pending: bool,
}

#[cfg_attr(feature = "specta", derive(specta::Type))]
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct KeyDetail {
    pub key: KeyBody,
    pub cells: Vec<CellInfo>,
    pub history: Vec<HistoryEntry>,
}

pub fn key_detail(conn: &Connection, key: &str) -> Result<Option<KeyDetail>> {
    let body: Option<String> = conn
        .query_row("SELECT body FROM key WHERE id = ?1", [key], |r| r.get(0))
        .optional()?;
    let Some(key_body) = body.and_then(|b| serde_json::from_str::<KeyBody>(&b).ok()) else {
        return Ok(None);
    };
    let src = source_locale(conn)?.unwrap_or_default();
    let src_hash: Option<String> = conn
        .query_row(
            "SELECT hash FROM cell WHERE key = ?1 AND loc = ?2",
            params![key, src],
            |r| r.get(0),
        )
        .optional()?
        .flatten();
    let mut cells = Vec::new();
    {
        let mut stmt = conn.prepare(
            "SELECT loc, value, status, src, conflict FROM cell WHERE key = ?1 ORDER BY loc",
        )?;
        let rows = stmt.query_map([key], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, Option<String>>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, Option<String>>(3)?,
                r.get::<_, bool>(4)?,
            ))
        })?;
        for row in rows {
            let (loc, value, status, csrc, conflict) = row?;
            let value: Option<Value> = value.and_then(|v| serde_json::from_str(&v).ok());
            let filled = value.as_ref().is_some_and(|v| !v.is_empty());
            let heads = if conflict {
                let mut hs: Vec<HeadInfo> = index::heads(conn, &format!("cell:{key}:{loc}"))?
                    .heads
                    .into_iter()
                    .filter_map(|h| {
                        let b: CellBody =
                            serde_json::from_value(Json::Object(h.record.fields.clone())).ok()?;
                        Some(HeadInfo {
                            time: crate::ids::stamp_millis(
                                crate::ids::parse_stamp(&h.id[..16]).unwrap_or(0),
                            ),
                            id: h.id,
                            value: b.value,
                            status: b.status,
                            author: h.author,
                        })
                    })
                    .collect();
                hs.sort_by(|a, b| b.id.cmp(&a.id));
                hs
            } else {
                Vec::new()
            };
            cells.push(CellInfo {
                outdated: loc != src && filled && csrc != src_hash,
                loc,
                value,
                status: Status::parse(&status).unwrap_or_default(),
                src: csrc,
                conflict,
                heads,
            });
        }
    }
    let mut history = Vec::new();
    {
        let mut stmt = conn.prepare(
            "SELECT id, entity, author, pending, line FROM version
             WHERE entity = ?1 OR (entity >= ?2 AND entity < ?3) ORDER BY id DESC LIMIT 200",
        )?;
        let rows = stmt.query_map(
            params![
                format!("key:{key}"),
                format!("cell:{key}:"),
                format!("cell:{key};")
            ],
            |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, String>(2)?,
                    r.get::<_, bool>(3)?,
                    r.get::<_, String>(4)?,
                ))
            },
        )?;
        for row in rows {
            let (id, entity, author, pending, line) = row?;
            let fields: Json = serde_json::from_str(&line).unwrap_or(Json::Null);
            let loc = entity
                .strip_prefix(&format!("cell:{key}:"))
                .map(str::to_string);
            let summary = if loc.is_some() {
                let value = fields.get("value").cloned().unwrap_or(Json::Null);
                let text = serde_json::from_value::<Value>(value)
                    .map(|v| v.search_text())
                    .unwrap_or_default();
                let status = fields
                    .get("status")
                    .and_then(Json::as_str)
                    .unwrap_or("translated");
                format!("{status}: {text}")
            } else {
                let name = fields.get("name").and_then(Json::as_str).unwrap_or("");
                if fields.get("del").and_then(Json::as_bool) == Some(true) {
                    format!("deleted {name}")
                } else {
                    format!("key {name}")
                }
            };
            history.push(HistoryEntry {
                time: crate::ids::stamp_millis(crate::ids::parse_stamp(&id[..16]).unwrap_or(0)),
                id,
                loc,
                author,
                summary,
                pending,
            });
        }
    }
    Ok(Some(KeyDetail {
        key: key_body,
        cells,
        history,
    }))
}

/// One key with all its cells, for export and AI.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct KeySnapshot {
    pub key: KeyBody,
    pub cells: BTreeMap<String, CellSnapshot>,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct CellSnapshot {
    pub value: Option<Value>,
    pub status: Status,
    pub src: Option<String>,
    pub outdated: bool,
    pub extra: Option<Json>,
}

/// All live keys of a namespace in `pos` order, with their cells.
pub fn namespace_snapshot(conn: &Connection, ns: &str) -> Result<Vec<KeySnapshot>> {
    let src = source_locale(conn)?.unwrap_or_default();
    let mut keys: Vec<KeySnapshot> = Vec::new();
    let mut pos: BTreeMap<String, usize> = BTreeMap::new();
    {
        let mut stmt =
            conn.prepare("SELECT body FROM key WHERE ns = ?1 AND del = 0 ORDER BY pos, id")?;
        for body in stmt.query_map([ns], |r| r.get::<_, String>(0))? {
            if let Ok(key) = serde_json::from_str::<KeyBody>(&body?) {
                pos.insert(key.key.clone(), keys.len());
                keys.push(KeySnapshot {
                    key,
                    cells: BTreeMap::new(),
                });
            }
        }
    }
    let mut stmt = conn.prepare(
        "SELECT c.key, c.loc, v.line, (c.loc <> ?2 AND c.empty = 0 AND c.src IS NOT s.hash)
         FROM cell c JOIN key k ON k.id = c.key JOIN version v ON v.id = c.head
         LEFT JOIN cell s ON s.key = c.key AND s.loc = ?2
         WHERE k.ns = ?1 AND k.del = 0",
    )?;
    let rows = stmt.query_map(params![ns, src], |r| {
        Ok((
            r.get::<_, String>(0)?,
            r.get::<_, String>(1)?,
            r.get::<_, String>(2)?,
            r.get::<_, bool>(3)?,
        ))
    })?;
    for row in rows {
        let (key, loc, line, outdated) = row?;
        let Ok(body) = serde_json::from_str::<CellBody>(&line) else {
            continue;
        };
        if let Some(&i) = pos.get(&key) {
            keys[i].cells.insert(
                loc,
                CellSnapshot {
                    value: body.value,
                    status: body.status,
                    src: body.src,
                    outdated,
                    extra: body.extra,
                },
            );
        }
    }
    Ok(keys)
}

pub fn glossary(conn: &Connection) -> Result<Vec<GlossaryBody>> {
    let mut stmt = conn
        .prepare("SELECT body FROM glossary WHERE del = 0 ORDER BY source COLLATE NOCASE, gid")?;
    let rows = stmt.query_map([], |r| r.get::<_, String>(0))?;
    let mut out = Vec::new();
    for b in rows {
        if let Ok(g) = serde_json::from_str(&b?) {
            out.push(g);
        }
    }
    Ok(out)
}
