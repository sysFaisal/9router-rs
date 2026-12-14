//! Port dari `open-sse/handlers/chatCore/requestDetail.js` 1:1.

#![allow(dead_code)]

use serde_json::{json, Map, Value};

use crate::db::driver::DbPool;
use crate::db::repos::usageRepo;
use crate::open_sse_utils_usage_tracking::canonicalize_usage;

/// `OPTIONAL_PARAMS` asal (urutan persis).
pub const OPTIONAL_PARAMS: &[&str] = &[
    "temperature", "top_p", "top_k",
    "max_tokens", "max_completion_tokens",
    "thinking", "reasoning", "enable_thinking",
    "presence_penalty", "frequency_penalty",
    "seed", "stop", "tools", "tool_choice",
    "response_format", "prediction", "store", "metadata",
    "n", "logprobs", "top_logprobs", "logit_bias",
    "user", "parallel_tool_calls",
];

pub fn module_name() -> &'static str {
    "open-sse/handlers/chatCore/requestDetail.js"
}

/// `extractRequestConfig(body, stream)` asal.
pub fn extract_request_config(body: &Value, stream: &Value) -> Value {
    let mut config = Map::new();
    config.insert("messages".to_string(), body.get("messages").cloned().unwrap_or(Value::Array(vec![])));
    config.insert("model".to_string(), body.get("model").cloned().unwrap_or(Value::Null));
    config.insert("stream".to_string(), stream.clone());
    for param in OPTIONAL_PARAMS {
        if let Some(v) = body.get(*param) {
            if !v.is_null() || body.as_object().map(|o| o.contains_key(*param)).unwrap_or(false) {
                config.insert(param.to_string(), v.clone());
            }
        }
    }
    Value::Object(config)
}

fn num(v: Option<&Value>) -> Value {
    v.cloned().unwrap_or(Value::Null)
}

/// `extractUsageFromResponse(responseBody)` asal.
pub fn extract_usage_from_response(response_body:Option<&Value>) -> Option<Value> {
    let response_body = response_body?;
    if !response_body.is_object() { return None; }
    let usage = response_body.get("usage");
    if let Some(input_tokens) = usage.and_then(|u| u.get("input_tokens")) {
        if !input_tokens.is_null() {
            let u = usage.unwrap();
            let get = |k: &str| u.get(k).cloned();
            let cached = get("cached_tokens").filter(|v| !v.is_null()).or_else(|| u.get("input_tokens_details").and_then(|d| d.get("cached_tokens")).cloned());
            let mut m = Map::new();
            m.insert("prompt_tokens".to_string(), num(u.get("input_tokens")));
            m.insert("completion_tokens".to_string(), num(u.get("output_tokens")));
            m.insert("cached_tokens".to_string(), cached.unwrap_or(Value::Null));
            m.insert("cache_read_input_tokens".to_string(), num(get("cache_read_input_tokens").as_ref().or(u.get("cache_read_input_tokens"))));
            m.insert("cache_creation_input_tokens".to_string(), num(u.get("cache_creation_input_tokens")));
            m.insert("cache_creation_1h_input_tokens".to_string(), num(u.get("cache_creation").and_then(|c| c.get("ephemeral_1h_input_tokens"))));
            return Some(Value::Object(m));
        }
    }
    // JS memakai `!== undefined` pada prompt_tokens; di Rust field ada & bukan Null dianggap hadir (Null = JS null -> ?? 0 jalur ini). Pertahankan cek keberadaan key seperti asal untuk cabang pertama; cabang ini pakai cek non-null agar objek usage kosong tidak salah cabang.
    let has_prompt = usage.and_then(|u| u.get("prompt_tokens")).map(|v| !v.is_null()).unwrap_or(false);
    if has_prompt {
        let u = usage.unwrap();
        let cached = u.get("cached_tokens").cloned().filter(|v| !v.is_null()).or_else(|| u.get("prompt_tokens_details").and_then(|d| d.get("cached_tokens")).cloned());
        let mut m = Map::new();
        m.insert("prompt_tokens".to_string(), num(u.get("prompt_tokens")));
        m.insert("completion_tokens".to_string(), num(u.get("completion_tokens")));
        m.insert("cached_tokens".to_string(), cached.unwrap_or(Value::Null));
        m.insert("reasoning_tokens".to_string(), num(u.get("completion_tokens_details").and_then(|d| d.get("reasoning_tokens"))));
        return Some(Value::Object(m));
    }
    let usage_metadata = response_body.get("usageMetadata").or_else(|| response_body.get("response").and_then(|r| r.get("usageMetadata")));
    if let Some(um) = usage_metadata {
        let mut m = Map::new();
        m.insert("prompt_tokens".to_string(), num(um.get("promptTokenCount")));
        m.insert("completion_tokens".to_string(), num(um.get("candidatesTokenCount")));
        m.insert("cached_tokens".to_string(), num(um.get("cachedContentTokenCount")));
        m.insert("reasoning_tokens".to_string(), num(um.get("thoughtsTokenCount")));
        return Some(Value::Object(m));
    }
    if response_body.get("done").and_then(Value::as_bool) == Some(true)
        && (response_body.get("prompt_eval_count").is_some() || response_body.get("eval_count").is_some()) {
        let prompt = response_body.get("prompt_eval_count").and_then(Value::as_i64).unwrap_or(0);
        let completion = response_body.get("eval_count").and_then(Value::as_i64).unwrap_or(0);
        let cached = response_body.get("prompt_eval_cached_count").and_then(Value::as_i64).unwrap_or(0);
        return Some(json!({
            "prompt_tokens": prompt,
            "completion_tokens": completion,
            "total_tokens": prompt + completion,
            "cached_tokens": cached,
        }));
    }
    None
}

/// `buildRequestDetail(base, overrides)` asal.
pub fn build_request_detail(base: &Value, overrides: Option<&Value>) -> Value {
    let mut m = Map::new();
    m.insert("provider".to_string(), base.get("provider").filter(|v| !v.is_null()).cloned().unwrap_or_else(|| Value::String("unknown".to_string())));
    m.insert("model".to_string(), base.get("model").filter(|v| !v.is_null()).cloned().unwrap_or_else(|| Value::String("unknown".to_string())));
    m.insert("connectionId".to_string(), base.get("connectionId").cloned().unwrap_or(Value::Null));
    m.insert("timestamp".to_string(), Value::String(chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Millis, true)));
    m.insert("latency".to_string(), base.get("latency").cloned().unwrap_or_else(|| json!({"ttft":0,"total":0})));
    m.insert("tokens".to_string(), base.get("tokens").cloned().unwrap_or_else(|| json!({"prompt_tokens":0,"completion_tokens":0})));
    m.insert("request".to_string(), base.get("request").cloned().unwrap_or(Value::Null));
    m.insert("providerRequest".to_string(), base.get("providerRequest").cloned().unwrap_or(Value::Null));
    m.insert("providerResponse".to_string(), base.get("providerResponse").cloned().unwrap_or(Value::Null));
    m.insert("response".to_string(), base.get("response").cloned().unwrap_or_else(|| json!({})));
    m.insert("pxpipe".to_string(), base.get("pxpipe").cloned().unwrap_or(Value::Null));
    m.insert("status".to_string(), base.get("status").filter(|v| !v.is_null()).cloned().unwrap_or_else(|| Value::String("success".to_string())));
    if let Some(over) = overrides {
        if let Some(obj) = over.as_object() {
            for (k, v) in obj { m.insert(k.clone(), v.clone()); }
        }
    }
    Value::Object(m)
}

fn tok_or(u: &Value, keys: &[&str]) -> i64 {
    for k in keys {
        if let Some(v) = u.get(*k) {
            if let Some(i) = v.as_i64() { return i; }
            if let Some(f) = v.as_f64() { return f as i64; }
        }
    }
    0
}

/// `formatDoneLine({ usage, latency })` asal.
pub fn format_done_line(usage: Option<&Value>, latency: Option<&Value>) -> String {
    let canonical = usage.and_then(|u| canonicalize_usage(u));
    let u = canonical.as_ref().or(usage);
    let empty = json!({});
    let u = u.unwrap_or(&empty);
    let in_tok = {
        let v = u.get("prompt_tokens").filter(|x| !x.is_null()).or_else(|| u.get("input_tokens"));
        v.and_then(Value::as_i64).unwrap_or(0)
    };
    let out_tok = {
        let v = u.get("completion_tokens").filter(|x| !x.is_null()).or_else(|| u.get("output_tokens"));
        v.and_then(Value::as_i64).unwrap_or(0)
    };
    let cache_read = u.get("cached_tokens").and_then(Value::as_i64)
        .or_else(|| u.get("cache_read_input_tokens").and_then(Value::as_i64))
        .or_else(|| u.get("prompt_tokens_details").and_then(|d| d.get("cached_tokens")).and_then(Value::as_i64))
        .unwrap_or(0);
    let cache_create = u.get("cache_creation_input_tokens").and_then(Value::as_i64).unwrap_or(0);
    let mut in_str = format!("IN {in_tok}");
    if cache_read != 0 || cache_create != 0 {
        let mut parts: Vec<String> = Vec::new();
        if cache_read != 0 { parts.push(format!("↻{cache_read}")); }
        if cache_create != 0 { parts.push(format!("+{cache_create}")); }
        in_str += &format!(" (CACHE {})", parts.join(" "));
    }
    let ttft = latency.and_then(|l| l.get("ttft")).and_then(Value::as_i64).unwrap_or(0);
    let ttft_str = if ttft != 0 { format!(" · TTFT {ttft}ms") } else { String::new() };
    let total = latency.and_then(|l| l.get("total")).and_then(Value::as_i64).unwrap_or(0);
    format!("DONE {total}ms{ttft_str} · {in_str} · OUT {out_tok}")
}

/// `saveUsageStats({...})` asal — async (DB pool). JS fire-and-forget.
pub async fn save_usage_stats(
    db: &DbPool,
    provider: Option<&str>,
    model: Option<&str>,
    tokens: Option<&Value>,
    connection_id: Option<&str>,
    api_key: Option<&str>,
    endpoint: Option<&str>,
    label: &str,
    silent: bool,
) {
    let Some(tokens) = tokens else { return };
    if !tokens.is_object() { return; }
    let in_tokens = tok_or(tokens, &["input_tokens", "prompt_tokens"]);
    let out_tokens = tok_or(tokens, &["output_tokens", "completion_tokens"]);
    if in_tokens == 0 && out_tokens == 0 { return; }
    if !silent {
        let time = chrono::Local::now().format("%H:%M:%S").to_string();
        let suffix = connection_id.map(|c| format!(" | account={}...", &c[..c.len().min(8)])).unwrap_or_default();
        println!("\x1b[32m[{time}] 📊 [{label}] {} | in={in_tokens} | out={out_tokens}{suffix}\x1b[0m", provider.unwrap_or("unknown").to_uppercase());
    }
    let normalized = canonicalize_usage(tokens).unwrap_or_else(|| json!({
        "prompt_tokens": tokens.get("prompt_tokens").and_then(Value::as_i64).or_else(|| tokens.get("input_tokens").and_then(Value::as_i64)).unwrap_or(0),
        "completion_tokens": tokens.get("completion_tokens").and_then(Value::as_i64).or_else(|| tokens.get("output_tokens").and_then(Value::as_i64)).unwrap_or(0),
    }));
    let entry = json!({
        "provider": provider.unwrap_or("unknown"),
        "model": model.unwrap_or("unknown"),
        "tokens": normalized,
        "timestamp": chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Millis, true),
        "connectionId": connection_id,
        "apiKey": api_key,
        "endpoint": endpoint,
    });
    let _ = usageRepo::save_request_usage(db, &entry, &json!({})).await;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn optional_params_exact() {
        assert_eq!(OPTIONAL_PARAMS.len(), 24);
        assert_eq!(OPTIONAL_PARAMS[0], "temperature");
        assert_eq!(OPTIONAL_PARAMS[23], "parallel_tool_calls");
    }

    #[test]
    fn usage_gemini_and_ollama() {
        let g = extract_usage_from_response(Some(&json!({"usageMetadata":{"promptTokenCount":3,"candidatesTokenCount":4,"cachedContentTokenCount":1,"thoughtsTokenCount":2}}))).unwrap();
        assert_eq!(g["prompt_tokens"], 3);
        let o = extract_usage_from_response(Some(&json!({"done":true,"prompt_eval_count":5,"eval_count":6,"prompt_eval_cached_count":2}))).unwrap();
        assert_eq!(o["total_tokens"], 11);
        assert_eq!(o["cached_tokens"], 2);
    }

    #[test]
    fn done_line_format() {
        let line = format_done_line(Some(&json!({"prompt_tokens":10,"completion_tokens":5})), Some(&json!({"total":100,"ttft":20})));
        assert!(line.contains("DONE 100ms"));
        assert!(line.contains("TTFT 20ms"));
        assert!(line.contains("IN 10"));
        assert!(line.contains("OUT 5"));
    }
}
