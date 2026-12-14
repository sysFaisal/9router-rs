//! Port dari 9router `open-sse/utils/streamHelpers.js` (192 baris).
//!
//! Nama fungsi mengikuti mapping JS: `parseSSELine -> parse_sse_line`,
//! `hasValuableContent -> has_valuable_content`,
//! `ensureStreamToolCallIds -> ensure_stream_tool_call_ids`,
//! `fixInvalidId -> fix_invalid_id`, `formatSSE -> format_sse`,
//! `buildStreamErrorBytes -> build_stream_error_bytes`.
//!
//! Perbedaan yang dipaksa bahasa:
//! - `utils/error.js` (`buildErrorBody`) masih stub Fase 0; body error
//!   dibangun lokal mengikuti `buildErrorBody` + `config/errorConfig.js`
//!   asal. ponytail: ganti dengan import saat file itu terport.
//! - `utils/sseConstants.js` masih stub; konstanta `SSE_DONE` lokal persis
//!   asal (pola sama seperti `codebuddyStream.rs` terport).
//! - `parse_sse_line` mengembalikan `None` untuk null; nilai JSON murni
//!   non-object (string/number/array) tetap diteruskan seperti `JSON.parse`.
//!   Kasus `{done:true}` dibedakan lewat helper [`is_done_chunk`].
//! - `format_sse` menerima `Option<&Value>` (`null`/`undefined` asal).
//! - `ensure_stream_tool_call_ids`: `seen_ids` adalah `Map` JS dengan key
//!   `tc.index` apa adanya; di Rust key-nya berupa `serde_json::Number`
//!   (index non-numerik tetap bisa disimpan, sama seperti Map JS).
//!   Index yang hilang tetap tidak disimpan (asal men-skip `set`).

#![allow(dead_code)]

use std::collections::HashMap;
use std::time::{SystemTime, UNIX_EPOCH};

use serde_json::{json, Map, Value};

use crate::open_sse_translator::concerns_tool_call::fallback_tool_call_id;
use crate::open_sse_translator::formats::FORMATS;

/// `SSE_DONE` (utils/sseConstants.js asal).
pub const SSE_DONE: &str = "data: [DONE]\n\n";

fn now_ms() -> u128 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0)
}

/// Truthiness JS untuk nilai JSON (`undefined` = tidak ada key).
fn js_truthy(value: Option<&Value>) -> bool {
    match value {
        None | Some(Value::Null) | Some(Value::Bool(false)) => false,
        Some(Value::Number(n)) => n.as_f64().map(|f| f != 0.0).unwrap_or(false),
        Some(Value::String(s)) => !s.is_empty(),
        _ => true,
    }
}

/// `data.done && ...` asal pada nilai hasil parse.
pub fn is_done_chunk(value: &Value) -> bool {
    js_truthy(value.get("done"))
}

/// `parseSSELine(line, format = null)` — port 1:1.
pub fn parse_sse_line(line: &str, format: Option<&str>) -> Option<Value> {
    if line.is_empty() {
        return None;
    }

    // NDJSON format (Ollama): raw JSON lines without "data:" prefix
    if format == Some(FORMATS::OLLAMA) {
        let trimmed = line.trim();
        if trimmed.starts_with('{') {
            return serde_json::from_str(trimmed).ok();
        }
        return None;
    }

    // Standard SSE format: "data: {...}"
    if !line.starts_with('d') {
        return None; // 'd' = 100
    }

    let data = line[5.min(line.len())..].trim();
    if data == "[DONE]" {
        return Some(json!({ "done": true }));
    }

    match serde_json::from_str::<Value>(data) {
        Ok(parsed) => Some(parsed),
        Err(_) => {
            if !data.is_empty() && data.chars().count() < 1000 {
                let preview: String = data.chars().take(100).collect();
                tracing::warn!(
                    "[WARN] Failed to parse SSE line ({} chars): {}...",
                    data.chars().count(),
                    preview
                );
            }
            None
        }
    }
}

/// `hasValuableContent(chunk, format)` — port 1:1.
pub fn has_valuable_content(chunk: &Value, format: &str) -> bool {
    // OpenAI format
    if format == FORMATS::OPENAI {
        if let Some(delta) = chunk
            .get("choices")
            .and_then(|c| c.as_array())
            .and_then(|arr| arr.first())
            .and_then(|choice| choice.get("delta"))
            .cloned()
        {
            let finish_reason = chunk
                .get("choices")
                .and_then(|c| c.as_array())
                .and_then(|arr| arr.first())
                .and_then(|choice| choice.get("finish_reason"));
            let non_empty_string = |v: Option<&Value>| {
                v.and_then(|x| x.as_str()).map(|s| !s.is_empty()).unwrap_or(false)
            };
            return non_empty_string(delta.get("content"))
                || non_empty_string(delta.get("reasoning_content"))
                || delta
                    .get("tool_calls")
                    .and_then(|t| t.as_array())
                    .map(|a| !a.is_empty())
                    .unwrap_or(false)
                || js_truthy(finish_reason)
                || js_truthy(delta.get("role"));
        }
        return true;
    }

    // Claude format
    if format == FORMATS::CLAUDE {
        let is_content_block_delta =
            chunk.get("type").and_then(|t| t.as_str()) == Some("content_block_delta");
        let delta = chunk.get("delta");
        let non_empty = |key: &str| {
            delta
                .and_then(|d| d.get(key))
                .and_then(|v| v.as_str())
                .map(|s| !s.is_empty())
                .unwrap_or(false)
        };
        let has_text = non_empty("text");
        let has_thinking = non_empty("thinking");
        let has_input_json = non_empty("partial_json");

        if is_content_block_delta && !has_text && !has_thinking && !has_input_json {
            return false;
        }
        return true;
    }

    true // Other formats: keep all chunks
}

/// `ensureStreamToolCallIds(chunk, seenIds)` — port 1:1. Mengembalikan
/// true bila chunk diubah. `seen_ids` berkunci `tc.index` apa adanya
/// (Number JSON; index hilang tidak pernah disimpan).
pub fn ensure_stream_tool_call_ids(
    chunk: &mut Value,
    seen_ids: &mut HashMap<serde_json::Number, String>,
) -> bool {
    let choices = match chunk.get_mut("choices").and_then(|c| c.as_array_mut()) {
        Some(choices) if !choices.is_empty() => choices,
        _ => return false,
    };
    let mut changed = false;

    for choice in choices.iter_mut() {
        let Some(calls) = choice
            .get_mut("delta")
            .and_then(|d| d.get_mut("tool_calls"))
            .and_then(|t| t.as_array_mut())
        else {
            continue;
        };

        for tc in calls.iter_mut() {
            if !tc.is_object() {
                continue;
            }

            let id_value = tc.get("id").cloned();
            let index_value = tc.get("index").cloned();
            let index_number = index_value
                .as_ref()
                .and_then(|v| v.as_number().cloned());

            if let Some(id) = id_value.as_ref().and_then(|v| v.as_str()) {
                if !id.is_empty() {
                    // typeof tc.id === "string" && tc.id.length > 0
                    if let Some(idx) = index_number {
                        seen_ids.insert(idx, id.to_string());
                    }
                    continue;
                }
            }

            // No id on this fragment. Reuse the one already seen for this
            // index, or mint one when the index is new to the client.
            let known = index_number.as_ref().and_then(|idx| seen_ids.get(idx));
            let id = match known {
                Some(existing) => existing.clone(),
                None => fallback_tool_call_id(index_number.clone().and_then(|n| n.as_i64())),
            };
            if let Some(obj) = tc.as_object_mut() {
                obj.insert("id".to_string(), Value::String(id.clone()));
            }
            if let Some(idx) = index_number {
                seen_ids.insert(idx, id);
            }
            changed = true;
        }
    }

    changed
}

/// `fixInvalidId(parsed)` — port 1:1. `Date.now().toString(36)` asal
/// menjadi base-36 dari milidetik epoch.
pub fn fix_invalid_id(parsed: &mut Value) -> bool {
    let needs_fix = match parsed.get("id") {
        Some(v) => {
            if let Some(s) = v.as_str() {
                s == "chat" || s == "completion" || s.chars().count() < 8
            } else {
                // `parsed.id.length` pada nilai non-string: JS melempar
                // untuk number/object; asal tidak menangkapnya. Di Rust
                // nilai non-string dianggap tidak valid dan diperbaiki.
                true
            }
        }
        None => false,
    };
    if !needs_fix {
        return false;
    }
    let fallback_id = parsed
        .get("extend_fields")
        .and_then(|ef| ef.get("requestId"))
        .filter(|v| js_truthy(Some(v)))
        .cloned()
        .or_else(|| {
            parsed
                .get("extend_fields")
                .and_then(|ef| ef.get("traceId"))
                .filter(|v| js_truthy(Some(v)))
                .cloned()
        })
        .unwrap_or_else(|| Value::String(to_base36(now_ms())));
    let fallback_str = match &fallback_id {
        Value::String(s) => s.clone(),
        other => other.to_string(),
    };
    if let Some(obj) = parsed.as_object_mut() {
        obj.insert(
            "id".to_string(),
            Value::String(format!("chatcmpl-{fallback_str}")),
        );
    }
    true
}

/// `Number.toString(36)` JS untuk milidetik epoch.
fn to_base36(mut n: u128) -> String {
    if n == 0 {
        return "0".to_string();
    }
    let digits = b"0123456789abcdefghijklmnopqrstuvwxyz";
    let mut out = Vec::new();
    while n > 0 {
        out.push(digits[(n % 36) as usize] as char);
        n /= 36;
    }
    out.iter().rev().collect()
}

fn clean_usage_payload(payload: Value) -> Value {
    if !js_truthy(Some(&payload)) || !payload.is_object() {
        return payload;
    }

    let mut cleaned = payload;

    let usage_is_null = cleaned.get("usage").map(|u| u.is_null()).unwrap_or(false);
    if usage_is_null {
        if let Some(obj) = cleaned.as_object_mut() {
            obj.remove("usage");
        }
    } else if let Some(usage) = cleaned.get("usage").cloned() {
        if usage.is_object()
            && usage.get("perf_metrics").map(|p| p.is_null()).unwrap_or(false)
        {
            if let (Some(obj), Some(usage_obj)) =
                (cleaned.as_object_mut(), usage.as_object().cloned())
            {
                let mut without_perf = usage_obj;
                without_perf.remove("perf_metrics");
                obj.insert("usage".to_string(), Value::Object(without_perf));
            }
        }
    }

    let response_is_object = cleaned
        .get("response")
        .map(|r| r.is_object())
        .unwrap_or(false);
    if response_is_object {
        let response = cleaned.get("response").cloned().unwrap();
        let cleaned_response = clean_usage_payload(response.clone());
        if cleaned_response != response {
            if let Some(obj) = cleaned.as_object_mut() {
                obj.insert("response".to_string(), cleaned_response);
            }
        }
    }

    cleaned
}

/// `formatSSE(data, sourceFormat)` — port 1:1.
pub fn format_sse(data: Option<&Value>, source_format: &str) -> String {
    let Some(data) = data else {
        return "data: null\n\n".to_string();
    };
    if js_truthy(data.get("done")) {
        return "data: [DONE]\n\n".to_string();
    }

    // OpenAI Responses API format
    if js_truthy(data.get("event")) && js_truthy(data.get("data")) {
        let event = data
            .get("event")
            .and_then(|v| v.as_str())
            .unwrap_or_default()
            .to_string();
        let cleaned_event_data = clean_usage_payload(data.get("data").cloned().unwrap());
        return format!(
            "event: {event}\ndata: {}\n\n",
            serde_json::to_string(&cleaned_event_data).unwrap_or_default()
        );
    }

    let data = clean_usage_payload(data.clone());

    // Claude format
    if source_format == FORMATS::CLAUDE && js_truthy(data.get("type")) {
        let event_type = data
            .get("type")
            .and_then(|v| v.as_str())
            .unwrap_or_default()
            .to_string();
        return format!(
            "event: {event_type}\ndata: {}\n\n",
            serde_json::to_string(&data).unwrap_or_default()
        );
    }

    format!(
        "data: {}\n\n",
        serde_json::to_string(&data).unwrap_or_default()
    )
}

/// `buildErrorBody(statusCode, message)` (utils/error.js) — dibangun lokal
/// karena file asal masih stub; mengikuti `config/errorConfig.js` persis.
fn build_error_body(status_code: u16, message: &str) -> Value {
    let (error_type, code) = match status_code {
        400 => ("invalid_request_error", "bad_request"),
        401 => ("authentication_error", "invalid_api_key"),
        402 => ("billing_error", "payment_required"),
        403 => ("permission_error", "insufficient_quota"),
        404 => ("invalid_request_error", "model_not_found"),
        406 => ("invalid_request_error", "model_not_supported"),
        429 => ("rate_limit_error", "rate_limit_exceeded"),
        500 => ("server_error", "internal_server_error"),
        502 => ("server_error", "bad_gateway"),
        503 => ("server_error", "service_unavailable"),
        504 => ("server_error", "gateway_timeout"),
        s if s >= 500 => ("server_error", "internal_server_error"),
        _ => ("invalid_request_error", ""),
    };
    let default_message = match status_code {
        400 => "Bad request",
        401 => "Invalid API key provided",
        402 => "Payment required",
        403 => "You exceeded your current quota",
        404 => "Model not found",
        406 => "Model not supported",
        429 => "Rate limit exceeded",
        500 => "Internal server error",
        502 => "Bad gateway - upstream provider error",
        503 => "Service temporarily unavailable",
        504 => "Gateway timeout",
        _ => "An error occurred",
    };
    let mut error = Map::new();
    error.insert(
        "message".to_string(),
        Value::String(if message.is_empty() {
            default_message.to_string()
        } else {
            message.to_string()
        }),
    );
    error.insert("type".to_string(), Value::String(error_type.to_string()));
    error.insert("code".to_string(), Value::String(code.to_string()));
    json!({ "error": Value::Object(error) })
}

/// `buildStreamErrorBytes(statusCode, message, clientFormat)` — port 1:1:
/// encoded bytes of the terminal SSE frame(s).
pub fn build_stream_error_bytes(
    status_code: u16,
    message: &str,
    client_format: &str,
) -> Vec<u8> {
    let error_body = build_error_body(status_code, message);
    let error = error_body.get("error").cloned().unwrap_or(Value::Null);

    let sse = if client_format == FORMATS::CLAUDE {
        let frame = json!({ "type": "error", "error": error });
        format_sse(Some(&frame), FORMATS::CLAUDE)
    } else {
        let frame = json!({ "error": error });
        format_sse(Some(&frame), client_format) + SSE_DONE
    };

    sse.into_bytes()
}

pub fn module_name() -> &'static str {
    "open-sse/utils/streamHelpers.js"
}
