//! The chunked, concurrent, cancelable translation run.

use crate::check::{check_output, parse_model_output};
use crate::prompt::build_prompt_with_feedback;
use crate::{
    ChunkRequest, Item, Progress, Provider, ProviderError, TranslateReport, TranslateRequest,
};
use futures_util::StreamExt;
use futures_util::stream;
use l10nkit_core::Value;
use std::time::Duration;
use tokio_util::sync::CancellationToken;

/// Tuning for [`translate_all`]. The defaults follow PLAN.md section 8.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TranslateOptions {
    /// Strings per request.
    pub chunk_size: usize,
    /// Requests in flight at once.
    pub max_concurrency: usize,
    /// Retries of one request after HTTP 429 or 5xx.
    pub max_retries: u32,
    /// First backoff delay; doubles on each retry.
    pub initial_backoff: Duration,
    /// Upper bound for any single wait, including a server's `Retry-After`.
    pub max_backoff: Duration,
}

impl Default for TranslateOptions {
    fn default() -> Self {
        TranslateOptions {
            chunk_size: 30,
            max_concurrency: 4,
            max_retries: 4,
            initial_backoff: Duration::from_secs(1),
            max_backoff: Duration::from_secs(30),
        }
    }
}

impl TranslateOptions {
    /// Wait before retry number `attempt` (0-based): `Retry-After` when given, else exponential,
    /// both capped at `max_backoff`.
    fn retry_delay(&self, attempt: u32, retry_after: Option<Duration>) -> Duration {
        let exponential = self.initial_backoff.saturating_mul(1u32 << attempt.min(16));
        retry_after.unwrap_or(exponential).min(self.max_backoff)
    }
}

/// Translates every text and plural item of `req` and reports accepted values and failures.
///
/// Raw and empty sources are reported as failed without being sent. Items whose answer fails the
/// checks are sent once more (with the rejection reason) and then reported as failed. On cancel,
/// in-flight requests are dropped, finished chunks are still returned and `cancelled` is set.
/// `on_progress` is called once at the start and after every finished chunk.
pub async fn translate_all(
    provider: &dyn Provider,
    req: TranslateRequest,
    opts: &TranslateOptions,
    cancel: CancellationToken,
    on_progress: impl Fn(Progress),
) -> TranslateReport {
    let total = req.items.len();
    let mut accepted: Vec<(usize, Value)> = Vec::new();
    let mut failed: Vec<(usize, String)> = Vec::new();
    let mut sendable: Vec<usize> = Vec::new();
    for (index, item) in req.items.iter().enumerate() {
        match &item.source {
            Value::Raw { .. } => {
                failed.push((index, "raw value: not sent for AI translation".into()))
            }
            v if v.is_empty() => failed.push((index, "empty source: nothing to translate".into())),
            _ => sendable.push(index),
        }
    }
    let progress = |accepted: &Vec<(usize, Value)>, failed: &Vec<(usize, String)>| Progress {
        done: accepted.len(),
        failed: failed.len(),
        total,
    };
    on_progress(progress(&accepted, &failed));

    let mut cancelled = cancel.is_cancelled();
    if !cancelled {
        let req_ref = &req;
        let chunks: Vec<Vec<usize>> = sendable
            .chunks(opts.chunk_size.max(1))
            .map(<[usize]>::to_vec)
            .collect();
        let mut outcomes = stream::iter(chunks)
            .map(|chunk| run_chunk(provider, req_ref, chunk, opts))
            .buffer_unordered(opts.max_concurrency.max(1));
        loop {
            tokio::select! {
                biased;
                _ = cancel.cancelled() => {
                    cancelled = true;
                    break;
                }
                next = outcomes.next() => match next {
                    Some(outcome) => {
                        accepted.extend(outcome.accepted);
                        failed.extend(outcome.failed);
                        on_progress(progress(&accepted, &failed));
                    }
                    None => break,
                },
            }
        }
    }

    accepted.sort_by_key(|(i, _)| *i);
    failed.sort_by_key(|(i, _)| *i);
    let id = |i: usize| req.items[i].id.clone();
    TranslateReport {
        results: accepted.into_iter().map(|(i, v)| (id(i), v)).collect(),
        failed: failed.into_iter().map(|(i, r)| (id(i), r)).collect(),
        cancelled,
    }
}

struct ChunkOutcome {
    accepted: Vec<(usize, Value)>,
    failed: Vec<(usize, String)>,
}

/// One chunk: a request, then one follow-up request for the items that failed the checks.
async fn run_chunk(
    provider: &dyn Provider,
    req: &TranslateRequest,
    chunk: Vec<usize>,
    opts: &TranslateOptions,
) -> ChunkOutcome {
    let mut outcome = ChunkOutcome {
        accepted: Vec::new(),
        failed: Vec::new(),
    };
    // (index, reason the previous answer was rejected)
    let mut pending: Vec<(usize, Option<String>)> = chunk.into_iter().map(|i| (i, None)).collect();
    for _attempt in 0..2 {
        let items: Vec<(&Item, Option<&str>)> = pending
            .iter()
            .map(|(i, reason)| (&req.items[*i], reason.as_deref()))
            .collect();
        let prompt = build_prompt_with_feedback(req, &items);
        let text = match call_with_retry(provider, &prompt, opts).await {
            Ok(text) => text,
            Err(e) => {
                let reason = format!("request failed: {e}");
                outcome
                    .failed
                    .extend(pending.into_iter().map(|(i, _)| (i, reason.clone())));
                return outcome;
            }
        };
        let ids: Vec<&str> = items.iter().map(|(item, _)| item.id.as_str()).collect();
        let parsed = parse_model_output(&text, &ids);
        let mut rejected = Vec::new();
        for (index, _) in &pending {
            let item = &req.items[*index];
            let result = match &parsed {
                None => Err("the model output contained no JSON object".to_string()),
                Some(map) => match map.get(&item.id) {
                    None => Err("missing from the model output".to_string()),
                    Some(answer) => check_output(&item.source, answer, &req.target_locale),
                },
            };
            match result {
                Ok(value) => outcome.accepted.push((*index, value)),
                Err(reason) => rejected.push((*index, Some(reason))),
            }
        }
        pending = rejected;
        if pending.is_empty() {
            break;
        }
    }
    outcome.failed.extend(
        pending
            .into_iter()
            .map(|(i, reason)| (i, reason.unwrap_or_default())),
    );
    outcome
}

async fn call_with_retry(
    provider: &dyn Provider,
    prompt: &ChunkRequest,
    opts: &TranslateOptions,
) -> Result<String, ProviderError> {
    let mut attempt = 0;
    loop {
        match provider.translate_chunk(prompt).await {
            Err(e) if e.is_retryable() && attempt < opts.max_retries => {
                tokio::time::sleep(opts.retry_delay(attempt, e.retry_after())).await;
                attempt += 1;
            }
            other => return other,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn retry_delay_doubles_and_caps() {
        let opts = TranslateOptions {
            initial_backoff: Duration::from_millis(100),
            max_backoff: Duration::from_secs(1),
            ..Default::default()
        };
        assert_eq!(opts.retry_delay(0, None), Duration::from_millis(100));
        assert_eq!(opts.retry_delay(2, None), Duration::from_millis(400));
        assert_eq!(opts.retry_delay(10, None), Duration::from_secs(1));
        assert_eq!(
            opts.retry_delay(0, Some(Duration::from_millis(700))),
            Duration::from_millis(700)
        );
        assert_eq!(
            opts.retry_delay(0, Some(Duration::from_secs(120))),
            Duration::from_secs(1)
        );
    }
}
