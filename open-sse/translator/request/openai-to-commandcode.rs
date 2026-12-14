//! Port dari 9router `open-sse/translator/request/openai-to-commandcode.js`
//! (260 baris).
//!
//! OpenAI → CommandCode request translator. Upstream `/alpha/generate`
//! schema (verified live with curl 2026-05-07):
//!  - params.system: STRING at top level (Anthropic-style; system messages
//!    NOT allowed in messages[])
//!  - params.messages[*].role ∈ {"user","assistant","tool"}
//!  - params.messages[*].content: Array of content blocks (NEVER a string)
//!  - image_url / image source → {type:"image", image:"data:...;base64,...", mimeType}
//!  - tool_use blocks (assistant): {type:"tool-call", toolCallId, toolName, input}
//!  - tool_result blocks (role=user): {type:"tool-result", toolCallId, toolName, output}
//!  - tools[*]: Anthropic plain {name, description, input_schema}
//
// Registrasi dilakukan eksplisit oleh
//! [`crate::open_sse_translator::init_translators`] via
//! [`register_openai_commandcode_request`] — akhir file asal:
//! `register(FORMATS.OPENAI, FORMATS.COMMANDCODE, openaiToCommandCodeRequest, null)`.

use std::collections::HashMap;

use serde_json::{json, Map, Value};

use crate::open_sse_translator::concerns_image::{encode_data_uri, parse_data_uri};
use crate::open_sse_translator::formats::FORMATS;
use crate::open_sse_translator::schema::{CLAUDE_BLOCK, OPENAI_BLOCK, ROLE};
use crate::open_sse_shared_command_code_headers::{
    command_code_working_dir, to_command_code_session_uuid,
};

const COMMAND_CODE_MAX_TOKENS: i64 = 64_000;

/// `flattenText(content)` asal.
fn flatten_text(content: Option<&Value>) -> String {
    match content {
        None | Some(Value::Null) => String::new(),
        Some(Value::String(s)) => s.clone(),
        Some(Value::Array(parts)) => {
            let mut out: Vec<String> = Vec::new();
            for part in parts {
                if let Value::String(s) = part {
                    out.push(s.clone());
                } else if let Some(text) = part.get("text").and_then(|v| v.as_str()) {
                    out.push(text.to_string());
                }
            }
            out.join("\n")
        }
        Some(other) => js_string(other),
    }
}

/// Koersi `String(v)` JS untuk skalar non-string pada `flattenText`.
fn js_string(value: &Value) -> String {
    match value {
        Value::String(s) => s.clone(),
        Value::Null => "null".to_string(),
        Value::Bool(b) => b.to_string(),
        Value::Number(n) => n.to_string(),
        Value::Array(a) => a
            .iter()
            .map(js_string)
            .collect::<Vec<_>>()
            .join(","),
        Value::Object(_) => "[object Object]".to_string(),
    }
}

/// `toNativeImageBlock(part)` asal.
fn to_native_image_block(part: &Value) -> Option<Value> {
    if !part.is_object() {
        return None;
    }
    let part_type = part.get("type").and_then(|v| v.as_str());

    if part_type == Some(OPENAI_BLOCK::IMAGE_URL) {
        let url = match part.get("image_url") {
            Some(Value::String(s)) => Some(s.clone()),
            Some(other) => other.get("url").and_then(|v| v.as_str()).map(|s| s.to_string()),
            None => None,
        };
        let (mime, base64) = parse_data_uri(url.as_deref())?;
        return Some(json!({
            "type": OPENAI_BLOCK::IMAGE,
            "image": encode_data_uri(&mime, &base64),
            "mimeType": mime,
            "mediaType": mime,
        }));
    }

    if part_type == Some(OPENAI_BLOCK::IMAGE) || part_type == Some(CLAUDE_BLOCK::IMAGE) {
        if let Some(image) = part.get("image").and_then(|v| v.as_str()) {
            if let Some(rest) = image.strip_prefix("data:") {
                let _ = rest;
                let parsed = parse_data_uri(Some(image));
                let mime = part
                    .get("mimeType")
                    .and_then(|v| v.as_str())
                    .or_else(|| parsed.as_ref().map(|(m, _)| m.as_str()))
                    .unwrap_or("image/png")
                    .to_string();
                return Some(json!({
                    "type": OPENAI_BLOCK::IMAGE,
                    "image": image,
                    "mimeType": mime,
                    "mediaType": mime,
                }));
            }
        }
        if let Some(source) = part.get("source") {
            if source.get("type").and_then(|v| v.as_str()) == Some("base64") {
                if let Some(data) = source.get("data").and_then(|v| v.as_str()) {
                    let mime = source
                        .get("media_type")
                        .and_then(|v| v.as_str())
                        .unwrap_or("image/png")
                        .to_string();
                    return Some(json!({
                        "type": OPENAI_BLOCK::IMAGE,
                        "image": encode_data_uri(&mime, data),
                        "mimeType": mime,
                        "mediaType": mime,
                    }));
                }
            }
        }
    }

    None
}

/// `toContentBlocks(content)` asal.
fn to_content_blocks(content: Option<&Value>) -> Vec<Value> {
    match content {
        None | Some(Value::Null) => vec![json!({"type": OPENAI_BLOCK::TEXT, "text": ""})],
        Some(Value::String(s)) => vec![json!({"type": OPENAI_BLOCK::TEXT, "text": s})],
        Some(Value::Array(parts)) => {
            let mut blocks: Vec<Value> = Vec::new();
            for part in parts {
                if let Value::String(s) = part {
                    blocks.push(json!({"type": OPENAI_BLOCK::TEXT, "text": s}));
                } else if part.is_object() {
                    if part.get("type").and_then(|v| v.as_str()) == Some(OPENAI_BLOCK::TEXT) {
                        if let Some(text) = part.get("text").and_then(|v| v.as_str()) {
                            blocks.push(json!({"type": OPENAI_BLOCK::TEXT, "text": text}));
                            continue;
                        }
                    }
                    if let Some(image) = to_native_image_block(part) {
                        blocks.push(image);
                    } else if let Some(text) = part.get("text").and_then(|v| v.as_str()) {
                        blocks.push(json!({"type": OPENAI_BLOCK::TEXT, "text": text}));
                    }
                }
            }
            if blocks.is_empty() {
                vec![json!({"type": OPENAI_BLOCK::TEXT, "text": ""})]
            } else {
                blocks
            }
        }
        Some(other) => vec![json!({"type": OPENAI_BLOCK::TEXT, "text": js_string(other)})],
    }
}

/// `safeParseJson(s)` asal (lokal file ini, bukan concerns/json).
fn safe_parse_json(value: Option<&Value>) -> Value {
    match value {
        None | Some(Value::Null) => json!({}),
        Some(Value::String(s)) => {
            let trimmed = s.trim();
            if trimmed.is_empty() {
                return json!({});
            }
            match serde_json::from_str::<Value>(trimmed) {
                Ok(parsed) if parsed.is_object() => parsed,
                Ok(parsed) => json!({"value": parsed}),
                Err(_) => json!({"raw": s}),
            }
        }
        Some(other) => other.clone(),
    }
}

/// `convertMessages(messages)` asal → `{messages, system}`.
fn convert_messages(messages: &[Value]) -> (Vec<Value>, String) {
    let out: Vec<Value> = Vec::new();
    let system_texts: Vec<String> = Vec::new();
    // Lookup toolCallId -> toolName across all assistant turns.
    let mut tool_call_id_to_name: HashMap<String, String> = HashMap::new();
    for m in messages {
        if m.get("role").and_then(|v| v.as_str()) == Some(ROLE::ASSISTANT) {
            if let Some(tool_calls) = m.get("tool_calls").and_then(|v| v.as_array()) {
                for tc in tool_calls {
                    let name = tc
                        .get("function")
                        .and_then(|f| f.get("name"))
                        .and_then(|v| v.as_str())
                        .filter(|s| !s.is_empty())
                        .or_else(|| tc.get("name").and_then(|v| v.as_str()).filter(|s| !s.is_empty()));
                    if let (Some(id), Some(name)) =
                        (tc.get("id").and_then(|v| v.as_str()), name)
                    {
                        tool_call_id_to_name.insert(id.to_string(), name.to_string());
                    }
                }
            }
        }
    }

    let mut out = out;
    let mut system_texts = system_texts;
    for m in messages {
        if m.is_null() {
            continue;
        }
        let role = m.get("role").and_then(|v| v.as_str()).unwrap_or("");

        if role == ROLE::SYSTEM {
            let t = flatten_text(m.get("content"));
            if !t.is_empty() {
                system_texts.push(t);
            }
            continue;
        }

        if role == ROLE::TOOL {
            let value = match m.get("content") {
                Some(Value::String(s)) => s.clone(),
                other => flatten_text(other),
            };
            let is_error = truthy(m.get("is_error")) || m.get("status").and_then(|v| v.as_str()) == Some("error");
            let tool_name = m
                .get("name")
                .and_then(|v| v.as_str())
                .filter(|s| !s.is_empty())
                .map(|s| s.to_string())
                .or_else(|| {
                    m.get("tool_call_id")
                        .and_then(|v| v.as_str())
                        .and_then(|id| tool_call_id_to_name.get(id).cloned())
                })
                .unwrap_or_else(|| "unknown".to_string());
            out.push(json!({
                "role": ROLE::TOOL,
                "content": [{
                    "type": "tool-result",
                    "toolCallId": m.get("tool_call_id").and_then(|v| v.as_str()).unwrap_or(""),
                    "toolName": tool_name,
                    "output": {"type": if is_error { "error-text" } else { "text" }, "value": value},
                }],
            }));
            continue;
        }

        if role == ROLE::ASSISTANT {
            let mut blocks: Vec<Value> = Vec::new();
            let rc = ["reasoning_content", "thought", "reasoning"]
                .iter()
                .find_map(|key| m.get(*key).and_then(|v| v.as_str()))
                .unwrap_or("");
            if !rc.is_empty() && !rc.trim().is_empty() {
                blocks.push(json!({"type": "reasoning", "text": rc}));
            }
            let text = flatten_text(m.get("content"));
            if !text.is_empty() {
                blocks.push(json!({"type": OPENAI_BLOCK::TEXT, "text": text}));
            }
            if let Some(tool_calls) = m.get("tool_calls").and_then(|v| v.as_array()) {
                for tc in tool_calls {
                    let function = tc.get("function");
                    let name = function
                        .and_then(|f| f.get("name"))
                        .and_then(|v| v.as_str())
                        .filter(|s| !s.is_empty())
                        .or_else(|| tc.get("name").and_then(|v| v.as_str()))
                        .unwrap_or("");
                    let arguments = function
                        .and_then(|f| f.get("arguments"))
                        .or_else(|| tc.get("input"));
                    blocks.push(json!({
                        "type": "tool-call",
                        "toolCallId": tc.get("id").and_then(|v| v.as_str()).unwrap_or(""),
                        "toolName": name,
                        "input": safe_parse_json(arguments),
                    }));
                }
            }
            out.push(json!({
                "role": ROLE::ASSISTANT,
                "content": if blocks.is_empty() {
                    vec![json!({"type": OPENAI_BLOCK::TEXT, "text": ""})]
                } else {
                    blocks
                },
            }));
            continue;
        }

        out.push(json!({
            "role": ROLE::USER,
            "content": to_content_blocks(m.get("content")),
        }));
    }

    (out, system_texts.join("\n\n"))
}

fn truthy(value: Option<&Value>) -> bool {
    matches!(value, Some(Value::Bool(true)))
}

/// `convertTools(tools)` asal.
fn convert_tools(tools: Option<&Value>) -> Option<Vec<Value>> {
    let tools = tools.and_then(|v| v.as_array())?;
    if tools.is_empty() {
        return None;
    }
    let mut result: Vec<Value> = Vec::new();
    for t in tools {
        if t.is_null() {
            continue;
        }
        if t.get("type").and_then(|v| v.as_str()) == Some(OPENAI_BLOCK::FUNCTION) {
            if let Some(function) = t.get("function") {
                result.push(json!({
                    "name": function.get("name").cloned().unwrap_or(Value::Null),
                    "description": function.get("description").cloned().unwrap_or(Value::Null),
                    "input_schema": function.get("parameters").cloned()
                        .unwrap_or_else(|| json!({"type": "object"})),
                }));
                continue;
            }
        }
        let has_name = t.get("name").and_then(|v| v.as_str()).is_some_and(|s| !s.is_empty());
        if has_name && (t.get("input_schema").is_some() || t.get("parameters").is_some()) {
            result.push(json!({
                "name": t.get("name").cloned().unwrap_or(Value::Null),
                "description": t.get("description").cloned().unwrap_or(Value::Null),
                "input_schema": t.get("input_schema").cloned()
                    .or_else(|| t.get("parameters").cloned())
                    .unwrap_or(Value::Null),
            }));
        }
    }
    if result.is_empty() {
        None
    } else {
        Some(result)
    }
}

/// `openaiToCommandCodeRequest(model, body, stream, credentials)` asal.
pub fn openai_to_command_code_request(
    model: &str,
    body: &Value,
    stream: bool,
    credentials: Option<&Value>,
) -> Value {
    let messages = body
        .get("messages")
        .and_then(|v| v.as_array())
        .cloned()
        .unwrap_or_default();
    let (messages, system) = convert_messages(&messages);

    let max_tokens = body
        .get("max_tokens")
        .or_else(|| body.get("max_output_tokens"))
        .cloned()
        .unwrap_or_else(|| Value::from(COMMAND_CODE_MAX_TOKENS));
    let temperature = body
        .get("temperature")
        .cloned()
        .unwrap_or_else(|| Value::from(0.3));

    let mut params = Map::new();
    params.insert("model".to_string(), Value::String(model.to_string()));
    params.insert("messages".to_string(), Value::Array(messages));
    params.insert("stream".to_string(), Value::Bool(stream));
    params.insert("max_tokens".to_string(), max_tokens);
    params.insert("temperature".to_string(), temperature);

    if !system.is_empty() {
        params.insert("system".to_string(), Value::String(system));
    }

    if let Some(tools) = convert_tools(body.get("tools")) {
        params.insert("tools".to_string(), Value::Array(tools));
    }
    if let Some(top_p) = body.get("top_p") {
        if !top_p.is_null() {
            params.insert("top_p".to_string(), top_p.clone());
        }
    }

    // Reasoning effort if specified by client (Claude effort or OpenAI reasoning_effort)
    let effort = body
        .get("reasoning_effort")
        .or_else(|| body.get("output_config").and_then(|v| v.get("effort")))
        .or_else(|| {
            body.get("reasoning")
                .filter(|v| v.is_object())
                .and_then(|v| v.get("effort"))
        });
    if let Some(effort) = effort.and_then(|v| v.as_str()) {
        if !effort.is_empty() {
            params.insert(
                "reasoning_effort".to_string(),
                Value::String(effort.to_string()),
            );
        }
    }

    let today = chrono::Utc::now().format("%Y-%m-%d").to_string();

    let client_session_id = credentials
        .and_then(|c| c.get("_clientSessionId"))
        .and_then(|v| v.as_str());

    json!({
        // Conversation-stable (session captured by translateRequest); the executor reuses it as x-session-id.
        "threadId": to_command_code_session_uuid(client_session_id),
        "memory": Value::Null,
        "taste": Value::Null,
        "skills": Value::Null,
        "permissionMode": "standard",
        "config": {
            "workingDir": command_code_working_dir(),
            "date": today,
            "environment": std::env::consts::OS,
            "structure": [],
            "isGitRepo": false,
            "currentBranch": "",
            "mainBranch": "",
            "gitStatus": "",
            "recentCommits": [],
        },
        "params": Value::Object(params),
    })
}

/// Registrasi pair persis akhir file asal.
pub fn register_openai_commandcode_request() {
    crate::open_sse_translator::register_request(
        FORMATS::OPENAI,
        FORMATS::COMMANDCODE,
        |model, body, stream, credentials, _options| {
            openai_to_command_code_request(model, body, stream, credentials)
        },
    );
}

pub fn module_name() -> &'static str {
    "open-sse/translator/request/openai-to-commandcode.js"
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn converts_system_tool_and_assistant() {
        let body = json!({
            "messages": [
                {"role": "system", "content": "Be terse."},
                {"role": "user", "content": "Run it."},
                {"role": "assistant", "content": "", "tool_calls": [
                    {"id": "c1", "type": "function", "function": {"name": "bash", "arguments": "{\"command\":\"ls\"}"}}
                ]},
                {"role": "tool", "tool_call_id": "c1", "content": "file.txt"}
            ],
            "tools": [
                {"type": "function", "function": {"name": "bash", "description": "shell", "parameters": {"type": "object", "properties": {"command": {"type": "string"}}}}}
            ],
            "temperature": 0.7
        });
        let out = openai_to_command_code_request("cmd-model", &body, true, None);
        let params = &out["params"];
        assert_eq!(params["system"], "Be terse.");
        assert_eq!(params["model"], "cmd-model");
        assert_eq!(params["stream"], true);
        assert_eq!(params["max_tokens"], 64000);
        assert_eq!(params["temperature"], 0.7);

        let messages = params["messages"].as_array().unwrap();
        assert_eq!(messages.len(), 3);
        // user content blocks never string
        assert_eq!(messages[0]["content"][0]["type"], "text");
        // assistant tool-call block
        let assistant = &messages[1];
        assert_eq!(assistant["role"], "assistant");
        assert_eq!(assistant["content"][0]["type"], "tool-call");
        assert_eq!(assistant["content"][0]["toolName"], "bash");
        assert_eq!(assistant["content"][0]["input"]["command"], "ls");
        // tool result resolves name via lookup map
        let tool = &messages[2];
        assert_eq!(tool["content"][0]["type"], "tool-result");
        assert_eq!(tool["content"][0]["toolName"], "bash");
        assert_eq!(tool["content"][0]["output"]["value"], "file.txt");

        assert_eq!(params["tools"][0]["name"], "bash");
        assert_eq!(params["tools"][0]["input_schema"]["type"], "object");
        assert_eq!(out["permissionMode"], "standard");
        assert!(out["threadId"].as_str().is_some_and(|s| !s.is_empty()));
    }

    #[test]
    fn image_and_defaults() {
        let body = json!({
            "messages": [
                {"role": "user", "content": [
                    {"type": "image_url", "image_url": {"url": "data:image/png;base64,AAA"}}
                ]}
            ]
        });
        let out = openai_to_command_code_request("m", &body, false, Some(&json!({"_clientSessionId": "sess-1"})));
        let block = &out["params"]["messages"][0]["content"][0];
        assert_eq!(block["type"], "image");
        assert_eq!(block["mimeType"], "image/png");
        assert!(block["image"].as_str().unwrap().starts_with("data:image/png;base64,"));
        assert_eq!(out["params"]["stream"], false);
    }
}
