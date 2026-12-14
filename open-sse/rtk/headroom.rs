//! port dari 9router `open-sse/rtk/headroom.js`.
//! POST messages to Headroom /v1/compress; returns compressed messages + stats or null.
//! Compress request body via Headroom proxy. Fail-open: returns null on any error.
//! /v1/compress only understands OpenAI shape, so Claude bodies are translated
//! to OpenAI, compressed, then translated back using 9Router's own translators.
//!
//! Perbedaan yang dipaksa bahasa (PLAN.md prinsip 5):
//! - JS memutasi objek body bersama (referensi target); di Rust body adalah
//!   `serde_json::Value` yang dimutasi in-place lewat indeks jalur — hasil
//!   akhir pada field target identik.
//! - Fetch memakai `reqwest` (sudah dependensi crate) dengan timeout per
//!   request; `diagnostics` JS adalah object bebas, di Rust berupa
//!   [`HeadroomDiagnostics`] dengan field yang dipetakan (reason/before/after/
//!   endpoint).
//! - `openaiResponsesToOpenAIRequest`/`openaiToOpenAIResponsesRequest` memakai
//!   translator Rust terport (`crate::open_sse_translator::request::openai_responses`).

#![allow(dead_code)]

use std::time::Duration;

use serde_json::{json, Map, Value};

use crate::open_sse_translator::formats::FORMATS;
use crate::open_sse_translator::request::openai_responses::{
    openai_responses_to_openai_request, openai_to_openai_responses_request,
};
use crate::open_sse_translator::schema::{CLAUDE_BLOCK, COMMANDCODE_BLOCK, OPENAI_BLOCK, RESPONSES_ITEM, ROLE};

use super::constants::HEADROOM_TOOL_OUTPUT_MAX_DEPTH;

const DEFAULT_TIMEOUT_MS: u64 = 3000;

fn normalizeTimeout(value: Option<u64>) -> u64 {
    match value {
        Some(v) if v > 0 => v,
        _ => DEFAULT_TIMEOUT_MS,
    }
}

fn jsonBytes(value: &Value) -> usize {
    serde_json::to_string(value).map(|s| s.len()).unwrap_or(0)
}

/// `diagnostics` asal: `{ reason?, before?, after?, endpoint? }`.
#[derive(Debug, Default, Clone)]
pub struct HeadroomDiagnostics {
    pub reason: Option<String>,
    pub before: Option<HeadroomSizeSnapshot>,
    pub after: Option<HeadroomSizeSnapshot>,
    pub endpoint: Option<String>,
}

#[derive(Debug, Default, Clone, Copy)]
pub struct HeadroomSizeSnapshot {
    pub body_bytes: usize,
    pub message_bytes: usize,
    pub tool_schema_bytes: usize,
    pub tool_history_bytes: usize,
}

fn setDiagnostic(diagnostics: &mut Option<&mut HeadroomDiagnostics>, reason: &str) {
    if let Some(d) = diagnostics.as_deref_mut() {
        if d.reason.is_none() {
            d.reason = Some(reason.to_string());
        }
    }
}

fn setDiagnosticDirect(diagnostics: &mut HeadroomDiagnostics, reason: &str) {
    if diagnostics.reason.is_none() {
        diagnostics.reason = Some(reason.to_string());
    }
}

/// Padanan `messagePayload(body)` asal.
fn messagePayload(body: &Value) -> Option<Vec<Value>> {
    if let Some(m) = body.get("messages").and_then(Value::as_array) {
        return Some(m.clone());
    }
    if let Some(m) = body.get("input").and_then(Value::as_array) {
        return Some(m.clone());
    }
    if let Some(m) = body.get("params").and_then(|p| p.get("messages")).and_then(Value::as_array) {
        return Some(m.clone());
    }
    if let Some(m) = body.get("request").and_then(|r| r.get("contents")).and_then(Value::as_array) {
        return Some(m.clone());
    }
    if let Some(c) = body.get("contents").and_then(Value::as_array) {
        return Some(c.clone());
    }
    if let Some(kiro) = collectKiroHeadroomMessages(body) {
        return Some(kiro.messages);
    }
    None
}

fn captureSizeSnapshot(body: &Value) -> HeadroomSizeSnapshot {
    let messages = messagePayload(body);
    let tool_history: Vec<Value> = messages
        .as_deref()
        .map(|msgs| {
            msgs.iter()
                .filter(|message| {
                    let role = message.get("role").and_then(Value::as_str);
                    role == Some(ROLE::TOOL)
                        || role == Some("function")
                        || message.get("tool_calls").and_then(Value::as_array).is_some_and(|a| !a.is_empty())
                        || message.get("type").and_then(Value::as_str) == Some(RESPONSES_ITEM::FUNCTION_CALL_OUTPUT)
                        || message
                            .get("parts")
                            .and_then(Value::as_array)
                            .is_some_and(|parts| parts.iter().any(|part| part.get("functionResponse").is_some() || part.get("functionCall").is_some()))
                        || message.get("content").and_then(Value::as_array).is_some_and(|content| {
                            content.iter().any(|part| {
                                matches!(
                                    part.get("type").and_then(Value::as_str),
                                    Some("tool_use") | Some("tool_result") | Some(COMMANDCODE_BLOCK::TOOL_CALL) | Some(COMMANDCODE_BLOCK::TOOL_RESULT)
                                )
                            })
                        })
                })
                .cloned()
                .collect()
        })
        .unwrap_or_default();
    let tool_schema = body
        .get("tools")
        .or_else(|| body.get("params").and_then(|p| p.get("tools")))
        .or_else(|| body.get("request").and_then(|r| r.get("tools")))
        .cloned()
        .unwrap_or_else(|| json!([]));
    HeadroomSizeSnapshot {
        body_bytes: jsonBytes(body),
        message_bytes: messages.as_ref().map(|m| jsonBytes(&Value::Array(m.clone()))).unwrap_or(0),
        tool_schema_bytes: jsonBytes(&tool_schema),
        tool_history_bytes: jsonBytes(&Value::Array(tool_history)),
    }
}

/// Padanan `scrubSensitiveUrlText` asal (regex `//[^/@\s]+@` dan query/fragment strip).
fn scrubSensitiveUrlText(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let bytes = text.as_bytes();
    let mut i = 0usize;
    // replace /\/\/[^/@\s]+@/g, "//"
    while i < bytes.len() {
        if bytes[i] == b'/' && i + 1 < bytes.len() && bytes[i + 1] == b'/' {
            let mut j = i + 2;
            let start = j;
            while j < bytes.len() && bytes[j] != b'@' && bytes[j] != b'/' && !bytes[j].is_ascii_whitespace() {
                j += 1;
            }
            if j < bytes.len() && bytes[j] == b'@' && j > start {
                out.push_str("//");
                i = j + 1;
                continue;
            }
        }
        let ch_len = text[i..].chars().next().map(|c| c.len_utf8()).unwrap_or(1);
        out.push_str(&text[i..i + ch_len]);
        i += ch_len;
    }
    stripUrlQueryFragment(&out)
}

/// `(https?:\/\/[^\s?#]+)[?#][^\s)]*` → `$1`
fn stripUrlQueryFragment(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    loop {
        // find "http://" or "https://"
        let http = rest.find("http://");
        let https = rest.find("https://");
        let (pos, scheme_len) = match (http, https) {
            (Some(a), Some(b)) => {
                if a <= b {
                    (a, 7)
                } else {
                    (b, 8)
                }
            }
            (Some(a), None) => (a, 7),
            (None, Some(b)) => (b, 8),
            (None, None) => {
                out.push_str(rest);
                break;
            }
        };
        out.push_str(&rest[..pos]);
        let after_scheme = &rest[pos + scheme_len..];
        // [^\s?#]+
        let host_len = after_scheme
            .bytes()
            .take_while(|b| !b.is_ascii_whitespace() && *b != b'?' && *b != b'#')
            .count();
        out.push_str(&rest[pos..pos + scheme_len + host_len]);
        let tail = &after_scheme[host_len..];
        if tail.starts_with('?') || tail.starts_with('#') {
            // [^\s)]*
            let drop_len = tail.bytes().take_while(|b| !b.is_ascii_whitespace() && *b != b')').count();
            rest = &tail[drop_len..];
        } else {
            rest = tail;
        }
    }
    out
}

fn describeFetchError(error: &reqwest::Error) -> String {
    let message = scrubSensitiveUrlText(&error.to_string());
    // JS: code = cause.code || error.code; reqwest tidak mengekspos code stabil,
    // pesan error sendiri sudah memuat konteks (fail-open tetap).
    if message.is_empty() {
        "request failed".to_string()
    } else {
        message
    }
}

fn buildCompressEndpoint(url: &str) -> String {
    match parseUrl(url) {
        Some(parsed) => {
            let mut pathname = parsed.pathname.clone();
            if pathname.ends_with('/') {
                pathname.pop();
            }
            format!("{}{}/v1/compress{}", parsed.origin, pathname_suffix(&parsed, &pathname), parsed.search_suffix())
        }
        None => {
            // catch: strip #..., split "?", append /v1/compress to base.
            let raw_no_hash = url.split('#').next().unwrap_or(url);
            let (base, query) = match raw_no_hash.split_once('?') {
                Some((b, q)) => (b, q),
                None => (raw_no_hash, ""),
            };
            let base = base.strip_suffix('/').unwrap_or(base);
            let endpoint = format!("{}/v1/compress", base);
            if query.is_empty() {
                endpoint
            } else {
                format!("{}?{}", endpoint, query)
            }
        }
    }
}

struct ParsedUrl {
    origin: String,
    pathname: String,
    search: String,
}

impl ParsedUrl {
    fn search_suffix(&self) -> String {
        if self.search.is_empty() {
            String::new()
        } else {
            format!("?{}", self.search)
        }
    }
}

fn pathname_suffix(parsed: &ParsedUrl, pathname: &str) -> String {
    // origin sudah memuat scheme://host[:port]; pathname adalah path penuh.
    let _ = parsed;
    pathname.to_string()
}

/// Parser URL minimal (scheme://host[:port]/path?query#frag) cukup untuk
/// `buildCompressEndpoint`/`maskEndpoint` asal; gagal → None (jalur catch asal).
fn parseUrl(url: &str) -> Option<ParsedUrl> {
    let (scheme, rest) = url.split_once("://")?;
    if scheme.is_empty() || !scheme.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '+' | '-' | '.')) {
        return None;
    }
    // username/password diabaikan untuk origin (maskEndpoint membersihkannya).
    let authority_end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    let authority = &rest[..authority_end];
    if authority.is_empty() {
        return None;
    }
    let hostport = match authority.rfind('@') {
        Some(at) => &authority[at + 1..],
        None => authority,
    };
    if hostport.is_empty() {
        return None;
    }
    let origin = format!("{}://{}", scheme, hostport);
    let after = &rest[authority_end..];
    let (path_and_query, _frag) = match after.split_once('#') {
        Some((pq, _)) => (pq, ()),
        None => (after, ()),
    };
    let (pathname, search) = match path_and_query.split_once('?') {
        Some((p, q)) => (p.to_string(), q.to_string()),
        None => (path_and_query.to_string(), String::new()),
    };
    let pathname = if pathname.is_empty() { "/".to_string() } else { pathname };
    Some(ParsedUrl { origin, pathname, search })
}

fn maskEndpoint(endpoint: &str) -> String {
    match parseUrl(endpoint) {
        Some(parsed) => {
            let mut pathname = parsed.pathname.clone();
            if pathname.ends_with('/') {
                pathname.pop();
            }
            format!("{}{}", parsed.origin, pathname)
        }
        None => {
            // String(endpoint).replace(/\/\/[^/@\s]+@/, "//").replace(/[?#].*$/, "")
            let scrubbed = scrubSensitiveUrlText(endpoint);
            match scrubbed.find(['?', '#']) {
                Some(i) => scrubbed[..i].to_string(),
                None => scrubbed,
            }
        }
    }
}

fn hasUnsafeResponsesInputForCompression(body: &Value) -> bool {
    let Some(input) = body.get("input").and_then(Value::as_array) else { return false };
    input.iter().any(|item| {
        if !item.is_object() {
            return false;
        }
        match item.get("type").and_then(Value::as_str) {
            Some(t) => t != "message",
            None => false,
        }
    })
}

/// Target penulisan ulang teks: jalur kunci dari root body.
type TargetPath = Vec<PathSeg>;

#[derive(Debug, Clone, PartialEq, Eq)]
enum PathSeg {
    Key(String),
    Index(usize),
}

fn getAtPath<'a>(root: &'a Value, path: &[PathSeg]) -> Option<&'a Value> {
    let mut cur = root;
    for seg in path {
        cur = match seg {
            PathSeg::Key(k) => cur.get(k.as_str())?,
            PathSeg::Index(i) => cur.as_array()?.get(*i)?,
        };
    }
    Some(cur)
}

fn setAtPath(root: &mut Value, path: &[PathSeg], value: Value) -> bool {
    let Some((last, parents)) = path.split_last() else { return false };
    let mut cur = root;
    for seg in parents {
        cur = match seg {
            PathSeg::Key(k) => match cur.get_mut(k.as_str()) {
                Some(v) => v,
                None => return false,
            },
            PathSeg::Index(i) => match cur.as_array_mut().and_then(|a| a.get_mut(*i)) {
                Some(v) => v,
                None => return false,
            },
        };
    }
    match last {
        PathSeg::Key(k) => match cur.as_object_mut() {
            Some(obj) => {
                obj.insert(k.clone(), value);
                true
            }
            None => false,
        },
        PathSeg::Index(i) => match cur.as_array_mut().and_then(|a| a.get_mut(*i)) {
            Some(slot) => {
                *slot = value;
                true
            }
            None => false,
        },
    }
}

struct Projection {
    messages: Vec<Value>,
    /// None untuk pesan metadata (tool_calls) tanpa target penulisan.
    targets: Vec<Option<TargetPath>>,
}

// Project only plain tool-output leaves. Keep protocol items and structured
// payloads in their native format instead of round-tripping the conversation.
fn collectToolOutputText(body: &Value, format: &str) -> Option<Projection> {
    let mut projected = Projection { messages: Vec::new(), targets: Vec::new() };

    fn visit(
        root: &Value,
        path: &mut Vec<PathSeg>,
        base_depth: usize,
        projected: &mut Projection,
    ) {
        // depth dibatasi HEADROOM_TOOL_OUTPUT_MAX_DEPTH dari titik awal
        // visit (JS: visit(..., depth = 0) pada nilai output/response).
        if path.len() - base_depth > HEADROOM_TOOL_OUTPUT_MAX_DEPTH {
            return;
        }
        let Some(value) = getAtPath(root, path) else { return };
        match value.clone() {
            Value::String(value) => {
                if value.trim().is_empty() {
                    return;
                }
                if serde_json::from_str::<Value>(&value).is_ok() {
                    return;
                }
                let id = format!("headroom-tool-{}", projected.messages.len());
                projected.messages.push(json!({"role": ROLE::TOOL, "tool_call_id": id, "content": value}));
                projected.targets.push(Some(path.clone()));
            }
            Value::Array(_) => {
                let len = value.as_array().map(|a| a.len()).unwrap_or(0);
                for i in 0..len {
                    path.push(PathSeg::Index(i));
                    visit(root, path, base_depth, projected);
                    path.pop();
                }
            }
            Value::Object(_) => {
                let type_val = value.get("type").and_then(Value::as_str).map(str::to_string);
                if let Some(t) = &type_val {
                    if t != OPENAI_BLOCK::TEXT && t != RESPONSES_ITEM::INPUT_TEXT {
                        return;
                    }
                }
                for field in ["result", "output", "content", "text"] {
                    if value.as_object().is_some_and(|o| o.contains_key(field)) {
                        path.push(PathSeg::Key(field.to_string()));
                        visit(root, path, base_depth, projected);
                        path.pop();
                    }
                }
            }
            _ => {}
        }
    }

    if format == FORMATS::OPENAI_RESPONSES && hasUnsafeResponsesInputForCompression(body) {
        if let Some(input) = body.get("input").and_then(Value::as_array) {
            for (idx, item) in input.iter().enumerate() {
                if item.get("type").and_then(Value::as_str) == Some(RESPONSES_ITEM::FUNCTION_CALL_OUTPUT) {
                    let mut path = vec![PathSeg::Key("input".to_string()), PathSeg::Index(idx), PathSeg::Key("output".to_string())];
                    { let base = path.len(); visit(body, &mut path, base, &mut projected); }
                }
            }
        }
    } else if [FORMATS::GEMINI, FORMATS::GEMINI_CLI, FORMATS::ANTIGRAVITY, FORMATS::VERTEX].contains(&format) {
        let contents = body
            .get("request")
            .and_then(|r| r.get("contents"))
            .or_else(|| body.get("contents"))?
            .as_array()?
            .clone();
        for (ci, content) in contents.iter().enumerate() {
            let base_path: Vec<PathSeg> = if body.get("request").and_then(|r| r.get("contents")).is_some() {
                vec![PathSeg::Key("request".to_string()), PathSeg::Key("contents".to_string())]
            } else {
                vec![PathSeg::Key("contents".to_string())]
            };
            let Some(parts) = content.get("parts").and_then(Value::as_array) else { continue };
            for (pi, part) in parts.iter().enumerate() {
                if part.get("functionResponse").is_some() {
                    let mut path = base_path.clone();
                    path.push(PathSeg::Index(ci));
                    path.push(PathSeg::Key("parts".to_string()));
                    path.push(PathSeg::Index(pi));
                    path.push(PathSeg::Key("functionResponse".to_string()));
                    path.push(PathSeg::Key("response".to_string()));
                    { let base = path.len(); visit(body, &mut path, base, &mut projected); }
                }
            }
        }
    } else {
        return None;
    }
    Some(projected)
}

fn applyToolOutputText(
    body: &mut Value,
    projection: &Projection,
    messages: &[Value],
    diagnostics: &mut Option<&mut HeadroomDiagnostics>,
) -> bool {
    if messages.len() != projection.messages.len() {
        setDiagnostic(diagnostics, "proxy response did not match tool-output count");
        return false;
    }
    let mut updates: Vec<(TargetPath, String)> = Vec::new();
    for (i, actual) in messages.iter().enumerate() {
        let expected_id = projection.messages[i].get("tool_call_id").and_then(Value::as_str).unwrap_or("");
        let actual_content = actual.get("content").and_then(Value::as_str);
        if actual.get("role").and_then(Value::as_str) != Some(ROLE::TOOL)
            || actual.get("tool_call_id").and_then(Value::as_str) != Some(expected_id)
            || actual_content.is_none()
        {
            setDiagnostic(diagnostics, "proxy response did not preserve tool-output IDs, order, roles or text");
            return false;
        }
        let actual_content = actual_content.unwrap();
        if let Some(target) = &projection.targets[i] {
            let original_text = getAtPath(body, target).and_then(Value::as_str).unwrap_or("");
            if !actual_content.trim().is_empty() && actual_content.chars().count() < original_text.chars().count() {
                updates.push((target.clone(), actual_content.to_string()));
            }
        }
    }
    for (target, text) in updates {
        setAtPath(body, &target, Value::String(text));
    }
    true
}

// Project text leaves, never the native blocks themselves. A Claude/OpenAI
// round-trip drops documents, signed thinking and tool-result metadata.
fn collectClaudeHeadroomMessages(body: &Value) -> Option<Projection> {
    let messages_array = body.get("messages").and_then(Value::as_array)?;
    let mut projection = Projection { messages: Vec::new(), targets: Vec::new() };

    fn add_text(
        projection: &mut Projection,
        role: &str,
        target: TargetPath,
        text: String,
        tool_call_id: Option<String>,
    ) {
        let mut msg = Map::new();
        msg.insert("role".to_string(), json!(role));
        msg.insert("content".to_string(), json!(text));
        if let Some(id) = tool_call_id {
            msg.insert("tool_call_id".to_string(), json!(id));
        }
        projection.messages.push(Value::Object(msg));
        projection.targets.push(Some(target));
    }

    fn add_content(
        projection: &mut Projection,
        role: &str,
        base_path: &[PathSeg],
        field: &str,
        root: &Value,
        tool_call_id: Option<String>,
    ) {
        let parent_path: Vec<PathSeg> = {
            let mut p = base_path.to_vec();
            p.push(PathSeg::Key(field.to_string()));
            p
        };
        let Some(value) = getAtPath(root, &parent_path) else { return };
        match value {
            Value::String(s) => {
                add_text(projection, role, parent_path, s.clone(), tool_call_id);
            }
            Value::Array(blocks) => {
                for (bi, block) in blocks.iter().enumerate() {
                    if block.get("type").and_then(Value::as_str) == Some(CLAUDE_BLOCK::TEXT) {
                        if let Some(t) = block.get("text").and_then(Value::as_str) {
                            let mut target = parent_path.clone();
                            target.push(PathSeg::Index(bi));
                            target.push(PathSeg::Key("text".to_string()));
                            add_text(projection, role, target, t.to_string(), tool_call_id.clone());
                        }
                    }
                }
            }
            _ => {}
        }
    }

    // addContent(ROLE.SYSTEM, body, "system")
    add_content(&mut projection, ROLE::SYSTEM, &[], "system", body, None);

    for (mi, message) in messages_array.iter().enumerate() {
        let msg_path = vec![PathSeg::Key("messages".to_string()), PathSeg::Index(mi)];
        let blocks: Vec<Value> = message.get("content").and_then(Value::as_array).cloned().unwrap_or_default();
        let role = message.get("role").and_then(Value::as_str).unwrap_or("");
        let tool_uses: Vec<&Value> = blocks
            .iter()
            .filter(|b| b.get("type").and_then(Value::as_str) == Some(CLAUDE_BLOCK::TOOL_USE))
            .collect();
        if role == ROLE::ASSISTANT && !tool_uses.is_empty() {
            let calls: Vec<Value> = tool_uses
                .iter()
                .map(|block| {
                    // JS: JSON.stringify(block.input || {}) — null/undefined → {}.
                    let input_json = match block.get("input") {
                        Some(v) if !v.is_null() => serde_json::to_string(v).unwrap_or_else(|_| "{}".to_string()),
                        _ => "{}".to_string(),
                    };
                    json!({
                        "id": block.get("id").cloned().unwrap_or(Value::Null),
                        "type": OPENAI_BLOCK::FUNCTION,
                        "function": {"name": block.get("name").cloned().unwrap_or(Value::Null), "arguments": input_json},
                    })
                })
                .collect();
            projection
                .messages
                .push(json!({"role": ROLE::ASSISTANT, "content": "", "tool_calls": calls}));
            projection.targets.push(None);
        }
        add_content(&mut projection, role, &msg_path, "content", body, None);
        for (bi, block) in blocks.iter().enumerate() {
            if block.get("type").and_then(Value::as_str) == Some(CLAUDE_BLOCK::TOOL_RESULT) {
                let tool_call_id = block.get("tool_use_id").and_then(Value::as_str).map(str::to_string);
                let block_path = {
                    let mut p = msg_path.clone();
                    p.push(PathSeg::Key("content".to_string()));
                    p.push(PathSeg::Index(bi));
                    p
                };
                add_content(&mut projection, ROLE::TOOL, &block_path, "content", body, tool_call_id);
            }
        }
    }

    if projection.targets.iter().any(|t| t.is_some()) {
        Some(projection)
    } else {
        None
    }
}

fn collectKiroHeadroomMessages(body: &Value) -> Option<Projection> {
    let state = body.get("conversationState")?;
    if !state.is_object() {
        return None;
    }
    let mut projection = Projection { messages: Vec::new(), targets: Vec::new() };

    fn add_text_target(
        projection: &mut Projection,
        role: &str,
        text: Option<String>,
        target: TargetPath,
        tool_call_id: Option<String>,
    ) {
        let Some(text) = text else { return };
        let mut msg = Map::new();
        msg.insert("role".to_string(), json!(role));
        msg.insert("content".to_string(), json!(text));
        if let Some(id) = tool_call_id {
            msg.insert("tool_call_id".to_string(), json!(id));
        }
        projection.messages.push(Value::Object(msg));
        projection.targets.push(Some(target));
    }

    fn to_tool_calls(tool_uses: Option<&Value>) -> Option<Vec<Value>> {
        let uses = tool_uses?.as_array()?;
        if uses.is_empty() {
            return None;
        }
        let calls: Vec<Value> = uses
            .iter()
            .map(|tool_use| {
                let input_json = match tool_use.get("input").filter(|v| !v.is_null()) {
                    Some(v) => serde_json::to_string(v).unwrap_or_else(|_| "{}".to_string()),
                    None => "{}".to_string(),
                };
                json!({
                    "id": tool_use.get("toolUseId").cloned().unwrap_or(Value::Null),
                    "type": "function",
                    "function": {
                        "name": tool_use.get("name").and_then(Value::as_str).unwrap_or(""),
                        "arguments": input_json,
                    },
                })
            })
            .filter(|call| {
                let has_id = call.get("id").is_some_and(|v| !v.is_null());
                let name_empty = call
                    .get("function")
                    .and_then(|f| f.get("name"))
                    .and_then(Value::as_str)
                    .map(|s| s.is_empty())
                    .unwrap_or(true);
                has_id || !name_empty
            })
            .collect();
        if calls.is_empty() {
            None
        } else {
            Some(calls)
        }
    }

    fn visit_item(
        projection: &mut Projection,
        item: &Value,
        item_path: &[PathSeg],
    ) {
        if let Some(user) = item.get("userInputMessage").filter(|u| !u.is_null()) {
            let mut user_path = item_path.to_vec();
            user_path.push(PathSeg::Key("userInputMessage".to_string()));

            let mut p = user_path.clone();
            p.push(PathSeg::Key("systemInstruction".to_string()));
            add_text_target(
                projection,
                "system",
                user.get("systemInstruction").and_then(Value::as_str).map(str::to_string),
                p,
                None,
            );
            let mut p = user_path.clone();
            p.push(PathSeg::Key("content".to_string()));
            add_text_target(
                projection,
                "user",
                user.get("content").and_then(Value::as_str).map(str::to_string),
                p,
                None,
            );

            if let Some(tool_results) = user
                .get("userInputMessageContext")
                .and_then(|c| c.get("toolResults"))
                .and_then(Value::as_array)
            {
                for (tri, tool_result) in tool_results.iter().enumerate() {
                    let Some(content) = tool_result.get("content").and_then(Value::as_array) else { continue };
                    for (pi, part) in content.iter().enumerate() {
                        let mut p = user_path.clone();
                        p.push(PathSeg::Key("userInputMessageContext".to_string()));
                        p.push(PathSeg::Key("toolResults".to_string()));
                        p.push(PathSeg::Index(tri));
                        p.push(PathSeg::Key("content".to_string()));
                        p.push(PathSeg::Index(pi));
                        p.push(PathSeg::Key("text".to_string()));
                        let tool_call_id = tool_result.get("toolUseId").and_then(Value::as_str).filter(|s| !s.is_empty()).map(str::to_string);
                        add_text_target(
                            projection,
                            "tool",
                            part.get("text").and_then(Value::as_str).map(str::to_string),
                            p,
                            tool_call_id,
                        );
                    }
                }
            }
            return;
        }

        if let Some(assistant) = item.get("assistantResponseMessage").filter(|a| !a.is_null()) {
            let tool_calls = to_tool_calls(assistant.get("toolUses"));
            let mut p = item_path.to_vec();
            p.push(PathSeg::Key("assistantResponseMessage".to_string()));
            p.push(PathSeg::Key("content".to_string()));
            let text = assistant.get("content").and_then(Value::as_str).map(str::to_string);
            if let Some(text) = text {
                let mut msg = Map::new();
                msg.insert("role".to_string(), json!("assistant"));
                msg.insert("content".to_string(), json!(text));
                if let Some(calls) = tool_calls {
                    msg.insert("tool_calls".to_string(), Value::Array(calls));
                }
                projection.messages.push(Value::Object(msg));
                projection.targets.push(Some(p));
            }
        }
    }

    let state_path = vec![PathSeg::Key("conversationState".to_string())];
    if let Some(history) = state.get("history").and_then(Value::as_array) {
        for (hi, item) in history.iter().enumerate() {
            let mut item_path = state_path.clone();
            item_path.push(PathSeg::Key("history".to_string()));
            item_path.push(PathSeg::Index(hi));
            visit_item(&mut projection, item, &item_path);
        }
    }
    if let Some(current) = state.get("currentMessage") {
        if !current.is_null() {
            let mut item_path = state_path.clone();
            item_path.push(PathSeg::Key("currentMessage".to_string()));
            visit_item(&mut projection, current, &item_path);
        }
    }

    if projection.messages.is_empty() {
        None
    } else {
        Some(projection)
    }
}

fn collectCommandCodeHeadroomMessages(body: &Value) -> Option<Projection> {
    let params = body.get("params")?;
    let messages_array = params.get("messages").and_then(Value::as_array)?;
    let mut projection = Projection { messages: Vec::new(), targets: Vec::new() };

    fn add_text(
        projection: &mut Projection,
        role: &str,
        target: TargetPath,
        text: String,
        extra: Option<(String, Option<String>)>, // (tool_call_id, name)
    ) {
        let mut msg = Map::new();
        msg.insert("role".to_string(), json!(role));
        msg.insert("content".to_string(), json!(text));
        if let Some((tool_call_id, name)) = extra {
            msg.insert("tool_call_id".to_string(), json!(tool_call_id));
            if let Some(name) = name {
                msg.insert("name".to_string(), json!(name));
            }
        }
        projection.messages.push(Value::Object(msg));
        projection.targets.push(Some(target));
    }

    // addText(ROLE.SYSTEM, params, "system")
    if let Some(sys) = params.get("system").and_then(Value::as_str) {
        add_text(
            &mut projection,
            ROLE::SYSTEM,
            vec![PathSeg::Key("params".to_string()), PathSeg::Key("system".to_string())],
            sys.to_string(),
            None,
        );
    }

    for (mi, message) in messages_array.iter().enumerate() {
        let Some(content) = message.get("content").and_then(Value::as_array) else { continue };
        let base_path = vec![
            PathSeg::Key("params".to_string()),
            PathSeg::Key("messages".to_string()),
            PathSeg::Index(mi),
            PathSeg::Key("content".to_string()),
        ];
        let role = message.get("role").and_then(Value::as_str).unwrap_or("");
        let tool_calls: Vec<&Value> = content
            .iter()
            .filter(|part| part.get("type").and_then(Value::as_str) == Some(COMMANDCODE_BLOCK::TOOL_CALL))
            .collect();
        if role == ROLE::ASSISTANT && !tool_calls.is_empty() {
            let calls: Vec<Value> = tool_calls
                .iter()
                .map(|part| {
                    let input_json = match part.get("input").filter(|v| !v.is_null()) {
                        Some(v) => serde_json::to_string(v).unwrap_or_else(|_| "{}".to_string()),
                        None => "{}".to_string(),
                    };
                    json!({
                        "id": part.get("toolCallId").cloned().unwrap_or(Value::Null),
                        "type": OPENAI_BLOCK::FUNCTION,
                        "function": {"name": part.get("toolName").cloned().unwrap_or(Value::Null), "arguments": input_json},
                    })
                })
                .collect();
            projection
                .messages
                .push(json!({"role": ROLE::ASSISTANT, "content": "", "tool_calls": calls}));
            // Tool metadata is context for the proxy; only native text fields are updated.
            projection.targets.push(None);
        }
        for (pi, part) in content.iter().enumerate() {
            let part_type = part.get("type").and_then(Value::as_str);
            if part_type == Some(OPENAI_BLOCK::TEXT) {
                if let Some(t) = part.get("text").and_then(Value::as_str) {
                    let mut target = base_path.clone();
                    target.push(PathSeg::Index(pi));
                    target.push(PathSeg::Key("text".to_string()));
                    add_text(&mut projection, role, target, t.to_string(), None);
                }
            } else if part_type == Some(COMMANDCODE_BLOCK::TOOL_RESULT)
                && part.get("output").and_then(|o| o.get("type")).and_then(Value::as_str) == Some(OPENAI_BLOCK::TEXT)
            {
                if let Some(v) = part.get("output").and_then(|o| o.get("value")).and_then(Value::as_str) {
                    let mut target = base_path.clone();
                    target.push(PathSeg::Index(pi));
                    target.push(PathSeg::Key("output".to_string()));
                    target.push(PathSeg::Key("value".to_string()));
                    let tool_call_id = part.get("toolCallId").and_then(Value::as_str).unwrap_or("").to_string();
                    let name = part.get("toolName").and_then(Value::as_str).map(str::to_string);
                    add_text(&mut projection, ROLE::TOOL, target, v.to_string(), Some((tool_call_id, name)));
                }
            }
        }
    }

    if projection.messages.is_empty() {
        None
    } else {
        Some(projection)
    }
}

fn textFromHeadroomMessage(message: &Value) -> Option<String> {
    match message.get("content") {
        Some(Value::String(c)) => Some(c.clone()),
        Some(Value::Array(parts)) => {
            let mut collected: Vec<String> = Vec::new();
            for part in parts {
                if let Some(s) = part.as_str() {
                    collected.push(s.to_string());
                } else if let Some(t) = part.get("text").and_then(Value::as_str) {
                    collected.push(t.to_string());
                }
            }
            if collected.is_empty() {
                None
            } else {
                Some(collected.join("\n"))
            }
        }
        _ => None,
    }
}

fn applyProjectedHeadroomMessages(
    body: &mut Value,
    projection: &Projection,
    compressed_messages: &[Value],
    diagnostics: &mut Option<&mut HeadroomDiagnostics>,
    label: &str,
) -> bool {
    if compressed_messages.len() != projection.messages.len() {
        setDiagnostic(diagnostics, &format!("proxy response did not match {} message count", label));
        return false;
    }

    let mut updates: Vec<(TargetPath, String)> = Vec::new();
    for i in 0..projection.messages.len() {
        let expected = &projection.messages[i];
        let actual = &compressed_messages[i];
        let expected_role = expected.get("role").and_then(Value::as_str);
        let actual_role = actual.get("role").and_then(Value::as_str);
        let expected_id = expected.get("tool_call_id").and_then(Value::as_str);
        let actual_id = actual.get("tool_call_id").and_then(Value::as_str);
        if actual_role != expected_role || actual_id != expected_id {
            setDiagnostic(diagnostics, &format!("proxy response did not preserve {} message order", label));
            return false;
        }

        let Some(text) = textFromHeadroomMessage(actual) else {
            setDiagnostic(diagnostics, &format!("proxy response missing {} text content", label));
            return false;
        };
        if let Some(target) = &projection.targets[i] {
            updates.push((target.clone(), text));
        }
    }

    for (target, text) in updates {
        setAtPath(body, &target, Value::String(text));
    }
    true
}

/// Opsi `compressWithHeadroom` asal.
pub struct HeadroomOptions {
    pub enabled: bool,
    pub url: Option<String>,
    pub model: Option<String>,
    pub format: Option<String>,
    pub compress_user_messages: Option<bool>,
    pub timeout_ms: Option<u64>,
}

// POST messages to Headroom /v1/compress; returns compressed messages + stats or null.
async fn callCompress(
    url: &str,
    messages: &[Value],
    model: &str,
    timeout_ms: u64,
    compress_user_messages: Option<bool>,
    diagnostics: &mut HeadroomDiagnostics,
) -> Option<Value> {
    let endpoint = buildCompressEndpoint(url);
    diagnostics.endpoint = Some(maskEndpoint(&endpoint));
    let mut payload = Map::new();
    payload.insert("messages".to_string(), Value::Array(messages.to_vec()));
    payload.insert("model".to_string(), json!(model));
    if compress_user_messages == Some(true) {
        payload.insert("config".to_string(), json!({"compress_user_messages": true}));
    }
    let client = match reqwest::Client::builder().timeout(Duration::from_millis(timeout_ms)).build() {
        Ok(c) => c,
        Err(e) => {
            setDiagnosticDirect(diagnostics, &format!("request failed: {}", describeFetchError(&e)));
            return None;
        }
    };
    let res = match client.post(&endpoint).header("Content-Type", "application/json").json(&Value::Object(payload)).send().await {
        Ok(r) => r,
        Err(e) => {
            setDiagnosticDirect(diagnostics, &format!("request failed: {}", describeFetchError(&e)));
            return None;
        }
    };
    if !res.status().is_success() {
        setDiagnosticDirect(diagnostics, &format!("proxy returned HTTP {}", res.status().as_u16()));
        return None;
    }
    let data: Value = match res.json().await {
        Ok(d) => d,
        Err(e) => {
            setDiagnosticDirect(diagnostics, &format!("request failed: {}", describeFetchError(&e)));
            return None;
        }
    };
    if !data.get("messages").is_some_and(Value::is_array) {
        setDiagnosticDirect(diagnostics, "proxy response missing messages[]");
        return None;
    }
    Some(data)
}

// Compress request body via Headroom proxy. Fail-open: returns null on any error.
// /v1/compress only understands OpenAI shape, so Claude bodies are translated
// to OpenAI, compressed, then translated back using 9Router's own translators.
pub async fn compressWithHeadroom(
    body: &mut Value,
    opts: HeadroomOptions,
    diagnostics: Option<&mut HeadroomDiagnostics>,
) -> Option<Value> {
    let timeout_ms = normalizeTimeout(opts.timeout_ms);

    // Diagnostics lokal bila pemanggil tidak memberi: hasil dibuang (seperti
    // `diagnostics || {}` asal pada jalur callCompress).
    let mut local_diag = HeadroomDiagnostics::default();
    let diag: &mut HeadroomDiagnostics = match diagnostics {
        Some(d) => d,
        None => &mut local_diag,
    };
    resolveHeadroom(body, &opts, timeout_ms, diag).await
}

async fn resolveHeadroom(
    body: &mut Value,
    opts: &HeadroomOptions,
    timeout_ms: u64,
    diagnostics: &mut HeadroomDiagnostics,
) -> Option<Value> {
    if !opts.enabled {
        setDiagnosticDirect(diagnostics, "disabled");
        return None;
    }
    let Some(url) = opts.url.as_deref().filter(|u| !u.is_empty()) else {
        setDiagnosticDirect(diagnostics, "missing proxy URL");
        return None;
    };
    if body.is_null() {
        setDiagnosticDirect(diagnostics, "missing request body");
        return None;
    }
    let format = opts.format.as_deref().unwrap_or("");
    let model = opts.model.as_deref().unwrap_or("");

    // Fail-open: panic apa pun di jalur proyeksi ditangkap sebagai None
    // (setara try/catch asal). Jaringan (await) di luar catch_unwind.
    let before_snapshot = captureSizeSnapshot(body);
    diagnostics.before = Some(before_snapshot);

    let tool_outputs = collectToolOutputText(body, format);
    if let Some(projection) = tool_outputs {
        if projection.messages.is_empty() {
            setDiagnosticDirect(diagnostics, "no eligible plain-text tool output");
            return None;
        }
        let mut call_diag = HeadroomDiagnostics::default();
        let data = callCompress(url, &projection.messages, model, timeout_ms, opts.compress_user_messages, &mut call_diag).await;
        if call_diag.reason.is_some() && diagnostics.reason.is_none() {
            diagnostics.reason = call_diag.reason.clone();
        }
        if call_diag.endpoint.is_some() {
            diagnostics.endpoint = call_diag.endpoint.clone();
        }
        let Some(data) = data else { return None };
        let resp_messages = data.get("messages").and_then(Value::as_array)?.clone();
        {
            let mut d: Option<&mut HeadroomDiagnostics> = Some(diagnostics);
            if !applyToolOutputText(body, &projection, &resp_messages, &mut d) {
                return None;
            }
        }
        diagnostics.after = Some(captureSizeSnapshot(body));
        return Some(data);
    }

    // Keep Claude's documents, tool blocks and signatures in their native form.
    // Only validated text leaves are copied back after compression.
    if format == FORMATS::CLAUDE {
        let Some(projection) = collectClaudeHeadroomMessages(body) else {
            setDiagnosticDirect(diagnostics, "Claude request has no eligible text content");
            return None;
        };
        let mut call_diag = HeadroomDiagnostics::default();
        let data = callCompress(url, &projection.messages, model, timeout_ms, opts.compress_user_messages, &mut call_diag).await;
        if call_diag.reason.is_some() && diagnostics.reason.is_none() {
            diagnostics.reason = call_diag.reason.clone();
        }
        if call_diag.endpoint.is_some() {
            diagnostics.endpoint = call_diag.endpoint.clone();
        }
        let data = data?;
        let resp_messages = data.get("messages").and_then(Value::as_array)?.clone();
        {
            let mut d: Option<&mut HeadroomDiagnostics> = Some(diagnostics);
            if !applyProjectedHeadroomMessages(body, &projection, &resp_messages, &mut d, "Claude") {
                return None;
            }
        }
        diagnostics.after = Some(captureSizeSnapshot(body));
        return Some(data);
    }

    // OpenAI Responses shape (Codex): body.input holds Responses items, NOT OpenAI
    // messages. Translate input -> OpenAI -> compress -> translate back to input so
    // body.input keeps the Responses contract (the proxy only understands OpenAI). (#1998)
    if format == "openai-responses" {
        if hasUnsafeResponsesInputForCompression(body) {
            setDiagnosticDirect(diagnostics, "skipped: openai-responses tool/reasoning input is not safe to compress");
            return None;
        }
        let oai = openai_responses_to_openai_request(model, body, false, None);
        let Some(oai_messages) = oai.get("messages").and_then(Value::as_array).cloned() else {
            setDiagnosticDirect(diagnostics, "openai-responses request did not translate to messages[]");
            return None;
        };
        let mut call_diag = HeadroomDiagnostics::default();
        let data = callCompress(url, &oai_messages, model, timeout_ms, opts.compress_user_messages, &mut call_diag).await;
        if call_diag.reason.is_some() && diagnostics.reason.is_none() {
            diagnostics.reason = call_diag.reason.clone();
        }
        if call_diag.endpoint.is_some() {
            diagnostics.endpoint = call_diag.endpoint.clone();
        }
        let data = data?;
        // input: undefined so the translator rebuilds input from the compressed
        // messages instead of returning the original input unchanged.
        let mut rebuilt_input_body = oai.clone();
        if let Value::Object(obj) = &mut rebuilt_input_body {
            obj.remove("input");
        }
        let resp_messages = data.get("messages").and_then(Value::as_array)?.clone();
        if let Value::Object(obj) = &mut rebuilt_input_body {
            obj.insert("messages".to_string(), Value::Array(resp_messages));
        }
        let responses_body = openai_to_openai_responses_request(model, &rebuilt_input_body, false, None);
        if let Some(new_input) = responses_body.get("input").and_then(Value::as_array).cloned() {
            if let Some(obj) = body.as_object_mut() {
                obj.insert("input".to_string(), Value::Array(new_input));
            }
        }
        diagnostics.after = Some(captureSizeSnapshot(body));
        return Some(data);
    }

    // Kiro shape: conversationState.history/currentMessage are projected to
    // OpenAI messages for the proxy, then copied back into the original Kiro
    // fields. Keep the provider payload shape intact for Kiro's executor.
    if format == "kiro" {
        let Some(projection) = collectKiroHeadroomMessages(body) else {
            setDiagnosticDirect(diagnostics, "Kiro request did not project to messages[]");
            return None;
        };
        let mut call_diag = HeadroomDiagnostics::default();
        let data = callCompress(url, &projection.messages, model, timeout_ms, opts.compress_user_messages, &mut call_diag).await;
        if call_diag.reason.is_some() && diagnostics.reason.is_none() {
            diagnostics.reason = call_diag.reason.clone();
        }
        if call_diag.endpoint.is_some() {
            diagnostics.endpoint = call_diag.endpoint.clone();
        }
        let data = data?;
        let resp_messages = data.get("messages").and_then(Value::as_array)?.clone();
        {
            let mut d: Option<&mut HeadroomDiagnostics> = Some(diagnostics);
            if !applyProjectedHeadroomMessages(body, &projection, &resp_messages, &mut d, "Kiro") {
                return None;
            }
        }
        diagnostics.after = Some(captureSizeSnapshot(body));
        return Some(data);
    }

    // CommandCode keeps native blocks under params. Project text for Headroom,
    // then update only those fields so tool calls, reasoning and images survive.
    if format == FORMATS::COMMANDCODE {
        let Some(projection) = collectCommandCodeHeadroomMessages(body) else {
            setDiagnosticDirect(diagnostics, "CommandCode request did not project to messages[]");
            return None;
        };
        let mut call_diag = HeadroomDiagnostics::default();
        let data = callCompress(url, &projection.messages, model, timeout_ms, opts.compress_user_messages, &mut call_diag).await;
        if call_diag.reason.is_some() && diagnostics.reason.is_none() {
            diagnostics.reason = call_diag.reason.clone();
        }
        if call_diag.endpoint.is_some() {
            diagnostics.endpoint = call_diag.endpoint.clone();
        }
        let data = data?;
        let resp_messages = data.get("messages").and_then(Value::as_array)?.clone();
        {
            let mut d: Option<&mut HeadroomDiagnostics> = Some(diagnostics);
            if !applyProjectedHeadroomMessages(body, &projection, &resp_messages, &mut d, "CommandCode") {
                return None;
            }
        }
        diagnostics.after = Some(captureSizeSnapshot(body));
        return Some(data);
    }

    // OpenAI shape: messages/input go straight to the proxy.
    let key = if body.get("messages").is_some_and(Value::is_array) {
        "messages"
    } else if body.get("input").is_some_and(Value::is_array) {
        "input"
    } else {
        let label = if format.is_empty() { "unknown" } else { format };
        setDiagnosticDirect(diagnostics, &format!("unsupported {} request shape", label));
        return None;
    };
    let payload_messages = body.get(key).and_then(Value::as_array)?.clone();
    let mut call_diag = HeadroomDiagnostics::default();
    let data = callCompress(url, &payload_messages, model, timeout_ms, opts.compress_user_messages, &mut call_diag).await;
    if call_diag.reason.is_some() && diagnostics.reason.is_none() {
        diagnostics.reason = call_diag.reason.clone();
    }
    if call_diag.endpoint.is_some() {
        diagnostics.endpoint = call_diag.endpoint.clone();
    }
    let data = data?;
    let resp_messages = data.get("messages").and_then(Value::as_array)?.clone();
    if let Some(obj) = body.as_object_mut() {
        obj.insert(key.to_string(), Value::Array(resp_messages));
    }
    diagnostics.after = Some(captureSizeSnapshot(body));
    Some(data)
}

pub fn formatHeadroomLog(stats: &Value) -> Option<String> {
    if stats.is_null() {
        return None;
    }
    let before = stats.get("tokens_before").and_then(Value::as_i64).unwrap_or(0);
    let after = stats.get("tokens_after").and_then(Value::as_i64).unwrap_or(0);
    let delta = stats.get("tokens_saved").and_then(Value::as_i64).unwrap_or(0);
    let pct = if before > 0 {
        format!("{:.1}", delta as f64 / before as f64 * 100.0)
    } else {
        "0".to_string()
    };
    let mut out = format!("reported token delta={} before={}", delta, before);
    if after != 0 {
        out += &format!(" after={}", after);
    }
    out += &format!(" ({}%)", pct);
    // JS: `.trim()` pada template — tidak ada spasi tepi; pertahankan.
    Some(out.trim().to_string())
}

pub fn formatHeadroomSizeLog(diagnostics: &HeadroomDiagnostics) -> String {
    let (Some(before), Some(after)) = (diagnostics.before, diagnostics.after) else {
        return String::new();
    };
    let effective = if before.body_bytes > 0 {
        format!("{:.1}", (before.body_bytes as i64 - after.body_bytes as i64) as f64 / before.body_bytes as f64 * 100.0)
    } else {
        "0.0".to_string()
    };
    format!(
        "body={}B→{}B messages={}B→{}B tools={}B→{}B toolHistory={}B→{}B effective={}%",
        before.body_bytes,
        after.body_bytes,
        before.message_bytes,
        after.message_bytes,
        before.tool_schema_bytes,
        after.tool_schema_bytes,
        before.tool_history_bytes,
        after.tool_history_bytes,
        effective
    )
}

pub fn isHeadroomPhantomSavings(stats: Option<&Value>, diagnostics: &HeadroomDiagnostics, min_shrink_ratio: Option<f64>) -> bool {
    let min_shrink_ratio = min_shrink_ratio.unwrap_or(0.05);
    let Some(stats) = stats else { return false };
    let saved = stats.get("tokens_saved").and_then(Value::as_i64).unwrap_or(0);
    if saved <= 0 {
        return false;
    }
    // Keep the body check for savings in Claude's top-level system prompt.
    let check = |before: usize, after: usize| before > 0 && after > 0 && (after as f64) >= before as f64 * (1.0 - min_shrink_ratio);
    let (Some(b), Some(a)) = (diagnostics.before, diagnostics.after) else { return false };
    check(b.body_bytes, a.body_bytes) && check(b.message_bytes, a.message_bytes)
}


#[cfg(test)]
mod tests {
    use serde_json::json;
    use super::*;

    #[test]
    fn endpoint_build_and_mask() {
        assert_eq!(buildCompressEndpoint("http://localhost:8787"), "http://localhost:8787/v1/compress");
        assert_eq!(buildCompressEndpoint("http://localhost:8787/"), "http://localhost:8787/v1/compress");
        assert_eq!(buildCompressEndpoint("http://user:pass@host:9000/base?x=1#frag"), "http://host:9000/base/v1/compress?x=1");
        assert_eq!(maskEndpoint("http://user:pass@host:9000/v1/compress?x=1"), "http://host:9000/v1/compress");
    }

    #[test]
    fn scrub_strips_credentials_and_query() {
        assert_eq!(scrubSensitiveUrlText("http://u:p@h/x?a=1"), "http://h/x");
    }

    #[test]
    fn normalize_timeout_default() {
        assert_eq!(normalizeTimeout(None), 3000);
        assert_eq!(normalizeTimeout(Some(0)), 3000);
        assert_eq!(normalizeTimeout(Some(500)), 500);
    }

    #[test]
    fn claude_projection_collects_text_leaves() {
        let body = json!({
            "system": "sys prompt",
            "messages": [
                {"role": "user", "content": [{"type": "text", "text": "hello"}, {"type": "tool_result", "tool_use_id": "t1", "content": "tool out"}]},
                {"role": "assistant", "content": [{"type": "tool_use", "id": "tu1", "name": "bash", "input": {"cmd": "ls"}}]},
            ]
        });
        let proj = collectClaudeHeadroomMessages(&body).expect("projection");
        assert_eq!(proj.messages.len(), 4);
        assert_eq!(proj.messages[0]["role"], "system");
        assert_eq!(proj.messages[1]["content"], "hello");
        assert_eq!(proj.messages[2]["content"], "tool out");
        assert_eq!(proj.messages[3]["role"], "assistant");
        assert!(proj.targets[3].is_none());
    }

    #[test]
    fn claude_apply_writes_back_only_text_leaves() {
        let mut body = json!({
            "messages": [
                {"role": "user", "content": [{"type": "tool_result", "tool_use_id": "t1", "content": "long tool output here"}]},
            ]
        });
        let proj = collectClaudeHeadroomMessages(&body).expect("projection");
        let compressed = vec![json!({"role": "tool", "tool_call_id": "t1", "content": "short"})];
        let mut diag = HeadroomDiagnostics::default();
        let mut d: Option<&mut HeadroomDiagnostics> = Some(&mut diag);
        assert!(applyProjectedHeadroomMessages(&mut body, &proj, &compressed, &mut d, "Claude"));
        assert_eq!(body["messages"][0]["content"][0]["content"], "short");
    }

    #[test]
    fn kiro_projection_and_no_system_prompt_field() {
        let body = json!({
            "conversationState": {
                "history": [{"userInputMessage": {"systemInstruction": "sys", "content": "hi", "userInputMessageContext": {"toolResults": [{"toolUseId": "k1", "content": [{"text": "out"}]}]}}}],
            }
        });
        let proj = collectKiroHeadroomMessages(&body).expect("projection");
        assert_eq!(proj.messages.len(), 3);
        assert_eq!(proj.messages[0]["role"], "system");
        assert_eq!(proj.messages[2]["role"], "tool");
        assert_eq!(proj.messages[2]["tool_call_id"], "k1");
    }

    #[test]
    fn commandcode_projection() {
        let body = json!({
            "params": {"system": "s", "messages": [
                {"role": "assistant", "content": [{"type": "tool-call", "toolCallId": "c1", "toolName": "bash", "input": {"x": 1}}]},
                {"role": "tool", "content": [{"type": "tool-result", "toolCallId": "c1", "toolName": "bash", "output": {"type": "text", "value": "res"}}]},
            ]}
        });
        let proj = collectCommandCodeHeadroomMessages(&body).expect("projection");
        assert_eq!(proj.messages.len(), 3);
        assert_eq!(proj.messages[2]["content"], "res");
    }

    #[test]
    fn tool_output_projection_responses() {
        let body = json!({
            "input": [
                {"type": "function_call_output", "output": "plain long output text"},
                {"type": "message", "role": "user", "content": "skip"},
            ]
        });
        let proj = collectToolOutputText(&body, FORMATS::OPENAI_RESPONSES).expect("projection");
        assert_eq!(proj.messages.len(), 1);
        assert_eq!(proj.messages[0]["tool_call_id"], "headroom-tool-0");
    }

    #[test]
    fn format_logs() {
        let stats = json!({"tokens_before": 1000, "tokens_after": 400, "tokens_saved": 600});
        assert_eq!(formatHeadroomLog(&stats).unwrap(), "reported token delta=600 before=1000 after=400 (60.0%)");
        assert!(formatHeadroomLog(&Value::Null).is_none());
    }

    #[tokio::test]
    async fn disabled_and_missing_url_fail_open() {
        let mut body = json!({"messages": []});
        let mut diag = HeadroomDiagnostics::default();
        let out = compressWithHeadroom(&mut body, HeadroomOptions { enabled: false, url: Some("http://x".into()), model: None, format: Some("openai".into()), compress_user_messages: None, timeout_ms: None }, Some(&mut diag)).await;
        assert!(out.is_none());
        assert_eq!(diag.reason.as_deref(), Some("disabled"));

        let mut diag2 = HeadroomDiagnostics::default();
        let out = compressWithHeadroom(&mut body, HeadroomOptions { enabled: true, url: None, model: None, format: None, compress_user_messages: None, timeout_ms: None }, Some(&mut diag2)).await;
        assert!(out.is_none());
        assert_eq!(diag2.reason.as_deref(), Some("missing proxy URL"));
    }

    #[tokio::test]
    async fn unsupported_shape_fail_open() {
        let mut body = json!({"nope": true});
        let mut diag = HeadroomDiagnostics::default();
        let out = compressWithHeadroom(&mut body, HeadroomOptions { enabled: true, url: Some("http://127.0.0.1:9".into()), model: None, format: Some("weird".into()), compress_user_messages: None, timeout_ms: Some(50) }, Some(&mut diag)).await;
        assert!(out.is_none());
        assert_eq!(diag.reason.as_deref(), Some("unsupported weird request shape"));
    }
}
