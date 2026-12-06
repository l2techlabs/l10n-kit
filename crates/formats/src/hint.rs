//! Verbatim hints: `cell.extra[fmt] = {"h": <hash>, "orig": <original>}`.
//!
//! On import, when the canonical rendering of a cell differs from the file, the original is kept
//! together with a hash of what it was imported as (name, translate flag, value). On export the
//! original is reused only while that hash still matches, so edited values are rendered fresh.

use crate::{extra_get, extra_set};
use l10nkit_core::{RawValue, Value, src_hash};
use serde_json::{Value as J, json};

/// Fingerprint of what a cell was imported as. Not a security measure: it only tells whether the
/// value changed since import. `context` is any other state the original text depends on (for
/// example the iOS `needs_review` state); most formats pass `""`.
pub fn hash(name: &str, translate: bool, value: &Value, context: &str) -> String {
    let v = serde_json::to_value(value).unwrap_or(J::Null);
    src_hash(&Value::Raw {
        raw: RawValue {
            format: "hint".into(),
            data: json!([name, translate, context, v]),
        },
    })
}

/// The stored original, when the hash matches.
pub fn get<'a>(extra: &'a Option<J>, fmt: &str, h: &str) -> Option<&'a J> {
    if extra_get(extra, fmt, "h")?.as_str()? == h {
        extra_get(extra, fmt, "orig")
    } else {
        None
    }
}

pub fn set(extra: &mut Option<J>, fmt: &str, h: String, orig: J) {
    extra_set(extra, fmt, "h", J::String(h));
    extra_set(extra, fmt, "orig", orig);
}
