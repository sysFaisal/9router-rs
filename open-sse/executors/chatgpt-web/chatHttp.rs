//! Port dari 9router `open-sse/executors/chatgpt-web/chatHttp.js` (279 baris).
//!
//! Chat HTTP biasa: sentinel -> `/f/conversation/prepare` ->
//! `/f/conversation` SSE -> poll dokumen sampai `is_complete`.
//! Tool calling memakai kontrak prompt `<tool>` bersama
//! (`translator/webTools.rs`); modul ini hanya memiliki format wire.
//!
//!ponytail: `prepare_tool_messages` dari `open_sse_translator::web_tools`
//! dipakai langsung. `signal` tidak dibawa (konvensi port); timeout
//! per-fetch via `tokio::time::timeout`.

#![allow(dead_code)]

use std::time::{SystemTime, UNIX_EPOCH};

use futures_util::StreamExt;
use serde_json::{json, Value as JsonValue};

use super::sentinel::fetch_sentinel_headers;
use crate::open_sse_translator::web_tools::prepare_tool_messages;

/// `SSE_DEADLINE_MS` asal.
pub const SSE_DEADLINE_MS: u64 = 120_000;
/// `POLL_INTERVAL_MS` asal.
pub const POLL_INTERVAL_MS: u64 = 1_500;
/// `POLL_TIMEOUT_MS` asal.
pub const POLL_TIMEOUT_MS: u64 = 180_000;
/// `MAX_SSE_BYTES` asal.
pub const MAX_SSE_BYTES: usize = 16 * 1024 * 1024;

/// `TOOL_ORDER` asal.
pub const TOOL_ORDER: &str =
    "Respond with ONLY <tool> blocks, one per line. No prose, no code fences, no explanation before or after the blocks.";
/// `TOOL_LEAD` asal.
pub const TOOL_LEAD: &str =
    "Use the client tools provided below. Do not answer with prose when a tool is needed.";

fn now_ms() -> u128 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0)
}

fn new_uuid() -> String {
    uuid::Uuid::new_v4().to_string()
}

/// Error berstatus asal (`Object.assign(new Error(...), {status})`).
#[derive(Debug, Clone)]
pub struct ChatHttpError {
    pub message: String,
    pub status: u16,
    pub code: Option<String>,
}

impl ChatHttpError {
    pub fn new(message: impl Into<String>, status: u16) -> Self {
        ChatHttpError {
            message: message.into(),
            status,
            code: None,
        }
    }
    fn with_code(status: u16, message: impl Into<String>, code: &str) -> Self {
        ChatHttpError {
            message: message.into(),
            status,
            code: Some(code.to_string()),
        }
    }
}

impl std::fmt::Display for ChatHttpError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.message)
    }
}

impl std::error::Error for ChatHttpError {}

/// `withToolOrder(prompt, hasTools, messages)` asal.
fn with_tool_order(prompt: &str, has_tools: bool, messages: &[JsonValue]) -> String {
    if !has_tools {
        return prompt.to_string();
    }
    let has_tool_results = messages
        .iter()
        .any(|m| m.get("role").and_then(JsonValue::as_str).unwrap_or("").to_lowercase() == "tool");
    if has_tool_results {
        prompt.to_string()
    } else {
        format!("{}\n\n{}\n\n{}", TOOL_LEAD, prompt, TOOL_ORDER)
    }
}

async fn fetch_with_timeout(
    url: &str,
    method: &str,
    headers: &[(String, String)],
    body: Option<&str>,
    timeout_ms: u64,
) -> Result<reqwest::Response, String> {
    let client = reqwest::Client::new();
    let mut request = match method {
        "POST" => client.post(url),
        _ => client.get(url),
    };
    for (k, v) in headers {
        request = request.header(k.as_str(), v.as_str());
    }
    if let Some(b) = body {
        request = request.body(b.to_string());
    }
    let send = async { request.send().await.map_err(|e| e.to_string()) };
    match tokio::time::timeout(std::time::Duration::from_millis(timeout_ms), send).await {
        Ok(r) => r,
        Err(_) => Err("request timed out".to_string()),
    }
}

/// `flattenMessages(messages)` asal (chatHttp).
fn flatten_messages(messages: &[JsonValue]) -> String {
    let mut system_lines: Vec<String> = Vec::new();
    let mut lines: Vec<String> = Vec::new();
    for message in messages {
        let role = message
            .get("role")
            .and_then(JsonValue::as_str)
            .unwrap_or("user")
            .to_string();
        let mut parts: Vec<String> = Vec::new();
        match message.get("content") {
            Some(JsonValue::String(s)) => parts.push(s.clone()),
            Some(JsonValue::Array(content)) => {
                for part in content {
                    match part {
                        JsonValue::String(s) => parts.push(s.clone()),
                        other => {
                            if let Some(t) = other.get("text").and_then(JsonValue::as_str) {
                                parts.push(t.to_string());
                            }
                        }
                    }
                }
            }
            _ => {}
        }
        if let Some(calls) = message.get("tool_calls").and_then(JsonValue::as_array) {
            for call in calls {
                let name = call
                    .get("function")
                    .and_then(|f| f.get("name"))
                    .and_then(JsonValue::as_str);
                let Some(name) = name else { continue };
                let raw_args = call
                    .get("function")
                    .and_then(|f| f.get("arguments"))
                    .cloned()
                    .unwrap_or(JsonValue::Null);
                let args_value: JsonValue = match &raw_args {
                    JsonValue::String(s) => serde_json::from_str(s).unwrap_or_else(|_| raw_args.clone()),
                    other => other.clone(),
                };
                parts.push(format!(
                    "<tool>{}</tool>",
                    serde_json::to_string(&json!({"name": name, "arguments": args_value}))
                        .unwrap_or_default()
                ));
            }
        }
        let text = parts.join("\n").trim().to_string();
        if text.is_empty() {
            continue;
        }
        if role == "system" || role == "developer" {
            system_lines.push(text);
        } else if role == "tool" {
            let id = message.get("tool_call_id").and_then(JsonValue::as_str);
            match id {
                Some(id) if !id.is_empty() => lines.push(format!("Tool result ({id}): {text}")),
                _ => lines.push(format!("Tool result: {text}")),
            }
        } else if role == "assistant" {
            lines.push(format!("Assistant: {text}"));
        } else {
            lines.push(text);
        }
    }
    let mut all = system_lines;
    all.extend(lines);
    all.join("\n\n")
}

/// `readSse(response, limit, deadlineMs)` asal.
async fn read_sse(mut response: reqwest::Response, limit: usize, deadline_ms: u64) -> String {
    let deadline = std::time::Instant::now() + std::time::Duration::from_millis(deadline_ms);
    let mut text = String::new();
    let mut stream = response.bytes_stream();
    let read_all = async {
        while let Some(chunk) = stream.next().await {
            match chunk {
                Ok(bytes) => {
                    text.push_str(&String::from_utf8_lossy(&bytes));
                    if text.len() > limit {
                        break;
                    }
                }
                Err(_) => break,
            }
        }
    };
    let _ = tokio::time::timeout_at(deadline.into(), read_all).await;
    text
}

/// Hasil `finishedAssistantText(document)` asal.
#[derive(Debug, Clone, PartialEq)]
pub struct FinishedText {
    pub text: String,
    pub error_text: String,
}

/// `finishedAssistantText(document)` asal.
fn finished_assistant_text(document: &JsonValue) -> Option<FinishedText> {
    let mapping = document.get("mapping")?;
    let mut text = String::new();
    let mut complete = false;
    let mut error_text = String::new();
    if let Some(map) = mapping.as_object() {
        for node in map.values() {
            let Some(message) = node.get("message") else { continue };
            let role = message
                .get("author")
                .and_then(|a| a.get("role"))
                .and_then(JsonValue::as_str)
                .unwrap_or("")
                .to_lowercase();
            if role == "assistant" {
                if message
                    .get("metadata")
                    .and_then(|m| m.get("is_complete"))
                    .and_then(JsonValue::as_bool)
                    == Some(true)
                {
                    complete = true;
                }
                if message
                    .get("content")
                    .and_then(|c| c.get("content_type"))
                    .and_then(JsonValue::as_str)
                    == Some("text")
                {
                    if let Some(parts) = message
                        .get("content")
                        .and_then(|c| c.get("parts"))
                        .and_then(JsonValue::as_array)
                    {
                        for part in parts {
                            if let JsonValue::String(s) = part {
                                text.push_str(s);
                            }
                        }
                    }
                }
                let is_error = message
                    .get("metadata")
                    .and_then(|m| m.get("is_error"))
                    .is_some_and(|v| v.as_bool() == Some(true) || !v.is_null());
                if is_error {
                    if let Some(parts) = message
                        .get("content")
                        .and_then(|c| c.get("parts"))
                        .and_then(JsonValue::as_array)
                    {
                        let joined: String = parts
                            .iter()
                            .filter_map(JsonValue::as_str)
                            .collect();
                        if !joined.is_empty() {
                            error_text = joined;
                        }
                    }
                }
            }
        }
    }
    if !complete {
        return None;
    }
    Some(FinishedText { text, error_text })
}

fn conversation_id_from_sse(sse_text: &str) -> String {
    let marker = "\"conversation_id\"";
    let mut from = 0usize;
    while let Some(pos) = sse_text[from..].find(marker) {
        let mut i = from + pos + marker.len();
        while i < sse_text.len() && sse_text.as_bytes()[i].is_ascii_whitespace() {
            i += 1;
        }
        if i < sse_text.len() && sse_text.as_bytes()[i] == b':' {
            i += 1;
            while i < sse_text.len() && sse_text.as_bytes()[i].is_ascii_whitespace() {
                i += 1;
            }
            if i < sse_text.len() && sse_text.as_bytes()[i] == b'"' {
                let start = i + 1;
                let end = start + 36;
                if end <= sse_text.len()
                    && sse_text[start..end]
                        .chars()
                        .all(|c| c.is_ascii_hexdigit() || c == '-')
                    && sse_text.as_bytes().get(end) == Some(&b'"')
                {
                    return sse_text[start..end].to_string();
                }
            }
        }
        from = from + pos + marker.len();
    }
    String::new()
}

/// Argumen `runChatGptWebHttpTurn(options)` asal.
#[derive(Debug, Clone)]
pub struct HttpTurnOptions {
    pub base_url: String,
    pub access_token: String,
    pub cookie: String,
    pub user_agent: String,
    pub body: JsonValue,
}

/// Hasil `runChatGptWebHttpTurn` asal.
#[derive(Debug, Clone)]
pub struct HttpTurnResult {
    pub text: String,
    pub has_tools: bool,
    pub requested_tools: JsonValue,
}

/// `runChatGptWebHttpTurn(options)` asal.
pub async fn run_chat_gpt_web_http_turn(
    options: &HttpTurnOptions,
) -> Result<HttpTurnResult, String> {
    if options.access_token.is_empty() {
        return Err(ChatHttpError::new("ChatGPT session has no access token", 401).message);
    }
    let messages: Vec<JsonValue> = options
        .body
        .get("messages")
        .and_then(JsonValue::as_array)
        .cloned()
        .unwrap_or_default();
    if messages.is_empty() {
        return Err(ChatHttpError::new("ChatGPT Web requires messages", 400).message);
    }
    let prepared = prepare_tool_messages(&options.body, &messages);
    let prompt = with_tool_order(
        &flatten_messages(&prepared.effective_messages),
        prepared.has_tools,
        &messages,
    );
    if prompt.trim().is_empty() {
        return Err(ChatHttpError::new("ChatGPT Web requires non-empty text", 400).message);
    }

    let sentinel = fetch_sentinel_headers(
        &options.base_url,
        &options.access_token,
        &options.user_agent,
    )
    .await?;
    let mut headers: Vec<(String, String)> = sentinel.clone();
    headers.push((
        "Authorization".to_string(),
        format!("Bearer {}", options.access_token),
    ));
    headers.push(("User-Agent".to_string(), options.user_agent.clone()));
    if !options.cookie.is_empty() {
        headers.push(("Cookie".to_string(), options.cookie.clone()));
    }
    headers.push(("Content-Type".to_string(), "application/json".to_string()));

    let base = options.base_url.trim_end_matches('/');
    let mut prepare_headers = headers.clone();
    prepare_headers.push(("Accept".to_string(), "application/json".to_string()));
    let prepare_body = json!({
        "action": "next",
        "parent_message_id": new_uuid(),
        "model": "auto",
        "client_prepare_state": "success",
        "timezone_offset_min": 0,
        "timezone": "UTC",
        "conversation_mode": {"kind": "primary_assistant"},
        "partial_query": {
            "id": new_uuid(),
            "author": {"role": "user"},
            "content": {"content_type": "text", "parts": [prompt]},
        },
        "supports_buffering": true,
        "supported_encodings": ["v1"],
        "client_contextual_info": {"app_name": "chatgpt.com"},
    });
    let prepare = fetch_with_timeout(
        &format!("{base}/backend-api/f/conversation/prepare"),
        "POST",
        &prepare_headers,
        Some(&prepare_body.to_string()),
        60_000,
    )
    .await
    .map_err(|e| e)?;
    if !prepare.status().is_success() {
        let status = prepare.status().as_u16();
        let detail: String = prepare.text().await.unwrap_or_default().chars().take(200).collect();
        return Err(ChatHttpError::new(
            format!("ChatGPT prepare failed (HTTP {status}) {detail}"),
            if status == 0 { 502 } else { status },
        )
        .message);
    }
    let prepare_json: JsonValue = prepare.json().await.unwrap_or(JsonValue::Null);

    let mut conv_headers = headers.clone();
    conv_headers.push(("Accept".to_string(), "text/event-stream".to_string()));
    conv_headers.push((
        "X-Conduit-Token".to_string(),
        prepare_json
            .get("conduit_token")
            .and_then(JsonValue::as_str)
            .unwrap_or("")
            .to_string(),
    ));
    conv_headers.push(("X-Oai-Turn-Trace-Id".to_string(), new_uuid()));
    let conversation_body = json!({
        "action": "next",
        "messages": [{
            "id": new_uuid(),
            "author": {"role": "user"},
            "create_time": now_ms() / 1000,
            "content": {"content_type": "text", "parts": [prompt]},
            "metadata": {"serialization_metadata": {"custom_symbol_offsets": []}},
        }],
        "parent_message_id": new_uuid(),
        "model": "auto",
        "client_prepare_state": "sent",
        "timezone_offset_min": 0,
        "timezone": "UTC",
        "conversation_mode": {"kind": "primary_assistant"},
        "enable_message_followups": true,
        "supports_buffering": true,
        "supported_encodings": ["v1"],
        "client_contextual_info": {"app_name": "chatgpt.com"},
        "force_parallel_switch": "auto",
    });
    let conversation = fetch_with_timeout(
        &format!("{base}/backend-api/f/conversation"),
        "POST",
        &conv_headers,
        Some(&conversation_body.to_string()),
        SSE_DEADLINE_MS + 15_000,
    )
    .await?;
    if !conversation.status().is_success() {
        return Err(ChatHttpError::new(
            format!("ChatGPT conversation failed (HTTP {})", conversation.status().as_u16()),
            conversation.status().as_u16().max(502),
        )
        .message);
    }
    let sse_text = read_sse(conversation, MAX_SSE_BYTES, SSE_DEADLINE_MS).await;
    let conversation_id = conversation_id_from_sse(&sse_text);
    if conversation_id.is_empty() {
        return Err(ChatHttpError::new(
            "ChatGPT conversation produced no conversation id",
            502,
        )
        .message);
    }

    let started = std::time::Instant::now();
    while started.elapsed() <= std::time::Duration::from_millis(POLL_TIMEOUT_MS) {
        let mut poll_headers: Vec<(String, String)> = Vec::new();
        poll_headers.push((
            "Authorization".to_string(),
            format!("Bearer {}", options.access_token),
        ));
        poll_headers.push(("User-Agent".to_string(), options.user_agent.clone()));
        poll_headers.push(("Accept".to_string(), "application/json".to_string()));
        if !options.cookie.is_empty() {
            poll_headers.push(("Cookie".to_string(), options.cookie.clone()));
        }
        let res = fetch_with_timeout(
            &format!("{base}/backend-api/conversation/{conversation_id}"),
            "GET",
            &poll_headers,
            None,
            30_000,
        )
        .await;
        match res {
            Ok(response) if response.status().is_success() => {
                let document: JsonValue = response.json().await.unwrap_or(JsonValue::Null);
                if let Some(finished) = finished_assistant_text(&document) {
                    if finished.text.trim().is_empty() && !finished.error_text.is_empty() {
                        let slice: String = finished
                            .error_text
                            .chars()
                            .take(200)
                            .collect();
                        return Err(ChatHttpError::new(
                            format!("ChatGPT refused the turn: {slice}"),
                            400,
                        )
                        .message);
                    }
                    if !prepared.has_tools {
                        tracing::debug!(target: "CGPT-WEB", "chat turn complete ({} chars)", finished.text.len());
                    }
                    return Ok(HttpTurnResult {
                        text: finished.text,
                        has_tools: prepared.has_tools,
                        requested_tools: prepared.requested_tools.clone(),
                    });
                }
            }
            Ok(response) => {
                tracing::debug!(target: "CGPT-WEB", "conversation poll status {}, retrying", response.status().as_u16());
            }
            Err(_) => {
                tracing::debug!(target: "CGPT-WEB", "conversation poll status network, retrying");
            }
        }
        tokio::time::sleep(std::time::Duration::from_millis(POLL_INTERVAL_MS)).await;
    }
    Err(ChatHttpError::new("ChatGPT chat turn timed out", 504).message)
}

pub fn module_name() -> &'static str {
    "open-sse/executors/chatgpt-web/chatHttp.js"
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tool_order_rules() {
        assert_eq!(with_tool_order("p", false, &[]), "p");
        let msgs = vec![json!({"role": "user", "content": "x"})];
        let out = with_tool_order("p", true, &msgs);
        assert!(out.starts_with(TOOL_LEAD) && out.ends_with(TOOL_ORDER), "{out}");
        let msgs = vec![json!({"role": "tool", "content": "r"})];
        assert_eq!(with_tool_order("p", true, &msgs), "p");
    }

    #[test]
    fn flatten_shape() {
        let msgs = vec![
            json!({"role": "system", "content": "be brief"}),
            json!({"role": "user", "content": "hi"}),
            json!({"role": "assistant", "content": "", "tool_calls": [{"id": "c1", "function": {"name": "f", "arguments": "{\"a\":1}"}}]}),
            json!({"role": "tool", "tool_call_id": "c1", "content": "done"}),
        ];
        let out = flatten_messages(&msgs);
        assert!(out.starts_with("be brief"), "{out}");
        assert!(out.contains("<tool>{\"arguments\":{\"a\":1},\"name\":\"f\"}</tool>"), "{out}");
        assert!(out.contains("Tool result (c1): done"), "{out}");
    }

    #[test]
    fn finished_text_parsing() {
        let doc = json!({
            "mapping": {
                "n1": {"message": {"author": {"role": "assistant"}, "metadata": {"is_complete": true}, "content": {"content_type": "text", "parts": ["Hel", "lo"]}}},
            }
        });
        let f = finished_assistant_text(&doc).unwrap();
        assert_eq!(f.text, "Hello");
        let incomplete = json!({"mapping": {"n1": {"message": {"author": {"role": "assistant"}, "metadata": {}, "content": {"content_type": "text", "parts": ["x"]}}}}});
        assert!(finished_assistant_text(&incomplete).is_none());
    }
}
