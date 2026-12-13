//! Port dari 9router `open-sse/translator/request/openai-responses.js`.
//! Translator: OpenAI Responses API ↔ OpenAI Chat Completions (request side).
//!
//! Gerbang slice Fase 4: file ini murni lokal (hanya `formats.js`,
//! `formats/responsesApi.js`, `schema/*`, dan `register` dari index) —
//! tidak ada dependensi `concerns/`/`services/`/`utils/` stub, sehingga
//! pair ini ikut diport di slice ini. Registrasi dilakukan eksplisit oleh
//! [`super::super::init_translators`] (`register` di akhir file asal).
//!
//! Responses API uses: { input: [...], instructions: "..." }
//! Chat API uses: { messages: [...] }

use std::collections::HashSet;

use serde_json::{json, Map, Value};

use crate::open_sse_translator::formats::responses_api::{
    clamp_responses_call_id, coerce_responses_arguments, coerce_responses_output,
    normalize_responses_input,
};
use crate::open_sse_translator::formats::FORMATS;
use crate::open_sse_translator::schema::{OPENAI_BLOCK, RESPONSES_ITEM, ROLE};

const MAX_TOOL_NAME_LEN: usize = 128;

fn str_or<'a>(v: Option<&'a Value>, fallback: &'a str) -> &'a str {
    v.and_then(|x| x.as_str()).unwrap_or(fallback)
}

/// `openaiResponsesToOpenAIRequest(model, body, stream, credentials)` —
/// Convert OpenAI Responses API request to OpenAI Chat Completions format.
pub fn openai_responses_to_openai_request(
    _model: &str,
    body: &Value,
    _stream: bool,
    _credentials: Option<&Value>,
) -> Value {
    if body.get("input").is_none_or(|v| v.is_null()) {
        return body.clone();
    }

    let mut result = body.clone();
    let Some(result_obj) = result.as_object_mut() else {
        return body.clone();
    };
    result_obj.insert("messages".to_string(), Value::Array(Vec::new()));

    // Convert instructions to system message
    let instructions = body.get("instructions").cloned().filter(|v| !v.is_null());
    if let Some(instructions) = instructions {
        if let Some(msgs) = result_obj.get_mut("messages").and_then(|m| m.as_array_mut()) {
            msgs.push(json!({"role": ROLE::SYSTEM, "content": instructions}));
        }
    }

    // Group items by conversation turn
    let mut current_assistant_msg: Option<Value> = None;
    let mut pending_tool_results: Vec<Value> = Vec::new();
    let mut pending_reasoning = String::new();
    let mut pending_reasoning_encrypted = String::new();
    let mut additional_tools: Vec<Value> = Vec::new();
    let mut custom_tool_names: HashSet<String> = HashSet::new();

    let Some(input_items) = body.get("input").and_then(normalize_responses_input) else {
        return body.clone();
    };

    // Extract reasoning text from summary[].text (encrypted_content is continuity-only)
    // (closure lokal asal `extractReasoningText`)
    fn extract_reasoning_text(item: &Value) -> String {
        if let Some(summary) = item.get("summary").and_then(|s| s.as_array()) {
            let txt = summary
                .iter()
                .map(|s| s.get("text").and_then(|t| t.as_str()).unwrap_or(""))
                .filter(|s| !s.is_empty())
                .collect::<Vec<_>>()
                .join("\n");
            if !txt.trim().is_empty() {
                return txt;
            }
        }
        if let Some(content) = item.get("content").and_then(|c| c.as_array()) {
            let txt = content
                .iter()
                .map(|c| c.get("text").and_then(|t| t.as_str()).unwrap_or(""))
                .filter(|s| !s.is_empty())
                .collect::<Vec<_>>()
                .join("\n");
            if !txt.trim().is_empty() {
                return txt;
            }
        }
        String::new()
    }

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
                let role_val = item.get("role").cloned().unwrap_or(Value::Null);
                let mut msg = json!({"role": role_val.clone(), "content": content});
                // Attach buffered reasoning to assistant turn (required by xiaomi-mimo + store=false continuity)
                if role_val.as_str() == Some(ROLE::ASSISTANT) {
                    if !pending_reasoning.is_empty() {
                        if let Value::Object(o) = &mut msg {
                            o.insert("reasoning_content".to_string(), json!(pending_reasoning.clone()));
                        }
                    }
                    if !pending_reasoning_encrypted.is_empty() {
                        if let Value::Object(o) = &mut msg {
                            o.insert("encrypted_content".to_string(), json!(pending_reasoning_encrypted.clone()));
                        }
                    }
                    pending_reasoning.clear();
                    pending_reasoning_encrypted.clear();
                } else {
                    pending_reasoning.clear();
                    pending_reasoning_encrypted.clear();
                }
                if let Some(msgs) = result_obj.get_mut("messages").and_then(|m| m.as_array_mut()) {
                    msgs.push(msg);
                }
            }
            Some(RESPONSES_ITEM::FUNCTION_CALL) | Some(RESPONSES_ITEM::CUSTOM_TOOL_CALL) => {
                let is_custom = item_type.as_deref() == Some(RESPONSES_ITEM::CUSTOM_TOOL_CALL);
                // Start or append to assistant message with tool_calls
                if current_assistant_msg.is_none() {
                    let mut m = json!({
                        "role": ROLE::ASSISTANT,
                        "content": Value::Null,
                        "tool_calls": []
                    });
                    if !pending_reasoning.is_empty() {
                        if let Value::Object(o) = &mut m {
                            o.insert("reasoning_content".to_string(), json!(pending_reasoning.clone()));
                        }
                    }
                    if !pending_reasoning_encrypted.is_empty() {
                        if let Value::Object(o) = &mut m {
                            o.insert("encrypted_content".to_string(), json!(pending_reasoning_encrypted.clone()));
                        }
                    }
                    pending_reasoning.clear();
                    pending_reasoning_encrypted.clear();
                    current_assistant_msg = Some(m);
                }
                // Skip items with empty/missing name — Codex/OpenAI reject nameless tool calls (#444)
                let name = item.get("name").and_then(|n| n.as_str()).unwrap_or("");
                if name.trim().is_empty() {
                    continue;
                }
                if is_custom {
                    custom_tool_names.insert(name.to_string());
                }
                let tool_input = if is_custom {
                    match item.get("input") {
                        Some(Value::String(s)) => s.clone(),
                        other => serde_json::to_string(&other.cloned().unwrap_or(Value::Null)).unwrap_or_default(),
                    }
                } else {
                    match item.get("arguments") {
                        Some(Value::String(s)) => s.clone(),
                        other => serde_json::to_string(&other.cloned().unwrap_or(Value::Null)).unwrap_or_else(|_| "{}".to_string()),
                    }
                };
                // JS: arguments: typeof toolInput === "string" ? toolInput : JSON.stringify(toolInput ?? {})
                let arguments = tool_input;
                if let Some(cur) = current_assistant_msg.as_mut() {
                    if let Some(tcs) = cur.get_mut("tool_calls").and_then(|t| t.as_array_mut()) {
                        tcs.push(json!({
                            "id": item.get("call_id").cloned().unwrap_or(Value::Null),
                            "type": OPENAI_BLOCK::FUNCTION,
                            "function": {
                                "name": item.get("name").cloned().unwrap_or(Value::Null),
                                "arguments": arguments
                            }
                        }));
                    }
                }
            }
            Some(RESPONSES_ITEM::FUNCTION_CALL_OUTPUT) | Some(RESPONSES_ITEM::CUSTOM_TOOL_CALL_OUTPUT) => {
                // Flush assistant message first if exists
                if let Some(m) = current_assistant_msg.take() {
                    if let Some(msgs) = result_obj.get_mut("messages").and_then(|m| m.as_array_mut()) {
                        msgs.push(m);
                    }
                }
                // Flush any pending tool results first
                if !pending_tool_results.is_empty() {
                    let pending = std::mem::take(&mut pending_tool_results);
                    if let Some(msgs) = result_obj.get_mut("messages").and_then(|m| m.as_array_mut()) {
                        msgs.extend(pending);
                    }
                }
                // Add tool result immediately
                let out = item.get("output").cloned().unwrap_or(Value::Null);
                let content = match &out {
                    Value::String(s) => Value::String(s.clone()),
                    other => Value::String(serde_json::to_string(other).unwrap_or_default()),
                };
                if let Some(msgs) = result_obj.get_mut("messages").and_then(|m| m.as_array_mut()) {
                    msgs.push(json!({
                        "role": ROLE::TOOL,
                        "tool_call_id": item.get("call_id").cloned().unwrap_or(Value::Null),
                        "content": content
                    }));
                }
            }
            Some(RESPONSES_ITEM::ADDITIONAL_TOOLS) => {
                if let Some(tools) = item.get("tools").and_then(|t| t.as_array()) {
                    additional_tools.extend(tools.iter().cloned());
                }
            }
            Some(RESPONSES_ITEM::REASONING) => {
                // Buffer reasoning text; attached to next assistant message/function_call.
                // Also stash encrypted_content so a later openai→responses hop can restore
                // the store=false continuity blob (Grok CLI / Codex multi-turn).
                let txt = extract_reasoning_text(item);
                if !txt.is_empty() {
                    if pending_reasoning.is_empty() {
                        pending_reasoning = txt;
                    } else {
                        pending_reasoning = format!("{pending_reasoning}\n{txt}");
                    }
                }
                if let Some(enc) = item.get("encrypted_content").and_then(|v| v.as_str()).filter(|s| !s.is_empty()) {
                    pending_reasoning_encrypted = enc.to_string();
                }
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

    // Convert tools format.
    // Responses API supports "hosted" tools (e.g. { type: "request_user_input" }) that carry no
    // explicit `name` field and cannot be represented as Chat Completions function declarations.
    // Filter them out to avoid sending nameless functionDeclarations to downstream providers
    // such as Gemini, which strictly validates function names.
    let mut response_tools: Vec<Value> = Vec::new();
    if let Some(t) = body.get("tools").and_then(|v| v.as_array()) {
        response_tools.extend(t.iter().cloned());
    }
    response_tools.extend(additional_tools);
    if !response_tools.is_empty() {
        let mut converted: Vec<Value> = Vec::new();
        for tool in &response_tools {
            // Already in Chat Completions format: { type: "function", function: { name, ... } }
            if tool.get("function").is_some_and(|f| !f.is_null()) {
                converted.push(tool.clone());
                continue;
            }
            // Responses API function/custom tool: { type, name, description, parameters|format }.
            let name = tool.get("name").and_then(|n| n.as_str()).unwrap_or("");
            if name.trim().is_empty() {
                continue;
            }
            if tool.get("type").and_then(|t| t.as_str()) == Some("custom") {
                custom_tool_names.insert(name.to_string());
                let format_hint = [
                    tool.get("format").and_then(|f| f.get("syntax")).and_then(|v| v.as_str()).unwrap_or(""),
                    tool.get("format").and_then(|f| f.get("definition")).and_then(|v| v.as_str()).unwrap_or(""),
                ]
                .iter()
                .filter(|s| !s.is_empty())
                .cloned()
                .collect::<Vec<_>>()
                .join("\n");
                let desc = str_or(tool.get("description"), "");
                let description = [desc, format_hint.as_str()]
                    .iter()
                    .filter(|s| !s.is_empty())
                    .cloned()
                    .collect::<Vec<_>>()
                    .join("\n\n");
                converted.push(json!({
                    "type": OPENAI_BLOCK::FUNCTION,
                    "function": {
                        "name": name,
                        "description": description,
                        "parameters": {
                            "type": "object",
                            "properties": {
                                "input": {
                                    "type": "string",
                                    "description": "Raw freeform input for this custom tool"
                                }
                            },
                            "required": ["input"],
                            "additionalProperties": false
                        }
                    }
                }));
                continue;
            }
            // Responses API function tool: { type: "function", name, description, parameters }
            // Only convert when a non-empty name is present; skip hosted tools without one.
            converted.push(json!({
                "type": OPENAI_BLOCK::FUNCTION,
                "function": {
                    "name": name,
                    "description": str_or(tool.get("description"), ""),
                    "parameters": normalize_tool_parameters(tool.get("parameters")),
                    "strict": tool.get("strict").cloned().unwrap_or(Value::Null)
                }
            }));
        }
        result_obj.insert("tools".to_string(), Value::Array(converted));
    }
    if !custom_tool_names.is_empty() {
        let mut names: Vec<Value> = custom_tool_names.iter().map(|s| json!(s)).collect();
        names.sort_by(|a, b| a.as_str().cmp(&b.as_str()));
        result_obj.insert("_customToolNames".to_string(), Value::Array(names));
    }

    // Cleanup Responses API specific fields
    // Map Responses-only max_output_tokens to Chat max_tokens (avoid leaking unknown field upstream)
    let max_output = result_obj.get("max_output_tokens").cloned().filter(|v| !v.is_null());
    if let Some(mot) = max_output {
        if !result_obj.contains_key("max_tokens") || result_obj.get("max_tokens").is_none_or(|v| v.is_null()) {
            result_obj.insert("max_tokens".to_string(), mot);
        }
        result_obj.remove("max_output_tokens");
    }

    result_obj.remove("input");
    result_obj.remove("instructions");
    result_obj.remove("include");
    result_obj.remove("prompt_cache_key");
    result_obj.remove("store");
    if let Some(effort) = result_obj.get("reasoning").and_then(|r| r.get("effort")).and_then(|v| v.as_str()).map(|s| s.to_string()) {
        result_obj.insert("reasoning_effort".to_string(), json!(effort));
    }
    result_obj.remove("reasoning");
    result_obj.remove("client_metadata");

    result
}

/// `extractInstructionsText(content)` (lokal openai-responses.js asal) —
/// Extract plain text from a system/developer message for Responses instructions.
fn extract_instructions_text(content: &Value) -> String {
    if let Some(s) = content.as_str() {
        return s.to_string();
    }
    if let Some(arr) = content.as_array() {
        return arr
            .iter()
            .map(|c| {
                if let Some(t) = c.get("text").and_then(|v| v.as_str()) {
                    return t.to_string();
                }
                if let Some(t) = c.get("content").and_then(|v| v.as_str()) {
                    return t.to_string();
                }
                String::new()
            })
            .filter(|s| !s.is_empty())
            .collect::<Vec<_>>()
            .join("\n");
    }
    String::new()
}

/// `normalizeToolParameters(params)` (lokal asal) — Ensure object schema always
/// has properties field (required by Codex Responses API).
fn normalize_tool_parameters(params: Option<&Value>) -> Value {
    match params {
        None | Some(Value::Null) => json!({"type": "object", "properties": {}}),
        Some(p) => {
            if p.get("type").and_then(|t| t.as_str()) == Some("object")
                && p.get("properties").is_none_or(|v| v.is_null())
            {
                let mut out = p.as_object().cloned().unwrap_or_default();
                out.insert("properties".to_string(), json!({}));
                Value::Object(out)
            } else {
                p.clone()
            }
        }
    }
}

/// `buildReasoningInputItem(msg)` (lokal asal) — Build a Responses `reasoning`
/// input item from Chat Completions assistant fields.
fn build_reasoning_input_item(msg: &Value) -> Option<Value> {
    if !msg.is_object() {
        return None;
    }
    let encrypted = [
        msg.get("encrypted_content").and_then(|v| v.as_str()).filter(|s| !s.is_empty()),
        msg.get("reasoning_encrypted_content").and_then(|v| v.as_str()).filter(|s| !s.is_empty()),
        msg.get("reasoning").and_then(|r| r.get("encrypted_content")).and_then(|v| v.as_str()).filter(|s| !s.is_empty()),
    ]
    .into_iter()
    .flatten()
    .next()
    .unwrap_or("")
    .to_string();

    let mut summary_text = String::new();
    if let Some(s) = msg.get("reasoning_content").and_then(|v| v.as_str()).filter(|s| !s.trim().is_empty()) {
        summary_text = s.to_string();
    } else if let Some(s) = msg.get("reasoning").and_then(|v| v.as_str()).filter(|s| !s.trim().is_empty()) {
        summary_text = s.to_string();
    } else if let Some(details) = msg.get("reasoning_details").and_then(|v| v.as_array()) {
        summary_text = details
            .iter()
            .map(|d| {
                if let Some(t) = d.get("text").and_then(|v| v.as_str()) {
                    return t.to_string();
                }
                if let Some(t) = d.get("content").and_then(|v| v.as_str()) {
                    return t.to_string();
                }
                String::new()
            })
            .filter(|s| !s.is_empty())
            .collect::<Vec<_>>()
            .join("\n");
    }

    if encrypted.is_empty() && summary_text.is_empty() {
        return None;
    }
    let mut item = Map::new();
    item.insert("type".to_string(), json!(RESPONSES_ITEM::REASONING));
    if !summary_text.is_empty() {
        item.insert(
            "summary".to_string(),
            json!([{"type": RESPONSES_ITEM::SUMMARY_TEXT, "text": summary_text}]),
        );
    }
    if !encrypted.is_empty() {
        item.insert("encrypted_content".to_string(), json!(encrypted));
    }
    Some(Value::Object(item))
}

/// `openaiToOpenAIResponsesRequest(model, body, stream, credentials)` —
/// Convert OpenAI Chat Completions to OpenAI Responses API format.
pub fn openai_to_openai_responses_request(
    model: &str,
    body: &Value,
    _stream: bool,
    _credentials: Option<&Value>,
) -> Value {
    // Body already in Responses API format (e.g. Cursor CLI calling /chat/completions with input[])
    if body.get("input").is_some_and(|v| !v.is_null()) {
        let mut out = body.clone();
        if let Value::Object(o) = &mut out {
            o.insert("model".to_string(), json!(model));
            o.insert("stream".to_string(), json!(true));
        }
        let has_mot = out.get("max_output_tokens").is_some_and(|v| !v.is_null());
        if !has_mot {
            let fallback = out
                .get("max_completion_tokens")
                .cloned()
                .filter(|v| !v.is_null())
                .or_else(|| out.get("max_tokens").cloned().filter(|v| !v.is_null()));
            if let Some(f) = fallback {
                if let Value::Object(o) = &mut out {
                    o.insert("max_output_tokens".to_string(), f);
                }
            }
        }
        if let Value::Object(o) = &mut out {
            o.remove("max_tokens");
            o.remove("max_completion_tokens");
        }
        return out;
    }

    let mut result = json!({
        "model": model,
        "input": [],
        "stream": true,
        "store": false
    });

    // Extract system message as instructions
    let mut has_system_message = false;
    let messages = body.get("messages").and_then(|m| m.as_array()).cloned().unwrap_or_default();

    let Some(result_obj) = result.as_object_mut() else { return result };
    for msg in &messages {
        let role = msg.get("role").and_then(|r| r.as_str()).unwrap_or("");
        if role == ROLE::SYSTEM || role == ROLE::DEVELOPER {
            // Use the first instruction-bearing message as instructions.
            // OpenAI recommends role="developer" for GPT-5/Codex as the system-level prompt.
            if !has_system_message {
                let text = extract_instructions_text(msg.get("content").unwrap_or(&Value::Null));
                result_obj.insert("instructions".to_string(), json!(text));
                has_system_message = true;
            }
            continue; // Skip instruction messages in input
        }

        // Convert user/assistant messages to input items
        if role == ROLE::USER || role == ROLE::ASSISTANT {
            // Multi-turn continuity for store=false Responses backends (Codex / Grok CLI):
            // re-emit a reasoning item before the assistant message when the chat-format
            // history carried reasoning text and/or encrypted_content from a prior turn.
            if role == ROLE::ASSISTANT {
                if let Some(reasoning_item) = build_reasoning_input_item(msg) {
                    if let Some(input) = result_obj.get_mut("input").and_then(|v| v.as_array_mut()) {
                        input.push(reasoning_item);
                    }
                }
            }

            let content_type = if role == ROLE::USER {
                RESPONSES_ITEM::INPUT_TEXT
            } else {
                RESPONSES_ITEM::OUTPUT_TEXT
            };
            let content: Vec<Value> = match msg.get("content") {
                Some(Value::String(s)) => vec![json!({"type": content_type, "text": s})],
                Some(Value::Array(parts)) => parts
                    .iter()
                    .map(|c| {
                        let ct = c.get("type").and_then(|t| t.as_str());
                        if ct == Some(OPENAI_BLOCK::TEXT) {
                            json!({"type": content_type, "text": c.get("text").cloned().unwrap_or(Value::Null)})
                        } else if ct == Some(OPENAI_BLOCK::IMAGE_URL) {
                            // Convert Chat Completions image_url → Responses API input_image
                            // Responses API expects: { type: "input_image", image_url: "<url string>" }
                            // Chat Completions sends: { type: "image_url", image_url: { url: "...", detail: "..." } }
                            let (url, detail) = match c.get("image_url") {
                                Some(Value::String(s)) => (s.clone(), "auto".to_string()),
                                Some(obj) => (
                                    obj.get("url").and_then(|u| u.as_str()).unwrap_or("").to_string(),
                                    obj.get("detail").and_then(|d| d.as_str()).unwrap_or("auto").to_string(),
                                ),
                                _ => (String::new(), "auto".to_string()),
                            };
                            json!({"type": RESPONSES_ITEM::INPUT_IMAGE, "image_url": url, "detail": detail})
                        } else if ct == Some(RESPONSES_ITEM::INPUT_IMAGE) {
                            c.clone()
                        } else {
                            // Serialize any unknown type (tool_use, tool_result, thinking, etc.) as text
                            let text = c
                                .get("text")
                                .cloned()
                                .filter(|v| !v.is_null())
                                .or_else(|| c.get("content").cloned().filter(|v| !v.is_null()))
                                .unwrap_or_else(|| c.clone());
                            let text_str = match &text {
                                Value::String(s) => s.clone(),
                                other => serde_json::to_string(other).unwrap_or_default(),
                            };
                            json!({"type": content_type, "text": text_str})
                        }
                    })
                    .collect(),
                _ => Vec::new(),
            };

            // Only push a message block if content is non-empty.
            // Assistant messages with only tool_calls have content: null — skip the
            // message block in that case; the tool_calls are pushed separately below.
            if !content.is_empty() {
                if let Some(input) = result_obj.get_mut("input").and_then(|v| v.as_array_mut()) {
                    input.push(json!({
                        "type": RESPONSES_ITEM::MESSAGE,
                        "role": role,
                        "content": content
                    }));
                }
            }
        }

        // Convert tool calls
        if role == ROLE::ASSISTANT && msg.get("tool_calls").is_some_and(|v| v.is_array()) {
            if let Some(tcs) = msg.get("tool_calls").and_then(|v| v.as_array()).cloned() {
                for tc in &tcs {
                    // Skip nameless calls — strict Responses upstreams reject them (#444)
                    let name = tc
                        .get("function")
                        .and_then(|f| f.get("name"))
                        .and_then(|n| n.as_str())
                        .unwrap_or("")
                        .trim();
                    if name.is_empty() {
                        continue;
                    }
                    let call_id = clamp_responses_call_id(tc.get("id").and_then(|v| v.as_str()));
                    let args = coerce_responses_arguments(
                        tc.get("function").and_then(|f| f.get("arguments")),
                    );
                    let name_slice: String = name.chars().take(MAX_TOOL_NAME_LEN).collect();
                    if let Some(input) = result_obj.get_mut("input").and_then(|v| v.as_array_mut()) {
                        input.push(json!({
                            "type": RESPONSES_ITEM::FUNCTION_CALL,
                            "call_id": call_id,
                            "name": name_slice,
                            "arguments": args
                        }));
                    }
                }
            }
        }

        // Convert tool results - output must be a string for Responses API
        if role == ROLE::TOOL {
            let call_id = clamp_responses_call_id(msg.get("tool_call_id").and_then(|v| v.as_str()));
            let output = coerce_responses_output(msg.get("content"));
            if let Some(input) = result_obj.get_mut("input").and_then(|v| v.as_array_mut()) {
                input.push(json!({
                    "type": RESPONSES_ITEM::FUNCTION_CALL_OUTPUT,
                    "call_id": call_id,
                    "output": output
                }));
            }
        }
    }

    // If no system message, leave instructions empty (will be filled by executor)
    if !has_system_message {
        result_obj.insert("instructions".to_string(), json!(""));
    }

    // Convert tools format
    if body.get("tools").is_some_and(|t| t.is_array()) {
        let tools = body.get("tools").and_then(|t| t.as_array()).cloned().unwrap_or_default();
        let mut converted: Vec<Value> = Vec::new();
        for tool in &tools {
            if tool.get("type").and_then(|t| t.as_str()) == Some(OPENAI_BLOCK::FUNCTION) {
                // Strict upstreams reject nameless/overlong tool declarations
                let name = tool
                    .get("function")
                    .and_then(|f| f.get("name"))
                    .and_then(|n| n.as_str())
                    .unwrap_or("")
                    .trim();
                if name.is_empty() {
                    continue;
                }
                let name_slice: String = name.chars().take(MAX_TOOL_NAME_LEN).collect();
                converted.push(json!({
                    "type": OPENAI_BLOCK::FUNCTION,
                    "name": name_slice,
                    "description": tool["function"]["description"].as_str().unwrap_or(""),
                    "parameters": normalize_tool_parameters(tool["function"].get("parameters")),
                    "strict": tool["function"]["strict"].clone()
                }));
            } else {
                converted.push(tool.clone());
            }
        }
        result_obj.insert("tools".to_string(), Value::Array(converted));
    }

    // Pass through other relevant fields
    if body.get("temperature").is_some_and(|v| !v.is_null()) {
        result_obj.insert("temperature".to_string(), body["temperature"].clone());
    }
    if body.get("max_output_tokens").is_some_and(|v| !v.is_null()) {
        result_obj.insert("max_output_tokens".to_string(), body["max_output_tokens"].clone());
    } else if body.get("max_completion_tokens").is_some_and(|v| !v.is_null()) {
        result_obj.insert("max_output_tokens".to_string(), body["max_completion_tokens"].clone());
    } else if body.get("max_tokens").is_some_and(|v| !v.is_null()) {
        result_obj.insert("max_output_tokens".to_string(), body["max_tokens"].clone());
    }
    if body.get("top_p").is_some_and(|v| !v.is_null()) {
        result_obj.insert("top_p".to_string(), body["top_p"].clone());
    }
    if body.get("reasoning").is_some_and(|v| !v.is_null()) {
        result_obj.insert("reasoning".to_string(), body["reasoning"].clone());
    }
    if body.get("reasoning_effort").is_some_and(|v| !v.is_null()) {
        result_obj.insert(
            "reasoning".to_string(),
            json!({"effort": body["reasoning_effort"].clone(), "summary": "auto"}),
        );
    }
    if body.get("service_tier").is_some_and(|v| !v.is_null()) {
        result_obj.insert("service_tier".to_string(), body["service_tier"].clone());
    }
    if body.get("prompt_cache_key").is_some_and(|v| !v.is_null()) {
        result_obj.insert("prompt_cache_key".to_string(), body["prompt_cache_key"].clone());
    }

    result
}

/// Registrasi pair ini (akhir file asal):
/// `register(FORMATS.OPENAI_RESPONSES, FORMATS.OPENAI, …)` dan
/// `register(FORMATS.OPENAI, FORMATS.OPENAI_RESPONSES, …)` (request fn saja).
pub fn register_openai_responses_request() {
    crate::open_sse_translator::register_request(
        FORMATS::OPENAI_RESPONSES,
        FORMATS::OPENAI,
        |model, body, stream, credentials, _opts| {
            openai_responses_to_openai_request(model, body, stream, credentials)
        },
    );
    crate::open_sse_translator::register_request(
        FORMATS::OPENAI,
        FORMATS::OPENAI_RESPONSES,
        |model, body, stream, credentials, _opts| {
            openai_to_openai_responses_request(model, body, stream, credentials)
        },
    );
}
