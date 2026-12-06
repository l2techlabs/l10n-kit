//! Lenient parsing and strict checking of untrusted model output.

use l10nkit_core::{Value, plural_categories, value::PLURAL_KEYS};
use serde_json::{Map, Value as Json};
use std::collections::BTreeMap;

const MAX_CANDIDATES: usize = 64;

/// Finds the JSON object in a model reply. Tolerates code fences, prose around the object and
/// a single wrapping object (`{"translations":{…}}`). Prefers the first object that contains one
/// of `expected_ids`; falls back to the first object found.
pub fn parse_model_output(raw: &str, expected_ids: &[&str]) -> Option<Map<String, Json>> {
    let mut first: Option<Map<String, Json>> = None;
    let mut pos = 0;
    for _ in 0..MAX_CANDIDATES {
        let Some(offset) = raw[pos..].find('{') else {
            break;
        };
        let start = pos + offset;
        let mut stream = serde_json::Deserializer::from_str(&raw[start..]).into_iter::<Json>();
        match stream.next() {
            Some(Ok(Json::Object(map))) => {
                let map = unwrap_single(map, expected_ids);
                if expected_ids.iter().any(|id| map.contains_key(*id)) {
                    return Some(map);
                }
                first.get_or_insert(map);
                pos = start + stream.byte_offset();
            }
            _ => pos = start + 1,
        }
        if pos >= raw.len() {
            break;
        }
    }
    first
}

/// `{"translations":{"a":…}}` → `{"a":…}` when the outer object has none of the ids.
fn unwrap_single(map: Map<String, Json>, expected_ids: &[&str]) -> Map<String, Json> {
    if map.len() == 1
        && !expected_ids.iter().any(|id| map.contains_key(*id))
        && let Some(Json::Object(inner)) = map.values().next()
        && expected_ids.iter().any(|id| inner.contains_key(*id))
    {
        return inner.clone();
    }
    map
}

/// Checks one model answer against its source and turns it into a [`Value`].
///
/// - text source: a non-empty string;
/// - plural source: an object with a non-empty string for every CLDR category the target locale
///   requires; other valid categories and exact selectors are kept, unknown keys are dropped;
/// - in both cases the placeholder set must equal the source's ([`Value::placeholder_set`]).
pub fn check_output(source: &Value, output: &Json, target_locale: &str) -> Result<Value, String> {
    let value = match (source, output) {
        (Value::Text(_), Json::String(s)) => {
            if s.trim().is_empty() {
                return Err("empty translation".into());
            }
            Value::Text(s.clone())
        }
        (Value::Text(_), _) => return Err("expected a text translation".into()),
        (Value::Plural { arg, .. }, Json::Object(forms)) => {
            let mut plural = BTreeMap::new();
            for (key, form) in forms {
                if !PLURAL_KEYS.contains(&key.as_str()) {
                    continue;
                }
                match form {
                    Json::String(s) if !s.trim().is_empty() => {
                        plural.insert(key.clone(), s.clone());
                    }
                    _ => return Err(format!("plural form \"{key}\" is empty or not a string")),
                }
            }
            let missing: Vec<&str> = plural_categories(target_locale)
                .into_iter()
                .filter(|c| !plural.contains_key(*c))
                .collect();
            if !missing.is_empty() {
                return Err(format!("missing plural categories: {}", missing.join(", ")));
            }
            Value::Plural {
                plural,
                arg: arg.clone(),
            }
        }
        (Value::Plural { .. }, _) => return Err("expected plural forms".into()),
        (Value::Raw { .. }, _) => return Err("raw values are not translated by AI".into()),
    };
    let expected = source.placeholder_set();
    let got = value.placeholder_set();
    if expected != got {
        return Err(format!(
            "placeholder mismatch: expected {{{}}}, got {{{}}}",
            expected.join(", "),
            got.join(", ")
        ));
    }
    Ok(value)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn plural(forms: &[(&str, &str)]) -> Value {
        Value::Plural {
            plural: forms
                .iter()
                .map(|(k, v)| (k.to_string(), v.to_string()))
                .collect(),
            arg: "count".into(),
        }
    }

    #[test]
    fn parses_fenced_json_and_stray_prose() {
        let raw = "Sure! Here you go:\n```json\n{\"a\": \"Hallo\", \"b\": {\"one\": \"x\"}}\n```\nLet me know {if} you need more.";
        let map = parse_model_output(raw, &["a", "b"]).unwrap();
        assert_eq!(map["a"], "Hallo");
        assert_eq!(map["b"]["one"], "x");
    }

    #[test]
    fn skips_unrelated_objects_and_unwraps_a_wrapper() {
        let raw = "<think>shape {\"note\": 1}</think> {\"translations\": {\"a\": \"Hi {name}\"}}";
        let map = parse_model_output(raw, &["a"]).unwrap();
        assert_eq!(map["a"], "Hi {name}");
        assert!(parse_model_output("no json here", &["a"]).is_none());
        assert!(parse_model_output("{broken", &["a"]).is_none());
        assert_eq!(parse_model_output("{\"x\":1}", &["a"]).unwrap()["x"], 1);
    }

    #[test]
    fn text_checks() {
        let src = Value::text("Hello {name}, {{literal}}");
        assert_eq!(
            check_output(&src, &json!("Hallo {name}, {{literal}}"), "de"),
            Ok(Value::text("Hallo {name}, {{literal}}"))
        );
        assert!(
            check_output(&src, &json!("Hallo"), "de")
                .unwrap_err()
                .contains("placeholder mismatch")
        );
        assert!(
            check_output(&src, &json!("Hallo {nombre}"), "de")
                .unwrap_err()
                .contains("placeholder mismatch")
        );
        assert!(
            check_output(&src, &json!("Hallo {name} {extra}"), "de")
                .unwrap_err()
                .contains("placeholder mismatch")
        );
        assert_eq!(
            check_output(&src, &json!("  "), "de"),
            Err("empty translation".into())
        );
        assert!(check_output(&src, &json!({"one": "x"}), "de").is_err());
        assert!(check_output(&src, &json!(5), "de").is_err());
    }

    #[test]
    fn plural_checks() {
        let src = plural(&[
            ("=0", "No files"),
            ("one", "{count} file in {dir}"),
            ("other", "{count} files in {dir}"),
        ]);
        let ok = json!({"one": "{count} файл в {dir}", "few": "{count} файла в {dir}", "many": "{count} файлов в {dir}", "other": "{count} файла в {dir}", "=0": "Нет файлов", "bogus": "dropped"});
        let v = check_output(&src, &ok, "ru").unwrap();
        let Value::Plural { plural, arg } = v else {
            panic!()
        };
        assert_eq!(arg, "count");
        assert_eq!(plural.len(), 5);
        assert!(!plural.contains_key("bogus"));

        let missing = json!({"one": "{count} файл в {dir}", "other": "{count} файла в {dir}"});
        assert_eq!(
            check_output(&src, &missing, "ru"),
            Err("missing plural categories: few, many".into())
        );
        // German needs only one/other; an extra category is fine.
        let de = json!({"one": "{count} Datei in {dir}", "other": "{count} Dateien in {dir}", "zero": "Keine in {dir}"});
        assert!(check_output(&src, &de, "de").is_ok());
        let lost = json!({"one": "{count} Datei", "other": "{count} Dateien"});
        assert!(
            check_output(&src, &lost, "de")
                .unwrap_err()
                .contains("placeholder mismatch")
        );
        assert!(check_output(&src, &json!("text"), "de").is_err());
        assert!(check_output(&src, &json!({"one": "", "other": "x {dir}"}), "de").is_err());
    }
}
