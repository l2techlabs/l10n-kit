//! "Translate missing" (PLAN.md section 8). The key is read from the keychain here and handed to
//! the `ai` crate per run; it never crosses IPC, and results land as `ai_draft`.

use crate::bridge::translatable;
use crate::secrets;
use crate::settings::AiPreset;
use crate::state::{AppState, lock};
use crate::sync;
use l10nkit_ai::{
    CancellationToken, GlossaryTerm, Item, OpenAiCompatible, Preset, TranslateOptions,
    TranslateRequest,
};
use l10nkit_core::query::{self, Filter, RowsQuery};
use l10nkit_core::{CellBody, Edit, Status, Value};
use serde::{Deserialize, Serialize};
use specta::Type;
use std::collections::HashMap;
use tauri::{AppHandle, Emitter, State};

pub fn preset_url(p: &AiPreset) -> &'static str {
    match p {
        AiPreset::Openai => Preset::OpenAi.base_url(),
        AiPreset::Openrouter => Preset::OpenRouter.base_url(),
        AiPreset::Ollama => Preset::Ollama.base_url(),
        AiPreset::Custom => "",
    }
}

#[derive(Clone, Debug, Serialize, Type)]
pub struct AiProgress {
    pub run: String,
    pub done: u32,
    pub failed: u32,
    pub total: u32,
}

#[derive(Clone, Debug, Serialize, Type)]
pub struct AiFailure {
    pub key: String,
    pub name: String,
    pub reason: String,
}

#[derive(Clone, Debug, Serialize, Type)]
pub struct AiDone {
    pub run: String,
    pub written: u32,
    pub failed: Vec<AiFailure>,
    pub cancelled: bool,
    pub error: Option<String>,
}

#[derive(Clone, Debug, Deserialize, Type)]
pub struct TranslateArgs {
    pub profile: String,
    pub locale: String,
    /// Limit to these keys (a selection); otherwise every missing cell of `ns` (or all namespaces).
    pub keys: Option<Vec<String>>,
    pub ns: Option<String>,
}

/// Starts a run in the background and returns its id. Progress arrives as `ai-progress`, the end as `ai-done`.
/// The strings a run translates: missing cells (or the selected keys) with a translatable source.
pub fn collect_request(
    conn: &rusqlite::Connection,
    args: &TranslateArgs,
) -> Result<(TranslateRequest, HashMap<String, String>), String> {
    let src = query::source_locale(conn)
        .map_err(|e| e.to_string())?
        .ok_or("Set the source locale first.")?;
    if src == args.locale {
        return Err("Pick a target locale other than the source.".into());
    }
    let mut items = Vec::new();
    let mut names = HashMap::new();
    let page = query::rows(
        conn,
        &RowsQuery {
            ns: args.ns.clone(),
            target: args.locale.clone(),
            filters: if args.keys.is_some() {
                vec![]
            } else {
                vec![Filter::Missing]
            },
            offset: 0,
            limit: 5000,
            ..Default::default()
        },
    )
    .map_err(|e| e.to_string())?;
    let mut rows = page.rows;
    let mut offset = 5000;
    while (rows.len() as i64) < page.total {
        let more = query::rows(
            conn,
            &RowsQuery {
                ns: args.ns.clone(),
                target: args.locale.clone(),
                filters: if args.keys.is_some() {
                    vec![]
                } else {
                    vec![Filter::Missing]
                },
                offset,
                limit: 5000,
                ..Default::default()
            },
        )
        .map_err(|e| e.to_string())?;
        if more.rows.is_empty() {
            break;
        }
        rows.extend(more.rows);
        offset += 5000;
    }
    let descs: std::collections::HashMap<String, String> = conn
        .prepare("SELECT id, descr FROM key WHERE del = 0 AND descr <> ''")
        .and_then(|mut st| st.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?.collect())
        .map_err(|e: rusqlite::Error| e.to_string())?;
    let wanted: Option<std::collections::HashSet<&String>> =
        args.keys.as_ref().map(|k| k.iter().collect());
    for row in &rows {
        if wanted.as_ref().is_some_and(|w| !w.contains(&row.key)) || !row.translate {
            continue;
        }
        let Some(source) = row.source.clone().filter(translatable) else {
            continue;
        };
        let desc = descs.get(&row.key).cloned();
        names.insert(row.key.clone(), row.name.clone());
        items.push(Item {
            id: row.key.clone(),
            source,
            desc,
        });
    }
    if items.is_empty() {
        return Err("Nothing to translate: no missing strings with a source text.".into());
    }
    let glossary = query::glossary(conn)
        .map_err(|e| e.to_string())?
        .into_iter()
        .map(|g| GlossaryTerm {
            target: g.targets.get(&args.locale).cloned(),
            source: g.source,
            dnt: g.dnt,
            note: g.note,
        })
        .collect();
    let instructions = query::setting(conn, "ai_instructions")
        .ok()
        .flatten()
        .and_then(|v| v.as_str().map(str::to_string))
        .filter(|s| !s.trim().is_empty());
    Ok((
        TranslateRequest {
            source_locale: src,
            target_locale: args.locale.clone(),
            instructions,
            glossary,
            items,
        },
        names,
    ))
}

/// Writes accepted results as `ai_draft` with `src` set, as one undo group, then flushes.
/// Cells someone filled in the meantime are left alone.
pub fn apply_results(
    p: &mut l10nkit_core::Project,
    locale: &str,
    results: Vec<(String, Value)>,
) -> Result<u32, String> {
    let mut edits = Vec::new();
    for (key, value) in results {
        let current = p.cell(&key, locale).ok().flatten();
        if current
            .as_ref()
            .and_then(|c| c.value.as_ref())
            .is_some_and(|v: &Value| !v.is_empty())
        {
            continue;
        }
        let src = p.current_src(&key).ok().flatten();
        edits.push(Edit::Cell(CellBody {
            key,
            loc: locale.to_string(),
            value: Some(value),
            status: Status::AiDraft,
            src,
            extra: None,
        }));
    }
    let n = edits.len() as u32;
    p.apply(edits)
        .and_then(|_| p.flush())
        .map_err(|e| e.to_string())?;
    Ok(n)
}

#[tauri::command]
#[specta::specta]
pub async fn ai_translate(
    app: AppHandle,
    state: State<'_, AppState>,
    args: TranslateArgs,
) -> Result<String, String> {
    let open = state.current()?;
    let profile = lock(&state.settings)
        .ai_profiles
        .iter()
        .find(|p| p.id == args.profile)
        .cloned()
        .ok_or("Choose an AI provider profile.")?;
    let key = secrets::get_key(&profile.id)?;
    if key.is_none() && profile.preset != AiPreset::Ollama && profile.preset != AiPreset::Custom {
        return Err("Add an API key for this provider first.".into());
    }
    let base = if profile.preset == AiPreset::Custom {
        profile.base_url.clone()
    } else {
        preset_url(&profile.preset).to_string()
    };
    let provider = OpenAiCompatible::new(base, profile.model.clone(), key)
        .map_err(|e| e.to_string())?
        .with_json_mode(profile.preset == AiPreset::Openai);

    // Collect the work on the read connection.
    let (request, names) = {
        let conn = lock(&open.reader);
        collect_request(&conn, &args)?
    };

    let run = l10nkit_core::ids::new_random_id();
    let cancel = CancellationToken::new();
    lock(&state.ai_runs).insert(run.clone(), cancel.clone());
    let run_id = run.clone();
    let locale = args.locale.clone();
    tauri::async_runtime::spawn(async move {
        let progress_app = app.clone();
        let progress_run = run_id.clone();
        let report = l10nkit_ai::translate_all(
            &provider,
            request,
            &TranslateOptions::default(),
            cancel,
            move |p| {
                let _ = progress_app.emit(
                    "ai-progress",
                    AiProgress {
                        run: progress_run.clone(),
                        done: p.done as u32,
                        failed: p.failed as u32,
                        total: p.total as u32,
                    },
                );
            },
        )
        .await;
        let state = tauri::Manager::state::<AppState>(&app);
        lock(&state.ai_runs).remove(&run_id);
        let mut done = AiDone {
            run: run_id.clone(),
            written: 0,
            failed: report
                .failed
                .iter()
                .map(|(id, reason)| AiFailure {
                    key: id.clone(),
                    name: names.get(id).cloned().unwrap_or_default(),
                    reason: reason.clone(),
                })
                .collect(),
            cancelled: report.cancelled,
            error: None,
        };
        // Write accepted results as ai_draft with src set, as one undo group.
        if let Ok(open) = state.current() {
            let mut p = lock(&open.project);
            match apply_results(&mut p, &locale, report.results) {
                Ok(n) => done.written = n,
                Err(e) => done.error = Some(e),
            }
        }
        sync::changed(&app);
        let _ = app.emit("ai-done", done);
    });
    Ok(run)
}

#[tauri::command]
#[specta::specta]
pub fn ai_cancel(state: State<'_, AppState>, run: String) {
    if let Some(token) = lock(&state.ai_runs).get(&run) {
        token.cancel();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::{AiProfile, LocalSettings};
    use l10nkit_core::Project;
    use wiremock::matchers::{header, method, path};
    use wiremock::{Mock, MockServer, Request, ResponseTemplate};

    const KEY: &str = "sk-test-L10NKIT-SECRET-7f3a91";

    fn contains(haystack: &[u8], needle: &str) -> bool {
        haystack
            .windows(needle.len())
            .any(|w| w == needle.as_bytes())
    }

    fn walk(dir: &std::path::Path, out: &mut Vec<std::path::PathBuf>) {
        for e in std::fs::read_dir(dir).unwrap().flatten() {
            if e.path().is_dir() {
                walk(&e.path(), out);
            } else {
                out.push(e.path());
            }
        }
    }

    /// PLAN Step 4 gate: "Translate missing" fills a locale with ai_draft cells, and the API key never
    /// appears in project files, the index, settings or anything sent over IPC.
    #[tokio::test(flavor = "multi_thread")]
    async fn translate_missing_writes_drafts_and_never_leaks_the_key() {
        let tmp = tempfile::tempdir().unwrap();
        let data = tmp.path().join("data");
        let mut p = Project::create(
            tmp.path(),
            "Leak",
            &data,
            &l10nkit_core::ids::new_device_id(),
            "Ada",
            "0.1.0",
        )
        .unwrap();
        p.set_setting("source_locale", "en".into()).unwrap();
        p.set_locale("en", true).unwrap();
        p.set_locale("fr", true).unwrap();
        let ns = p.add_namespace("app").unwrap();
        let hello = p.add_key(&ns, "hello").unwrap();
        let bad = p.add_key(&ns, "bad").unwrap();
        p.edit_cell(
            &hello,
            "en",
            Some(Value::text("Hello {name}")),
            Status::Translated,
        )
        .unwrap();
        p.edit_cell(
            &bad,
            "en",
            Some(Value::text("Bye {name}")),
            Status::Translated,
        )
        .unwrap();
        p.flush().unwrap();

        let server = MockServer::start().await;
        let (h, b) = (hello.clone(), bad.clone());
        Mock::given(method("POST"))
            .and(path("/chat/completions"))
            .and(header("authorization", format!("Bearer {KEY}").as_str()))
            .respond_with(move |_: &Request| {
                // "bad" drops its placeholder, so the output check must reject it.
                let content =
                    serde_json::json!({ h.as_str(): "Bonjour {name}", b.as_str(): "Au revoir" })
                        .to_string();
                ResponseTemplate::new(200).set_body_json(
                    serde_json::json!({ "choices": [{ "message": { "content": content } }] }),
                )
            })
            .mount(&server)
            .await;

        let args = TranslateArgs {
            profile: "p".into(),
            locale: "fr".into(),
            keys: None,
            ns: None,
        };
        let (request, _names) = collect_request(p.conn(), &args).unwrap();
        assert_eq!(request.items.len(), 2);
        let provider =
            OpenAiCompatible::new(server.uri(), "test-model", Some(KEY.to_string())).unwrap();
        let opts = TranslateOptions {
            initial_backoff: std::time::Duration::from_millis(1),
            ..Default::default()
        };
        let report =
            l10nkit_ai::translate_all(&provider, request, &opts, CancellationToken::new(), |_| {})
                .await;
        assert_eq!(
            report.failed.len(),
            1,
            "placeholder mismatch is rejected: {:?}",
            report.failed
        );
        assert_eq!(report.failed[0].0, bad);
        let failures: Vec<AiFailure> = report
            .failed
            .iter()
            .map(|(k, r)| AiFailure {
                key: k.clone(),
                name: String::new(),
                reason: r.clone(),
            })
            .collect();
        let written = apply_results(&mut p, "fr", report.results).unwrap();
        assert_eq!(written, 1);
        let cell = p.cell(&hello, "fr").unwrap().unwrap();
        assert_eq!(cell.status, Status::AiDraft);
        assert_eq!(cell.value, Some(Value::text("Bonjour {name}")));
        assert!(cell.src.is_some());

        // IPC payloads.
        let done = AiDone {
            run: "r".into(),
            written,
            failed: failures,
            cancelled: false,
            error: None,
        };
        assert!(!serde_json::to_string(&done).unwrap().contains(KEY));
        let profile = AiProfile {
            id: "p".into(),
            name: "OpenAI".into(),
            preset: AiPreset::Openai,
            base_url: String::new(),
            model: "m".into(),
        };
        let info = crate::commands::AiProfileInfo {
            profile: profile.clone(),
            has_key: true,
        };
        assert!(!serde_json::to_string(&info).unwrap().contains(KEY));
        assert!(!format!("{provider:?}").contains(KEY));
        // Settings never hold the key.
        let settings = LocalSettings {
            ai_profiles: vec![profile],
            ai_keys: vec!["p".into()],
            ..Default::default()
        };
        settings.save(&data).unwrap();
        // Every file of the project folder and the app-data folder (index, WAL, settings).
        drop(p);
        let mut files = Vec::new();
        walk(tmp.path(), &mut files);
        assert!(files.len() > 3);
        for f in files {
            assert!(
                !contains(&std::fs::read(&f).unwrap(), KEY),
                "API key found in {}",
                f.display()
            );
        }
    }
}
