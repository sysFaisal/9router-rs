//! port dari 9router `open-sse/utils/usageTracking.js` — 1:1.
//!
//! ponytail: `COLORS` dibekukan identik. `logUsage`/`saveUsageStats` asal
//! adalah no-op hook selain console line terkondisi `DEBUG_USAGE`; di Rust
//! `log_usage` mengembalikan `Option<String>` (line yang akan di-print bila
//! `LOG_USAGE_VERBOSE=1`) agar perilaku teramati sama tanpa side-effect IO
//! diam-diam. `getTimeString` memakai jam UTC (sama seperti `debugLog.rs`).

#![allow(dead_code)]

use serde_json::{json, Map, Value};

use crate::open_sse_translator::formats::FORMATS;

/// `COLORS` asal.
pub mod COLORS {
    pub const reset: &str = "\x1b[0m";
    pub const red: &str = "\x1b[31m";
    pub const green: &str = "\x1b[32m";
    pub const yellow: &str = "\x1b[33m";
    pub const blue: &str = "\x1b[34m";
    pub const cyan: &str = "\x1b[36m";
}

/// `BUFFER_TOKENS` asal.
const BUFFER_TOKENS: i64 = 2000;

fn debug_usage() -> bool {
    static VALUE: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *VALUE.get_or_init(|| std::env::var("LOG_USAGE_VERBOSE").ok().as_deref() == Some("1"))
}

fn get_time_string() -> String {
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);
    let day = secs.rem_euclid(86_400);
    format!("{:02}:{:02}:{:02}", day / 3600, (day % 3600) / 60, day % 60)
}

fn num_field(usage: &Value, key: &str) -> Option<f64> {
    usage.get(key).and_then(Value::as_f64)
}

fn cloned_field(usage: &Value, key: &str) -> Option<Value> {
    usage.get(key).cloned().filter(|v| !v.is_null())
}

/// `addBufferToUsage(usage)` asal.
pub fn add_buffer_to_usage(usage: &Value) -> Value {
    if !usage.is_object() {
        return usage.clone();
    }
    let mut result = usage.as_object().unwrap().clone();
    let add = |result: &mut Map<String, Value>, key: &str| {
        if let Some(v) = result.get(key).and_then(Value::as_f64) {
            result.insert(key.to_string(), num_value(v + BUFFER_TOKENS as f64));
        }
    };
    add(&mut result, "input_tokens");
    add(&mut result, "prompt_tokens");
    if result.contains_key("total_tokens") {
        add(&mut result, "total_tokens");
    } else if result.contains_key("prompt_tokens") && result.contains_key("completion_tokens")
    {
        let total = result.get("prompt_tokens").and_then(Value::as_f64).unwrap_or(0.0)
            + result
                .get("completion_tokens")
                .and_then(Value::as_f64)
                .unwrap_or(0.0);
        result.insert("total_tokens".to_string(), num_value(total));
    }
    Value::Object(result)
}

/// `filterUsageForFormat(usage, targetFormat)` asal.
pub fn filter_usage_for_format(usage: &Value, target_format: &str) -> Value {
    if !usage.is_object() {
        return usage.clone();
    }
    const CLAUDE_FIELDS: &[&str] = &[
        "input_tokens",
        "output_tokens",
        "cache_read_input_tokens",
        "cache_creation_input_tokens",
        "estimated",
    ];
    const GEMINI_FIELDS: &[&str] = &[
        "promptTokenCount",
        "candidatesTokenCount",
        "totalTokenCount",
        "cachedContentTokenCount",
        "thoughtsTokenCount",
        "estimated",
    ];
    const RESPONSES_FIELDS: &[&str] = &[
        "input_tokens",
        "output_tokens",
        "input_tokens_details",
        "output_tokens_details",
        "estimated",
    ];
    const DEFAULT_FIELDS: &[&str] = &[
        "prompt_tokens",
        "completion_tokens",
        "total_tokens",
        "cached_tokens",
        "reasoning_tokens",
        "prompt_tokens_details",
        "completion_tokens_details",
        "estimated",
    ];
    let fields: &[&str] = match target_format {
        FORMATS::CLAUDE => CLAUDE_FIELDS,
        FORMATS::GEMINI | FORMATS::GEMINI_CLI | FORMATS::ANTIGRAVITY => GEMINI_FIELDS,
        FORMATS::OPENAI_RESPONSES | FORMATS::OPENAI_RESPONSE => RESPONSES_FIELDS,
        _ => DEFAULT_FIELDS,
    };
    let mut filtered = Map::new();
    for field in fields {
        if let Some(v) = usage.get(*field) {
            if !v.is_null() {
                filtered.insert(field.to_string(), v.clone());
            }
        }
    }
    Value::Object(filtered)
}

fn assign_number(normalized: &mut Map<String, Value>, key: &str, value: Option<&Value>) {
    let Some(value) = value.filter(|v| !v.is_null()) else {
        return;
    };
    if let Some(n) = value.as_f64() {
        if n.is_finite() {
            normalized.insert(key.to_string(), num_value(n));
        }
    }
}

/// `normalizeUsage(usage)` asal.
pub fn normalize_usage(usage: &Value) -> Option<Value> {
    if !usage.is_object() {
        return None;
    }
    let mut normalized = Map::new();
    assign_number(&mut normalized, "prompt_tokens", usage.get("prompt_tokens"));
    assign_number(
        &mut normalized,
        "completion_tokens",
        usage.get("completion_tokens"),
    );
    assign_number(&mut normalized, "total_tokens", usage.get("total_tokens"));
    assign_number(
        &mut normalized,
        "cache_read_input_tokens",
        usage.get("cache_read_input_tokens"),
    );
    assign_number(
        &mut normalized,
        "cache_creation_input_tokens",
        usage.get("cache_creation_input_tokens"),
    );
    let cache_1h = usage
        .get("cache_creation_1h_input_tokens")
        .filter(|v| !v.is_null())
        .or_else(|| {
            usage
                .get("cache_creation")
                .and_then(|c| c.get("ephemeral_1h_input_tokens"))
        });
    assign_number(&mut normalized, "cache_creation_1h_input_tokens", cache_1h);
    assign_number(&mut normalized, "cached_tokens", usage.get("cached_tokens"));
    assign_number(
        &mut normalized,
        "reasoning_tokens",
        usage.get("reasoning_tokens"),
    );
    if usage
        .get("prompt_tokens_details")
        .map(Value::is_object)
        .unwrap_or(false)
    {
        normalized.insert(
            "prompt_tokens_details".to_string(),
            usage.get("prompt_tokens_details").unwrap().clone(),
        );
    }
    if usage
        .get("completion_tokens_details")
        .map(Value::is_object)
        .unwrap_or(false)
    {
        normalized.insert(
            "completion_tokens_details".to_string(),
            usage.get("completion_tokens_details").unwrap().clone(),
        );
    }
    if normalized.is_empty() {
        return None;
    }
    Some(Value::Object(normalized))
}

fn num_or_0(v: Option<&Value>) -> f64 {
    v.and_then(Value::as_f64)
        .filter(|n| n.is_finite())
        .unwrap_or(0.0)
}

/// JS `Number` tunggal: integer serializes tanpa `.0`. `json!(f64)` Rust
/// menghasilkan float (`125.0`) yang tidak sama dengan `125` di `Value`.
/// Token count selalu integral di sumber JS; nilai non-integral (jarang,
/// mis. hasil estimasi) tetap float persis.
fn num_value(n: f64) -> Value {
    if n.fract() == 0.0 && n.is_finite() && n.abs() < 9_007_199_254_740_992.0 {
        json!(n as i64)
    } else {
        json!(n)
    }
}

/// `canonicalizeUsage(usage)` asal.
pub fn canonicalize_usage(usage: &Value) -> Option<Value> {
    if !usage.is_object() {
        return None;
    }
    let completion = num_or_0(
        usage
            .get("completion_tokens")
            .filter(|v| !v.is_null())
            .or_else(|| usage.get("output_tokens")),
    );
    let reasoning = num_or_0(usage.get("reasoning_tokens"));
    let cache_creation = num_or_0(
        usage
            .get("cache_creation_input_tokens")
            .filter(|v| !v.is_null())
            .or_else(|| {
                usage
                    .get("prompt_tokens_details")
                    .and_then(|d| d.get("cache_creation_tokens"))
            }),
    );
    let mut prompt = num_or_0(
        usage
            .get("prompt_tokens")
            .filter(|v| !v.is_null())
            .or_else(|| usage.get("input_tokens")),
    );
    let cached = if usage.get("cached_tokens").is_none()
        && (usage.get("cache_read_input_tokens").is_some()
            && !usage.get("cache_read_input_tokens").unwrap().is_null()
            || usage.get("cache_creation_input_tokens").is_some()
                && !usage.get("cache_creation_input_tokens").unwrap().is_null())
    {
        let cached_read = num_or_0(usage.get("cache_read_input_tokens"));
        prompt += cached_read + cache_creation;
        cached_read
    } else {
        num_or_0(
            usage
                .get("cached_tokens")
                .filter(|v| !v.is_null())
                .or_else(|| {
                    usage
                        .get("prompt_tokens_details")
                        .and_then(|d| d.get("cached_tokens"))
                }),
        )
    };
    let mut result = Map::new();
    result.insert("prompt_tokens".to_string(), num_value(prompt));
    result.insert("completion_tokens".to_string(), num_value(completion));
    result.insert("total_tokens".to_string(), num_value(prompt + completion));
    result.insert("cached_tokens".to_string(), num_value(cached));
    result.insert(
        "cache_creation_input_tokens".to_string(),
        num_value(cache_creation),
    );
    let cache_creation_1h = cache_creation.min(num_or_0(
        usage
            .get("cache_creation_1h_input_tokens")
            .filter(|v| !v.is_null())
            .or_else(|| {
                usage
                    .get("cache_creation")
                    .and_then(|c| c.get("ephemeral_1h_input_tokens"))
            }),
    ));
    if cache_creation_1h > 0.0 {
        result.insert(
            "cache_creation_1h_input_tokens".to_string(),
            num_value(cache_creation_1h),
        );
    }
    if reasoning > 0.0 {
        result.insert("reasoning_tokens".to_string(), num_value(reasoning));
    }
    Some(Value::Object(result))
}

/// `hasValidUsage(usage)` asal.
pub fn has_valid_usage(usage: Option<&Value>) -> bool {
    let Some(usage) = usage.filter(|u| u.is_object()) else {
        return false;
    };
    const TOKEN_FIELDS: &[&str] = &[
        "prompt_tokens",
        "completion_tokens",
        "total_tokens",
        "input_tokens",
        "output_tokens",
        "promptTokenCount",
        "candidatesTokenCount",
    ];
    TOKEN_FIELDS
        .iter()
        .any(|field| usage.get(*field).and_then(Value::as_f64).map(|n| n > 0.0).unwrap_or(false))
}

/// `extractUsage(chunk)` asal.
pub fn extract_usage(chunk: &Value) -> Option<Value> {
    if !chunk.is_object() {
        return None;
    }
    let chunk_type = chunk.get("type").and_then(Value::as_str);

    if chunk_type == Some("message_start") {
        if let Some(u) = chunk.get("message").and_then(|m| m.get("usage")) {
            if u.is_object() {
                return normalize_usage(&json!({
                    "prompt_tokens": u.get("input_tokens").and_then(Value::as_f64).unwrap_or(0.0),
                    "completion_tokens": u.get("output_tokens").and_then(Value::as_f64).unwrap_or(0.0),
                    "cache_read_input_tokens": u.get("cache_read_input_tokens").cloned().unwrap_or(Value::Null),
                    "cache_creation_input_tokens": u.get("cache_creation_input_tokens").cloned().unwrap_or(Value::Null),
                    "cache_creation_1h_input_tokens": u.get("cache_creation").and_then(|c| c.get("ephemeral_1h_input_tokens")).cloned().unwrap_or(Value::Null),
                }));
            }
        }
    }
    if chunk_type == Some("message_delta") {
        if let Some(u) = chunk.get("usage") {
            if u.is_object() {
                return normalize_usage(&json!({
                    "prompt_tokens": u.get("input_tokens").and_then(Value::as_f64).unwrap_or(0.0),
                    "completion_tokens": u.get("output_tokens").and_then(Value::as_f64).unwrap_or(0.0),
                    "cache_read_input_tokens": u.get("cache_read_input_tokens").cloned().unwrap_or(Value::Null),
                    "cache_creation_input_tokens": u.get("cache_creation_input_tokens").cloned().unwrap_or(Value::Null),
                    "cache_creation_1h_input_tokens": u.get("cache_creation").and_then(|c| c.get("ephemeral_1h_input_tokens")).cloned().unwrap_or(Value::Null),
                }));
            }
        }
    }
    if (chunk_type == Some("response.completed") || chunk_type == Some("response.done"))
        && chunk
            .get("response")
            .and_then(|r| r.get("usage"))
            .map(Value::is_object)
            .unwrap_or(false)
    {
        let usage = chunk.get("response").and_then(|r| r.get("usage")).unwrap().clone();
        let cached_tokens = usage
            .get("input_tokens_details")
            .and_then(|d| d.get("cached_tokens"))
            .cloned();
        let mut payload = json!({
            "prompt_tokens": usage.get("input_tokens").and_then(Value::as_f64)
                .or_else(|| usage.get("prompt_tokens").and_then(Value::as_f64)).unwrap_or(0.0),
            "completion_tokens": usage.get("output_tokens").and_then(Value::as_f64)
                .or_else(|| usage.get("completion_tokens").and_then(Value::as_f64)).unwrap_or(0.0),
            "cached_tokens": cached_tokens.clone().unwrap_or(Value::Null),
            "reasoning_tokens": usage.get("output_tokens_details").and_then(|d| d.get("reasoning_tokens")).cloned().unwrap_or(Value::Null),
        });
        if let Some(cached) = cached_tokens.filter(|v| !v.is_null() && v.as_f64().map(|n| n != 0.0).unwrap_or(false)) {
            payload["prompt_tokens_details"] = json!({ "cached_tokens": cached });
        }
        return normalize_usage(&payload);
    }

    if let Some(u) = chunk.get("usage") {
        if u.is_object() && u.get("prompt_tokens").is_some_and(|v| !v.is_null()) {
            let cached = u
                .get("prompt_tokens_details")
                .and_then(|d| d.get("cached_tokens"))
                .filter(|v| v.as_f64().map(|n| n != 0.0).unwrap_or(false))
                .cloned()
                .or_else(|| u.get("prompt_cache_hit_tokens").filter(|v| !v.is_null()).cloned())
                .or_else(|| u.get("cached_tokens").filter(|v| !v.is_null()).cloned())
                .unwrap_or(Value::Null);
            let mut payload = json!({
                "prompt_tokens": u.get("prompt_tokens").cloned().unwrap_or(Value::Null),
                "completion_tokens": u.get("completion_tokens").and_then(Value::as_f64).unwrap_or(0.0),
                "cached_tokens": cached,
                "cache_creation_input_tokens": u.get("cache_creation_input_tokens").cloned().unwrap_or(Value::Null),
                "reasoning_tokens": u.get("completion_tokens_details").and_then(|d| d.get("reasoning_tokens")).cloned().unwrap_or(Value::Null),
            });
            if let Some(v) = u.get("prompt_tokens_details").filter(|v| v.is_object()) {
                payload["prompt_tokens_details"] = v.clone();
            }
            if let Some(v) = u.get("completion_tokens_details").filter(|v| v.is_object()) {
                payload["completion_tokens_details"] = v.clone();
            }
            return normalize_usage(&payload);
        }
        // Non-streaming Claude `type: "message"` or Responses JSON with `usage.input_tokens`.
        if u.is_object() && u.get("input_tokens").is_some_and(|v| !v.is_null()) {
            let input_details_cached = u
                .get("input_tokens_details")
                .and_then(|d| d.get("cached_tokens"))
                .filter(|v| !v.is_null());
            let explicit_cached = u.get("cached_tokens").filter(|v| !v.is_null());
            let cached_tokens = explicit_cached.or(input_details_cached).cloned().unwrap_or(Value::Null);
            let mut payload = json!({
                "prompt_tokens": u.get("input_tokens").cloned().unwrap_or(Value::Null),
                "completion_tokens": u.get("output_tokens").and_then(Value::as_f64).unwrap_or(0.0),
                "cached_tokens": cached_tokens.clone(),
                "cache_read_input_tokens": u.get("cache_read_input_tokens").cloned().unwrap_or(Value::Null),
                "cache_creation_input_tokens": u.get("cache_creation_input_tokens").cloned().unwrap_or(Value::Null),
                "cache_creation_1h_input_tokens": u.get("cache_creation").and_then(|c| c.get("ephemeral_1h_input_tokens")).cloned().unwrap_or(Value::Null),
                "reasoning_tokens": u.get("output_tokens_details").and_then(|d| d.get("reasoning_tokens")).cloned().unwrap_or(Value::Null),
            });
            if !cached_tokens.is_null() {
                payload["prompt_tokens_details"] = json!({ "cached_tokens": cached_tokens });
            }
            return normalize_usage(&payload);
        }
    }

    let usage_meta = chunk
        .get("usageMetadata")
        .filter(|v| v.is_object())
        .or_else(|| chunk.get("response").and_then(|r| r.get("usageMetadata")).filter(|v| v.is_object()));
    if let Some(meta) = usage_meta.cloned() {
        return normalize_usage(&json!({
            "prompt_tokens": meta.get("promptTokenCount").and_then(Value::as_f64).unwrap_or(0.0),
            "completion_tokens": meta.get("candidatesTokenCount").and_then(Value::as_f64).unwrap_or(0.0),
            "total_tokens": meta.get("totalTokenCount").cloned().unwrap_or(Value::Null),
            "cached_tokens": meta.get("cachedContentTokenCount").cloned().unwrap_or(Value::Null),
            "reasoning_tokens": meta.get("thoughtsTokenCount").cloned().unwrap_or(Value::Null),
        }));
    }

    if chunk.get("done").and_then(Value::as_bool) == Some(true)
        && chunk.get("prompt_eval_count").and_then(Value::as_f64).is_some()
    {
        let prompt = chunk.get("prompt_eval_count").and_then(Value::as_f64).unwrap_or(0.0);
        let completion = chunk.get("eval_count").and_then(Value::as_f64).unwrap_or(0.0);
        let cached = chunk.get("prompt_eval_cached_count").and_then(Value::as_f64).unwrap_or(0.0);
        return normalize_usage(&json!({
            "prompt_tokens": prompt,
            "completion_tokens": completion,
            "total_tokens": prompt + completion,
            "cached_tokens": cached,
        }));
    }

    None
}

/// `mergeUsage(prev, next)` asal.
pub fn merge_usage(prev: Option<&Value>, next: Option<&Value>) -> Option<Value> {
    match (prev, next) {
        (None, None) => None,
        (None, Some(n)) => Some(n.clone()),
        (Some(p), None) => Some(p.clone()),
        (Some(prev), Some(next)) => {
            let Some(mut merged) = prev.as_object().cloned() else {
                return Some(next.clone());
            };
            let next_has_cache = next
                .get("cache_read_input_tokens")
                .is_some_and(|v| !v.is_null())
                || next
                    .get("cache_creation_input_tokens")
                    .is_some_and(|v| !v.is_null());
            let prev_has_cache = prev
                .get("cache_read_input_tokens")
                .is_some_and(|v| !v.is_null())
                || prev
                    .get("cache_creation_input_tokens")
                    .is_some_and(|v| !v.is_null());
            let prefer_next_input = next_has_cache
                && !prev_has_cache
                && next.get("prompt_tokens").is_some_and(|v| !v.is_null());
            if let Some(next_obj) = next.as_object() {
                for (k, v) in next_obj.iter() {
                    if let Some(n) = v.as_f64() {
                        if n.is_finite() {
                            if k == "prompt_tokens" && prefer_next_input {
                                merged.insert(k.clone(), v.clone());
                            } else {
                                let current = merged
                                    .get(k)
                                    .and_then(Value::as_f64)
                                    .unwrap_or(0.0);
                                merged.insert(k.clone(), num_value(current.max(n)));
                            }
                        }
                    } else if v.is_object() || v.is_array() {
                        merged.insert(k.clone(), v.clone());
                    }
                }
            }
            Some(Value::Object(merged))
        }
    }
}

/// `estimateInputTokens(body)` asal.
pub fn estimate_input_tokens(body: Option<&Value>) -> i64 {
    let Some(body) = body.filter(|b| b.is_object()) else {
        return 0;
    };
    match serde_json::to_string(body) {
        Ok(body_str) => ((body_str.chars().count() as f64) / 4.0).ceil() as i64,
        Err(_) => 0,
    }
}

/// `estimateOutputTokens(contentLength)` asal.
pub fn estimate_output_tokens(content_length: i64) -> i64 {
    if content_length <= 0 {
        return 0;
    }
    ((content_length as f64) / 4.0).floor().max(1.0) as i64
}

/// `formatUsage(inputTokens, outputTokens, targetFormat)` asal.
pub fn format_usage(input_tokens: i64, output_tokens: i64, target_format: &str) -> Value {
    if target_format == FORMATS::CLAUDE {
        return add_buffer_to_usage(&json!({
            "input_tokens": input_tokens,
            "output_tokens": output_tokens,
            "estimated": true,
        }));
    }
    add_buffer_to_usage(&json!({
        "prompt_tokens": input_tokens,
        "completion_tokens": output_tokens,
        "total_tokens": input_tokens + output_tokens,
        "estimated": true,
    }))
}

/// `estimateUsage(body, contentLength, targetFormat)` asal.
pub fn estimate_usage(body: Option<&Value>, content_length: i64, target_format: &str) -> Value {
    format_usage(
        estimate_input_tokens(body),
        estimate_output_tokens(content_length),
        target_format,
    )
}

/// `logUsage(provider, usage, model, connectionId, apiKey)` asal —
/// mengembalikan line bila `DEBUG_USAGE` (`LOG_USAGE_VERBOSE=1`), selain
/// itu `None` (asal: no-op + return awal).
pub fn log_usage(
    provider: Option<&str>,
    usage: Option<&Value>,
    _model: Option<&str>,
    connection_id: Option<&str>,
    _api_key: Option<&str>,
) -> Option<String> {
    let usage = usage?;
    if !usage.is_object() {
        return None;
    }
    if !debug_usage() {
        return None;
    }
    let p = provider.map(|s| s.to_uppercase()).unwrap_or_else(|| "UNKNOWN".to_string());
    let in_tokens = num_field(usage, "prompt_tokens")
        .or_else(|| num_field(usage, "input_tokens"))
        .unwrap_or(0.0);
    let out_tokens = num_field(usage, "completion_tokens")
        .or_else(|| num_field(usage, "output_tokens"))
        .unwrap_or(0.0);
    let account_prefix = connection_id
        .map(|id| format!("{}...", id.chars().take(8).collect::<String>()))
        .unwrap_or_else(|| "unknown".to_string());
    let mut msg = format!(
        "[{}] 📊 {}[USAGE] {} | in={} | out={} | account={}{}",
        get_time_string(),
        COLORS::green,
        p,
        format_token_number(in_tokens),
        format_token_number(out_tokens),
        account_prefix,
        COLORS::reset,
    );
    if usage.get("estimated").and_then(Value::as_bool).unwrap_or(false) {
        msg.push_str(&format!(" {}(estimated){}", COLORS::yellow, COLORS::reset));
    }
    let cache_read = num_field(usage, "cache_read_input_tokens")
        .or_else(|| num_field(usage, "cached_tokens"))
        .or_else(|| {
            usage
                .get("prompt_tokens_details")
                .and_then(|d| d.get("cached_tokens"))
                .and_then(Value::as_f64)
        });
    if let Some(v) = cache_read.filter(|n| *n != 0.0) {
        msg.push_str(&format!(" | cache_read={}", format_token_number(v)));
    }
    if let Some(v) = num_field(usage, "cache_creation_input_tokens").filter(|n| *n != 0.0) {
        msg.push_str(&format!(" | cache_create={}", format_token_number(v)));
    }
    if let Some(v) = num_field(usage, "reasoning_tokens").filter(|n| *n != 0.0) {
        msg.push_str(&format!(" | reasoning={}", format_token_number(v)));
    }
    Some(msg)
}

fn format_token_number(n: f64) -> String {
    if n.fract() == 0.0 && n.is_finite() {
        format!("{}", n as i64)
    } else {
        format!("{}", n)
    }
}

pub fn module_name() -> &'static str {
    "open-sse/utils/usageTracking.js"
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn canonicalize_folds_claude_cache_and_is_idempotent() {
        let claude = json!({
            "prompt_tokens": 100,
            "completion_tokens": 10,
            "cache_read_input_tokens": 20,
            "cache_creation_input_tokens": 5,
        });
        let out = canonicalize_usage(&claude).unwrap();
        assert_eq!(out["prompt_tokens"], 125);
        assert_eq!(out["total_tokens"], 135);
        assert_eq!(out["cached_tokens"], 20);
        let again = canonicalize_usage(&out).unwrap();
        assert_eq!(again["prompt_tokens"], 125);
    }

    #[test]
    fn extract_and_merge_usage_keep_cache() {
        let start = json!({"type": "message_start", "message": {"usage": {"input_tokens": 100, "output_tokens": 1, "cache_read_input_tokens": 7}}});
        let delta = json!({"type": "message_delta", "usage": {"output_tokens": 42}});
        let a = extract_usage(&start).unwrap();
        let b = extract_usage(&delta).unwrap();
        let merged = merge_usage(Some(&a), Some(&b)).unwrap();
        assert_eq!(merged["prompt_tokens"], 100);
        assert_eq!(merged["completion_tokens"], 42);
        assert_eq!(merged["cache_read_input_tokens"], 7);
        assert!(has_valid_usage(Some(&merged)));
    }

    #[test]
    fn estimate_adds_buffer() {
        let est = estimate_usage(Some(&json!({"messages": []})), 40, FORMATS::OPENAI);
        assert_eq!(est["completion_tokens"], 10);
        assert!(est["prompt_tokens"].as_f64().unwrap() >= 2000.0);
    }

    #[test]
    fn extract_non_stream_claude_and_responses_and_openai_cached() {
        let openai = json!({"usage": {"prompt_tokens": 1000, "completion_tokens": 50, "prompt_tokens_details": {"cached_tokens": 800}}});
        let ou = canonicalize_usage(&extract_usage(&openai).unwrap()).unwrap();
        assert_eq!(ou["cached_tokens"], 800);
        assert_eq!(ou["prompt_tokens"], 1000);

        let claude_msg = json!({"type": "message", "usage": {"input_tokens": 100, "output_tokens": 20, "cache_read_input_tokens": 500, "cache_creation_input_tokens": 50}});
        let cu = canonicalize_usage(&extract_usage(&claude_msg).unwrap()).unwrap();
        assert_eq!(cu["cached_tokens"], 500);
        assert_eq!(cu["cache_creation_input_tokens"], 50);
        assert_eq!(cu["prompt_tokens"], 650);

        let resp_json = json!({"id": "resp_1", "usage": {"input_tokens": 900, "output_tokens": 30, "input_tokens_details": {"cached_tokens": 600}}});
        let ru = canonicalize_usage(&extract_usage(&resp_json).unwrap()).unwrap();
        assert_eq!(ru["cached_tokens"], 600);
        assert_eq!(ru["prompt_tokens"], 900);
    }
}
