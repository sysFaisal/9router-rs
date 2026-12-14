//! Port dari `open-sse/handlers/chatCore/nonStreamingHandler.js` 1:1.
//! ponytail (seam IO): sama seperti `sseToJsonHandler.rs` — upstream ter-buffer
//! di [`CoreUpstreamResponse`]; usage/detail diteruskan via hasil agar
//! `chatCore.rs` (belum wiring) yang memanggil persistensi.

#![allow(dead_code)]

use std::collections::{HashMap, HashSet};

use serde_json::{json, Map, Value};

use crate::open_sse_handlers_chat_core_request_detail::{
    extract_usage_from_response,
};
use crate::open_sse_handlers_chat_core_sse_to_json_handler::parse_sse_to_open_ai_response;
use crate::open_sse_handlers_chat_core_streaming_handler::CoreUpstreamResponse;
use crate::open_sse_shared_cline_envelope::unwrap_cline_envelope;
use crate::open_sse_translator::concerns_claude_message::open_ai_completion_to_claude_message;
use crate::open_sse_translator::formats::FORMATS;
use crate::open_sse_translator::response::ollama_to_openai::ollama_body_to_open_ai;
use crate::open_sse_utils_claude_cloaking::decloak_tool_names;
use crate::open_sse_utils_error::create_error_result;
use crate::open_sse_utils_opencode_fingerprint::restore_tool_names;
use crate::open_sse_utils_usage_tracking::{add_buffer_to_usage, filter_usage_for_format};

const RESPONSES_ITEM_REASONING: &str = "reasoning";
const RESPONSES_ITEM_SUMMARY_TEXT: &str = "summary_text";
const RESPONSES_ITEM_MESSAGE: &str = "message";
const RESPONSES_ITEM_OUTPUT_TEXT: &str = "output_text";
const RESPONSES_ITEM_FUNCTION_CALL: &str = "function_call";
const RESPONSES_ITEM_CUSTOM_TOOL_CALL: &str = "custom_tool_call";

pub fn module_name() -> &'static str {
    "open-sse/handlers/chatCore/nonStreamingHandler.js"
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

/// `openAICompletionToResponses(responseBody, customToolNames)` asal.
pub fn open_ai_completion_to_responses(response_body: &Value, custom_tool_names: Option<&HashSet<String>>) -> Value {
    let choice = response_body.get("choices").and_then(Value::as_array).and_then(|a| a.first()).cloned();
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
    let finish = choice.get("finish_reason").and_then(Value::as_str).unwrap_or("");
    let status = if finish == "tool_calls" || finish == "stop" { "completed".to_string() } else if finish.is_empty() { "completed".to_string() } else { finish.to_string() };
    let id_raw = response_body.get("id").and_then(Value::as_str).unwrap_or("");
    let id = format!("resp_{id_raw}").replacen("resp_chatcmpl-", "resp_", 1);
    json!({
        "id": id,
        "object": "response",
        "created_at": response_body.get("created").and_then(Value::as_i64).unwrap_or_else(|| chrono::Utc::now().timestamp()),
        "model": response_body.get("model").cloned().unwrap_or_else(|| Value::String("unknown".to_string())),
        "status": status,
        "background": false,
        "error": Value::Null,
        "output": output,
        "usage": {"input_tokens": prompt, "output_tokens": completion, "total_tokens": total},
    })
}

/// `translateNonStreamingResponse(responseBody, targetFormat, sourceFormat, customToolNames)` asal.
pub fn translate_non_streaming_response(response_body: &Value, target_format: &str, source_format: &str, custom_tool_names: Option<&HashSet<String>>) -> Value {
    if target_format == source_format { return response_body.clone(); }
    if target_format == FORMATS::OPENAI && source_format == FORMATS::OPENAI_RESPONSES {
        return open_ai_completion_to_responses(response_body, custom_tool_names);
    }
    if target_format == FORMATS::OPENAI && source_format == FORMATS::CLAUDE {
        return open_ai_completion_to_claude_message(response_body);
    }
    if target_format == FORMATS::OPENAI { return response_body.clone(); }
    if target_format == FORMATS::GEMINI || target_format == FORMATS::ANTIGRAVITY || target_format == FORMATS::GEMINI_CLI || target_format == FORMATS::VERTEX {
        let response = response_body.get("response").filter(|v| !v.is_null()).unwrap_or(response_body);
        let Some(candidates) = response.get("candidates").and_then(Value::as_array) else { return response_body.clone() };
        let Some(candidate) = candidates.first() else { return response_body.clone() };
        let content = candidate.get("content").cloned().unwrap_or_else(|| json!({}));
        let usage = response.get("usageMetadata").or_else(|| response_body.get("usageMetadata")).cloned();
        let mut text_content = String::new();
        let mut reasoning_content = String::new();
        let mut tool_calls: Vec<Value> = Vec::new();
        if let Some(parts) = content.get("parts").and_then(Value::as_array) {
            for part in parts {
                if part.get("thought").and_then(Value::as_bool) == Some(true) {
                    if let Some(t) = part.get("text").and_then(Value::as_str) { reasoning_content.push_str(t); }
                } else if let Some(t) = part.get("text").and_then(Value::as_str) {
                    text_content.push_str(t);
                }
                if let Some(fc) = part.get("functionCall") {
                    let name = fc.get("name").and_then(Value::as_str).unwrap_or("");
                    let args = fc.get("args").cloned().unwrap_or_else(|| json!({}));
                    tool_calls.push(json!({
                        "id": format!("call_{name}_{}_{}", chrono::Utc::now().timestamp_millis(), tool_calls.len()),
                        "type": "function",
                        "function": {"name": name, "arguments": serde_json::to_string(&args).unwrap_or_else(|_| "{}".to_string())},
                    }));
                }
                let inline = part.get("inlineData").or_else(|| part.get("inline_data"));
                if let Some(data) = inline.and_then(|i| i.get("data")).and_then(Value::as_str) {
                    let mime = inline.and_then(|i| i.get("mimeType")).and_then(Value::as_str).or_else(|| inline.and_then(|i| i.get("mime_type")).and_then(Value::as_str)).unwrap_or("image/png");
                    text_content.push_str(&format!("\n![image](data:{mime};base64,{data})\n"));
                }
            }
        }
        let mut message = Map::new();
        message.insert("role".to_string(), Value::String("assistant".to_string()));
        if !text_content.is_empty() { message.insert("content".to_string(), Value::String(text_content)); }
        if !reasoning_content.is_empty() { message.insert("reasoning_content".to_string(), Value::String(reasoning_content)); }
        if !tool_calls.is_empty() { message.insert("tool_calls".to_string(), Value::Array(tool_calls.clone())); }
        if !message.contains_key("content") && !message.contains_key("tool_calls") {
            message.insert("content".to_string(), Value::String(String::new()));
        }
        let mut finish = candidate.get("finishReason").and_then(Value::as_str).unwrap_or("stop").to_lowercase();
        if finish == "stop" && !tool_calls.is_empty() { finish = "tool_calls".to_string(); }
        let response_id = response.get("responseId").and_then(Value::as_str).map(str::to_string).unwrap_or_else(|| chrono::Utc::now().timestamp_millis().to_string());
        let created = response.get("createTime").and_then(Value::as_str).and_then(|s| chrono::DateTime::parse_from_rfc3339(s).ok()).map(|d| d.timestamp()).unwrap_or_else(|| chrono::Utc::now().timestamp());
        let mut result = Map::new();
        result.insert("id".to_string(), Value::String(format!("chatcmpl-{response_id}")));
        result.insert("object".to_string(), Value::String("chat.completion".to_string()));
        result.insert("created".to_string(), json!(created));
        result.insert("model".to_string(), response.get("modelVersion").cloned().unwrap_or_else(|| Value::String("gemini".to_string())));
        result.insert("choices".to_string(), json!([{"index": 0, "message": Value::Object(message), "finish_reason": finish}]));
        if let Some(u) = usage {
            let prompt = u.get("promptTokenCount").and_then(Value::as_i64).unwrap_or(0) + u.get("thoughtsTokenCount").and_then(Value::as_i64).unwrap_or(0);
            let completion = u.get("candidatesTokenCount").and_then(Value::as_i64).unwrap_or(0);
            let mut usage_obj = Map::new();
            usage_obj.insert("prompt_tokens".to_string(), json!(prompt));
            usage_obj.insert("completion_tokens".to_string(), json!(completion));
            usage_obj.insert("total_tokens".to_string(), json!(u.get("totalTokenCount").and_then(Value::as_i64).unwrap_or(0)));
            let thoughts = u.get("thoughtsTokenCount").and_then(Value::as_i64).unwrap_or(0);
            if thoughts > 0 { usage_obj.insert("completion_tokens_details".to_string(), json!({"reasoning_tokens": thoughts})); }
            result.insert("usage".to_string(), Value::Object(usage_obj));
        }
        return Value::Object(result);
    }
    if target_format == FORMATS::CLAUDE {
        if response_body.get("choices").is_some() { return response_body.clone(); }
        if let Some(c) = response_body.get("content") { if !c.is_array() && !c.is_null() { return response_body.clone(); } }
        let mut text_content = String::new();
        let mut thinking_content = String::new();
        let mut tool_calls: Vec<Value> = Vec::new();
        let blocks = response_body.get("content").and_then(Value::as_array).cloned().unwrap_or_default();
        for block in &blocks {
            let ty = block.get("type").and_then(Value::as_str).unwrap_or("");
            if ty == "text" {
                let raw = block.get("text").and_then(Value::as_str).unwrap_or("");
                let stripped = strip_json_code_fence(raw);
                text_content.push_str(&stripped);
            } else if ty == "thinking" {
                thinking_content.push_str(block.get("thinking").and_then(Value::as_str).unwrap_or(""));
            } else if ty == "tool_use" {
                let input = block.get("input").cloned().unwrap_or_else(|| json!({}));
                tool_calls.push(json!({
                    "id": block.get("id").cloned().unwrap_or(Value::Null),
                    "type": "function",
                    "function": {"name": block.get("name").cloned().unwrap_or(Value::Null), "arguments": serde_json::to_string(&input).unwrap_or_else(|_| "{}".to_string())},
                }));
            }
        }
        let mut message = Map::new();
        message.insert("role".to_string(), Value::String("assistant".to_string()));
        if !text_content.is_empty() { message.insert("content".to_string(), Value::String(text_content)); }
        if !thinking_content.is_empty() { message.insert("reasoning_content".to_string(), Value::String(thinking_content)); }
        if !tool_calls.is_empty() { message.insert("tool_calls".to_string(), Value::Array(tool_calls.clone())); }
        if !message.contains_key("content") && !message.contains_key("tool_calls") {
            message.insert("content".to_string(), Value::String(String::new()));
        }
        let mut finish = response_body.get("stop_reason").and_then(Value::as_str).unwrap_or("stop").to_string();
        if finish == "end_turn" { finish = "stop".to_string(); }
        if finish == "tool_use" { finish = "tool_calls".to_string(); }
        let mut result = Map::new();
        result.insert("id".to_string(), Value::String(format!("chatcmpl-{}", response_body.get("id").and_then(Value::as_str).unwrap_or(&chrono::Utc::now().timestamp_millis().to_string()))));
        result.insert("object".to_string(), Value::String("chat.completion".to_string()));
        result.insert("created".to_string(), json!(chrono::Utc::now().timestamp()));
        result.insert("model".to_string(), response_body.get("model").cloned().unwrap_or_else(|| Value::String("claude".to_string())));
        result.insert("choices".to_string(), json!([{"index": 0, "message": Value::Object(message), "finish_reason": finish}]));
        if let Some(u) = response_body.get("usage") {
            let inp = u.get("input_tokens").and_then(Value::as_i64).unwrap_or(0);
            let out = u.get("output_tokens").and_then(Value::as_i64).unwrap_or(0);
            result.insert("usage".to_string(), json!({"prompt_tokens": inp, "completion_tokens": out, "total_tokens": inp + out}));
        }
        return Value::Object(result);
    }
    if target_format == FORMATS::OLLAMA {
        return ollama_body_to_open_ai(response_body);
    }
    response_body.clone()
}

fn strip_json_code_fence(raw: &str) -> String {
    // `.replace(/^\s*```\s*json\s*\n?/i, "").replace(/\n?\s*```\s*$/i, "")` asal.
    let mut s = raw.trim_start().to_string();
    if s.to_lowercase().starts_with("```json") {
        s = s[7..].to_string();
        if let Some(first) = s.chars().next() {
            if first == '\n' { s.remove(0); }
        }
        s = s.trim_start().to_string();
    }
    let trimmed_end = s.trim_end().to_string();
    if trimmed_end.ends_with("```") {
        s = trimmed_end[..trimmed_end.len() - 3].trim_end().to_string();
    }
    s
}

/// Seam IO `handleNonStreamingResponse` (lihat header modul).
pub struct NonStreamingContext {
    pub provider: String,
    pub model: String,
    pub source_format: String,
    pub target_format: String,
    pub on_request_success: bool,
    pub tool_name_map: Option<HashMap<String, String>>,
    pub custom_tool_names: Option<HashSet<String>>,
}

pub struct NonStreamingOutcome {
    pub success: bool,
    pub status: u16,
    pub body: Value,
    pub usage: Option<Value>,
    pub content: Option<String>,
    pub thinking: Option<String>,
    pub finish_reason: Option<String>,
    pub failed_status: Option<u16>,
}

/// `handleNonStreamingResponse({...})` asal — seam ter-buffer.
pub fn handle_non_streaming_response(upstream: &CoreUpstreamResponse, ctx: &NonStreamingContext) -> NonStreamingOutcome {
    let content_type = upstream.content_type.to_lowercase();
    let mut response_body: Value;
    if content_type.contains("text/event-stream") {
        let sse_text = String::from_utf8_lossy(&upstream.body).to_string();
        let parsed = parse_sse_to_open_ai_response(&sse_text, Some(&ctx.model));
        let Some(parsed) = parsed else {
            return fail_outcome(502, "Invalid SSE response for non-streaming request");
        };
        if let Some(err) = parsed.get("error").cloned() {
            let upstream_status = err.get("status").and_then(Value::as_i64).unwrap_or(0);
            let status = if (400..=599).contains(&upstream_status) { upstream_status as u16 } else { 502 };
            let msg = err.get("message").and_then(Value::as_str).unwrap_or("Upstream SSE stream failed");
            return fail_outcome(status, msg);
        }
        response_body = parsed;
    } else {
        match serde_json::from_slice::<Value>(&upstream.body) {
            Ok(v) => response_body = v,
            Err(_) => return fail_outcome(502, &format!("Invalid JSON response from {}", ctx.provider)),
        }
    }
    response_body = unwrap_cline_envelope(&response_body, Some(&ctx.provider)).clone();
    response_body = decloak_tool_names(&response_body, ctx.tool_name_map.as_ref());
    let usage = extract_usage_from_response(Some(&response_body));
    let needs = ctx.target_format != ctx.source_format;
    let mut translated = if needs {
        translate_non_streaming_response(&response_body, &ctx.target_format, &ctx.source_format, ctx.custom_tool_names.as_ref())
    } else {
        response_body.clone()
    };
    let is_claude_msg = ctx.source_format == FORMATS::CLAUDE && translated.get("type").and_then(Value::as_str) == Some("message");
    let is_responses_resp = ctx.source_format == FORMATS::OPENAI_RESPONSES && translated.get("object").and_then(Value::as_str) == Some("response");
    // Fix finish_reason tool_calls.
    if let Some(choices) = translated.get("choices").and_then(Value::as_array) {
        if let Some(first) = choices.first() {
            let has_tools = first.pointer("/message/tool_calls").and_then(Value::as_array).map(|a| !a.is_empty()).unwrap_or(false);
            let fr = first.get("finish_reason").and_then(Value::as_str).unwrap_or("");
            if has_tools && fr != "tool_calls" {
                if let Some(arr) = translated.get_mut("choices").and_then(Value::as_array_mut) {
                    if let Some(c0) = arr.first_mut() { c0["finish_reason"] = Value::String("tool_calls".to_string()); }
                }
            }
        }
    }
    if !is_claude_msg && !is_responses_resp {
        if let Some(o) = translated.as_object_mut() {
            if !o.contains_key("object") || o["object"].is_null() { o.insert("object".to_string(), Value::String("chat.completion".to_string())); }
            if !o.contains_key("created") || o["created"].is_null() { o.insert("created".to_string(), json!(chrono::Utc::now().timestamp())); }
            o.remove("prompt_filter_results");
        }
        if let Some(choices) = translated.get_mut("choices").and_then(Value::as_array_mut) {
            for c in choices.iter_mut() {
                if let Some(o) = c.as_object_mut() { o.remove("content_filter_results"); }
            }
        }
    }
    if let Some(u) = translated.get("usage").cloned() {
        let buffered = add_buffer_to_usage(&u);
        let filtered = filter_usage_for_format(&buffered, &ctx.source_format);
        if let Some(o) = translated.as_object_mut() { o.insert("usage".to_string(), filtered); }
    }
    if !is_claude_msg && !is_responses_resp {
        if let Some(choices) = translated.get_mut("choices").and_then(Value::as_array_mut) {
            for choice in choices.iter_mut() {
                let strip = {
                    let r = choice.pointer("/message/reasoning_content").map(|v| !v.is_null()).unwrap_or(false);
                    let c = choice.pointer("/message/content").map(|v| matches!(v, Value::String(s) if !s.is_empty())).unwrap_or(false);
                    r && c
                };
                if strip {
                    if let Some(msg) = choice.get_mut("message").and_then(Value::as_object_mut) { msg.remove("reasoning_content"); }
                }
            }
        }
    }
    let content = translated.pointer("/choices/0/message/content").and_then(Value::as_str).map(str::to_string)
        .or_else(|| translated.get("content").and_then(Value::as_str).map(str::to_string));
    let thinking = translated.pointer("/choices/0/message/reasoning_content").and_then(Value::as_str).map(str::to_string)
        .or_else(|| translated.get("reasoning_content").and_then(Value::as_str).map(str::to_string));
    let finish = translated.pointer("/choices/0/finish_reason").and_then(Value::as_str).map(str::to_string);
    let restored = match &ctx.tool_name_map {
        Some(map) if !map.is_empty() => restore_tool_names(&translated, map),
        _ => translated,
    };
    NonStreamingOutcome {
        success: true,
        status: 200,
        body: restored,
        usage,
        content,
        thinking,
        finish_reason: finish,
        failed_status: None,
    }
}

fn fail_outcome(status: u16, message: &str) -> NonStreamingOutcome {
    let e = create_error_result(status, message, None, None);
    NonStreamingOutcome {
        success: false,
        status: e.status,
        body: e.response.body,
        usage: None,
        content: None,
        thinking: None,
        finish_reason: None,
        failed_status: Some(status),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn claude_to_openai_translation() {
        let body = json!({"id":"msg_1","model":"claude-x","content":[{"type":"text","text":"hello"},{"type":"tool_use","id":"tu_1","name":"f","input":{"a":1}}],"stop_reason":"tool_use","usage":{"input_tokens":3,"output_tokens":4}});
        let out = translate_non_streaming_response(&body, FORMATS::CLAUDE, FORMATS::OPENAI, None);
        assert_eq!(out["choices"][0]["message"]["content"], "hello");
        assert_eq!(out["choices"][0]["finish_reason"], "tool_calls");
        assert_eq!(out["usage"]["total_tokens"], 7);
    }

    #[test]
    fn passthrough_when_same_format() {
        let body = json!({"choices":[{"message":{"content":"x"}}]});
        assert_eq!(translate_non_streaming_response(&body, FORMATS::OPENAI, FORMATS::OPENAI, None), body);
    }
}
