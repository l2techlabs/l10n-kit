//! Order-preserving JSON (ARB and JSON files keep key order) independent of serde_json's
//! `preserve_order` feature, plus a writer in the common `"key": value` pretty style.

use serde::de::{Deserialize, Deserializer, MapAccess, SeqAccess, Visitor};
use serde_json::Value as SJ;
use std::fmt;

#[derive(Clone, Debug, PartialEq)]
pub enum J {
    Null,
    Bool(bool),
    Num(serde_json::Number),
    Str(String),
    Arr(Vec<J>),
    Obj(Vec<(String, J)>),
}

impl<'de> Deserialize<'de> for J {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<J, D::Error> {
        struct V;
        impl<'de> Visitor<'de> for V {
            type Value = J;
            fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
                f.write_str("JSON")
            }
            fn visit_unit<E>(self) -> Result<J, E> {
                Ok(J::Null)
            }
            fn visit_bool<E>(self, v: bool) -> Result<J, E> {
                Ok(J::Bool(v))
            }
            fn visit_i64<E>(self, v: i64) -> Result<J, E> {
                Ok(J::Num(v.into()))
            }
            fn visit_u64<E>(self, v: u64) -> Result<J, E> {
                Ok(J::Num(v.into()))
            }
            fn visit_f64<E>(self, v: f64) -> Result<J, E> {
                Ok(serde_json::Number::from_f64(v)
                    .map(J::Num)
                    .unwrap_or(J::Null))
            }
            fn visit_str<E>(self, v: &str) -> Result<J, E> {
                Ok(J::Str(v.to_string()))
            }
            fn visit_string<E>(self, v: String) -> Result<J, E> {
                Ok(J::Str(v))
            }
            fn visit_seq<A: SeqAccess<'de>>(self, mut a: A) -> Result<J, A::Error> {
                let mut v = Vec::new();
                while let Some(x) = a.next_element()? {
                    v.push(x);
                }
                Ok(J::Arr(v))
            }
            fn visit_map<A: MapAccess<'de>>(self, mut a: A) -> Result<J, A::Error> {
                let mut v = Vec::new();
                while let Some((k, x)) = a.next_entry::<String, J>()? {
                    v.push((k, x));
                }
                Ok(J::Obj(v))
            }
        }
        d.deserialize_any(V)
    }
}

pub fn parse(bytes: &[u8]) -> Result<J, String> {
    serde_json::from_slice(bytes).map_err(|e| e.to_string())
}

impl J {
    pub fn to_serde(&self) -> SJ {
        match self {
            J::Null => SJ::Null,
            J::Bool(b) => SJ::Bool(*b),
            J::Num(n) => SJ::Number(n.clone()),
            J::Str(s) => SJ::String(s.clone()),
            J::Arr(a) => SJ::Array(a.iter().map(J::to_serde).collect()),
            J::Obj(o) => SJ::Object(o.iter().map(|(k, v)| (k.clone(), v.to_serde())).collect()),
        }
    }

    /// From serde_json; object keys sorted unless `first` names keys to put first.
    pub fn from_serde(v: &SJ, first: &[&str]) -> J {
        match v {
            SJ::Null => J::Null,
            SJ::Bool(b) => J::Bool(*b),
            SJ::Number(n) => J::Num(n.clone()),
            SJ::String(s) => J::Str(s.clone()),
            SJ::Array(a) => J::Arr(a.iter().map(|x| J::from_serde(x, first)).collect()),
            SJ::Object(o) => {
                let mut keys: Vec<&String> = o.keys().collect();
                keys.sort_by_key(|k| {
                    (
                        first.iter().position(|f| f == k).unwrap_or(first.len()),
                        (*k).clone(),
                    )
                });
                J::Obj(
                    keys.into_iter()
                        .map(|k| (k.clone(), J::from_serde(&o[k], first)))
                        .collect(),
                )
            }
        }
    }

    pub fn get(&self, key: &str) -> Option<&J> {
        match self {
            J::Obj(o) => o.iter().find(|(k, _)| k == key).map(|(_, v)| v),
            _ => None,
        }
    }
}

pub fn quote(s: &str) -> String {
    serde_json::to_string(s).unwrap_or_else(|_| "\"\"".into())
}

/// Pretty JSON with `indent` spaces (`0` = minified), `"key": value`, empty containers `{}`/`[]`.
pub fn write(v: &J, indent: usize, level: usize, out: &mut String) {
    let pad = |out: &mut String, l: usize| {
        out.push('\n');
        out.push_str(&" ".repeat(indent * l));
    };
    match v {
        J::Null => out.push_str("null"),
        J::Bool(b) => out.push_str(if *b { "true" } else { "false" }),
        J::Num(n) => out.push_str(&n.to_string()),
        J::Str(s) => out.push_str(&quote(s)),
        J::Arr(a) if a.is_empty() => out.push_str("[]"),
        J::Obj(o) if o.is_empty() => out.push_str("{}"),
        J::Arr(a) => {
            out.push('[');
            for (i, x) in a.iter().enumerate() {
                if i > 0 {
                    out.push(',');
                }
                if indent > 0 {
                    pad(out, level + 1);
                }
                write(x, indent, level + 1, out);
            }
            if indent > 0 {
                pad(out, level);
            }
            out.push(']');
        }
        J::Obj(o) => {
            out.push('{');
            for (i, (k, x)) in o.iter().enumerate() {
                if i > 0 {
                    out.push(',');
                }
                if indent > 0 {
                    pad(out, level + 1);
                }
                out.push_str(&quote(k));
                out.push_str(if indent > 0 { ": " } else { ":" });
                write(x, indent, level + 1, out);
            }
            if indent > 0 {
                pad(out, level);
            }
            out.push('}');
        }
    }
}

/// Indentation of the first indented line (2 when none).
pub fn detect_indent(text: &str) -> usize {
    text.lines()
        .skip(1)
        .find(|l| !l.trim().is_empty())
        .map(|l| l.len() - l.trim_start_matches(' ').len())
        .filter(|n| *n > 0)
        .unwrap_or(2)
}
