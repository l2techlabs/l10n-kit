//! The provider trait and the OpenAI-compatible chat completions adapter.

use futures_util::future::BoxFuture;
use serde::{Deserialize, Serialize};
use std::fmt;
use std::time::Duration;

/// One prompt for one chunk of strings, as built by [`crate::build_prompt`].
/// Adapters map it onto their API (system + user message).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChunkRequest {
    pub system: String,
    pub user: String,
}

/// A translation backend. Returns the model's raw text; parsing and checks happen in this crate.
/// Dyn-compatible so the shell can hold a `Box<dyn Provider>` for whichever adapter a profile uses.
pub trait Provider: Send + Sync {
    fn translate_chunk<'a>(
        &'a self,
        chunk: &'a ChunkRequest,
    ) -> BoxFuture<'a, Result<String, ProviderError>>;
}

/// Errors from a provider. Messages never contain request headers or the API key.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum ProviderError {
    /// Non-success HTTP status. `message` is a short, redacted excerpt of the response body.
    #[error("HTTP {status}: {message}")]
    Http {
        status: u16,
        retry_after: Option<Duration>,
        message: String,
    },
    #[error("network error: {0}")]
    Network(String),
    #[error("request timed out")]
    Timeout,
    #[error("invalid response: {0}")]
    InvalidResponse(String),
    #[error("could not set up the HTTP client: {0}")]
    Setup(String),
}

impl ProviderError {
    /// HTTP 429 and 5xx are retried with backoff. Everything else fails the chunk.
    pub fn is_retryable(&self) -> bool {
        matches!(self, ProviderError::Http { status, .. } if *status == 429 || (500..600).contains(status))
    }

    pub fn retry_after(&self) -> Option<Duration> {
        match self {
            ProviderError::Http { retry_after, .. } => *retry_after,
            _ => None,
        }
    }
}

/// Base URL presets. The model is always free text.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Preset {
    OpenAi,
    OpenRouter,
    Ollama,
}

impl Preset {
    pub const ALL: [Preset; 3] = [Preset::OpenAi, Preset::OpenRouter, Preset::Ollama];

    pub fn base_url(self) -> &'static str {
        match self {
            Preset::OpenAi => "https://api.openai.com/v1",
            Preset::OpenRouter => "https://openrouter.ai/api/v1",
            Preset::Ollama => "http://localhost:11434/v1",
        }
    }

    pub fn requires_key(self) -> bool {
        !matches!(self, Preset::Ollama)
    }

    /// Whether `response_format: {"type":"json_object"}` is sent. Only OpenAI guarantees it;
    /// OpenRouter models and local servers vary, so they rely on the prompt and lenient parsing.
    pub fn json_mode(self) -> bool {
        matches!(self, Preset::OpenAi)
    }
}

const DEFAULT_TIMEOUT: Duration = Duration::from_secs(120);
const CONNECT_TIMEOUT: Duration = Duration::from_secs(15);
const MAX_ERROR_EXCERPT: usize = 300;

/// `POST {base_url}/chat/completions`. `Debug` redacts the key; the type is not serializable.
pub struct OpenAiCompatible {
    base_url: String,
    model: String,
    api_key: Option<String>,
    json_mode: bool,
    timeout: Duration,
    client: reqwest::Client,
}

impl fmt::Debug for OpenAiCompatible {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("OpenAiCompatible")
            .field("base_url", &self.base_url)
            .field("model", &self.model)
            .field("api_key", &self.api_key.as_ref().map(|_| "[redacted]"))
            .field("json_mode", &self.json_mode)
            .field("timeout", &self.timeout)
            .finish()
    }
}

impl OpenAiCompatible {
    /// A blank key counts as no key. JSON mode is off; see [`OpenAiCompatible::with_json_mode`].
    pub fn new(
        base_url: impl Into<String>,
        model: impl Into<String>,
        api_key: Option<String>,
    ) -> Result<Self, ProviderError> {
        let client = reqwest::Client::builder()
            .connect_timeout(CONNECT_TIMEOUT)
            .build()
            .map_err(|e| ProviderError::Setup(e.to_string()))?;
        Ok(OpenAiCompatible {
            base_url: base_url.into().trim().trim_end_matches('/').to_string(),
            model: model.into().trim().to_string(),
            api_key: api_key.filter(|k| !k.trim().is_empty()),
            json_mode: false,
            timeout: DEFAULT_TIMEOUT,
            client,
        })
    }

    pub fn from_preset(
        preset: Preset,
        model: impl Into<String>,
        api_key: Option<String>,
    ) -> Result<Self, ProviderError> {
        Ok(Self::new(preset.base_url(), model, api_key)?.with_json_mode(preset.json_mode()))
    }

    /// Sends `response_format: {"type":"json_object"}` when on.
    pub fn with_json_mode(mut self, on: bool) -> Self {
        self.json_mode = on;
        self
    }

    /// Whole-request timeout (default 120 s; local models can be slow).
    pub fn with_timeout(mut self, timeout: Duration) -> Self {
        self.timeout = timeout;
        self
    }

    pub fn base_url(&self) -> &str {
        &self.base_url
    }

    pub fn model(&self) -> &str {
        &self.model
    }

    pub fn has_api_key(&self) -> bool {
        self.api_key.is_some()
    }

    fn endpoint(&self) -> String {
        format!("{}/chat/completions", self.base_url)
    }

    fn body(&self, chunk: &ChunkRequest) -> serde_json::Value {
        let mut body = serde_json::json!({
            "model": self.model,
            "messages": [
                {"role": "system", "content": chunk.system},
                {"role": "user", "content": chunk.user},
            ],
            "stream": false,
        });
        if self.json_mode {
            body["response_format"] = serde_json::json!({"type": "json_object"});
        }
        body
    }

    /// Removes the key from any text that may end up in an error message.
    fn redact(&self, text: &str) -> String {
        match &self.api_key {
            Some(key) => text.replace(key.as_str(), "[redacted]"),
            None => text.to_string(),
        }
    }

    fn transport_error(&self, e: reqwest::Error) -> ProviderError {
        if e.is_timeout() {
            ProviderError::Timeout
        } else {
            // reqwest's message names the URL, never headers; redact anyway in case the user
            // pasted the key into the base URL.
            ProviderError::Network(self.redact(&error_chain(&e)))
        }
    }

    async fn send(&self, chunk: &ChunkRequest) -> Result<String, ProviderError> {
        let mut request = self
            .client
            .post(self.endpoint())
            .timeout(self.timeout)
            .json(&self.body(chunk));
        if let Some(key) = &self.api_key {
            // reqwest marks this header sensitive, so it is hidden from its own Debug output too.
            request = request.bearer_auth(key);
        }
        let response = request.send().await.map_err(|e| self.transport_error(e))?;
        let status = response.status();
        let retry_after = response
            .headers()
            .get(reqwest::header::RETRY_AFTER)
            .and_then(|v| v.to_str().ok())
            .and_then(|v| v.trim().parse::<u64>().ok())
            .map(Duration::from_secs);
        let text = response.text().await.map_err(|e| self.transport_error(e))?;
        if !status.is_success() {
            return Err(ProviderError::Http {
                status: status.as_u16(),
                retry_after,
                message: self.redact(&error_excerpt(&text)),
            });
        }
        let json: serde_json::Value = serde_json::from_str(&text)
            .map_err(|e| ProviderError::InvalidResponse(format!("response is not JSON ({e})")))?;
        let content = json
            .pointer("/choices/0/message/content")
            .and_then(|c| c.as_str())
            .unwrap_or_default();
        if content.trim().is_empty() {
            return Err(ProviderError::InvalidResponse(
                "the model returned no content".into(),
            ));
        }
        Ok(content.to_string())
    }
}

impl Provider for OpenAiCompatible {
    fn translate_chunk<'a>(
        &'a self,
        chunk: &'a ChunkRequest,
    ) -> BoxFuture<'a, Result<String, ProviderError>> {
        Box::pin(self.send(chunk))
    }
}

/// `error.message` from an OpenAI-style error body, or the start of the body.
fn error_excerpt(body: &str) -> String {
    let from_json = serde_json::from_str::<serde_json::Value>(body)
        .ok()
        .and_then(|v| {
            v.pointer("/error/message")
                .or_else(|| v.get("error"))
                .or_else(|| v.get("message"))
                .and_then(|m| m.as_str().map(str::to_string))
        });
    let text = from_json.unwrap_or_else(|| body.trim().to_string());
    if text.is_empty() {
        return "(empty body)".into();
    }
    let mut out: String = text.chars().take(MAX_ERROR_EXCERPT).collect();
    if out.len() < text.len() {
        out.push('…');
    }
    out
}

fn error_chain(e: &dyn std::error::Error) -> String {
    let mut out = e.to_string();
    let mut source = e.source();
    while let Some(s) = source {
        out.push_str(": ");
        out.push_str(&s.to_string());
        source = s.source();
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn trims_trailing_slash_and_blank_key() {
        let p = OpenAiCompatible::new("http://x/v1/", "m", Some("  ".into())).unwrap();
        assert_eq!(p.endpoint(), "http://x/v1/chat/completions");
        assert!(!p.has_api_key());
    }

    #[test]
    fn json_mode_only_in_body_when_on() {
        let chunk = ChunkRequest {
            system: "s".into(),
            user: "u".into(),
        };
        let p = OpenAiCompatible::from_preset(Preset::Ollama, "llama3", None).unwrap();
        assert!(p.body(&chunk).get("response_format").is_none());
        let p = OpenAiCompatible::from_preset(Preset::OpenAi, "gpt", Some("k".into())).unwrap();
        assert_eq!(p.body(&chunk)["response_format"]["type"], "json_object");
    }

    #[test]
    fn error_excerpt_prefers_error_message() {
        assert_eq!(
            error_excerpt(r#"{"error":{"message":"bad key"}}"#),
            "bad key"
        );
        assert_eq!(error_excerpt("plain"), "plain");
        assert_eq!(error_excerpt(""), "(empty body)");
        assert_eq!(
            error_excerpt(&"x".repeat(1000)).chars().count(),
            MAX_ERROR_EXCERPT + 1
        );
    }

    #[test]
    fn retryable_statuses() {
        let http = |status| ProviderError::Http {
            status,
            retry_after: None,
            message: String::new(),
        };
        assert!(http(429).is_retryable());
        assert!(http(503).is_retryable());
        assert!(!http(400).is_retryable());
        assert!(!http(401).is_retryable());
        assert!(!ProviderError::Timeout.is_retryable());
    }
}
