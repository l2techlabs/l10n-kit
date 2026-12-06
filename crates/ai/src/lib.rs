//! L10nKit AI translation (PLAN.md section 8): a provider trait, an OpenAI-compatible adapter,
//! prompt building, checks on untrusted model output, and the chunked, cancelable
//! "translate missing" run. No Tauri. This crate never decides cell statuses: the shell writes
//! accepted results as `ai_draft`.

mod check;
mod prompt;
mod provider;
mod translate;

pub use check::{check_output, parse_model_output};
pub use prompt::{build_prompt, relevant_glossary};
pub use provider::{ChunkRequest, OpenAiCompatible, Preset, Provider, ProviderError};
pub use translate::{TranslateOptions, translate_all};

pub use tokio_util::sync::CancellationToken;

use l10nkit_core::Value;
use serde::{Deserialize, Serialize};

/// One glossary entry. `dnt` (do not translate) terms must be kept verbatim.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct GlossaryTerm {
    pub source: String,
    #[serde(default)]
    pub target: Option<String>,
    #[serde(default)]
    pub dnt: bool,
    #[serde(default)]
    pub note: Option<String>,
}

/// One string to translate. `id` is opaque to this crate (the shell's key id).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Item {
    pub id: String,
    pub source: Value,
    #[serde(default)]
    pub desc: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TranslateRequest {
    pub source_locale: String,
    pub target_locale: String,
    /// The project's shared `ai_instructions`.
    #[serde(default)]
    pub instructions: Option<String>,
    #[serde(default)]
    pub glossary: Vec<GlossaryTerm>,
    pub items: Vec<Item>,
}

/// Outcome of a run. `results` and `failed` follow the request's item order.
/// Items neither in `results` nor in `failed` were not finished because the run was cancelled.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct TranslateReport {
    /// Accepted translations, keyed by item id.
    pub results: Vec<(String, Value)>,
    /// Item id and a human-readable reason (raw or empty sources, failed checks, request errors).
    pub failed: Vec<(String, String)>,
    pub cancelled: bool,
}

/// Progress event. `done` counts accepted items, `failed` counts failed or skipped ones.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Progress {
    pub done: usize,
    pub failed: usize,
    pub total: usize,
}
