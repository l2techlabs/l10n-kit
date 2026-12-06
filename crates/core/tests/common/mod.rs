#![allow(dead_code)]

use l10nkit_core::changefile::{is_change_file_name, read_change_file};
use l10nkit_core::index;
use l10nkit_core::record::{CellBody, Record, RecordType, SettingBody};
use l10nkit_core::value::canonical_json;
use serde_json::{Map, Value as Json};
use std::collections::{BTreeMap, HashSet};
use std::fs;
use std::path::Path;

/// All records in all complete change files of a project folder, deduplicated by id.
pub fn all_records(folder: &Path) -> Vec<Record> {
    let mut out = BTreeMap::new();
    let Ok(devices) = fs::read_dir(folder.join("changes")) else {
        return Vec::new();
    };
    for d in devices.flatten() {
        let device = d.file_name().to_string_lossy().to_string();
        for f in fs::read_dir(d.path()).unwrap().flatten() {
            let name = f.file_name().to_string_lossy().to_string();
            if !is_change_file_name(&name) {
                continue;
            }
            if let Ok(cf) = read_change_file(&f.path(), &device) {
                for r in cf.records {
                    out.entry(r.id.clone()).or_insert(r);
                }
            }
        }
    }
    out.into_values().collect()
}

/// A naive fold over a set of records, rendered exactly like `index::state_dump`.
pub fn naive_dump(records: &[Record]) -> Vec<String> {
    let mut by_entity: BTreeMap<String, Vec<&Record>> = BTreeMap::new();
    for r in records {
        by_entity.entry(r.entity.clone()).or_default().push(r);
    }
    let mut groups: BTreeMap<u8, Vec<(String, String)>> = BTreeMap::new();
    for versions in by_entity.values() {
        let replaced: HashSet<&String> = versions.iter().flat_map(|v| v.parents.iter()).collect();
        let heads: Vec<&&Record> = versions
            .iter()
            .filter(|v| !replaced.contains(&v.id))
            .collect();
        let cur = heads.iter().max_by(|a, b| a.id.cmp(&b.id)).unwrap();
        let body = || canonical_json(&Json::Object(cur.fields.clone()));
        let s = |k: &str| {
            cur.fields
                .get(k)
                .and_then(Json::as_str)
                .unwrap_or("")
                .to_string()
        };
        let flag = |k: &str| cur.fields.get(k).and_then(Json::as_bool).unwrap_or(false) as u8;
        let (order, sort_key, line) = match cur.t {
            RecordType::Ns => (0, s("ns"), format!("ns|{}|{}|{}", s("ns"), cur.id, body())),
            RecordType::Key => (
                1,
                s("key"),
                format!("key|{}|{}|{}", s("key"), cur.id, body()),
            ),
            RecordType::Cell => {
                let b: CellBody = serde_json::from_value(Json::Object(cur.fields.clone())).unwrap();
                let distinct: HashSet<String> = heads
                    .iter()
                    .map(|h| canonical_json(h.fields.get("value").unwrap_or(&Json::Null)))
                    .collect();
                let value = b
                    .value
                    .as_ref()
                    .map(|v| canonical_json(&serde_json::to_value(v).unwrap()));
                (
                    2,
                    format!("{}|{}", b.key, b.loc),
                    format!(
                        "cell|{}|{}|{}|{}|{}|{}|{}",
                        b.key,
                        b.loc,
                        cur.id,
                        value.unwrap_or_else(|| "null".into()),
                        b.status.as_str(),
                        b.src.clone().unwrap_or_else(|| "-".into()),
                        (distinct.len() > 1) as u8
                    ),
                )
            }
            RecordType::Locale => (
                3,
                s("loc"),
                format!("locale|{}|{}|{}", s("loc"), cur.id, flag("del")),
            ),
            RecordType::Glossary => (
                4,
                s("gid"),
                format!("glossary|{}|{}|{}", s("gid"), cur.id, body()),
            ),
            RecordType::Setting => {
                let b: SettingBody =
                    serde_json::from_value(Json::Object(cur.fields.clone())).unwrap();
                (
                    5,
                    b.name.clone(),
                    format!("setting|{}|{}|{}", b.name, cur.id, canonical_json(&b.value)),
                )
            }
        };
        groups.entry(order).or_default().push((sort_key, line));
    }
    let mut out = Vec::new();
    for (_, mut lines) in groups {
        lines.sort();
        out.extend(lines.into_iter().map(|(_, l)| l));
    }
    out
}

pub fn dump(conn: &rusqlite::Connection) -> Vec<String> {
    index::state_dump(conn).unwrap()
}

pub fn fields(v: Json) -> Map<String, Json> {
    match v {
        Json::Object(m) => m,
        _ => panic!("object expected"),
    }
}

/// Copies every complete change file from `from` into `to` (as a cloud client would).
pub fn sync_folder(from: &Path, to: &Path) {
    for d in fs::read_dir(from.join("changes")).unwrap().flatten() {
        let dest = to.join("changes").join(d.file_name());
        fs::create_dir_all(&dest).unwrap();
        for f in fs::read_dir(d.path()).unwrap().flatten() {
            let name = f.file_name().to_string_lossy().to_string();
            if is_change_file_name(&name) && !dest.join(&name).exists() {
                fs::copy(f.path(), dest.join(&name)).unwrap();
            }
        }
    }
}
