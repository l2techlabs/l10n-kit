//! Change-log records (PLAN.md section 4, "Records") and their typed bodies.

use crate::ids::{is_device_id, is_hex_id, is_version_id, version_device};
use crate::locale::is_canonical_locale;
use crate::value::{Placeholder, Value};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value as Json};
use std::collections::BTreeMap;

/// The change-log format number this build reads and writes.
pub const FORMAT_VERSION: u64 = 1;
/// At most this many parents per record.
const MAX_PARENTS: usize = 256;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum RecordType {
    Ns,
    Key,
    Cell,
    Locale,
    Glossary,
    Setting,
}

impl RecordType {
    pub fn as_str(self) -> &'static str {
        match self {
            RecordType::Ns => "ns",
            RecordType::Key => "key",
            RecordType::Cell => "cell",
            RecordType::Locale => "locale",
            RecordType::Glossary => "glossary",
            RecordType::Setting => "setting",
        }
    }

    pub fn parse(s: &str) -> Option<RecordType> {
        Some(match s {
            "ns" => RecordType::Ns,
            "key" => RecordType::Key,
            "cell" => RecordType::Cell,
            "locale" => RecordType::Locale,
            "glossary" => RecordType::Glossary,
            "setting" => RecordType::Setting,
            _ => return None,
        })
    }
}

/// One version of one entity, as read from or written to a change file.
#[derive(Clone, Debug, PartialEq)]
pub struct Record {
    pub t: RecordType,
    pub id: String,
    pub parents: Vec<String>,
    /// Entity identity, e.g. `cell:<key>:<loc>`.
    pub entity: String,
    /// All fields except `t`, `id` and `parents`.
    pub fields: Map<String, Json>,
    /// The exact JSON line (without the newline).
    pub line: String,
}

#[derive(Clone, Debug, thiserror::Error, PartialEq)]
pub enum RecordError {
    #[error("not a JSON object")]
    NotObject,
    #[error("invalid or missing field `{0}`")]
    Field(&'static str),
    #[error("version id belongs to another device")]
    ForeignId,
}

fn str_field<'a>(
    fields: &'a Map<String, Json>,
    name: &'static str,
) -> Result<&'a str, RecordError> {
    fields
        .get(name)
        .and_then(Json::as_str)
        .ok_or(RecordError::Field(name))
}

fn is_setting_name(s: &str) -> bool {
    !s.is_empty() && s.len() <= 64 && s.bytes().all(|b| b.is_ascii_lowercase() || b == b'_')
}

/// Entity identity for a record type and its fields; validates the identity fields.
pub fn entity_of(t: RecordType, fields: &Map<String, Json>) -> Result<String, RecordError> {
    Ok(match t {
        RecordType::Ns => {
            let ns = str_field(fields, "ns")?;
            if !is_hex_id(ns) {
                return Err(RecordError::Field("ns"));
            }
            format!("ns:{ns}")
        }
        RecordType::Key => {
            let key = str_field(fields, "key")?;
            if !is_hex_id(key) {
                return Err(RecordError::Field("key"));
            }
            format!("key:{key}")
        }
        RecordType::Cell => {
            let key = str_field(fields, "key")?;
            let loc = str_field(fields, "loc")?;
            if !is_hex_id(key) {
                return Err(RecordError::Field("key"));
            }
            if !is_canonical_locale(loc) {
                return Err(RecordError::Field("loc"));
            }
            format!("cell:{key}:{loc}")
        }
        RecordType::Locale => {
            let loc = str_field(fields, "loc")?;
            if !is_canonical_locale(loc) {
                return Err(RecordError::Field("loc"));
            }
            format!("locale:{loc}")
        }
        RecordType::Glossary => {
            let gid = str_field(fields, "gid")?;
            if !is_hex_id(gid) {
                return Err(RecordError::Field("gid"));
            }
            format!("glossary:{gid}")
        }
        RecordType::Setting => {
            let name = str_field(fields, "name")?;
            if !is_setting_name(name) {
                return Err(RecordError::Field("name"));
            }
            format!("setting:{name}")
        }
    })
}

impl Record {
    /// Parses one record line from a change file written by `device`.
    /// `Ok(None)` means an unknown record type, which readers ignore.
    pub fn parse(line: &str, device: &str) -> Result<Option<Record>, RecordError> {
        let Ok(json) = serde_json::from_str::<Json>(line) else {
            return Err(RecordError::NotObject);
        };
        let Some(fields) = json.as_object() else {
            return Err(RecordError::NotObject);
        };
        let Some(t) = fields.get("t").and_then(Json::as_str) else {
            return Err(RecordError::Field("t"));
        };
        let Some(t) = RecordType::parse(t) else {
            return Ok(None);
        };
        let id = str_field(fields, "id")?.to_string();
        if !is_version_id(&id) {
            return Err(RecordError::Field("id"));
        }
        if version_device(&id) != device {
            return Err(RecordError::ForeignId);
        }
        let parents = match fields.get("parents") {
            Some(Json::Array(items)) if items.len() <= MAX_PARENTS => items
                .iter()
                .map(|p| p.as_str().filter(|p| is_version_id(p)).map(str::to_string))
                .collect::<Option<Vec<_>>>()
                .ok_or(RecordError::Field("parents"))?,
            _ => return Err(RecordError::Field("parents")),
        };
        let entity = entity_of(t, fields)?;
        check_json(t, &json)?;
        let Json::Object(mut fields) = json else {
            unreachable!()
        };
        fields.remove("t");
        fields.remove("id");
        fields.remove("parents");
        Ok(Some(Record {
            t,
            id,
            parents,
            entity,
            fields,
            line: line.to_string(),
        }))
    }

    /// Parses a line this index validated before it stored it. Skips validation.
    pub fn parse_trusted(line: &str) -> Option<Record> {
        let Json::Object(mut fields) = serde_json::from_str::<Json>(line).ok()? else {
            return None;
        };
        let t = RecordType::parse(fields.remove("t")?.as_str()?)?;
        let id = fields.remove("id")?.as_str()?.to_string();
        let parents = match fields.remove("parents")? {
            Json::Array(items) => items
                .into_iter()
                .filter_map(|p| p.as_str().map(str::to_string))
                .collect(),
            _ => return None,
        };
        let entity = entity_of(t, &fields).ok()?;
        Some(Record {
            t,
            id,
            parents,
            entity,
            fields,
            line: line.to_string(),
        })
    }

    /// Builds a new record and its JSON line (`t`, `id`, `parents` first, then the fields sorted by name).
    pub fn build(
        t: RecordType,
        id: String,
        parents: Vec<String>,
        fields: Map<String, Json>,
    ) -> Result<Record, RecordError> {
        let entity = entity_of(t, &fields)?;
        check_json(t, &Json::Object(fields.clone()))?;
        let mut line = String::from("{\"t\":");
        line.push_str(&Json::String(t.as_str().into()).to_string());
        line.push_str(",\"id\":");
        line.push_str(&Json::String(id.clone()).to_string());
        line.push_str(",\"parents\":");
        line.push_str(&serde_json::to_string(&parents).expect("strings serialize"));
        let mut names: Vec<&String> = fields.keys().collect();
        names.sort();
        for name in names {
            line.push(',');
            line.push_str(&Json::String(name.clone()).to_string());
            line.push(':');
            line.push_str(&crate::value::canonical_json(&fields[name]));
        }
        line.push('}');
        Ok(Record {
            t,
            id,
            parents,
            entity,
            fields,
            line,
        })
    }
}

/// Validates that a record body deserializes into its typed form (without copying it).
fn check_json(t: RecordType, obj: &Json) -> Result<(), RecordError> {
    let ok = match t {
        RecordType::Ns => NsBody::deserialize(obj).is_ok(),
        RecordType::Key => KeyBody::deserialize(obj).is_ok(),
        RecordType::Cell => CellBody::deserialize(obj).is_ok(),
        RecordType::Locale => LocaleBody::deserialize(obj).is_ok(),
        RecordType::Glossary => GlossaryBody::deserialize(obj).is_ok(),
        RecordType::Setting => SettingBody::deserialize(obj).is_ok(),
    };
    if ok {
        Ok(())
    } else {
        Err(RecordError::Field("body"))
    }
}

fn is_false(b: &bool) -> bool {
    !*b
}
fn default_true() -> bool {
    true
}
fn is_true(b: &bool) -> bool {
    *b
}

/// Review status of a cell.
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Status {
    AiDraft,
    #[default]
    Translated,
    Reviewed,
}

impl Status {
    pub fn as_str(self) -> &'static str {
        match self {
            Status::AiDraft => "ai_draft",
            Status::Translated => "translated",
            Status::Reviewed => "reviewed",
        }
    }
    pub fn parse(s: &str) -> Option<Status> {
        Some(match s {
            "ai_draft" => Status::AiDraft,
            "translated" => Status::Translated,
            "reviewed" => Status::Reviewed,
            _ => return None,
        })
    }
}

/// `ns` record body. `files` maps a platform to its file stem (L10nKit extension, see the decision log).
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct NsBody {
    pub ns: String,
    pub name: String,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub files: BTreeMap<String, String>,
    /// File-level passthrough per platform, e.g. `{"ios":{"version":"1.0"}}`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "specta", specta(type = Option<specta_typescript::Unknown>))]
    pub extra: Option<Json>,
    #[serde(default, skip_serializing_if = "is_false")]
    pub del: bool,
}

#[cfg_attr(feature = "specta", derive(specta::Type))]
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct KeyBody {
    pub key: String,
    pub ns: String,
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub desc: Option<String>,
    #[serde(default)]
    #[cfg_attr(feature = "specta", specta(type = f64))]
    pub pos: i64,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub placeholders: Vec<Placeholder>,
    /// Absent means all platforms.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub platforms: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub names: BTreeMap<String, String>,
    #[serde(default = "default_true", skip_serializing_if = "is_true")]
    pub translate: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "specta", specta(type = Option<specta_typescript::Unknown>))]
    pub extra: Option<Json>,
    #[serde(default, skip_serializing_if = "is_false")]
    pub del: bool,
}

impl KeyBody {
    pub fn new(key: String, ns: String, name: String, pos: i64) -> KeyBody {
        KeyBody {
            key,
            ns,
            name,
            desc: None,
            pos,
            placeholders: Vec::new(),
            platforms: None,
            names: BTreeMap::new(),
            translate: true,
            extra: None,
            del: false,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct CellBody {
    pub key: String,
    pub loc: String,
    /// `None` (or JSON null) means empty.
    #[serde(default)]
    pub value: Option<Value>,
    #[serde(default)]
    pub status: Status,
    #[serde(default)]
    pub src: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub extra: Option<Json>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct LocaleBody {
    pub loc: String,
    #[serde(default, skip_serializing_if = "is_false")]
    pub del: bool,
}

#[cfg_attr(feature = "specta", derive(specta::Type))]
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct GlossaryBody {
    pub gid: String,
    pub source: String,
    #[serde(default)]
    pub targets: BTreeMap<String, String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
    #[serde(default, skip_serializing_if = "is_false")]
    pub dnt: bool,
    #[serde(default, skip_serializing_if = "is_false")]
    pub del: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SettingBody {
    pub name: String,
    #[serde(default)]
    pub value: Json,
}

/// Serializes a typed body into record fields.
pub fn to_fields<T: Serialize>(body: &T) -> Map<String, Json> {
    match serde_json::to_value(body).expect("body serializes") {
        Json::Object(m) => m,
        _ => unreachable!("bodies are structs"),
    }
}

/// Checks a device id taken from a directory name.
pub fn valid_device_dir(name: &str) -> bool {
    is_device_id(name)
}

#[cfg(test)]
mod tests {
    use super::*;

    const DEV: &str = "k3f7x2m7q2ab";

    #[test]
    fn parses_plan_example() {
        let key = "5f2c".repeat(8);
        let line = format!(
            r#"{{"t":"cell","id":"0193a5c2f1e80000-{DEV}","parents":["0193a5c2e0010000-{DEV}"],"key":"{key}","loc":"fr","value":"Accueil","status":"ai_draft","src":"9a41c0de77b2f310"}}"#
        );
        let r = Record::parse(&line, DEV).unwrap().unwrap();
        assert_eq!(r.entity, format!("cell:{key}:fr"));
        let body: CellBody = serde_json::from_value(Json::Object(r.fields.clone())).unwrap();
        assert_eq!(body.status, Status::AiDraft);
        assert_eq!(body.value, Some(Value::text("Accueil")));
    }

    #[test]
    fn rejects_bad_records() {
        let key = "ab".repeat(16);
        let ok = |s: &str| Record::parse(s, DEV);
        assert_eq!(ok("[1]"), Err(RecordError::NotObject));
        assert_eq!(ok(r#"{"t":"future","x":1}"#), Ok(None));
        let foreign =
            r#"{"t":"locale","id":"0193a5c2f1e80000-aaaaaaaaaaaa","parents":[],"loc":"fr"}"#;
        assert_eq!(ok(foreign), Err(RecordError::ForeignId));
        let bad_loc = format!(
            r#"{{"t":"cell","id":"0193a5c2f1e80000-{DEV}","parents":[],"key":"{key}","loc":"../etc"}}"#
        );
        assert_eq!(ok(&bad_loc), Err(RecordError::Field("loc")));
        let bad_status = format!(
            r#"{{"t":"cell","id":"0193a5c2f1e80000-{DEV}","parents":[],"key":"{key}","loc":"fr","status":"done"}}"#
        );
        assert_eq!(ok(&bad_status), Err(RecordError::Field("body")));
    }

    #[test]
    fn build_round_trips() {
        let body = LocaleBody {
            loc: "pt-BR".into(),
            del: false,
        };
        let r = Record::build(
            RecordType::Locale,
            format!("0193a5c2f1e80000-{DEV}"),
            vec![],
            to_fields(&body),
        )
        .unwrap();
        assert_eq!(
            r.line,
            format!(r#"{{"t":"locale","id":"0193a5c2f1e80000-{DEV}","parents":[],"loc":"pt-BR"}}"#)
        );
        assert_eq!(Record::parse(&r.line, DEV).unwrap().unwrap(), r);
    }
}
