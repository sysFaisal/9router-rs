//! Port dari 9router `open-sse/translator/formats/responsesApi.js`.
//! OpenAI Responses API helpers. Pure local — tidak bergantung concerns/config eksternal
//! selain konstanta schema.

use std::sync::atomic::{AtomicU64, Ordering};

use serde_json::{json, Value};

use super::super::schema::{OPENAI_BLOCK, RESPONSES_ITEM, ROLE};

/// Blok placeholder untuk input kosong (sama seperti asal: text "...").
fn ellipsis_message() -> Value {
    json!([{
        "type": RESPONSES_ITEM::MESSAGE,
        "role": ROLE::USER,
        "content": [{ "type": RESPONSES_ITEM::INPUT_TEXT, "text": "..." }]
    }])
}

/// `normalizeResponsesInput(input)` — Normalize Responses API input to array format.
/// Accepts string or array, returns array of message items; null bila invalid.
pub fn normalize_responses_input(input: &Value) -> Option<Vec<Value>> {
    if let Some(s) = input.as_str() {
        let text = if s.trim().is_empty() { "..." } else { s };
        return Some(vec![json!({
            "type": RESPONSES_ITEM::MESSAGE,
            "role": ROLE::USER,
            "content": [{ "type": RESPONSES_ITEM::INPUT_TEXT, "text": text }]
        })]);
    }
    if let Some(arr) = input.as_array() {
        // Empty input[] would produce messages:[] which all providers reject (#389)
        if arr.is_empty() {
            return Some(ellipsis_message().as_array().cloned().unwrap_or_default());
        }
        return Some(arr.clone());
    }
    None
}

/// `MAX_RESPONSES_CALL_ID_LEN` (responsesApi.js asal).
pub const MAX_RESPONSES_CALL_ID_LEN: usize = 64;

// Fallback ids share one Date.now() when a batch of items is sanitized in a tight
// loop — a per-process sequence keeps same-millisecond ids unique so
// function_call ↔ function_call_output correlation never collides.
static RESPONSES_CALL_ID_SEQ: AtomicU64 = AtomicU64::new(0);

fn now_ms() -> u128 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0)
}

/// `clampResponsesCallId(id)` (responsesApi.js asal).
pub fn clamp_responses_call_id(id: Option<&str>) -> String {
    match id {
        Some(s) if !s.is_empty() => {
            if s.chars().count() > MAX_RESPONSES_CALL_ID_LEN {
                s.chars().take(MAX_RESPONSES_CALL_ID_LEN).collect()
            } else {
                s.to_string()
            }
        }
        _ => format!("call_{}_{}", now_ms(), RESPONSES_CALL_ID_SEQ.fetch_add(1, Ordering::Relaxed) + 1),
    }
}

/// `coerceResponsesArguments(value)` (responsesApi.js asal) — Single-stringify:
/// objects → JSON once; valid JSON strings pass through untouched; anything else
/// (partial fragments, empty) falls back to "{}".
pub fn coerce_responses_arguments(value: Option<&Value>) -> String {
    match value {
        None | Some(Value::Null) => return "{}".to_string(),
        Some(Value::String(s)) => {
            if s.is_empty() {
                return "{}".to_string();
            }
            match serde_json::from_str::<Value>(s) {
                Ok(_) => s.clone(),
                Err(_) => "{}".to_string(),
            }
        }
        Some(v) => serde_json::to_string(v).unwrap_or_else(|_| "{}".to_string()),
    }
}

/// `coerceResponsesOutput(value)` (responsesApi.js asal) — function_call_output.output
/// must be a string — never null/object.
pub fn coerce_responses_output(value: Option<&Value>) -> String {
    match value {
        None | Some(Value::Null) => String::new(),
        Some(Value::String(s)) => s.clone(),
        Some(Value::Array(arr)) => arr
            .iter()
            .map(|c| {
                c.get("text")
                    .and_then(|t| t.as_str())
                    .map(|s| s.to_string())
                    .unwrap_or_else(|| serde_json::to_string(c).unwrap_or_else(|_| c.to_string()))
            })
            .collect::<Vec<_>>()
            .join(""),
        Some(v) => serde_json::to_string(v).unwrap_or_else(|_| v.to_string()),
    }
}

/// `convertResponsesApiFormat(body)` — Convert OpenAI Responses API format to
/// standard chat completions format. Responses API: { input, instructions };
/// Chat API: { messages }. Mengembalikan body baru bila ada `input`, selain itu
/// body asal apa adanya (clone mengikuti JS `{ ...body }`).
pub fn convert_responses_api_format(body: &Value) -> Value {
    if body.get("input").is_none_or(|v| v.is_null()) {
        return body.clone();
    }
    let mut result = body.clone();
    let Some(result_obj) = result.as_object_mut() else {
        return body.clone();
    };
    result_obj.insert("messages".to_string(), Value::Array(Vec::new()));

    // Convert instructions to system message
    let instructions = body.get("instructions").cloned();
    if let Some(instructions) = instructions.filter(|v| !v.is_null()) {
        if let Some(msgs) = result_obj.get_mut("messages").and_then(|m| m.as_array_mut()) {
            msgs.push(json!({"role": ROLE::SYSTEM, "content": instructions}));
        }
    }

    // Group items by conversation turn
    let mut current_assistant_msg: Option<Value> = None;
    let mut pending_tool_results: Vec<Value> = Vec::new();

    let Some(input_items) = body.get("input").and_then(normalize_responses_input) else {
        return body.clone();
    };

    for item in &input_items {
        // Determine item type - Droid CLI sends role-based items without 'type' field
        let item_type: Option<String> = item
            .get("type")
            .and_then(|t| t.as_str())
            .map(|s| s.to_string())
            .or_else(|| {
                item.get("role")
                    .filter(|r| !r.is_null())
                    .map(|_| RESPONSES_ITEM::MESSAGE.to_string())
            });

        match item_type.as_deref() {
            Some(RESPONSES_ITEM::MESSAGE) => {
                // Flush any pending assistant message with tool calls
                if let Some(m) = current_assistant_msg.take() {
                    if let Some(msgs) = result_obj.get_mut("messages").and_then(|m| m.as_array_mut()) {
                        msgs.push(m);
                    }
                }
                // Flush pending tool results
                if !pending_tool_results.is_empty() {
                    let pending = std::mem::take(&mut pending_tool_results);
                    if let Some(msgs) = result_obj.get_mut("messages").and_then(|m| m.as_array_mut()) {
                        msgs.extend(pending);
                    }
                }

                // Convert content: input_text → text, output_text → text, input_image → image_url
                let content = match item.get("content") {
                    Some(Value::Array(parts)) => Value::Array(
                        parts
                            .iter()
                            .map(|c| match c.get("type").and_then(|t| t.as_str()) {
                                Some(RESPONSES_ITEM::INPUT_TEXT) | Some(RESPONSES_ITEM::OUTPUT_TEXT) => {
                                    json!({"type": OPENAI_BLOCK::TEXT, "text": c.get("text").cloned().unwrap_or(Value::Null)})
                                }
                                Some(RESPONSES_ITEM::INPUT_IMAGE) => {
                                    let url = c
                                        .get("image_url")
                                        .cloned()
                                        .filter(|v| !v.is_null())
                                        .or_else(|| c.get("file_id").cloned())
                                        .and_then(|v| v.as_str().map(|s| s.to_string()))
                                        .unwrap_or_default();
                                    json!({"type": OPENAI_BLOCK::IMAGE_URL, "image_url": {"url": url, "detail": c.get("detail").and_then(|d| d.as_str()).unwrap_or("auto")}})
                                }
                                _ => c.clone(),
                            })
                            .collect(),
                    ),
                    Some(other) => other.clone(),
                    None => Value::Null,
                };
                if let Some(msgs) = result_obj.get_mut("messages").and_then(|m| m.as_array_mut()) {
                    msgs.push(json!({"role": item.get("role").cloned().unwrap_or(Value::Null), "content": content}));
                }
            }
            Some(RESPONSES_ITEM::FUNCTION_CALL) => {
                // Start or append to assistant message with tool_calls
                if current_assistant_msg.is_none() {
                    current_assistant_msg = Some(
                        json!({"role": ROLE::ASSISTANT, "content": Value::Null, "tool_calls": []}),
                    );
                }
                // Skip items with empty/missing name — upstream APIs reject nameless tool calls (#444)
                let name_ok = item
                    .get("name")
                    .and_then(|n| n.as_str())
                    .is_some_and(|s| !s.trim().is_empty());
                if !name_ok {
                    continue;
                }
                if let Some(cur) = current_assistant_msg.as_mut() {
                    if let Some(tcs) = cur.get_mut("tool_calls").and_then(|t| t.as_array_mut()) {
                        tcs.push(json!({
                            "id": item.get("call_id").cloned().unwrap_or(Value::Null),
                            "type": OPENAI_BLOCK::FUNCTION,
                            "function": {
                                "name": item.get("name").cloned().unwrap_or(Value::Null),
                                "arguments": item.get("arguments").cloned().unwrap_or(Value::Null)
                            }
                        }));
                    }
                }
            }
            Some(RESPONSES_ITEM::FUNCTION_CALL_OUTPUT) => {
                // Flush assistant message first if exists
                if let Some(m) = current_assistant_msg.take() {
                    if let Some(msgs) = result_obj.get_mut("messages").and_then(|m| m.as_array_mut()) {
                        msgs.push(m);
                    }
                }
                // Add tool result
                let out = item.get("output").cloned().unwrap_or(Value::Null);
                let content = match &out {
                    Value::String(s) => Value::String(s.clone()),
                    other => Value::String(serde_json::to_string(other).unwrap_or_default()),
                };
                pending_tool_results.push(json!({
                    "role": ROLE::TOOL,
                    "tool_call_id": item.get("call_id").cloned().unwrap_or(Value::Null),
                    "content": content
                }));
            }
            Some(RESPONSES_ITEM::REASONING) => {
                // Skip reasoning items - they are for display only
                continue;
            }
            _ => {}
        }
    }

    // Flush remaining
    if let Some(m) = current_assistant_msg.take() {
        if let Some(msgs) = result_obj.get_mut("messages").and_then(|m| m.as_array_mut()) {
            msgs.push(m);
        }
    }
    if !pending_tool_results.is_empty() {
        if let Some(msgs) = result_obj.get_mut("messages").and_then(|m| m.as_array_mut()) {
            msgs.extend(pending_tool_results);
        }
    }

    // Cleanup Responses API specific fields
    for key in ["input", "instructions", "include", "prompt_cache_key", "store", "reasoning"] {
        result_obj.remove(key);
    }

    result
}
