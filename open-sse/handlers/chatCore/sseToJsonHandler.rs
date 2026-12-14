//! Port dari `open-sse/handlers/chatCore/sseToJsonHandler.js` 1:1.
//! ponytail (seam IO): JS `providerResponse` (fetch Response) menjadi
//! `CoreUpstreamResponse` di `chatCore/streamingHandler.rs` (status +
//! content-type + body bytes + flag is_sse); `saveRequestDetail`/`appendLog`
//! adalah callback opsional pemanggil (chatCore.rs belum wiring — lihat
//! `worker_done`). Logika murni (parse, konversi, reasoning-strip) port penuh.

#![allow(dead_code)]

use std::collections::{BTreeMap, HashMap, HashSet};

use serde_json::{json, Map, Value};

use crate::open_sse_handlers_chat_core_streaming_handler::CoreUpstreamResponse;
use crate::open_sse_transformer_stream_to_json::convert_responses_stream_to_json;
use crate::open_sse_translator::concerns_claude_message::open_ai_completion_to_claude_message;
use crate::open_sse_translator::concerns_reasoning::extract_reasoning_text;
use crate::open_sse_translator::formats::FORMATS;
use crate::open_sse_utils_error::create_error_result;
use crate::open_sse_utils_opencode_fingerprint::restore_tool_names;

/// `ROLE.ASSISTANT` / `RESPONSES_ITEM.*` asal (schema constants).
const RESPONSES_ITEM_REASONING: &str = "reasoning";
const RESPONSES_ITEM_SUMMARY_TEXT: &str = "summary_text";
const RESPONSES_ITEM_MESSAGE: &str = "message";
const RESPONSES_ITEM_OUTPUT_TEXT: &str = "output_text";
const RESPONSES_ITEM_FUNCTION_CALL: &str = "function_call";
const RESPONSES_ITEM_CUSTOM_TOOL_CALL: &str = "custom_tool_call";

pub fn module_name() -> &'static str {
    "open-sse/handlers/chatCore/sseToJsonHandler.js"
}

/// `isResponsesProvider(p)` asal.
pub fn is_responses_provider(p: &str) -> bool {
    crate::registry::by_id(p)
        .and_then(|d| d.jget(&["transport", "format"]))
        .and_then(|v| v.as_str())
        == Some(FORMATS::OPENAI_RESPONSES)
}

fn text_from_responses_message_item(item: &Value) -> String {
    let Some(content) = item.get("content").and_then(Value::as_array) else { return String::new() };
    if let Some(c) = content.iter().find(|c| c.get("type").and_then(Value::as_str) == Some("output_text")) {
        if let Some(t) = c.get("text").and_then(Value::as_str) { return t.to_string(); }
    }
    if let Some(c) = content.iter().find(|c| c.get("text").is_some()) {
        if let Some(t) = c.get("text").and_then(Value::as_str) { return t.to_string(); }
    }
    String::new()
}

/// `pickAssistantMessageForChatCompletion(output)` asal.
pub fn pick_assistant_message_for_chat_completion(output: &Value) -> (Option<Value>, Option<String>) {
    let Some(arr) = output.as_array() else { return (None, None) };
    let messages: Vec<&Value> = arr.iter().filter(|i| i.get("type").and_then(Value::as_str) == Some("message")).collect();
    if messages.is_empty() { return (None, None); }
    for item in messages.iter().rev() {
        let text = text_from_responses_message_item(item);
        if !text.is_empty() { return (Some((*item).clone()), Some(text)); }
    }
    let last = messages[messages.len() - 1];
    (Some(last.clone()), Some(text_from_responses_message_item(last)))
}

fn extract_custom_tool_input(arguments_value: Option<&Value>) -> String {
    let arguments_text = match arguments_value {
        Some(Value::String(s)) => s.clone(),
        Some(other) => serde_json::to_string(other).unwrap_or_else(|_| "{}".to_string()),
        None => "{}".to_string(),
    };
    if let Ok(parsed) = serde_json::from_str::<Value>(&arguments_text) {
        if let Some(input) = parsed.get("input").and_then(Value::as_str) { return input.to_string(); }
    }
    arguments_text
}

fn now_sec() -> i64 {
    chrono::Utc::now().timestamp()
}

/// `chatCompletionToResponses(responseBody, customToolNames)` asal.
pub fn chat_completion_to_responses(response_body: &Value, custom_tool_names: Option<&HashSet<String>>) -> Value {
    let choice = response_body.get("choices").and_then(Value::as_array).and_then(|a| a.first());
    let Some(choice) = choice else { return response_body.clone() };
    let message = choice.get("message").cloned().unwrap_or_else(|| json!({}));
    let mut output: Vec<Value> = Vec::new();
    let reasoning = message.get("reasoning_content").and_then(Value::as_str).filter(|s| !s.is_empty())
        .or_else(|| message.get("reasoning").and_then(Value::as_str).filter(|s| !s.is_empty()));
    if let Some(r) = reasoning {
        output.push(json!({"type": RESPONSES_ITEM_REASONING, "summary": [{"type": RESPONSES_ITEM_SUMMARY_TEXT, "text": r}]}));
    }
    let text = message.get("content").and_then(Value::as_str).unwrap_or("");
    if !text.is_empty() {
        output.push(json!({"type": RESPONSES_ITEM_MESSAGE, "role": "assistant", "content": [{"type": RESPONSES_ITEM_OUTPUT_TEXT, "text": text, "annotations": []}]}));
    }
    if let Some(tool_calls) = message.get("tool_calls").and_then(Value::as_array) {
        for tc in tool_calls {
            let fn_obj = tc.get("function").cloned().unwrap_or_else(|| json!({}));
            let name = fn_obj.get("name").and_then(Value::as_str).unwrap_or("");
            let custom = custom_tool_names.map(|s| s.contains(name)).unwrap_or(false);
            let tc_id = tc.get("id").and_then(Value::as_str).unwrap_or("");
            let mut item = Map::new();
            item.insert("type".to_string(), Value::String(if custom { RESPONSES_ITEM_CUSTOM_TOOL_CALL.to_string() } else { RESPONSES_ITEM_FUNCTION_CALL.to_string() }));
            item.insert("id".to_string(), Value::String(format!("{}_{}", if custom { "ctc" } else { "fc" }, tc_id)));
            item.insert("call_id".to_string(), Value::String(tc_id.to_string()));
            item.insert("name".to_string(), Value::String(name.to_string()));
            if custom {
                item.insert("input".to_string(), Value::String(extract_custom_tool_input(fn_obj.get("arguments"))));
            } else {
                let args = match fn_obj.get("arguments") {
                    Some(Value::String(s)) => s.clone(),
                    Some(other) => serde_json::to_string(other).unwrap_or_else(|_| "{}".to_string()),
                    None => "{}".to_string(),
                };
                item.insert("arguments".to_string(), Value::String(args));
            }
            output.push(Value::Object(item));
        }
    }
    let usage = response_body.get("usage").cloned().unwrap_or_else(|| json!({}));
    let prompt = usage.get("prompt_tokens").and_then(Value::as_i64).unwrap_or_else(|| usage.get("input_tokens").and_then(Value::as_i64).unwrap_or(0));
    let completion = usage.get("completion_tokens").and_then(Value::as_i64).unwrap_or_else(|| usage.get("output_tokens").and_then(Value::as_i64).unwrap_or(0));
    let total = usage.get("total_tokens").and_then(Value::as_i64).unwrap_or(prompt + completion);
    let id_raw = response_body.get("id").and_then(Value::as_str).unwrap_or("");
    let id = format!("resp_{id_raw}").replacen("resp_chatcmpl-", "resp_", 1);
    json!({
        "id": id,
        "object": "response",
        "created_at": response_body.get("created").and_then(Value::as_i64).unwrap_or_else(now_sec),
        "model": response_body.get("model").cloned().unwrap_or_else(|| Value::String("unknown".to_string())),
        "status": "completed",
        "background": false,
        "error": Value::Null,
        "output": output,
        "usage": {"input_tokens": prompt, "output_tokens": completion, "total_tokens": total},
    })
}

/// `parseSSEToOpenAIResponse(rawSSE, fallbackModel)` asal.
pub fn parse_sse_to_open_ai_response(raw_sse: &str, fallback_model: Option<&str>) -> Option<Value> {
    let mut chunks: Vec<Value> = Vec::new();
    let mut stream_error: Option<Value> = None;
    for line in raw_sse.lines() {
        let trimmed = line.trim();
        if !trimmed.starts_with("data:") { continue; }
        let payload = trimmed[5..].trim();
        if payload.is_empty() || payload == "[DONE]" { continue; }
        if let Ok(chunk) = serde_json::from_str::<Value>(payload) {
            if let Some(err) = chunk.get("error").filter(|v| !v.is_null()).cloned() {
                stream_error = Some(err);
            } else {
                chunks.push(chunk);
            }
        }
    }
    if let Some(err) = stream_error {
        return Some(json!({"error": err}));
    }
    if chunks.is_empty() { return None; }
    let first = chunks[0].clone();
    let mut content_parts: Vec<String> = Vec::new();
    let mut reasoning_parts: Vec<String> = Vec::new();
    let mut tool_map: BTreeMap<i64, Value> = BTreeMap::new();
    let mut finish_reason = "stop".to_string();
    let mut usage: Option<Value> = None;
    for chunk in &chunks {
        let choice = chunk.get("choices").and_then(Value::as_array).and_then(|a| a.first()).cloned().unwrap_or_else(|| json!({}));
        let delta = choice.get("delta").cloned().unwrap_or_else(|| json!({}));
        if let Some(c) = delta.get("content").and_then(Value::as_str) {
            if !c.is_empty() { content_parts.push(c.to_string()); }
        }
        let reasoning_text = extract_reasoning_text(&delta);
        if !reasoning_text.is_empty() { reasoning_parts.push(reasoning_text); }
        if let Some(fr) = choice.get("finish_reason").and_then(Value::as_str) { finish_reason = fr.to_string(); }
        if let Some(u) = chunk.get("usage").filter(|v| v.is_object()) { usage = Some(u.clone()); }
        if let Some(tool_calls) = delta.get("tool_calls").and_then(Value::as_array) {
            for tc in tool_calls {
                let idx = tc.get("index").and_then(Value::as_i64).unwrap_or(0);
                let entry = tool_map.entry(idx).or_insert_with(|| json!({"id": "", "type": "function", "function": {"name": "", "arguments": ""}}));
                if let Some(id) = tc.get("id").and_then(Value::as_str) {
                    if !id.is_empty() { entry["id"] = Value::String(id.to_string()); }
                }
                if let Some(fn_obj) = tc.get("function") {
                    if let Some(name) = fn_obj.get("name").and_then(Value::as_str) {
                        let cur = entry["function"]["name"].as_str().unwrap_or("").to_string();
                        entry["function"]["name"] = Value::String(format!("{cur}{name}"));
                    }
                    if let Some(args) = fn_obj.get("arguments").and_then(Value::as_str) {
                        let cur = entry["function"]["arguments"].as_str().unwrap_or("").to_string();
                        entry["function"]["arguments"] = Value::String(format!("{cur}{args}"));
                    }
                }
            }
        }
    }
    let has_tools = !tool_map.is_empty();
    let content_joined = content_parts.join("");
    let mut message = Map::new();
    message.insert("role".to_string(), Value::String("assistant".to_string()));
    if content_joined.is_empty() && has_tools {
        message.insert("content".to_string(), Value::Null);
    } else {
        message.insert("content".to_string(), Value::String(content_joined));
    }
    if !reasoning_parts.is_empty() {
        message.insert("reasoning_content".to_string(), Value::String(reasoning_parts.join("")));
    }
    if has_tools {
        let tools: Vec<Value> = tool_map.into_values().collect();
        message.insert("tool_calls".to_string(), Value::Array(tools));
    }
    let mut result = Map::new();
    result.insert("id".to_string(), first.get("id").cloned().filter(|v| !v.is_null()).unwrap_or_else(|| Value::String(format!("chatcmpl-{}", chrono::Utc::now().timestamp_millis()))));
    result.insert("object".to_string(), Value::String("chat.completion".to_string()));
    result.insert("created".to_string(), first.get("created").cloned().unwrap_or_else(|| json!(now_sec())));
    result.insert("model".to_string(), first.get("model").cloned().filter(|v| !v.is_null()).or_else(|| fallback_model.map(|m| Value::String(m.to_string()))).unwrap_or_else(|| Value::String("unknown".to_string())));
    result.insert("choices".to_string(), json!([{"index": 0, "message": Value::Object(message), "finish_reason": finish_reason}]));
    if let Some(u) = usage { result.insert("usage".to_string(), u); }
    Some(Value::Object(result))
}

/// Seam IO untuk `handleForcedSSEToJson` (lihat header modul).
pub struct SseToJsonContext {
    pub provider: String,
    pub model: String,
    pub source_format: String,
    pub target_format: String,
    pub request_start_ms: i64,
    pub endpoint: Option<String>,
    pub track_done: bool,
    pub on_request_success: bool,
    pub custom_tool_names: Option<HashSet<String>>,
    pub tool_name_map: Option<HashMap<String, String>>,
}

pub struct SseToJsonOutcome {
    pub handled: bool,
    pub success: bool,
    pub status: u16,
    pub body: Value,
    pub usage: Option<Value>,
    pub finish_reason: Option<String>,
    pub content: Option<String>,
}

fn handled_err(status: u16, message: &str) -> SseToJsonOutcome {
    let e = create_error_result(status, message, None, None);
    SseToJsonOutcome { handled: true, success: false, status: e.status, body: e.response.body, usage: None, finish_reason: None, content: None }
}

/// `handleForcedSSEToJson({...})` asal — varian seam: body upstream sudah
/// ter-buffer di [`CoreUpstreamResponse`]; pemanggil (chatCore.rs) meneruskan
/// `saveUsageStats`/detail sesuai `usage`/`content` di hasil.
pub fn handle_forced_sse_to_json(upstream: &CoreUpstreamResponse, ctx: &SseToJsonContext) -> SseToJsonOutcome {
    let content_type = upstream.content_type.to_lowercase();
    let is_sse = content_type.contains("text/event-stream") || (upstream.content_type.is_empty() && is_responses_provider(&ctx.provider));
    if !is_sse {
        return SseToJsonOutcome { handled: false, success: false, status: 0, body: Value::Null, usage: None, finish_reason: None, content: None };
    }
    let body_text = String::from_utf8_lossy(&upstream.body).to_string();
    let is_codex_responses_api = is_responses_provider(&ctx.provider) || ctx.target_format == FORMATS::OPENAI_RESPONSES;
    if is_codex_responses_api {
        let chunks = vec![Ok::<Vec<u8>, crate::open_sse_utils_responses_json_idle_timeout::ResponsesJsonIdleTimeoutError>(upstream.body.clone())];
        let json_response = match convert_responses_stream_to_json(chunks.into_iter()) {
            Ok(v) => v,
            Err(err) => {
                // `instanceof ResponsesJsonIdleTimeoutError` asal.
                if is_idle_timeout_error(&err.to_string()) {
                    return handled_err(504, &err.to_string());
                }
                return handled_err(502, "Failed to convert streaming response to JSON");
            }
        };
        let usage = json_response.get("usage").cloned().unwrap_or_else(|| json!({}));
        let in_for_log = usage.get("input_tokens").and_then(Value::as_i64).unwrap_or(0)
            + usage.get("cache_read_input_tokens").and_then(Value::as_i64).or_else(|| usage.get("cached_tokens").and_then(Value::as_i64)).unwrap_or(0)
            + usage.get("cache_creation_input_tokens").and_then(Value::as_i64).unwrap_or(0);
        let output_val = json_response.get("output").cloned().unwrap_or(Value::Null);
        let (_msg_item, text_content) = pick_assistant_message_for_chat_completion(&output_val);
        let text_content = text_content.clone();
        if ctx.source_format == FORMATS::OPENAI_RESPONSES {
            let restored = restore_maybe(&json_response, ctx);
            return SseToJsonOutcome { handled: true, success: true, status: 200, body: restored, usage: Some(usage.clone()), finish_reason: json_response.get("status").and_then(Value::as_str).map(str::to_string), content: text_content };
        }
        let cache_read = usage.get("cache_read_input_tokens").and_then(Value::as_i64).or_else(|| usage.get("cached_tokens").and_then(Value::as_i64)).unwrap_or(0);
        let cache_create = usage.get("cache_creation_input_tokens").and_then(Value::as_i64).unwrap_or(0);
        let in_tokens = usage.get("input_tokens").and_then(Value::as_i64).unwrap_or(0) + cache_read + cache_create;
        let out_tokens = usage.get("output_tokens").and_then(Value::as_i64).unwrap_or(0);
        let mut cache_details = Map::new();
        if cache_read > 0 || cache_create > 0 {
            let mut details = Map::new();
            if cache_read > 0 { details.insert("cached_tokens".to_string(), json!(cache_read)); }
            if cache_create > 0 { details.insert("cache_creation_tokens".to_string(), json!(cache_create)); }
            cache_details.insert("prompt_tokens_details".to_string(), Value::Object(details));
        }
        let output_arr = json_response.get("output").and_then(Value::as_array).cloned().unwrap_or_default();
        let func_calls: Vec<&Value> = output_arr.iter().filter(|i| i.get("type").and_then(Value::as_str) == Some("function_call")).collect();
        let tool_calls: Vec<Value> = func_calls.iter().enumerate().map(|(idx, item)| {
            let name = item.get("name").and_then(Value::as_str).unwrap_or("");
            let id = item.get("call_id").and_then(Value::as_str).filter(|s| !s.is_empty()).map(str::to_string)
                .unwrap_or_else(|| format!("call_{name}_{}_{idx}", chrono::Utc::now().timestamp_millis()));
            let args = match item.get("arguments") {
                Some(Value::String(s)) => s.clone(),
                Some(other) => serde_json::to_string(other).unwrap_or_else(|_| "{}".to_string()),
                None => "{}".to_string(),
            };
            json!({"id": id, "type": "function", "function": {"name": name, "arguments": args}})
        }).collect();
        let has_tool_calls = !tool_calls.is_empty();
        let text = text_content.clone().unwrap_or_default();
        let mut final_resp: Value;
        if ctx.source_format == FORMATS::ANTIGRAVITY || ctx.source_format == FORMATS::GEMINI || ctx.source_format == FORMATS::GEMINI_CLI {
            final_resp = json!({
                "response": {
                    "candidates": [{"content": {"role": "model", "parts": [{"text": text}]}, "finishReason": "STOP", "index": 0}],
                    "usageMetadata": {"promptTokenCount": in_tokens, "candidatesTokenCount": out_tokens, "totalTokenCount": in_tokens + out_tokens},
                    "modelVersion": ctx.model,
                    "responseId": json_response.get("id").cloned().unwrap_or_else(|| Value::String(format!("resp_{}", chrono::Utc::now().timestamp_millis()))),
                }
            });
        } else {
            let response_done = json_response.get("status").and_then(Value::as_str) == Some("completed") || json_response.get("status").and_then(Value::as_str) == Some("done");
            let finish_reason = if has_tool_calls { "tool_calls".to_string() } else if response_done { "stop".to_string() } else { json_response.get("status").and_then(Value::as_str).unwrap_or("stop").to_string() };
            let mut message = Map::new();
            message.insert("role".to_string(), Value::String("assistant".to_string()));
            if text.is_empty() && has_tool_calls { message.insert("content".to_string(), Value::Null); } else { message.insert("content".to_string(), Value::String(text.clone())); }
            if has_tool_calls { message.insert("tool_calls".to_string(), Value::Array(tool_calls)); }
            let mut usage_obj = Map::new();
            usage_obj.insert("prompt_tokens".to_string(), json!(in_tokens));
            usage_obj.insert("completion_tokens".to_string(), json!(out_tokens));
            usage_obj.insert("total_tokens".to_string(), json!(in_tokens + out_tokens));
            for (k, v) in cache_details { usage_obj.insert(k, v); }
            final_resp = json!({
                "id": json_response.get("id").cloned().unwrap_or_else(|| Value::String(format!("chatcmpl-{}", chrono::Utc::now().timestamp_millis()))),
                "object": "chat.completion",
                "created": json_response.get("created_at").cloned().unwrap_or_else(|| json!(now_sec())),
                "model": json_response.get("model").cloned().unwrap_or_else(|| Value::String(ctx.model.clone())),
                "choices": [{"index": 0, "message": Value::Object(message), "finish_reason": finish_reason}],
                "usage": Value::Object(usage_obj),
            });
        }
        if ctx.source_format == FORMATS::CLAUDE {
            final_resp = open_ai_completion_to_claude_message(&final_resp);
        }
        let restored = restore_maybe(&final_resp, ctx);
        let _ = in_for_log;
        return SseToJsonOutcome { handled: true, success: true, status: 200, body: restored, usage: Some(usage), finish_reason: None, content: text_content };
    }
    // Standard Chat Completions SSE path.
    let parsed = parse_sse_to_open_ai_response(&body_text, Some(&ctx.model));
    let Some(mut parsed) = parsed else {
        return handled_err(502, "Invalid SSE response for non-streaming request");
    };
    if let Some(err) = parsed.get("error").cloned() {
        let upstream_status = err.get("status").and_then(Value::as_i64).unwrap_or(0);
        let status = if (400..=599).contains(&upstream_status) { upstream_status as u16 } else { 502 };
        let msg = err.get("message").and_then(Value::as_str).unwrap_or("Upstream SSE stream failed");
        return handled_err(status, msg);
    }
    let usage = parsed.get("usage").cloned().unwrap_or_else(|| json!({}));
    if usage.is_object() && !usage.as_object().unwrap().is_empty() {
        if let Some(o) = parsed.as_object_mut() { o.insert("usage".to_string(), usage.clone()); }
    }
    // Strip reasoning_content hanya bila content non-kosong (asal).
    if let Some(choices) = parsed.get_mut("choices").and_then(Value::as_array_mut) {
        for choice in choices.iter_mut() {
            let strip = {
                let has_reasoning = choice.pointer("/message/reasoning_content").map(|v| !v.is_null()).unwrap_or(false);
                let has_content = choice.pointer("/message/content").map(|v| matches!(v, Value::String(s) if !s.is_empty())).unwrap_or(false);
                has_reasoning && has_content
            };
            if strip {
                if let Some(msg) = choice.get_mut("message").and_then(Value::as_object_mut) { msg.remove("reasoning_content"); }
            }
        }
    }
    let final_body = if ctx.source_format == FORMATS::OPENAI_RESPONSES {
        chat_completion_to_responses(&parsed, ctx.custom_tool_names.as_ref())
    } else if ctx.source_format == FORMATS::CLAUDE {
        open_ai_completion_to_claude_message(&parsed)
    } else {
        parsed.clone()
    };
    let finish = parsed.pointer("/choices/0/finish_reason").and_then(Value::as_str).map(str::to_string);
    let content = parsed.pointer("/choices/0/message/content").and_then(Value::as_str).map(str::to_string);
    let restored = restore_maybe(&final_body, ctx);
    SseToJsonOutcome { handled: true, success: true, status: 200, body: restored, usage: Some(usage), finish_reason: finish, content }
}

fn restore_maybe(body: &Value, ctx: &SseToJsonContext) -> Value {
    match &ctx.tool_name_map {
        Some(map) if !map.is_empty() => restore_tool_names(body, map),
        _ => body.clone(),
    }
}

fn is_idle_timeout_error(msg: &str) -> bool {
    // `ResponsesJsonIdleTimeoutError` asal: pesan idle timeout; deteksi string
    // seam (error iterator dari converter membawa pesan ini).
    msg.to_lowercase().contains("idle") || msg.to_lowercase().contains("timeout")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_sse_accumulates() {
        let sse = "data: {\"id\":\"chatcmpl-1\",\"model\":\"m\",\"choices\":[{\"delta\":{\"content\":\"hi \"}}]}\n\ndata: {\"choices\":[{\"delta\":{\"content\":\"there\",\"tool_calls\":[{\"index\":0,\"id\":\"call_1\",\"function\":{\"name\":\"f\",\"arguments\":\"{}\"}}]},\"finish_reason\":\"tool_calls\"}],\"usage\":{\"prompt_tokens\":3,\"completion_tokens\":2,\"total_tokens\":5}}\n\ndata: [DONE]\n";
        let parsed = parse_sse_to_open_ai_response(sse, Some("m")).unwrap();
        assert_eq!(parsed["choices"][0]["message"]["content"], "hi there");
        assert_eq!(parsed["choices"][0]["finish_reason"], "tool_calls");
        assert_eq!(parsed["usage"]["total_tokens"], 5);
    }

    #[test]
    fn parse_sse_error_and_empty() {
        let err = parse_sse_to_open_ai_response("data: {\"error\":{\"message\":\"boom\",\"status\":403}}\n", Some("m")).unwrap();
        assert_eq!(err["error"]["message"], "boom");
        assert!(parse_sse_to_open_ai_response("data: [DONE]\n", Some("m")).is_none());
    }
}
