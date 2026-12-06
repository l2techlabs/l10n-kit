//! Prompt building. The per-string data travels as JSON so ids, texts and plural forms are
//! unambiguous for the model.

use crate::{ChunkRequest, GlossaryTerm, Item, TranslateRequest};
use l10nkit_core::{Value, plural_categories, value::PLURAL_KEYS};
use serde_json::{Map, json};

const SYSTEM_RULES: &str = "\
You are a professional software localization translator. Translate the user interface strings \
you are given from the source locale to the target locale, keeping the meaning, tone and length \
appropriate for an app UI. Use each string's description as context.

Rules:
1. Placeholders are names in single curly braces, such as {name} or {count}. Keep every \
placeholder exactly as written: never translate, rename, add or remove one. You may move it \
within the sentence.
2. \"{{\" and \"}}\" are literal braces. Keep them doubled exactly as in the source.
3. Follow the glossary: when a term has a target, use it. Terms marked do_not_translate must \
appear unchanged in the translation.
4. A plural string has a \"plural\" object and a \"categories\" list. Return an object with one \
complete translation for every category in \"categories\" (the forms the target language needs), \
each keeping the placeholders.
5. Reply with a single JSON object and nothing else: no comments, no code fences. Its keys are \
the string ids; each value is the translated string for a text entry, or an object mapping \
category to translated string for a plural entry.";

/// Glossary entries whose source term occurs (case-insensitively) in any of the items' source
/// texts, in glossary order. Do-not-translate terms are included like any other.
pub fn relevant_glossary<'a>(
    glossary: &'a [GlossaryTerm],
    items: &[&Item],
) -> Vec<&'a GlossaryTerm> {
    let haystack: Vec<String> = items
        .iter()
        .map(|i| i.source.search_text().to_lowercase())
        .collect();
    glossary
        .iter()
        .filter(|g| {
            let term = g.source.trim().to_lowercase();
            !term.is_empty() && haystack.iter().any(|h| h.contains(&term))
        })
        .collect()
}

/// Builds the prompt for one chunk. `req.items` is ignored; `items` are the chunk's strings.
pub fn build_prompt(req: &TranslateRequest, items: &[&Item]) -> ChunkRequest {
    let with_feedback: Vec<(&Item, Option<&str>)> = items.iter().map(|i| (*i, None)).collect();
    build_prompt_with_feedback(req, &with_feedback)
}

/// Like [`build_prompt`], with an optional reason per item why its previous answer was rejected.
pub(crate) fn build_prompt_with_feedback(
    req: &TranslateRequest,
    items: &[(&Item, Option<&str>)],
) -> ChunkRequest {
    let mut system = SYSTEM_RULES.to_string();
    if let Some(instructions) = req
        .instructions
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        system.push_str("\n\nProject instructions:\n");
        system.push_str(instructions);
    }

    let plain: Vec<&Item> = items.iter().map(|(i, _)| *i).collect();
    let glossary: Vec<serde_json::Value> = relevant_glossary(&req.glossary, &plain)
        .into_iter()
        .map(|g| {
            let mut entry = Map::new();
            entry.insert("source".into(), json!(g.source));
            if g.dnt {
                entry.insert("do_not_translate".into(), json!(true));
            } else if let Some(target) = &g.target {
                entry.insert("target".into(), json!(target));
            }
            if let Some(note) = &g.note {
                entry.insert("note".into(), json!(note));
            }
            serde_json::Value::Object(entry)
        })
        .collect();

    let target_categories = plural_categories(&req.target_locale);
    let strings: Vec<serde_json::Value> = items
        .iter()
        .map(|(item, feedback)| {
            let mut entry = Map::new();
            entry.insert("id".into(), json!(item.id));
            match &item.source {
                Value::Plural { plural, .. } => {
                    entry.insert("plural".into(), json!(plural));
                    entry.insert(
                        "categories".into(),
                        json!(prompt_categories(plural.keys(), &target_categories)),
                    );
                }
                other => {
                    entry.insert("text".into(), json!(other.search_text()));
                }
            }
            if let Some(desc) = item.desc.as_deref().filter(|d| !d.trim().is_empty()) {
                entry.insert("description".into(), json!(desc));
            }
            if let Some(reason) = feedback {
                entry.insert("previous_answer_rejected".into(), json!(reason));
            }
            serde_json::Value::Object(entry)
        })
        .collect();

    let mut payload = Map::new();
    payload.insert("source_locale".into(), json!(req.source_locale));
    payload.insert("target_locale".into(), json!(req.target_locale));
    if !glossary.is_empty() {
        payload.insert("glossary".into(), json!(glossary));
    }
    payload.insert("strings".into(), json!(strings));

    let user = format!(
        "Translate these strings from {} to {}. Answer with the JSON object only.\n\n{}",
        req.source_locale,
        req.target_locale,
        serde_json::to_string_pretty(&payload).expect("JSON values serialize")
    );
    ChunkRequest { system, user }
}

/// Exact selectors present in the source (`=0`, `=1`, `=2`) followed by the target's CLDR categories.
fn prompt_categories<'a>(
    source_keys: impl Iterator<Item = &'a String>,
    target: &[&'static str],
) -> Vec<&'static str> {
    let source_keys: Vec<&String> = source_keys.collect();
    let mut out: Vec<&'static str> = PLURAL_KEYS
        .iter()
        .copied()
        .filter(|k| k.starts_with('=') && source_keys.iter().any(|s| s.as_str() == *k))
        .collect();
    out.extend_from_slice(target);
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeMap;

    fn req(target: &str) -> TranslateRequest {
        TranslateRequest {
            source_locale: "en".into(),
            target_locale: target.into(),
            instructions: Some("Use informal tone.".into()),
            glossary: vec![
                GlossaryTerm {
                    source: "Workspace".into(),
                    target: Some("Arbeitsbereich".into()),
                    dnt: false,
                    note: None,
                },
                GlossaryTerm {
                    source: "L10nKit".into(),
                    target: None,
                    dnt: true,
                    note: Some("brand".into()),
                },
                GlossaryTerm {
                    source: "Invoice".into(),
                    target: Some("Rechnung".into()),
                    dnt: false,
                    note: None,
                },
            ],
            items: vec![],
        }
    }

    fn payload(chunk: &ChunkRequest) -> serde_json::Value {
        let start = chunk.user.find('{').unwrap();
        serde_json::from_str(&chunk.user[start..]).unwrap()
    }

    #[test]
    fn glossary_is_filtered_case_insensitively_and_keeps_dnt() {
        let items = [
            Item {
                id: "a".into(),
                source: Value::text("Open your workspace"),
                desc: Some("Button".into()),
            },
            Item {
                id: "b".into(),
                source: Value::text("Welcome to l10nkit"),
                desc: None,
            },
        ];
        let refs: Vec<&Item> = items.iter().collect();
        let chunk = build_prompt(&req("de"), &refs);
        let p = payload(&chunk);
        let glossary = p["glossary"].as_array().unwrap();
        assert_eq!(glossary.len(), 2);
        assert_eq!(glossary[0]["source"], "Workspace");
        assert_eq!(glossary[0]["target"], "Arbeitsbereich");
        assert_eq!(glossary[1]["source"], "L10nKit");
        assert_eq!(glossary[1]["do_not_translate"], true);
        assert_eq!(glossary[1]["note"], "brand");
        assert!(!chunk.user.contains("Invoice"));
        assert!(chunk.system.contains("Use informal tone."));
        assert!(chunk.system.contains("{name}"));
        assert!(chunk.system.contains("\"{{\""));
        assert_eq!(p["source_locale"], "en");
        assert_eq!(p["target_locale"], "de");
        assert_eq!(p["strings"][0]["id"], "a");
        assert_eq!(p["strings"][0]["text"], "Open your workspace");
        assert_eq!(p["strings"][0]["description"], "Button");
        assert!(p["strings"][1].get("description").is_none());
    }

    #[test]
    fn no_glossary_key_when_nothing_matches() {
        let items = [Item {
            id: "a".into(),
            source: Value::text("Hello"),
            desc: None,
        }];
        let refs: Vec<&Item> = items.iter().collect();
        assert!(
            payload(&build_prompt(&req("de"), &refs))
                .get("glossary")
                .is_none()
        );
    }

    #[test]
    fn plural_lists_target_categories_and_source_exact_selectors() {
        let items = [Item {
            id: "files".into(),
            source: Value::Plural {
                plural: BTreeMap::from([
                    ("=0".into(), "No files".into()),
                    ("one".into(), "{count} file".into()),
                    ("other".into(), "{count} files".into()),
                ]),
                arg: "count".into(),
            },
            desc: None,
        }];
        let refs: Vec<&Item> = items.iter().collect();
        let p = payload(&build_prompt(&req("ru"), &refs));
        assert_eq!(
            p["strings"][0]["categories"],
            json!(["=0", "one", "few", "many", "other"])
        );
        assert_eq!(p["strings"][0]["plural"]["=0"], "No files");
        let p = payload(&build_prompt(&req("ja"), &refs));
        assert_eq!(p["strings"][0]["categories"], json!(["=0", "other"]));
    }
}
