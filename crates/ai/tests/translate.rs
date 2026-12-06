//! End-to-end tests against a mock OpenAI-compatible server. No real provider is ever called.

use futures_util::future::BoxFuture;
use l10nkit_ai::{
    CancellationToken, ChunkRequest, Item, OpenAiCompatible, Progress, Provider, ProviderError,
    TranslateOptions, TranslateReport, TranslateRequest, translate_all,
};
use l10nkit_core::Value;
use serde_json::{Value as Json, json};
use std::collections::BTreeMap;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use wiremock::matchers::{method, path};
use wiremock::{Mock, MockServer, Request, ResponseTemplate};

const KEY: &str = "sk-super-secret-key-123456";

fn fast_opts() -> TranslateOptions {
    TranslateOptions {
        initial_backoff: Duration::from_millis(1),
        max_backoff: Duration::from_millis(10),
        ..Default::default()
    }
}

fn provider(server: &MockServer, key: Option<&str>) -> OpenAiCompatible {
    OpenAiCompatible::new(
        format!("{}/v1/", server.uri()),
        "test-model",
        key.map(str::to_string),
    )
    .unwrap()
}

fn text_item(id: &str, text: &str) -> Item {
    Item {
        id: id.into(),
        source: Value::text(text),
        desc: None,
    }
}

fn plural_item(id: &str, forms: &[(&str, &str)]) -> Item {
    Item {
        id: id.into(),
        source: Value::Plural {
            plural: forms
                .iter()
                .map(|(k, v)| (k.to_string(), v.to_string()))
                .collect(),
            arg: "count".into(),
        },
        desc: None,
    }
}

fn request(target: &str, items: Vec<Item>) -> TranslateRequest {
    TranslateRequest {
        source_locale: "en".into(),
        target_locale: target.into(),
        instructions: None,
        glossary: vec![],
        items,
    }
}

/// The `strings` array of the prompt carried by a chat completions request body.
fn prompt_strings(user: &str) -> Vec<Json> {
    let start = user.find('{').unwrap();
    let payload: Json = serde_json::from_str(&user[start..]).unwrap();
    payload["strings"].as_array().unwrap().clone()
}

fn request_strings(req: &Request) -> Vec<Json> {
    let body: Json = serde_json::from_slice(&req.body).unwrap();
    prompt_strings(body["messages"][1]["content"].as_str().unwrap())
}

/// A correct answer for one prompt entry: `"T:" + source`, every requested plural category filled.
fn good_answer(entry: &Json) -> Json {
    if let Some(text) = entry.get("text") {
        json!(format!("T:{}", text.as_str().unwrap()))
    } else {
        let plural = &entry["plural"];
        let forms: BTreeMap<String, String> = entry["categories"]
            .as_array()
            .unwrap()
            .iter()
            .map(|c| {
                let c = c.as_str().unwrap();
                let src = plural.get(c).unwrap_or(&plural["other"]).as_str().unwrap();
                (c.to_string(), format!("T:{src}"))
            })
            .collect();
        json!(forms)
    }
}

fn good_answers(strings: &[Json]) -> Json {
    let map: serde_json::Map<String, Json> = strings
        .iter()
        .map(|s| (s["id"].as_str().unwrap().to_string(), good_answer(s)))
        .collect();
    Json::Object(map)
}

fn completion(content: &str) -> ResponseTemplate {
    ResponseTemplate::new(200).set_body_json(json!({
        "id": "chatcmpl-1",
        "choices": [{"index": 0, "message": {"role": "assistant", "content": content}, "finish_reason": "stop"}],
    }))
}

/// Responds with correct translations for whatever the request asks for.
fn echo(req: &Request) -> ResponseTemplate {
    completion(&good_answers(&request_strings(req)).to_string())
}

async fn run(
    provider: &dyn Provider,
    req: TranslateRequest,
    opts: &TranslateOptions,
) -> (TranslateReport, Vec<Progress>) {
    let events = Mutex::new(Vec::new());
    let report = translate_all(provider, req, opts, CancellationToken::new(), |p| {
        events.lock().unwrap().push(p)
    })
    .await;
    (report, events.into_inner().unwrap())
}

#[tokio::test]
async fn happy_path_text_and_plural() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/v1/chat/completions"))
        .respond_with(|req: &Request| {
            let answers = good_answers(&request_strings(req));
            completion(&format!(
                "Here are the translations:\n```json\n{answers:#}\n```\nEnjoy!"
            ))
        })
        .expect(1)
        .mount(&server)
        .await;
    let p = provider(&server, Some(KEY));
    let req = request(
        "ru",
        vec![
            text_item("greet", "Hello {name}, {{braces}}"),
            plural_item(
                "files",
                &[
                    ("=0", "No files"),
                    ("one", "{count} file"),
                    ("other", "{count} files"),
                ],
            ),
        ],
    );
    let (report, events) = run(&p, req, &fast_opts()).await;

    assert!(report.failed.is_empty(), "{:?}", report.failed);
    assert!(!report.cancelled);
    assert_eq!(
        report.results[0],
        ("greet".into(), Value::text("T:Hello {name}, {{braces}}"))
    );
    let (id, Value::Plural { plural, arg }) = &report.results[1] else {
        panic!("expected plural")
    };
    assert_eq!(id, "files");
    assert_eq!(arg, "count");
    assert_eq!(
        plural.keys().collect::<Vec<_>>(),
        ["=0", "few", "many", "one", "other"]
    );
    assert_eq!(plural["few"], "T:{count} files");
    assert_eq!(
        events.first(),
        Some(&Progress {
            done: 0,
            failed: 0,
            total: 2
        })
    );
    assert_eq!(
        events.last(),
        Some(&Progress {
            done: 2,
            failed: 0,
            total: 2
        })
    );

    let received = server.received_requests().await.unwrap();
    let auth = received[0]
        .headers
        .get("authorization")
        .unwrap()
        .to_str()
        .unwrap();
    assert_eq!(auth, format!("Bearer {KEY}"));
    let body: Json = serde_json::from_slice(&received[0].body).unwrap();
    assert_eq!(body["model"], "test-model");
    assert!(body.get("response_format").is_none());
}

#[tokio::test]
async fn lenient_parsing_of_stray_prose() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .respond_with(|req: &Request| {
            let answers = good_answers(&request_strings(req));
            completion(&format!(
                "Sure {{thing}}. {answers} Hope that helps {{ok}}."
            ))
        })
        .mount(&server)
        .await;
    let (report, _) = run(
        &provider(&server, None),
        request("de", vec![text_item("a", "Save")]),
        &fast_opts(),
    )
    .await;
    assert_eq!(
        report.results,
        vec![("a".to_string(), Value::text("T:Save"))]
    );
}

#[tokio::test]
async fn placeholder_mismatch_is_retried_once_then_failed() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .respond_with(|req: &Request| {
            let strings = request_strings(req);
            let mut answers = good_answers(&strings);
            if answers.get("bad").is_some() {
                answers["bad"] = json!("Hallo ohne Platzhalter");
            }
            completion(&answers.to_string())
        })
        .expect(2)
        .mount(&server)
        .await;
    let req = request(
        "de",
        vec![text_item("bad", "Hello {name}"), text_item("good", "Bye")],
    );
    let (report, events) = run(&provider(&server, None), req, &fast_opts()).await;

    assert_eq!(
        report.results,
        vec![("good".to_string(), Value::text("T:Bye"))]
    );
    assert_eq!(report.failed.len(), 1);
    assert_eq!(report.failed[0].0, "bad");
    assert!(
        report.failed[0].1.contains("placeholder mismatch"),
        "{}",
        report.failed[0].1
    );
    assert_eq!(
        events.last(),
        Some(&Progress {
            done: 1,
            failed: 1,
            total: 2
        })
    );

    // The follow-up request carries only the rejected item and the reason.
    let received = server.received_requests().await.unwrap();
    let retry = request_strings(&received[1]);
    assert_eq!(retry.len(), 1);
    assert_eq!(retry[0]["id"], "bad");
    assert!(
        retry[0]["previous_answer_rejected"]
            .as_str()
            .unwrap()
            .contains("placeholder")
    );
}

#[tokio::test]
async fn rejected_item_accepted_on_follow_up() {
    let server = MockServer::start().await;
    let calls = Arc::new(AtomicUsize::new(0));
    let counter = calls.clone();
    Mock::given(method("POST"))
        .respond_with(move |req: &Request| {
            if counter.fetch_add(1, Ordering::SeqCst) == 0 {
                completion(r#"{"a": "{wrong}"}"#)
            } else {
                echo(req)
            }
        })
        .mount(&server)
        .await;
    let (report, _) = run(
        &provider(&server, None),
        request("de", vec![text_item("a", "Hi {name}")]),
        &fast_opts(),
    )
    .await;
    assert_eq!(
        report.results,
        vec![("a".to_string(), Value::text("T:Hi {name}"))]
    );
    assert!(report.failed.is_empty());
    assert_eq!(calls.load(Ordering::SeqCst), 2);
}

#[tokio::test]
async fn missing_plural_category_for_russian_is_rejected() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .respond_with(completion(
            r#"{"n": {"one": "{count} файл", "other": "{count} файла"}}"#,
        ))
        .expect(2)
        .mount(&server)
        .await;
    let req = request(
        "ru",
        vec![plural_item(
            "n",
            &[("one", "{count} file"), ("other", "{count} files")],
        )],
    );
    let (report, _) = run(&provider(&server, None), req, &fast_opts()).await;
    assert!(report.results.is_empty());
    assert_eq!(
        report.failed,
        vec![(
            "n".to_string(),
            "missing plural categories: few, many".to_string()
        )]
    );
}

#[tokio::test]
async fn rate_limit_then_success_caps_retry_after() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .respond_with(ResponseTemplate::new(429).insert_header("retry-after", "30"))
        .up_to_n_times(1)
        .with_priority(1)
        .mount(&server)
        .await;
    Mock::given(method("POST"))
        .respond_with(echo)
        .mount(&server)
        .await;
    let started = Instant::now();
    let (report, _) = run(
        &provider(&server, None),
        request("de", vec![text_item("a", "Save")]),
        &fast_opts(),
    )
    .await;
    assert!(
        started.elapsed() < Duration::from_secs(5),
        "Retry-After must be capped by max_backoff"
    );
    assert_eq!(report.results.len(), 1);
    assert_eq!(server.received_requests().await.unwrap().len(), 2);
}

#[tokio::test]
async fn server_errors_are_retried() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .respond_with(ResponseTemplate::new(500).set_body_string("upstream exploded"))
        .up_to_n_times(2)
        .with_priority(1)
        .mount(&server)
        .await;
    Mock::given(method("POST"))
        .respond_with(echo)
        .mount(&server)
        .await;
    let (report, _) = run(
        &provider(&server, None),
        request("de", vec![text_item("a", "Save")]),
        &fast_opts(),
    )
    .await;
    assert_eq!(report.results.len(), 1);
    assert_eq!(server.received_requests().await.unwrap().len(), 3);
}

#[tokio::test]
async fn retries_are_bounded_and_client_errors_are_not_retried() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .respond_with(ResponseTemplate::new(503).set_body_string("busy"))
        .expect(3)
        .mount(&server)
        .await;
    let opts = TranslateOptions {
        max_retries: 2,
        ..fast_opts()
    };
    let (report, _) = run(
        &provider(&server, None),
        request("de", vec![text_item("a", "Save")]),
        &opts,
    )
    .await;
    assert_eq!(
        report.failed,
        vec![(
            "a".to_string(),
            "request failed: HTTP 503: busy".to_string()
        )]
    );
    server.verify().await;

    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .respond_with(
            ResponseTemplate::new(400)
                .set_body_json(json!({"error": {"message": "unknown model"}})),
        )
        .expect(1)
        .mount(&server)
        .await;
    let (report, _) = run(
        &provider(&server, None),
        request("de", vec![text_item("a", "Save")]),
        &fast_opts(),
    )
    .await;
    assert_eq!(
        report.failed,
        vec![(
            "a".to_string(),
            "request failed: HTTP 400: unknown model".to_string()
        )]
    );
}

#[tokio::test]
async fn cancel_mid_run_returns_finished_chunks() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .respond_with(|req: &Request| echo(req).set_delay(Duration::from_millis(150)))
        .mount(&server)
        .await;
    let items: Vec<Item> = (0..6)
        .map(|i| text_item(&format!("k{i}"), "Save"))
        .collect();
    let opts = TranslateOptions {
        chunk_size: 2,
        max_concurrency: 1,
        ..fast_opts()
    };
    let cancel = CancellationToken::new();
    let trigger = cancel.clone();
    let p = provider(&server, None);
    let report = translate_all(&p, request("de", items), &opts, cancel, move |progress| {
        if progress.done >= 2 {
            trigger.cancel();
        }
    })
    .await;
    assert!(report.cancelled);
    assert_eq!(
        report
            .results
            .iter()
            .map(|(id, _)| id.as_str())
            .collect::<Vec<_>>(),
        ["k0", "k1"]
    );
    assert!(report.failed.is_empty());
}

#[tokio::test]
async fn cancelled_before_start_sends_nothing() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .respond_with(echo)
        .expect(0)
        .mount(&server)
        .await;
    let cancel = CancellationToken::new();
    cancel.cancel();
    let report = translate_all(
        &provider(&server, None),
        request("de", vec![text_item("a", "x")]),
        &fast_opts(),
        cancel,
        |_| {},
    )
    .await;
    assert!(report.cancelled);
    assert!(report.results.is_empty());
}

#[tokio::test]
async fn no_authorization_header_without_key() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .respond_with(echo)
        .mount(&server)
        .await;
    let (report, _) = run(
        &provider(&server, None),
        request("de", vec![text_item("a", "Save")]),
        &fast_opts(),
    )
    .await;
    assert_eq!(report.results.len(), 1);
    let received = server.received_requests().await.unwrap();
    assert!(received[0].headers.get("authorization").is_none());
}

#[tokio::test]
async fn api_key_never_leaks() {
    let server = MockServer::start().await;
    // Some providers echo the key back in their error body.
    Mock::given(method("POST"))
        .respond_with(ResponseTemplate::new(401).set_body_json(
            json!({"error": {"message": format!("Incorrect API key provided: {KEY}")}}),
        ))
        .mount(&server)
        .await;
    let p = provider(&server, Some(KEY));
    assert!(!format!("{p:?}").contains(KEY));
    assert!(format!("{p:?}").contains("[redacted]"));

    let chunk = ChunkRequest {
        system: "s".into(),
        user: "u".into(),
    };
    let err = p.translate_chunk(&chunk).await.unwrap_err();
    assert!(matches!(err, ProviderError::Http { status: 401, .. }));
    assert!(!err.to_string().contains(KEY), "{err}");
    assert!(!format!("{err:?}").contains(KEY));

    let (report, _) = run(
        &p,
        request("de", vec![text_item("a", "Save")]),
        &fast_opts(),
    )
    .await;
    assert_eq!(report.failed.len(), 1);
    assert!(
        report.failed[0]
            .1
            .contains("Incorrect API key provided: [redacted]")
    );
    assert!(!format!("{report:?}").contains(KEY));
    assert!(!serde_json::to_string(&report).unwrap().contains(KEY));

    // The key was really sent, so the checks above are meaningful.
    let received = server.received_requests().await.unwrap();
    assert!(received.iter().all(|r| {
        r.headers
            .get("authorization")
            .unwrap()
            .to_str()
            .unwrap()
            .ends_with(KEY)
    }));
}

#[tokio::test]
async fn network_error_does_not_leak_key() {
    // Nothing listens on this port once the listener is dropped. (Not a dropped MockServer:
    // wiremock pools those and hands them to other tests.)
    let port = std::net::TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
        .port();
    let p = OpenAiCompatible::new(format!("http://127.0.0.1:{port}/v1"), "m", Some(KEY.into()))
        .unwrap();
    let err = p
        .translate_chunk(&ChunkRequest {
            system: "s".into(),
            user: "u".into(),
        })
        .await
        .unwrap_err();
    assert!(matches!(err, ProviderError::Network(_)), "{err:?}");
    assert!(!format!("{err} {err:?}").contains(KEY));
}

#[tokio::test]
async fn raw_and_empty_values_are_skipped() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .respond_with(echo)
        .expect(1)
        .mount(&server)
        .await;
    let raw: Value =
        serde_json::from_value(json!({"raw": {"format": "xcstrings", "data": {"x": 1}}})).unwrap();
    let req = request(
        "de",
        vec![
            Item {
                id: "raw".into(),
                source: raw,
                desc: None,
            },
            text_item("empty", ""),
            text_item("ok", "Save"),
        ],
    );
    let (report, events) = run(&provider(&server, None), req, &fast_opts()).await;
    assert_eq!(report.results.len(), 1);
    assert_eq!(
        report
            .failed
            .iter()
            .map(|(id, _)| id.as_str())
            .collect::<Vec<_>>(),
        ["raw", "empty"]
    );
    assert!(report.failed[0].1.contains("raw"));
    assert_eq!(
        events.first(),
        Some(&Progress {
            done: 0,
            failed: 2,
            total: 3
        })
    );
    let sent = request_strings(&server.received_requests().await.unwrap()[0]);
    assert_eq!(sent.len(), 1);
}

#[tokio::test]
async fn chunks_of_thirty() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .respond_with(echo)
        .expect(3)
        .mount(&server)
        .await;
    let items: Vec<Item> = (0..65)
        .map(|i| text_item(&format!("k{i:02}"), "Item {n}"))
        .collect();
    let (report, events) = run(&provider(&server, None), request("de", items), &fast_opts()).await;
    assert_eq!(report.results.len(), 65);
    assert_eq!(report.results[64].0, "k64", "results keep request order");
    assert_eq!(events.len(), 4);
    let mut sizes: Vec<usize> = server
        .received_requests()
        .await
        .unwrap()
        .iter()
        .map(|r| request_strings(r).len())
        .collect();
    sizes.sort();
    assert_eq!(sizes, [5, 30, 30]);
}

#[tokio::test]
async fn glossary_reaches_the_request() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .respond_with(echo)
        .mount(&server)
        .await;
    let mut req = request("de", vec![text_item("a", "Open L10NKIT settings")]);
    req.instructions = Some("Formal tone.".into());
    req.glossary = vec![
        l10nkit_ai::GlossaryTerm {
            source: "L10nKit".into(),
            target: None,
            dnt: true,
            note: None,
        },
        l10nkit_ai::GlossaryTerm {
            source: "Invoice".into(),
            target: Some("Rechnung".into()),
            dnt: false,
            note: None,
        },
    ];
    run(&provider(&server, None), req, &fast_opts()).await;
    let body: Json =
        serde_json::from_slice(&server.received_requests().await.unwrap()[0].body).unwrap();
    let system = body["messages"][0]["content"].as_str().unwrap();
    let user = body["messages"][1]["content"].as_str().unwrap();
    assert!(system.contains("Formal tone."));
    assert!(user.contains("\"do_not_translate\": true"));
    assert!(user.contains("L10nKit"));
    assert!(!user.contains("Invoice"));
}

/// Counts requests in flight to check the concurrency cap without timing assumptions.
struct SlowProvider {
    in_flight: AtomicUsize,
    max_seen: AtomicUsize,
    calls: AtomicUsize,
}

impl Provider for SlowProvider {
    fn translate_chunk<'a>(
        &'a self,
        chunk: &'a ChunkRequest,
    ) -> BoxFuture<'a, Result<String, ProviderError>> {
        Box::pin(async move {
            self.calls.fetch_add(1, Ordering::SeqCst);
            let now = self.in_flight.fetch_add(1, Ordering::SeqCst) + 1;
            self.max_seen.fetch_max(now, Ordering::SeqCst);
            tokio::time::sleep(Duration::from_millis(30)).await;
            self.in_flight.fetch_sub(1, Ordering::SeqCst);
            Ok(good_answers(&prompt_strings(&chunk.user)).to_string())
        })
    }
}

#[tokio::test]
async fn at_most_four_requests_in_flight() {
    let p = SlowProvider {
        in_flight: AtomicUsize::new(0),
        max_seen: AtomicUsize::new(0),
        calls: AtomicUsize::new(0),
    };
    let items: Vec<Item> = (0..300)
        .map(|i| text_item(&format!("k{i}"), "Save"))
        .collect();
    let (report, _) = run(&p, request("de", items), &TranslateOptions::default()).await;
    assert_eq!(report.results.len(), 300);
    assert_eq!(p.calls.load(Ordering::SeqCst), 10);
    assert_eq!(p.max_seen.load(Ordering::SeqCst), 4);
}

#[test]
fn translate_all_future_is_send() {
    fn assert_send<T: Send>(_: T) {}
    let p = OpenAiCompatible::new("http://localhost:1/v1", "m", None).unwrap();
    let opts = TranslateOptions::default();
    assert_send(translate_all(
        &p,
        request("de", vec![]),
        &opts,
        CancellationToken::new(),
        |_| {},
    ));
}
