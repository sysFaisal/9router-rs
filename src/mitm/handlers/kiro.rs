//! Port dari 9router `src/mitm/handlers/kiro.js` (CodeWhisperer ⇄ OpenAI + AWS EventStream).
//!
//! ponytail: debug trace file (`kiro-debug.log`) ditulis hanya saat
//! `NODE_ENV=development` persis asal; path-nya di JS relatif ke
//! `__dirname/../../../data/logs/mitm/` — di Rust dihitung dari
//! `DATA_DIR/logs/mitm/kiro-debug.log` (setara untuk bundle standalone).
//! SECURITY: frame payload tidak di-log; hanya panjang/awalan yang
//! di-log saat `DEBUG_MITM` (persis asal).

use std::collections::HashMap;
use std::io::Write;

use serde_json::{json, Map, Value};

use crate::stub_mitm_handlers_base::ResponseSink;
use crate::stub_mitm_logger::err_msg;

fn dbg(msg: &str) {
    if !crate::stub_mitm_config::is_dev() {
        return;
    }
    let dir = crate::stub_mitm_paths::data_dir().join("logs").join("mitm");
    let _ = std::fs::create_dir_all(&dir);
    let path = dir.join("kiro-debug.log");
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(path) {
        use std::time::{SystemTime, UNIX_EPOCH};
        let secs = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
        let _ = writeln!(f, "{secs} {msg}");
    }
}

// ─── CRC32 (polinomial 0xEDB88320, sama seperti AWS EventStream) ───────────

fn crc32_table() -> [u32; 256] {
    let mut t = [0u32; 256];
    for n in 0..256u32 {
        let mut c = n;
        for _ in 0..8 {
            c = if c & 1 != 0 { 0xEDB88320 ^ (c >> 1) } else { c >> 1 };
        }
        t[n as usize] = c;
    }
    t
}

pub fn crc32(buf: &[u8]) -> u32 {
    let table = crc32_table();
    let mut crc = 0xFFFF_FFFFu32;
    for &b in buf {
        crc = (crc >> 8) ^ table[((crc ^ b as u32) & 0xFF) as usize];
    }
    crc ^ 0xFFFF_FFFF
}

pub struct KiroState {
    pub model_id: Option<String>,
    pub tool_call_init: HashMap<usize, (String, String)>, // idx → (id, name)
    pub has_tool_calls: bool,
    pub finish_sent: bool,
    pub usage: Option<Value>,
    pub in_think: bool,
    pub think_buf: String,
    pub initial_sent: bool,
}

pub fn init_kiro_state(model_id: Option<&str>) -> KiroState {
    KiroState {
        model_id: model_id.map(|s| s.to_string()),
        tool_call_init: HashMap::new(),
        has_tool_calls: false,
        finish_sent: false,
        usage: None,
        in_think: false,
        think_buf: String::new(),
        initial_sent: false,
    }
}

/// Ekstrak blok thinking (`<thinking>`/`<think>`, termasuk tag terbelah antar chunk).
pub fn extract_thinking(text: &str, state: &mut KiroState) -> (Option<String>, Option<String>) {
    if text.is_empty() {
        return (None, None);
    }
    let mut working = text.to_string();
    if state.in_think && !state.think_buf.is_empty() {
        working = format!("{}{}", state.think_buf, working);
        state.think_buf.clear();
        state.in_think = false;
    }
    let lower = working.to_ascii_lowercase();
    let (tag, close_tag, start_idx) = if let Some(i) = lower.find("<thinking>") {
        ("<thinking>", "</thinking>", i)
    } else if let Some(i) = lower.find("<think>") {
        ("<think>", "</think>", i)
    } else {
        return (None, Some(working));
    };
    let end_idx = working[start_idx + tag.len()..]
        .find(close_tag)
        .map(|i| start_idx + tag.len() + i);
    match end_idx {
        None => {
            state.in_think = true;
            state.think_buf = working[start_idx..].to_string();
            let before = working[..start_idx].trim().to_string();
            (None, if before.is_empty() { None } else { Some(before) })
        }
        Some(end) => {
            let thinking = working[start_idx + tag.len()..end].to_string();
            let before = working[..start_idx].trim().to_string();
            let after = working[end + close_tag.len()..].trim().to_string();
            let rest = format!("{before}{after}");
            let (sub_thinking, sub_text) = if rest.is_empty() {
                (None, None)
            } else {
                let mut tmp = KiroState {
                    model_id: state.model_id.clone(),
                    tool_call_init: HashMap::new(),
                    has_tool_calls: false,
                    finish_sent: false,
                    usage: None,
                    in_think: false,
                    think_buf: String::new(),
                    initial_sent: false,
                };
                let r = extract_thinking(&rest, &mut tmp);
                state.in_think = tmp.in_think;
                state.think_buf = tmp.think_buf.clone();
                r
            };
            let _ = sub_thinking; // asal: `thinking: thinking || null` hanya blok pertama
            (
                if thinking.is_empty() { None } else { Some(thinking) },
                sub_text,
            )
        }
    }
}

// ─── AWS EventStream frame builder ──────────────────────────────────────────

fn encode_header(name: &str, value: &str) -> Vec<u8> {
    let name_b = name.as_bytes();
    let val_b = value.as_bytes();
    let mut buf = Vec::with_capacity(1 + name_b.len() + 1 + 2 + val_b.len());
    buf.push(name_b.len() as u8);
    buf.extend_from_slice(name_b);
    buf.push(7); // string type
    buf.extend_from_slice(&(val_b.len() as u16).to_be_bytes());
    buf.extend_from_slice(val_b);
    buf
}

pub fn build_event_stream_frame(event_type: &str, payload: &Value, content_type: &str) -> Vec<u8> {
    let payload_buf = serde_json::to_vec(payload).unwrap_or_default();
    let mut headers_buf = Vec::new();
    headers_buf.extend(encode_header(":message-type", "event"));
    headers_buf.extend(encode_header(":event-type", event_type));
    headers_buf.extend(encode_header(":content-type", content_type));
    let headers_len = headers_buf.len();
    let total_len = 4 + 4 + 4 + headers_len + payload_buf.len() + 4;
    let mut frame = vec![0u8; total_len];
    frame[0..4].copy_from_slice(&(total_len as u32).to_be_bytes());
    frame[4..8].copy_from_slice(&(headers_len as u32).to_be_bytes());
    let prelude_crc = crc32(&frame[0..8]);
    frame[8..12].copy_from_slice(&prelude_crc.to_be_bytes());
    frame[12..12 + headers_len].copy_from_slice(&headers_buf);
    frame[12 + headers_len..12 + headers_len + payload_buf.len()].copy_from_slice(&payload_buf);
    let msg_crc = crc32(&frame[..total_len - 4]);
    frame[total_len - 4..].copy_from_slice(&msg_crc.to_be_bytes());
    frame
}

pub fn build_initial_response_frame(conversation_id: &str) -> Vec<u8> {
    build_event_stream_frame(
        "initial-response",
        &json!({ "conversationId": conversation_id }),
        "application/x-amz-json-1.0",
    )
}

fn with_initial_frame(state: &mut KiroState, frames: Vec<Vec<u8>>) -> Option<Vec<Vec<u8>>> {
    if state.initial_sent {
        return if frames.is_empty() { None } else { Some(frames) };
    }
    state.initial_sent = true;
    let mut out = vec![build_initial_response_frame("")];
    out.extend(frames);
    Some(out)
}

// ─── CodeWhisperer → OpenAI ────────────────────────────────────────────────

fn safe_args_string(value: Option<&Value>) -> String {
    match value {
        Some(Value::String(s)) => s.clone(),
        Some(v) => serde_json::to_string(v).unwrap_or_else(|_| "{}".to_string()),
        None => "{}".to_string(),
    }
}

fn convert_user_input_message(uim: &Value) -> Vec<Value> {
    let mut out = Vec::new();
    let empty: Vec<Value> = Vec::new();
    let tool_results = uim
        .pointer("/userInputMessageContext/toolResults")
        .and_then(|v| v.as_array())
        .unwrap_or(&empty);

    for tr in tool_results {
        let text = tr
            .get("content")
            .and_then(|v| v.as_array())
            .map(|arr| {
                arr.iter()
                    .filter_map(|c| c.get("text").and_then(|t| t.as_str()))
                    .collect::<Vec<_>>()
                    .join("\n")
            })
            .unwrap_or_default();
        out.push(json!({
            "role": "tool",
            "tool_call_id": tr.get("toolUseId").and_then(|v| v.as_str()).unwrap_or(""),
            "content": text,
        }));
    }

    let mime = |fmt: &str| -> Option<&'static str> {
        match fmt {
            "png" => Some("image/png"),
            "jpeg" | "jpg" => Some("image/jpeg"),
            "gif" => Some("image/gif"),
            "webp" => Some("image/webp"),
            _ => None,
        }
    };
    let mut image_parts: Vec<Value> = Vec::new();
    if let Some(images) = uim.get("images").and_then(|v| v.as_array()) {
        for image in images {
            let fmt = image.get("format").and_then(|v| v.as_str()).unwrap_or("");
            let bytes = image
                .pointer("/source/bytes")
                .and_then(|v| v.as_str())
                .unwrap_or("");
            if let (Some(m), false) = (mime(fmt), bytes.is_empty()) {
                image_parts.push(json!({
                    "type": "image_url",
                    "image_url": { "url": format!("data:{m};base64,{bytes}") },
                }));
            }
        }
    }

    let text = uim.get("content").and_then(|v| v.as_str()).unwrap_or("").trim().to_string();
    if !image_parts.is_empty() {
        let mut content: Vec<Value> = Vec::new();
        if !text.is_empty() {
            content.push(json!({ "type": "text", "text": text }));
        }
        content.extend(image_parts);
        out.push(json!({ "role": "user", "content": content }));
    } else if !text.is_empty() || tool_results.is_empty() {
        out.push(json!({ "role": "user", "content": text }));
    }
    out
}

fn convert_assistant_response_message(arm: &Value) -> Value {
    let empty: Vec<Value> = Vec::new();
    let tool_uses = arm.get("toolUses").and_then(|v| v.as_array()).unwrap_or(&empty);
    if !tool_uses.is_empty() {
        let calls: Vec<Value> = tool_uses
            .iter()
            .map(|tu| {
                json!({
                    "id": tu.get("toolUseId").and_then(|v| v.as_str())
                        .map(|s| s.to_string())
                        .unwrap_or_else(|| format!("call_{}", now_ms())),
                    "type": "function",
                    "function": {
                        "name": tu.get("name").and_then(|v| v.as_str()).unwrap_or(""),
                        "arguments": safe_args_string(tu.get("input")),
                    },
                })
            })
            .collect();
        return json!({
            "role": "assistant",
            "content": arm.get("content").cloned().unwrap_or(Value::Null),
            "tool_calls": calls,
        });
    }
    json!({
        "role": "assistant",
        "content": arm.get("content").and_then(|v| v.as_str()).unwrap_or(""),
    })
}

fn now_ms() -> u128 {
    use std::time::{SystemTime, UNIX_EPOCH};
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_millis()).unwrap_or(0)
}

/// conversationState → OpenAI messages[].
pub fn code_whisperer_to_messages(body: &Value) -> Vec<Value> {
    let empty: Vec<Value> = Vec::new();
    let history = body
        .pointer("/conversationState/history")
        .and_then(|v| v.as_array())
        .unwrap_or(&empty);
    let mut messages = Vec::new();
    for item in history {
        if let Some(uim) = item.get("userInputMessage") {
            messages.extend(convert_user_input_message(uim));
        } else if let Some(arm) = item.get("assistantResponseMessage") {
            messages.push(convert_assistant_response_message(arm));
        }
    }
    if let Some(uim) = body.pointer("/conversationState/currentMessage/userInputMessage") {
        messages.extend(convert_user_input_message(uim));
    }
    messages
}

/// Tool definitions CodeWhisperer → OpenAI.
pub fn extract_tools(body: &Value) -> Vec<Value> {
    let empty: Vec<Value> = Vec::new();
    let from_current = body
        .pointer("/conversationState/currentMessage/userInputMessage/userInputMessageContext/tools")
        .and_then(|v| v.as_array())
        .unwrap_or(&empty);
    let from_history = body
        .pointer("/conversationState/history")
        .and_then(|v| v.as_array())
        .and_then(|h| {
            h.iter().find_map(|item| {
                item.pointer("/userInputMessage/userInputMessageContext/tools")
                    .and_then(|v| v.as_array())
            })
        })
        .unwrap_or(&empty);
    let cw_tools = if !from_current.is_empty() { from_current } else { from_history };
    cw_tools
        .iter()
        .map(|item| {
            let spec = item.get("toolSpecification").unwrap_or(item);
            let name = spec.get("name").and_then(|v| v.as_str()).unwrap_or("");
            json!({
                "type": "function",
                "function": {
                    "name": name,
                    "description": spec.get("description").and_then(|v| v.as_str())
                        .map(|s| s.to_string())
                        .unwrap_or_else(|| format!("Tool: {name}")),
                    "parameters": spec.pointer("/inputSchema/json").cloned()
                        .unwrap_or_else(|| json!({ "type": "object", "properties": {}, "required": [] })),
                },
            })
        })
        .collect()
}

// ─── OpenAI SSE → EventStream ──────────────────────────────────────────────

fn emit_finish(state: &mut KiroState) -> Option<Vec<Vec<u8>>> {
    let mut frames = Vec::new();
    if state.has_tool_calls {
        let mut keys: Vec<usize> = state.tool_call_init.keys().copied().collect();
        keys.sort();
        for idx in keys {
            let (id, name) = state.tool_call_init.get(&idx).cloned().unwrap_or_default();
            frames.push(build_event_stream_frame(
                "toolUseEvent",
                &json!({ "name": name, "stop": true, "toolUseId": id }),
                "application/json",
            ));
        }
    } else {
        frames.push(build_event_stream_frame("messageStopEvent", &json!({}), "application/json"));
    }
    state.finish_sent = true;
    if let Some(usage) = &state.usage {
        frames.push(build_event_stream_frame(
            "usageEvent",
            &json!({
                "inputTokens": usage.get("prompt_tokens").and_then(|v| v.as_u64()).unwrap_or(0),
                "outputTokens": usage.get("completion_tokens").and_then(|v| v.as_u64()).unwrap_or(0),
            }),
            "application/json",
        ));
    }
    state.tool_call_init.clear();
    if frames.is_empty() { None } else { Some(frames) }
}

/// Konversi satu chunk OpenAI SSE → frame EventStream. `None` chunk = flush.
pub fn convert_openai_to_kiro(chunk: Option<&Value>, state: &mut KiroState) -> Option<Vec<Vec<u8>>> {
    let Some(chunk) = chunk else {
        if state.finish_sent {
            return None;
        }
        if state.in_think && !state.think_buf.is_empty() {
            state.in_think = false;
            let thinking = std::mem::take(&mut state.think_buf);
            let frame = build_event_stream_frame(
                "reasoningContentEvent",
                &json!({
                    "content": thinking,
                    "modelId": state.model_id.clone().unwrap_or_else(|| "kiro-unknown".to_string()),
                }),
                "application/json",
            );
            return with_initial_frame(state, vec![frame]);
        }
        let frame = build_event_stream_frame("messageStopEvent", &json!({}), "application/json");
        return with_initial_frame(state, vec![frame]);
    };

    let mut frames: Vec<Vec<u8>> = Vec::new();
    let choice = chunk.get("choices").and_then(|v| v.as_array()).and_then(|a| a.first());
    let delta = choice.and_then(|c| c.get("delta")).cloned().unwrap_or(Value::Null);

    if state.model_id.is_none() {
        if let Some(m) = chunk.get("model").and_then(|v| v.as_str()) {
            state.model_id = Some(m.to_string());
        }
    }
    let model_id = state.model_id.clone().unwrap_or_else(|| "unknown".to_string());

    if let Some(usage) = chunk.get("usage") {
        if !usage.is_null() {
            state.usage = Some(usage.clone());
        }
    }

    if let Some(tool_calls) = delta.get("tool_calls").and_then(|v| v.as_array()) {
        state.has_tool_calls = true;
        for tc in tool_calls {
            let idx = tc.get("index").and_then(|v| v.as_u64()).unwrap_or(0) as usize;
            let tc_id = tc.get("id").and_then(|v| v.as_str()).unwrap_or("");
            let tc_name = tc.pointer("/function/name").and_then(|v| v.as_str()).unwrap_or("");
            if !tc_id.is_empty() && !tc_name.is_empty() && !state.tool_call_init.contains_key(&idx) {
                state.tool_call_init.insert(idx, (tc_id.to_string(), tc_name.to_string()));
                dbg(&format!("toolUseEvent init: {tc_name} ({tc_id})"));
                frames.push(build_event_stream_frame(
                    "toolUseEvent",
                    &json!({ "name": tc_name, "toolUseId": tc_id }),
                    "application/json",
                ));
            }
            if let Some(args) = tc.pointer("/function/arguments").and_then(|v| v.as_str()) {
                if !args.is_empty() {
                    let (init_id, init_name) = state
                        .tool_call_init
                        .get(&idx)
                        .cloned()
                        .unwrap_or_default();
                    dbg(&format!("toolUseEvent fragment: {}", &args[..args.len().min(100)]));
                    frames.push(build_event_stream_frame(
                        "toolUseEvent",
                        &json!({
                            "input": args,
                            "name": if !init_name.is_empty() { init_name } else { tc_name.to_string() },
                            "toolUseId": if !init_id.is_empty() { init_id } else { tc_id.to_string() },
                        }),
                        "application/json",
                    ));
                }
            }
        }
    }

    if let Some(rc) = delta.get("reasoning_content").and_then(|v| v.as_str()) {
        if !rc.is_empty() {
            frames.push(build_event_stream_frame(
                "reasoningContentEvent",
                &json!({ "content": rc, "modelId": model_id }),
                "application/json",
            ));
        }
    }

    if let Some(content) = delta.get("content").and_then(|v| v.as_str()) {
        if !content.is_empty() {
            let (thinking, text) = extract_thinking(content, state);
            if let Some(t) = thinking {
                frames.push(build_event_stream_frame(
                    "reasoningContentEvent",
                    &json!({ "content": t, "modelId": model_id }),
                    "application/json",
                ));
            }
            if let Some(t) = text {
                frames.push(build_event_stream_frame(
                    "assistantResponseEvent",
                    &json!({ "content": t, "modelId": model_id }),
                    "application/json",
                ));
            }
        }
    }

    if let Some(choice_v) = choice {
        if choice_v.get("finish_reason").map(|v| !v.is_null()).unwrap_or(false) {
            if let Some(finish) = emit_finish(state) {
                frames.extend(finish);
            }
        }
    }

    if frames.is_empty() {
        if !state.initial_sent {
            return with_initial_frame(state, Vec::new());
        }
        return None;
    }
    with_initial_frame(state, frames)
}

/// Deteksi format binary AWS EventStream (prelude masuk akal).
pub fn is_binary_event_stream(buffer: &[u8]) -> bool {
    if buffer.len() < 12 {
        return false;
    }
    let total = u32::from_be_bytes([buffer[0], buffer[1], buffer[2], buffer[3]]) as usize;
    let headers = u32::from_be_bytes([buffer[4], buffer[5], buffer[6], buffer[7]]) as usize;
    total > 12 && total < 1_000_000 && headers < total.saturating_sub(12)
}

/// Intercept Kiro IDE: parse CodeWhisperer → OpenAI → router → EventStream.
pub async fn intercept<S: ResponseSink>(
    client_headers: &HashMap<String, String>,
    body_buffer: &[u8],
    mapped_model: &str,
    res: &mut S,
) {
    match intercept_inner(client_headers, body_buffer, mapped_model, res).await {
        Ok(()) => {}
        Err(e) => {
            err_msg(&format!("[Kiro MITM] Request processing failed: {e}"));
            if !res.headers_sent() {
                let mut h = HashMap::new();
                h.insert("Content-Type".to_string(), "application/json".to_string());
                res.write_head(500, &h);
            }
            let mut err = Map::new();
            err.insert("message".to_string(), Value::String(e));
            err.insert("type".to_string(), Value::String("mitm_error".to_string()));
            err.insert("handler".to_string(), Value::String("kiro".to_string()));
            res.end(json!({ "error": err }).to_string().as_bytes());
        }
    }
}

async fn intercept_inner<S: ResponseSink>(
    client_headers: &HashMap<String, String>,
    body_buffer: &[u8],
    mapped_model: &str,
    res: &mut S,
) -> Result<(), String> {
    if is_binary_event_stream(body_buffer) {
        return Err(format!(
            "Binary EventStream format detected ({}B) - request should use passthrough instead of intercept",
            body_buffer.len()
        ));
    }
    let body: Value = serde_json::from_slice(body_buffer).map_err(|e| e.to_string())?;
    let messages = code_whisperer_to_messages(&body);
    if messages.is_empty() {
        return Err("codeWhispererToMessages produced 0 messages — check request body".to_string());
    }
    let tools = extract_tools(&body);
    let mut openai_body = json!({
        "model": mapped_model,
        "messages": messages,
        "stream": true,
    });
    if !tools.is_empty() {
        if let Some(obj) = openai_body.as_object_mut() {
            obj.insert("tools".to_string(), Value::Array(tools));
            obj.insert("tool_choice".to_string(), Value::String("auto".to_string()));
        }
    }
    let router_res = crate::stub_mitm_handlers_base::fetch_router(
        &openai_body,
        "/v1/chat/completions",
        client_headers,
    )
    .await?;
    let mut state = init_kiro_state(Some(mapped_model));
    crate::stub_mitm_handlers_base::pipe_transformed_event_stream(
        router_res,
        res,
        &mut state,
        convert_openai_to_kiro,
    )
    .await;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn crc32_known() {
        // CRC32("123456789") = 0xCBF43926
        assert_eq!(crc32(b"123456789"), 0xCBF43926);
    }

    #[test]
    fn frame_roundtrip_lengths() {
        let f = build_event_stream_frame("messageStopEvent", &json!({}), "application/json");
        let total = u32::from_be_bytes([f[0], f[1], f[2], f[3]]) as usize;
        assert_eq!(total, f.len());
        let headers_len = u32::from_be_bytes([f[4], f[5], f[6], f[7]]) as usize;
        assert!(headers_len > 0 && headers_len < total);
        assert_eq!(crc32(&f[..8]), u32::from_be_bytes([f[8], f[9], f[10], f[11]]));
    }

    #[test]
    fn converts_messages() {
        let body = json!({
            "conversationState": {
                "history": [
                    { "userInputMessage": { "content": "hi" } },
                    { "assistantResponseMessage": { "content": "hello" } }
                ],
                "currentMessage": { "userInputMessage": { "content": "again" } }
            }
        });
        let msgs = code_whisperer_to_messages(&body);
        assert_eq!(msgs.len(), 3);
        assert_eq!(msgs[0]["content"], "hi");
    }

    #[test]
    fn thinking_extract_complete() {
        let mut st = init_kiro_state(None);
        let (t, txt) = extract_thinking("a<thinking>deep</thinking>b", &mut st);
        assert_eq!(t.as_deref(), Some("deep"));
        assert_eq!(txt.as_deref(), Some("ab"));
    }

    #[test]
    fn thinking_buffered_partial() {
        let mut st = init_kiro_state(None);
        let (t, txt) = extract_thinking("x<thinking>part", &mut st);
        assert_eq!(t, None);
        assert_eq!(txt.as_deref(), Some("x"));
        let (t2, _) = extract_thinking("ial</thinking>y", &mut st);
        assert_eq!(t2.as_deref(), Some("partial"));
    }
}
