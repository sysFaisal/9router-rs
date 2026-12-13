//! Port dari 9router `open-sse/translator/concerns/usage.js`.
//! Mapping nama JS->Rust: `buildUsage` -> `build_usage` (struct
//! [`BuildUsageParams`]), `toOpenAIUsage` -> `to_open_ai_usage` +
//! per-provider extractors `extract_*` (JS object `USAGE_EXTRACTORS`).
//!
//! Perbedaan yang dipaksa bahasa:
//! - Objek parameter destructuring JS (`build_usage` args) menjadi struct
//!   [`BuildUsageParams`] dengan field yang sama; sumber `to_open_ai_usage`
//!   adalah `&Value` (JS membaca field dari `raw` apa adanya, termasuk
//!   `raw?.x` pada input non-object — Rust menghasilkan 0 pada field yang
//!   hilang/tipe salah, mengikuti `n()` asal).
//! - `n(v)` asal: `typeof v === "number" ? v : 0`. Di Rust `as_i64()` dengan
//!   fallback `as_f64` trunc ke i64 — token count selalu integer pada
//!   pemakaian nyata; `NaN` (tak terjangkau dari JSON) menjadi 0.
//! - Urutan key output dipertahankan persis asal (preserve_order serde_json).

use serde_json::{Map, Value};

/// `buildUsage({ promptTokens, completionTokens, totalTokens, cachedTokens = 0,
/// cacheCreationTokens = 0, reasoningTokens = 0 })` -->
/// `build_usage(&BuildUsageParams { .. })`. Build OpenAI usage object.
/// Caller computes prompt/completion/total (provider math). Optional
/// details added only when > 0 (matches existing claude/gemini/codex behavior).
#[derive(Debug, Clone, Copy, Default)]
pub struct BuildUsageParams {
    pub prompt_tokens: i64,
    pub completion_tokens: i64,
    pub total_tokens: i64,
    pub cached_tokens: i64,
    pub cache_creation_tokens: i64,
    pub reasoning_tokens: i64,
}

pub fn build_usage(p: &BuildUsageParams) -> Value {
    let mut usage = Map::new();
    usage.insert("prompt_tokens".to_string(), Value::from(p.prompt_tokens));
    usage.insert(
        "completion_tokens".to_string(),
        Value::from(p.completion_tokens),
    );
    usage.insert("total_tokens".to_string(), Value::from(p.total_tokens));
    if p.cached_tokens > 0 || p.cache_creation_tokens > 0 {
        let mut details = Map::new();
        if p.cached_tokens > 0 {
            details.insert("cached_tokens".to_string(), Value::from(p.cached_tokens));
        }
        if p.cache_creation_tokens > 0 {
            details.insert(
                "cache_creation_tokens".to_string(),
                Value::from(p.cache_creation_tokens),
            );
        }
        usage.insert(
            "prompt_tokens_details".to_string(),
            Value::Object(details),
        );
    }
    if p.reasoning_tokens > 0 {
        let mut details = Map::new();
        details.insert(
            "reasoning_tokens".to_string(),
            Value::from(p.reasoning_tokens),
        );
        usage.insert(
            "completion_tokens_details".to_string(),
            Value::Object(details),
        );
    }
    Value::Object(usage)
}

/// `const n = (v) => (typeof v === "number" ? v : 0)` — non-number -> 0.
fn n(v: Option<&Value>) -> i64 {
    match v {
        Some(Value::Number(num)) => num
            .as_i64()
            .or_else(|| num.as_f64().map(|f| f as i64))
            .unwrap_or(0),
        _ => 0,
    }
}

fn field<'a>(raw: &'a Value, key: &str) -> Option<&'a Value> {
    raw.get(key)
}

/// Per-provider raw token field-map + math. Returns buildUsage() args
/// (NOT the usage object). Keeps each provider's exact semantics:
/// claude/gemini fold cache+reasoning, others don't.
pub mod extractors {
    use super::BuildUsageParams;
    use serde_json::Value;

    /// `USAGE_EXTRACTORS.claude(raw)`.
    pub fn claude(raw: &Value) -> BuildUsageParams {
        let input = super::n(super::field(raw, "input_tokens"));
        let output = super::n(super::field(raw, "output_tokens"));
        let cache_read = super::n(super::field(raw, "cache_read_input_tokens"));
        let cache_create = super::n(super::field(raw, "cache_creation_input_tokens"));
        let prompt = input + cache_read + cache_create;
        BuildUsageParams {
            prompt_tokens: prompt,
            completion_tokens: output,
            total_tokens: prompt + output,
            cached_tokens: cache_read,
            cache_creation_tokens: cache_create,
            reasoning_tokens: 0,
        }
    }

    /// `USAGE_EXTRACTORS.gemini(raw)`.
    pub fn gemini(raw: &Value) -> BuildUsageParams {
        let cached = super::n(super::field(raw, "cachedContentTokenCount"));
        let prompt = super::n(super::field(raw, "promptTokenCount"));
        let thoughts = super::n(super::field(raw, "thoughtsTokenCount"));
        let total = super::n(super::field(raw, "totalTokenCount"));
        let mut candidates = super::n(super::field(raw, "candidatesTokenCount"));
        // Fallback: derive candidates from total when upstream omits it
        if candidates == 0 && total > 0 {
            candidates = total - prompt - thoughts;
            if candidates < 0 {
                candidates = 0;
            }
        }
        BuildUsageParams {
            prompt_tokens: prompt,
            completion_tokens: candidates + thoughts,
            total_tokens: total,
            cached_tokens: cached,
            cache_creation_tokens: 0,
            reasoning_tokens: thoughts,
        }
    }

    /// `USAGE_EXTRACTORS.kiro(raw)`.
    pub fn kiro(raw: &Value) -> BuildUsageParams {
        let input = super::n(super::field(raw, "inputTokens"));
        let output = super::n(super::field(raw, "outputTokens"));
        // ponytail: Amazon Q (Kiro upstream) does not expose cache fields today,
        // but pass through any cache_read/cache_creation/cached_tokens if the
        // event shape grows them later so cost tracking keeps working without
        // a second pass.
        let cached = super::n(super::field(raw, "cache_read_input_tokens"))
            + super::n(super::field(raw, "cachedTokens"))
            + super::n(super::field(raw, "cached_tokens"));
        let cache_creation = super::n(super::field(raw, "cache_creation_input_tokens"));
        let mut out = BuildUsageParams {
            prompt_tokens: input,
            completion_tokens: output,
            total_tokens: input + output,
            cached_tokens: 0,
            cache_creation_tokens: 0,
            reasoning_tokens: 0,
        };
        if cached > 0 {
            out.cached_tokens = cached;
        }
        if cache_creation > 0 {
            out.cache_creation_tokens = cache_creation;
        }
        out
    }

    /// `USAGE_EXTRACTORS.ollama(raw)`.
    pub fn ollama(raw: &Value) -> BuildUsageParams {
        let input = super::n(super::field(raw, "prompt_eval_count"));
        let output = super::n(super::field(raw, "eval_count"));
        // prompt_eval_cached_count is a cache-read subset of prompt_eval_count
        // (Ollama reports prompt tokens cache-INCLUSIVE, matching OpenAI/Gemini).
        let cached = super::n(super::field(raw, "prompt_eval_cached_count"));
        BuildUsageParams {
            prompt_tokens: input,
            completion_tokens: output,
            total_tokens: input + output,
            cached_tokens: cached,
            cache_creation_tokens: 0,
            reasoning_tokens: 0,
        }
    }

    /// `USAGE_EXTRACTORS.commandcode(raw)`.
    pub fn commandcode(raw: &Value) -> BuildUsageParams {
        let input = super::n(super::field(raw, "inputTokens"));
        let output = super::n(super::field(raw, "outputTokens"));
        let total = match super::field(raw, "totalTokens") {
            Some(Value::Number(_)) => super::n(super::field(raw, "totalTokens")),
            _ => input + output,
        };
        let cached = super::n(
            super::field(raw, "inputTokenDetails")
                .and_then(|d| super::field(d, "cacheReadTokens")),
        );
        let cache_create = super::n(
            super::field(raw, "inputTokenDetails")
                .and_then(|d| super::field(d, "cacheWriteTokens")),
        );
        BuildUsageParams {
            prompt_tokens: input,
            completion_tokens: output,
            total_tokens: total,
            cached_tokens: cached,
            cache_creation_tokens: cache_create,
            reasoning_tokens: 0,
        }
    }
}

/// `toOpenAIUsage(raw, kind)` — Convert provider-native usage object ->
/// OpenAI usage. Returns null if no extractor/raw (`None` di Rust).
/// JS guard `typeof raw !== "object"` menolak string/number/boolean tapi
/// menerima array; di Rust guard dipertahankan persis:
/// `Value::Array` lolos (semua field hilang -> extractor menghasilkan 0,
/// `commandcode` memakai fallback `input + output`), skalar ditolak.
pub fn to_open_ai_usage(raw: &Value, kind: &str) -> Option<Value> {
    let extract: fn(&Value) -> BuildUsageParams = match kind {
        "claude" => extractors::claude,
        "gemini" => extractors::gemini,
        "kiro" => extractors::kiro,
        "ollama" => extractors::ollama,
        "commandcode" => extractors::commandcode,
        _ => return None,
    };
    if raw.is_null() || !(raw.is_object() || raw.is_array()) {
        return None;
    }
    Some(build_usage(&extract(raw)))
}
