//! Port dari 9router `open-sse/translator/request/claude-to-openai.js`.
//! Translator: Claude Messages API -> OpenAI Chat Completions (request side).
//! Mapping nama JS->Rust: `claudeToOpenAIRequest` -> `claude_to_open_ai_request`,
//! `convertClaudeMessage` -> `convert_claude_message`,
//! `convertToolChoice` -> `convert_tool_choice`,
//! `fixMissingToolResponsesOpenAI` -> `fix_missing_tool_responses_open_ai`,
//! `systemReminderText` -> `system_reminder_text`.
//!
//! Registrasi dilakukan eksplisit oleh [`super::super::init_translators`]
//! via [`register_claude_openai_request`] (`register` di akhir file asal).
//!
//! ponytail: `encodeDataUri` diport lokal sebagai fn privat di pairing file
//! ini dari `open-sse/translator/concerns/image.js:2-4` (file concerns/image
//! belum diport utuh — `fetchImageAsBase64`/`isPrivateIp`/`resolvePinnedIps`/
//! `detectImageMime` tidak ikut). Upgrade path: ganti dengan import
//! `concerns_image::encode_data_uri` saat file itu diport.
//!
//! Perbedaan yang dipaksa bahasa: `opts.preserveCacheControl` menjadi field
//! [`TranslationOptions::preserve_cache_control`]; nilai `undefined` JS
//! (mis. `block.text` hilang) menjadi `Value::Null`.

use serde_json::{json, Map, Value};

use crate::open_sse_translator::concerns_message::{
    collapse_text_parts, strip_anthropic_billing_header,
};
use crate::open_sse_translator::formats::max_tokens::adjust_max_tokens;
use crate::open_sse_translator::formats::FORMATS;
use crate::open_sse_translator::schema::{CLAUDE_BLOCK, OPENAI_BLOCK, ROLE};
use crate::open_sse_translator::TranslationOptions;

/// JS truthiness untuk `Value`: object/array truthy walau kosong; string
/// kosong, angka 0, false, null falsy.
fn js_truthy(v: &Value) -> bool {
    match v {
        Value::Null => false,
        Value::Bool(b) => *b,
        Value::Number(n) => n.as_f64().is_some_and(|f| f != 0.0),
        Value::String(s) => !s.is_empty(),
        Value::Array(_) | Value::Object(_) => true,
    }
}

fn js_truthy_opt(v: Option<&Value>) -> bool {
    v.is_some_and(js_truthy)
}

/// Koersi template literal JS `${v}` (`undefined` bila key tidak ada).
fn js_template(v: Option<&Value>) -> String {
    match v {
        None => "undefined".to_string(),
        Some(Value::Null) => "null".to_string(),
        Some(Value::Bool(b)) => b.to_string(),
        Some(Value::Number(n)) => match n.as_i64().or_else(|| n.as_u64().map(|u| u as i64)) {
            Some(i) => i.to_string(),
            None => n.to_string(),
        },
        Some(Value::String(s)) => s.clone(),
        Some(Value::Array(a)) => a
            .iter()
            .map(|e| match e {
                Value::Null => String::new(),
                other => js_template(Some(other)),
            })
            .collect::<Vec<_>>()
            .join(","),
        Some(Value::Object(_)) => "[object Object]".to_string(),
    }
}

/// ponytail: `encodeDataUri(mimeType, base64)` dari
/// `open-sse/translator/concerns/image.js:2-4` — implementasi lokal identik
/// (murni trivial, tanpa fetch/SSRF guard). Upgrade path: pindahkan ke
/// `concerns/image.rs` saat diport.
fn encode_data_uri(mime_type: Option<&Value>, base64: Option<&Value>) -> String {
    format!("data:{};base64,{}", js_template(mime_type), js_template(base64))
}

fn json_stringify(v: &Value) -> String {
    serde_json::to_string(v).unwrap_or_default()
}

fn type_is(v: &Value, expected: &str) -> bool {
    v.get("type").and_then(|t| t.as_str()) == Some(expected)
}

/// `claudeToOpenAIRequest(model, body, stream, credentials, opts = {})` —
/// Convert Claude request to OpenAI format.
pub fn claude_to_open_ai_request(
    model: &str,
    body: &Value,
    stream: bool,
    _credentials: Option<&Value>,
    opts: &TranslationOptions,
) -> Value {
    let mut result = Map::new();
    result.insert("model".to_string(), json!(model));
    result.insert("messages".to_string(), Value::Array(Vec::new()));
    result.insert("stream".to_string(), json!(stream));

    // Max tokens
    if js_truthy_opt(body.get("max_tokens")) {
        result.insert(
            "max_tokens".to_string(),
            json!(adjust_max_tokens(body, None)),
        );
    }

    // Temperature
    if let Some(temperature) = body.get("temperature") {
        result.insert("temperature".to_string(), temperature.clone());
    }

    let mut messages: Vec<Value> = Vec::new();

    // System message
    if js_truthy_opt(body.get("system")) {
        let system = body.get("system").unwrap();
        let system_content: Value =
            if opts.preserve_cache_control
                && system
                    .as_array()
                    .is_some_and(|arr| arr.iter().any(|s| js_truthy_opt(s.get("cache_control"))))
            {
                let system_arr = system.as_array().unwrap();
                let mut system_parts: Vec<Value> = Vec::new();
                for block in system_arr {
                    let text = strip_anthropic_billing_header(
                        block.get("text").and_then(|t| t.as_str()),
                    );
                    if !text.is_empty() {
                        let mut part = Map::new();
                        part.insert("type".to_string(), json!(OPENAI_BLOCK::TEXT));
                        part.insert("text".to_string(), json!(text));
                        if js_truthy_opt(block.get("cache_control")) {
                            part.insert(
                                "cache_control".to_string(),
                                block.get("cache_control").unwrap().clone(),
                            );
                        }
                        system_parts.push(Value::Object(part));
                    } else if js_truthy_opt(block.get("cache_control")) && !system_parts.is_empty()
                    {
                        // Removing a billing-only block must not remove its prefix cache boundary.
                        let cache_control = block.get("cache_control").unwrap().clone();
                        if let Some(last) = system_parts.last_mut() {
                            if let Value::Object(o) = last {
                                o.insert("cache_control".to_string(), cache_control);
                            }
                        }
                    }
                }
                if system_parts
                    .iter()
                    .any(|s| js_truthy_opt(s.get("cache_control")))
                {
                    Value::Array(system_parts)
                } else {
                    Value::String(
                        system_parts
                            .iter()
                            .filter_map(|s| s.get("text").and_then(|t| t.as_str()))
                            .collect::<Vec<_>>()
                            .join("\n"),
                    )
                }
            } else if let Some(system_arr) = system.as_array() {
                Value::String(
                    system_arr
                        .iter()
                        .map(|s| {
                            strip_anthropic_billing_header(s.get("text").and_then(|t| t.as_str()))
                        })
                        .filter(|t| !t.is_empty())
                        .collect::<Vec<_>>()
                        .join("\n"),
                )
            } else {
                Value::String(strip_anthropic_billing_header(system.as_str()))
            };

        let has_content = match &system_content {
            Value::Array(a) => !a.is_empty(),
            Value::String(s) => !s.is_empty(),
            _ => false,
        };
        if has_content {
            messages.push(json!({"role": ROLE::SYSTEM, "content": system_content}));
        }
    }

    // Convert messages
    if let Some(body_messages) = body.get("messages").and_then(|m| m.as_array()) {
        for msg in body_messages {
            for converted in convert_claude_message(msg, opts) {
                messages.push(converted);
            }
        }
    }

    // Fix missing tool responses - OpenAI requires every tool_call to have a response.
    // Local variant: scans contiguous tool replies + inserts "[No response received]"
    // (distinct from the global immediate-next check in concerns/toolCall, runs on the openai leg).
    fix_missing_tool_responses_open_ai(&mut messages);

    result.insert("messages".to_string(), Value::Array(messages));

    // Tools
    if body
        .get("tools")
        .is_some_and(|t| js_truthy(t) && t.is_array())
    {
        let tools = body.get("tools").and_then(|t| t.as_array()).unwrap();
        let converted: Vec<Value> = tools
            .iter()
            .map(|tool| {
                let description = match tool.get("description") {
                    Some(v) if js_truthy(v) => js_template(Some(v)),
                    _ => String::new(),
                };
                let parameters = match tool.get("input_schema") {
                    Some(v) if js_truthy(v) => v.clone(),
                    _ => json!({"type": "object", "properties": {}}),
                };
                json!({
                    "type": OPENAI_BLOCK::FUNCTION,
                    "function": {
                        "name": tool.get("name").cloned().unwrap_or(Value::Null),
                        "description": description,
                        "parameters": parameters
                    }
                })
            })
            .collect();
        result.insert("tools".to_string(), Value::Array(converted));
    }

    // Tool choice
    if js_truthy_opt(body.get("tool_choice")) {
        result.insert(
            "tool_choice".to_string(),
            convert_tool_choice(body.get("tool_choice").unwrap()),
        );
    }

    if let Some(effort) = body.get("reasoning_effort") {
        result.insert("reasoning_effort".to_string(), effort.clone());
    } else if let Some(effort) = body.get("output_config").and_then(|c| c.get("effort")) {
        result.insert("reasoning_effort".to_string(), effort.clone());
    } else if let Some(effort) = body.get("reasoning").and_then(|c| c.get("effort")) {
        result.insert("reasoning_effort".to_string(), effort.clone());
    }

    if let Some(reasoning) = body.get("reasoning") {
        result.insert("reasoning".to_string(), reasoning.clone());
    }

    Value::Object(result)
}

/// `fixMissingToolResponsesOpenAI(messages)` — Fix missing tool responses -
/// add empty responses for tool_calls without responses.
fn fix_missing_tool_responses_open_ai(messages: &mut Vec<Value>) {
    let mut i = 0;
    while i < messages.len() {
        let msg = &messages[i];
        let is_assistant = msg.get("role").and_then(|r| r.as_str()) == Some(ROLE::ASSISTANT);
        let tool_calls = if is_assistant {
            msg.get("tool_calls").and_then(|t| t.as_array())
        } else {
            None
        };
        let Some(tool_calls) = tool_calls.filter(|t| !t.is_empty()) else {
            i += 1;
            continue;
        };
        let tool_call_ids: Vec<Value> = tool_calls
            .iter()
            .map(|tc| tc.get("id").cloned().unwrap_or(Value::Null))
            .collect();

        // Collect all tool response IDs that IMMEDIATELY follow this assistant message
        let mut responded_ids: Vec<Value> = Vec::new();
        let mut insert_position = i + 1;
        for j in (i + 1)..messages.len() {
            let next_msg = &messages[j];
            if next_msg.get("role").and_then(|r| r.as_str()) == Some(ROLE::TOOL)
                && js_truthy_opt(next_msg.get("tool_call_id"))
            {
                responded_ids.push(next_msg.get("tool_call_id").unwrap().clone());
                insert_position = j + 1;
            } else {
                break;
            }
        }

        // Find missing responses and insert them
        let missing_ids: Vec<Value> = tool_call_ids
            .into_iter()
            .filter(|id| !responded_ids.contains(id))
            .collect();

        if !missing_ids.is_empty() {
            let missing_count = missing_ids.len();
            for (k, id) in missing_ids.into_iter().enumerate() {
                messages.insert(
                    insert_position + k,
                    json!({
                        "role": ROLE::TOOL,
                        "tool_call_id": id,
                        "content": "[No response received]"
                    }),
                );
            }
            i = insert_position + missing_count - 1;
        }
        i += 1;
    }
}

/// `systemReminderText(content)` — Wrap mid-conversation system text so it
/// ends as a user turn (avoids Anthropic prefill 400). Uses <instructions>
/// tags that Claude models treat as authoritative directives.
fn system_reminder_text(content: &Value) -> String {
    let parts: Vec<String> = match content {
        Value::Array(arr) => arr
            .iter()
            .filter(|c| type_is(c, CLAUDE_BLOCK::TEXT))
            .map(|c| c.get("text").and_then(|t| t.as_str()).unwrap_or("").to_string())
            .collect(),
        Value::String(s) => vec![s.clone()],
        _ => vec![String::new()],
    };
    let text = parts
        .into_iter()
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join("\n");
    if text.trim().is_empty() {
        return String::new();
    }
    format!("<instructions>\n{text}\n</instructions>")
}

/// `convertClaudeMessage(msg, opts = {})` — Convert single Claude message -
/// returns single message or array of messages (di Rust: Vec selalu).
fn convert_claude_message(msg: &Value, opts: &TranslationOptions) -> Vec<Value> {
    // Some clients send content as a single block object; normalize to the
    // one-element array every branch below (the system-reminder fold included)
    // expects. Must run BEFORE the role branch: systemReminderText only reads
    // arrays and strings, so a bare-object system turn was dropped outright.
    let content_owned: Value = match msg.get("content") {
        Some(v @ Value::Object(_)) => Value::Array(vec![v.clone()]),
        Some(v) => v.clone(),
        None => Value::Null,
    };

    let msg_role = msg.get("role").and_then(|r| r.as_str());

    // Mid-conversation system message -> user (per Anthropic placement rules)
    if msg_role == Some(ROLE::SYSTEM) {
        let text = system_reminder_text(&content_owned);
        return if text.is_empty() {
            Vec::new()
        } else {
            vec![json!({"role": ROLE::USER, "content": text})]
        };
    }

    let role = if msg_role == Some(ROLE::USER) || msg_role == Some(ROLE::TOOL) {
        ROLE::USER
    } else {
        ROLE::ASSISTANT
    };

    // Simple string content
    if let Value::String(s) = &content_owned {
        return vec![json!({"role": role, "content": s})];
    }

    // Array content
    if let Value::Array(blocks) = &content_owned {
        let mut parts: Vec<Value> = Vec::new();
        let mut tool_calls: Vec<Value> = Vec::new();
        let mut tool_results: Vec<Value> = Vec::new();

        for block in blocks {
            match block.get("type").and_then(|t| t.as_str()) {
                Some(CLAUDE_BLOCK::TEXT) => {
                    let mut part = Map::new();
                    part.insert("type".to_string(), json!(OPENAI_BLOCK::TEXT));
                    part.insert(
                        "text".to_string(),
                        block.get("text").cloned().unwrap_or(Value::Null),
                    );
                    if opts.preserve_cache_control && js_truthy_opt(block.get("cache_control")) {
                        part.insert(
                            "cache_control".to_string(),
                            block.get("cache_control").unwrap().clone(),
                        );
                    }
                    parts.push(Value::Object(part));
                }

                Some(CLAUDE_BLOCK::IMAGE) => {
                    let source = block.get("source");
                    if source.and_then(|s| s.get("type")).and_then(|t| t.as_str())
                        == Some("base64")
                    {
                        let source = source.unwrap();
                        parts.push(json!({
                            "type": OPENAI_BLOCK::IMAGE_URL,
                            "image_url": {
                                "url": encode_data_uri(source.get("media_type"), source.get("data"))
                            }
                        }));
                    }
                }

                Some(CLAUDE_BLOCK::TOOL_USE) => {
                    let arguments = match block.get("input").filter(|v| js_truthy(v)) {
                        Some(input) => json_stringify(input),
                        None => "{}".to_string(),
                    };
                    tool_calls.push(json!({
                        "id": block.get("id").cloned().unwrap_or(Value::Null),
                        "type": OPENAI_BLOCK::FUNCTION,
                        "function": {
                            "name": block.get("name").cloned().unwrap_or(Value::Null),
                            "arguments": arguments
                        }
                    }));
                }

                Some(CLAUDE_BLOCK::TOOL_RESULT) => {
                    let mut result_content = String::new();
                    let mut result_images: Vec<Value> = Vec::new();
                    let block_content = block.get("content");
                    match block_content {
                        Some(Value::String(s)) => {
                            result_content = s.clone();
                        }
                        Some(Value::Array(inner)) => {
                            for c in inner {
                                if type_is(c, CLAUDE_BLOCK::IMAGE)
                                    && c.get("source").and_then(|s| s.get("type")).and_then(|t| t.as_str())
                                        == Some("base64")
                                {
                                    let source = c.get("source").unwrap();
                                    result_images.push(json!({
                                        "type": OPENAI_BLOCK::IMAGE_URL,
                                        "image_url": {
                                            "url": encode_data_uri(
                                                source.get("media_type"),
                                                source.get("data")
                                            )
                                        }
                                    }));
                                }
                            }
                            let text_only: Vec<&Value> = inner
                                .iter()
                                .filter(|c| type_is(c, CLAUDE_BLOCK::TEXT))
                                .collect();
                            let joined = text_only
                                .iter()
                                .map(|c| c.get("text").and_then(|t| t.as_str()).unwrap_or(""))
                                .collect::<Vec<_>>()
                                .join("\n");
                            result_content = if !joined.is_empty() {
                                joined
                            } else if !result_images.is_empty() {
                                String::new()
                            } else {
                                json_stringify(block_content.unwrap())
                            };
                        }
                        Some(other) if js_truthy(other) => {
                            result_content = json_stringify(other);
                        }
                        _ => {}
                    }

                    tool_results.push(json!({
                        "role": ROLE::TOOL,
                        "tool_call_id": block.get("tool_use_id").cloned().unwrap_or(Value::Null),
                        "content": result_content
                    }));
                    // The OpenAI tool role is text-only, so a screenshot or any other image a
                    // tool returned would otherwise vanish. Hand it to the model in the user
                    // turn that follows the tool messages, tagged with the call it came from.
                    if !result_images.is_empty() {
                        parts.push(json!({
                            "type": OPENAI_BLOCK::TEXT,
                            "text": format!(
                                "[Image from tool result {}]",
                                js_template(block.get("tool_use_id"))
                            )
                        }));
                        parts.extend(result_images);
                    }
                }

                _ => {}
            }
        }

        // If has tool results, return array of tool messages
        if !tool_results.is_empty() {
            if !parts.is_empty() {
                let mut out = tool_results;
                out.push(json!({
                    "role": ROLE::USER,
                    "content": collapse_text_parts(&parts, opts.preserve_cache_control)
                }));
                return out;
            }
            return tool_results;
        }

        // If has tool calls, return assistant message with tool_calls
        if !tool_calls.is_empty() {
            let mut result = Map::new();
            result.insert("role".to_string(), json!(ROLE::ASSISTANT));
            if !parts.is_empty() {
                result.insert(
                    "content".to_string(),
                    collapse_text_parts(&parts, opts.preserve_cache_control),
                );
            }
            result.insert("tool_calls".to_string(), Value::Array(tool_calls));
            return vec![Value::Object(result)];
        }

        // Return content
        if !parts.is_empty() {
            return vec![json!({
                "role": role,
                "content": collapse_text_parts(&parts, opts.preserve_cache_control)
            })];
        }

        // Empty content array
        if blocks.is_empty() {
            return vec![json!({"role": role, "content": ""})];
        }
    }

    Vec::new()
}

/// `convertToolChoice(choice)` — Convert tool choice.
fn convert_tool_choice(choice: &Value) -> Value {
    if !js_truthy(choice) {
        return json!("auto");
    }
    if let Value::String(_) = choice {
        return choice.clone();
    }

    match choice.get("type").and_then(|t| t.as_str()) {
        Some("auto") => json!("auto"),
        Some("any") => json!("required"),
        Some("tool") => json!({
            "type": OPENAI_BLOCK::FUNCTION,
            "function": {"name": choice.get("name").cloned().unwrap_or(Value::Null)}
        }),
        _ => json!("auto"),
    }
}

/// Registrasi pair ini (akhir file asal):
/// `register(FORMATS.CLAUDE, FORMATS.OPENAI, claudeToOpenAIRequest, null)`.
pub fn register_claude_openai_request() {
    crate::open_sse_translator::register_request(
        FORMATS::CLAUDE,
        FORMATS::OPENAI,
        |model, body, stream, credentials, opts| {
            claude_to_open_ai_request(model, body, stream, credentials, opts)
        },
    );
}
