//! Port 1:1 dari 9router `open-sse/transformer/responsesTransformer.js`
//! (443 baris): Chat Completions SSE -> Codex Responses API SSE.
//!
//! JS name mapping: `createResponsesLogger` -> [`create_responses_logger`],
//! `createResponsesApiTransformStream` ->
//! [`create_responses_api_transform_stream`] (struct
//! [`ResponsesApiTransformStream`], `transform(chunk)` -> [`push_chunk`],
//! `flush(controller)` -> [`flush`]).
//!
//! Perbedaan yang dipaksa port:
//! - `TransformStream` web tidak ada padanannya; stateful struct dengan
//!   `push_chunk(&[u8]) -> Vec<u8>` (byte yang di-`enqueue` JS asal) dan
//!   `flush() -> Vec<u8>` memberi kontrak yang sama untuk wiring
//!   (axum/reqwest chunk bytes).
//! - Logger `fs`/`path` Node: di Rust memakai `std::fs` (selalu ada di
//!   native). Kegagalan `create_dir_all` setara `catch -> return null`
//!   menjadi `None`. `Math.random().toString(36).slice(2, 8)` menjadi 6
//!   char base36 dari `getrandom` (string ini hanya dipakai sebagai nama
//!   direktori unik, tidak kontraktual); pola sama seperti
//!   `translator/webTools.rs`.
//! - Indeks output (`choice.index`, `tc.index`) dipaksa ke `i64`; JS asal
//!   juga hanya memakai nilai integer pada jalur ini (`parseInt(idx)` di
//!   close handler). Kunci map `BTreeMap` menjaga urutan iterasi numerik
//!   naik yang sama dengan iterasi kunci integer-like pada objek JS.

#![allow(dead_code)]

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use serde_json::{json, Value};

// ---------------------------------------------------------------------------
// Waktu & id acak (Date.now / Math.random asal)
// ---------------------------------------------------------------------------

fn now_ms() -> u128 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0)
}

fn now_sec() -> i64 {
    (now_ms() / 1000) as i64
}

/// `Math.random().toString(36).slice(2, 2 + len)` — char base36 acak.
fn random_base36(len: usize) -> String {
    const DIGITS36: &[u8; 36] = b"0123456789abcdefghijklmnopqrstuvwxyz";
    let mut buf = vec![0u8; len];
    if getrandom::fill(&mut buf).is_err() {
        // Fail-open deterministik: asal tidak pernah gagal (Math.random).
        let seed = now_ms() as u64
            ^ (std::process::id() as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15);
        for (i, byte) in buf.iter_mut().enumerate() {
            let shift = (i % 8) * 8;
            *byte = ((seed >> shift) ^ (seed.wrapping_mul(0x2545_F491_4F6C_DD1D) >> shift)) as u8;
        }
    }
    buf.iter()
        .map(|b| DIGITS36[(*b % 36) as usize] as char)
        .collect()
}

/// Nilai JS truthy untuk field string/id: string non-kosong, atau
/// number/bool yang akan di-stringifikasi template literal asal.
fn js_id_string(v: Option<&Value>) -> Option<String> {
    match v {
        Some(Value::String(s)) if !s.is_empty() => Some(s.clone()),
        Some(Value::Number(n)) if n.as_f64() != Some(0.0) => Some(n.to_string()),
        Some(Value::Bool(true)) => Some("true".to_string()),
        _ => None,
    }
}

/// `value || 0` / `value ?? 0` untuk indeks (number/string numerik).
fn js_index(v: Option<&Value>) -> i64 {
    match v {
        Some(Value::Number(n)) => n
            .as_i64()
            .or_else(|| n.as_u64().map(|u| u as i64))
            .or_else(|| n.as_f64().map(|f| f as i64))
            .unwrap_or(0),
        Some(Value::String(s)) => s.trim().parse().unwrap_or(0),
        _ => 0,
    }
}

/// Truthiness JS untuk `finish_reason` (string non-kosong pada praktiknya).
fn js_truthy(v: &Value) -> bool {
    match v {
        Value::Null => false,
        Value::Bool(b) => *b,
        Value::Number(n) => n.as_f64().map(|f| f != 0.0).unwrap_or(false),
        Value::String(s) => !s.is_empty(),
        Value::Array(_) | Value::Object(_) => true,
    }
}

/// Capture grup 1 dari regex asal `/^data:\s*(.+)$/m` pada satu pesan SSE:
/// baris pertama yang diawali `data:` dengan isi non-kosong setelah spasi.
fn data_payload(msg: &str) -> Option<&str> {
    for line in msg.lines() {
        if let Some(rest) = line.strip_prefix("data:") {
            if !rest.is_empty() {
                return Some(rest.trim_start());
            }
        }
    }
    None
}

// ---------------------------------------------------------------------------
// createResponsesLogger (Node fs) -> create_responses_logger (std::fs)
// ---------------------------------------------------------------------------

/// Logger file asal: menampung event input/output lalu menulis
/// `1_input_stream.txt` / `2_output_stream.txt` saat `flush`.
pub struct ResponsesLogger {
    log_dir: PathBuf,
    input_events: Vec<String>,
    output_events: Vec<String>,
}

impl ResponsesLogger {
    /// `logInput(event)` asal.
    pub fn log_input(&mut self, event: &str) {
        self.input_events.push(event.to_string());
    }

    /// `logOutput(event)` asal.
    pub fn log_output(&mut self, event: &str) {
        self.output_events.push(event.to_string());
    }

    /// `flush()` asal: tulis kedua file; gagal -> log console, tidak throw.
    pub fn flush(&self) {
        let write_all = |this: &Self| -> std::io::Result<()> {
            std::fs::write(
                this.log_dir.join("1_input_stream.txt"),
                this.input_events.join("\n"),
            )?;
            std::fs::write(
                this.log_dir.join("2_output_stream.txt"),
                this.output_events.join("\n"),
            )
        };
        if let Err(e) = write_all(self) {
            println!("[RESPONSES] Failed to write logs: {e}");
        }
    }
}

/// `createResponsesLogger(model, logsDir = null)` asal.
///
/// Di JS worker tanpa `fs.mkdirSync` fungsi mengembalikan `null`; di Rust
/// `std::fs` selalu tersedia, jadi padanannya adalah kegagalan mkdir
/// menghasilkan `None` (perilaku `catch -> return null` asal).
pub fn create_responses_logger(model: &str, logs_dir: Option<&Path>) -> Option<ResponsesLogger> {
    // new Date().toISOString().replace(/[:.]/g, "").slice(0, 15)
    let iso = chrono::Utc::now().format("%Y-%m-%dT%H:%M:%S%.3fZ").to_string();
    let cleaned: String = iso.chars().filter(|c| *c != ':' && *c != '.').collect();
    let timestamp = &cleaned[..15.min(cleaned.len())];
    let unique_id = random_base36(6);
    let base_dir = logs_dir
        .map(Path::to_path_buf)
        .unwrap_or_else(|| std::env::current_dir().unwrap_or_else(|_| PathBuf::from(".")));
    let log_dir = base_dir
        .join("logs")
        .join(format!("responses_{model}_{timestamp}_{unique_id}"));

    std::fs::create_dir_all(&log_dir).ok()?;

    Some(ResponsesLogger {
        log_dir,
        input_events: Vec::new(),
        output_events: Vec::new(),
    })
}

// ---------------------------------------------------------------------------
// createResponsesApiTransformStream -> ResponsesApiTransformStream
// ---------------------------------------------------------------------------

/// State `transform` + `flush` asal, 1:1 (nama field JS -> snake_case).
pub struct ResponsesApiTransformStream {
    seq: u64,
    response_id: String,
    created: i64,
    started: bool,
    msg_text_buf: BTreeMap<i64, String>,
    msg_item_added: BTreeMap<i64, bool>,
    msg_content_added: BTreeMap<i64, bool>,
    msg_item_done: BTreeMap<i64, bool>,
    reasoning_id: String,
    reasoning_index: i64,
    reasoning_buf: String,
    reasoning_part_added: bool,
    reasoning_done: bool,
    in_thinking: bool,
    func_args_buf: BTreeMap<i64, String>,
    func_names: BTreeMap<i64, String>,
    func_call_ids: BTreeMap<i64, String>,
    func_args_done: BTreeMap<i64, bool>,
    func_item_done: BTreeMap<i64, bool>,
    buffer: String,
    completed_sent: bool,
    logger: Option<ResponsesLogger>,
}

impl ResponsesApiTransformStream {
    /// `createResponsesApiTransformStream(null)` asal.
    pub fn new() -> Self {
        Self::with_logger(None)
    }

    /// `createResponsesApiTransformStream(logger)` asal.
    pub fn with_logger(logger: Option<ResponsesLogger>) -> Self {
        Self {
            seq: 0,
            response_id: format!("resp_{}", now_ms()),
            created: now_sec(),
            started: false,
            msg_text_buf: BTreeMap::new(),
            msg_item_added: BTreeMap::new(),
            msg_content_added: BTreeMap::new(),
            msg_item_done: BTreeMap::new(),
            reasoning_id: String::new(),
            reasoning_index: -1,
            reasoning_buf: String::new(),
            reasoning_part_added: false,
            reasoning_done: false,
            in_thinking: false,
            func_args_buf: BTreeMap::new(),
            func_names: BTreeMap::new(),
            func_call_ids: BTreeMap::new(),
            func_args_done: BTreeMap::new(),
            func_item_done: BTreeMap::new(),
            buffer: String::new(),
            completed_sent: false,
            logger,
        }
    }

    /// `nextSeq()` + `emit(controller, eventType, data)` asal.
    fn emit(&mut self, out: &mut Vec<u8>, event_type: &str, mut data: Value) {
        self.seq += 1;
        if let Some(obj) = data.as_object_mut() {
            obj.insert("sequence_number".to_string(), json!(self.seq));
        }
        let payload = serde_json::to_string(&data).unwrap_or_default();
        let output = format!("event: {event_type}\ndata: {payload}\n\n");
        if let Some(logger) = self.logger.as_mut() {
            logger.log_output(output.trim());
        }
        out.extend_from_slice(output.as_bytes());
    }

    /// `startReasoning(controller, idx)` asal.
    fn start_reasoning(&mut self, out: &mut Vec<u8>, idx: i64) {
        if self.reasoning_id.is_empty() {
            self.reasoning_id = format!("rs_{}_{idx}", self.response_id);
            self.reasoning_index = idx;
            let reasoning_id = self.reasoning_id.clone();

            self.emit(out, "response.output_item.added", json!({
                "type": "response.output_item.added",
                "output_index": idx,
                "item": {
                    "id": reasoning_id,
                    "type": "reasoning",
                    "summary": []
                }
            }));

            self.emit(out, "response.reasoning_summary_part.added", json!({
                "type": "response.reasoning_summary_part.added",
                "item_id": reasoning_id,
                "output_index": idx,
                "summary_index": 0,
                "part": { "type": "summary_text", "text": "" }
            }));
            self.reasoning_part_added = true;
        }
    }

    /// `emitReasoningDelta(controller, text)` asal.
    fn emit_reasoning_delta(&mut self, out: &mut Vec<u8>, text: &str) {
        if text.is_empty() {
            return;
        }
        self.reasoning_buf.push_str(text);
        let item_id = self.reasoning_id.clone();
        let output_index = self.reasoning_index;
        self.emit(out, "response.reasoning_summary_text.delta", json!({
            "type": "response.reasoning_summary_text.delta",
            "item_id": item_id,
            "output_index": output_index,
            "summary_index": 0,
            "delta": text
        }));
    }

    /// `closeReasoning(controller)` asal.
    fn close_reasoning(&mut self, out: &mut Vec<u8>) {
        if !self.reasoning_id.is_empty() && !self.reasoning_done {
            self.reasoning_done = true;
            let reasoning_id = self.reasoning_id.clone();
            let output_index = self.reasoning_index;
            let buf = self.reasoning_buf.clone();

            self.emit(out, "response.reasoning_summary_text.done", json!({
                "type": "response.reasoning_summary_text.done",
                "item_id": reasoning_id,
                "output_index": output_index,
                "summary_index": 0,
                "text": buf
            }));

            self.emit(out, "response.reasoning_summary_part.done", json!({
                "type": "response.reasoning_summary_part.done",
                "item_id": reasoning_id.clone(),
                "output_index": output_index,
                "summary_index": 0,
                "part": { "type": "summary_text", "text": buf }
            }));

            self.emit(out, "response.output_item.done", json!({
                "type": "response.output_item.done",
                "output_index": output_index,
                "item": {
                    "id": reasoning_id,
                    "type": "reasoning",
                    "summary": [{ "type": "summary_text", "text": buf }]
                }
            }));
        }
    }

    /// `closeMessage(controller, idx)` asal.
    fn close_message(&mut self, out: &mut Vec<u8>, idx: i64) {
        let added = self.msg_item_added.get(&idx).copied().unwrap_or(false);
        let done = self.msg_item_done.get(&idx).copied().unwrap_or(false);
        if added && !done {
            self.msg_item_done.insert(idx, true);
            let full_text = self.msg_text_buf.get(&idx).cloned().unwrap_or_default();
            let msg_id = format!("msg_{}_{idx}", self.response_id);

            self.emit(out, "response.output_text.done", json!({
                "type": "response.output_text.done",
                "item_id": msg_id,
                "output_index": idx,
                "content_index": 0,
                "text": full_text,
                "logprobs": []
            }));

            self.emit(out, "response.content_part.done", json!({
                "type": "response.content_part.done",
                "item_id": msg_id,
                "output_index": idx,
                "content_index": 0,
                "part": { "type": "output_text", "annotations": [], "logprobs": [], "text": full_text }
            }));

            self.emit(out, "response.output_item.done", json!({
                "type": "response.output_item.done",
                "output_index": idx,
                "item": {
                    "id": msg_id,
                    "type": "message",
                    "content": [{ "type": "output_text", "annotations": [], "logprobs": [], "text": full_text }],
                    "role": "assistant"
                }
            }));
        }
    }

    /// `closeToolCall(controller, idx)` asal.
    fn close_tool_call(&mut self, out: &mut Vec<u8>, idx: i64) {
        let call_id = self.func_call_ids.get(&idx).cloned();
        let item_done = self.func_item_done.get(&idx).copied().unwrap_or(false);
        if let Some(call_id) = call_id {
            if !item_done {
                let args = self
                    .func_args_buf
                    .get(&idx)
                    .cloned()
                    .unwrap_or_else(|| "{}".to_string());
                let name = self.func_names.get(&idx).cloned().unwrap_or_default();
                let item_id = format!("fc_{call_id}");

                self.emit(out, "response.function_call_arguments.done", json!({
                    "type": "response.function_call_arguments.done",
                    "item_id": item_id,
                    "output_index": idx,
                    "arguments": args
                }));

                self.emit(out, "response.output_item.done", json!({
                    "type": "response.output_item.done",
                    "output_index": idx,
                    "item": {
                        "id": item_id,
                        "type": "function_call",
                        "arguments": args,
                        "call_id": call_id,
                        "name": name
                    }
                }));

                self.func_item_done.insert(idx, true);
                self.func_args_done.insert(idx, true);
            }
        }
    }

    /// `sendCompleted(controller)` asal.
    fn send_completed(&mut self, out: &mut Vec<u8>) {
        if !self.completed_sent {
            self.completed_sent = true;
            let response_id = self.response_id.clone();
            let created = self.created;
            self.emit(out, "response.completed", json!({
                "type": "response.completed",
                "response": {
                    "id": response_id,
                    "object": "response",
                    "created_at": created,
                    "status": "completed",
                    "background": false,
                    "error": null
                }
            }));
        }
    }

    /// Satu pesan SSE (`msg` dari split `\n\n`) — isi loop `transform` asal.
    fn process_message(&mut self, out: &mut Vec<u8>, msg: &str) {
        if msg.trim().is_empty() {
            return;
        }
        let Some(data_match) = data_payload(msg) else {
            return;
        };
        let data_str = data_match.trim();
        if data_str == "[DONE]" {
            return;
        }
        let Ok(parsed) = serde_json::from_str::<Value>(data_str) else {
            return;
        };
        let choices = parsed.get("choices").and_then(Value::as_array);
        let Some(choices) = choices.filter(|c| !c.is_empty()) else {
            return;
        };
        // `parsed.choices[0]` — clone agar tidak meminjam `parsed` saat
        // memanggil method &mut self di bawah.
        let choice = choices[0].clone();
        let idx = js_index(choice.get("index"));
        let delta = choice.get("delta").cloned().unwrap_or(Value::Null);

        // Emit initial events
        if !self.started {
            self.started = true;
            if let Some(id) = js_id_string(parsed.get("id")) {
                self.response_id = format!("resp_{id}");
            }
            let response_id = self.response_id.clone();
            let created = self.created;

            self.emit(out, "response.created", json!({
                "type": "response.created",
                "response": {
                    "id": response_id,
                    "object": "response",
                    "created_at": created,
                    "status": "in_progress",
                    "background": false,
                    "error": null,
                    "output": []
                }
            }));

            self.emit(out, "response.in_progress", json!({
                "type": "response.in_progress",
                "response": {
                    "id": response_id,
                    "object": "response",
                    "created_at": created,
                    "status": "in_progress"
                }
            }));
        }

        // Handle reasoning_content (OpenAI native format)
        if let Some(reasoning) = delta
            .get("reasoning_content")
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
        {
            let reasoning = reasoning.to_string();
            self.start_reasoning(out, idx);
            self.emit_reasoning_delta(out, &reasoning);
        }

        // Handle text content (may contain <think> tags). Cabang
        // `state.inThinking && content` pada asal memakai `continue`
        // (melewati tool_calls + finish_reason pesan ini) — dipertahankan
        // lewat `skip_rest`.
        let mut skip_rest = false;
        if let Some(content_str) = delta
            .get("content")
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
        {
            let mut content = content_str.to_string();

            if content.contains("<think>") {
                self.in_thinking = true;
                content = content.replacen("<think>", "", 1);
                self.start_reasoning(out, idx);
            }

            if content.contains("</think>") {
                let (think_part, text_part) = content.split_once("</think>").unwrap();
                let think_part = think_part.to_string();
                let text_part = text_part.to_string();
                if !think_part.is_empty() {
                    self.emit_reasoning_delta(out, &think_part);
                }
                self.close_reasoning(out);
                self.in_thinking = false;
                content = text_part;
            }

            if self.in_thinking && !content.is_empty() {
                let content = content.clone();
                self.emit_reasoning_delta(out, &content);
                skip_rest = true;
            } else if !content.is_empty() {
                // The answer starts, so thinking is over. Upstreams that send
                // reasoning via reasoning_content never emit "</think>", so
                // close it here rather than at finish.
                self.close_reasoning(out);
                if !self.msg_item_added.get(&idx).copied().unwrap_or(false) {
                    self.msg_item_added.insert(idx, true);
                    let msg_id = format!("msg_{}_{idx}", self.response_id);
                    self.emit(out, "response.output_item.added", json!({
                        "type": "response.output_item.added",
                        "output_index": idx,
                        "item": { "id": msg_id, "type": "message", "content": [], "role": "assistant" }
                    }));
                }

                if !self.msg_content_added.get(&idx).copied().unwrap_or(false) {
                    self.msg_content_added.insert(idx, true);
                    let msg_id = format!("msg_{}_{idx}", self.response_id);
                    self.emit(out, "response.content_part.added", json!({
                        "type": "response.content_part.added",
                        "item_id": msg_id,
                        "output_index": idx,
                        "content_index": 0,
                        "part": { "type": "output_text", "annotations": [], "logprobs": [], "text": "" }
                    }));
                }

                let msg_id = format!("msg_{}_{idx}", self.response_id);
                self.emit(out, "response.output_text.delta", json!({
                    "type": "response.output_text.delta",
                    "item_id": msg_id,
                    "output_index": idx,
                    "content_index": 0,
                    "delta": content,
                    "logprobs": []
                }));

                self.msg_text_buf.entry(idx).or_default().push_str(&content);
            }
        }

        if skip_rest {
            return;
        }

        // Handle tool_calls
        if let Some(tool_calls) = delta.get("tool_calls").and_then(Value::as_array).cloned() {
            self.close_reasoning(out);
            self.close_message(out, idx);

            for tc in &tool_calls {
                let tc_idx = js_index(tc.get("index"));
                let new_call_id = js_id_string(tc.get("id"));
                let func_name = tc
                    .get("function")
                    .and_then(|f| f.get("name"))
                    .and_then(Value::as_str)
                    .filter(|s| !s.is_empty())
                    .map(str::to_string);

                if let Some(func_name) = func_name {
                    self.func_names.insert(tc_idx, func_name);
                }

                if !self.func_call_ids.contains_key(&tc_idx) {
                    if let Some(new_call_id) = &new_call_id {
                        self.func_call_ids.insert(tc_idx, new_call_id.clone());
                        let name = self.func_names.get(&tc_idx).cloned().unwrap_or_default();
                        let item_id = format!("fc_{new_call_id}");
                        self.emit(out, "response.output_item.added", json!({
                            "type": "response.output_item.added",
                            "output_index": tc_idx,
                            "item": {
                                "id": item_id,
                                "type": "function_call",
                                "arguments": "",
                                "call_id": new_call_id,
                                "name": name
                            }
                        }));
                    }
                }

                self.func_args_buf.entry(tc_idx).or_default();

                if let Some(args) = tc
                    .get("function")
                    .and_then(|f| f.get("arguments"))
                    .and_then(Value::as_str)
                    .filter(|s| !s.is_empty())
                {
                    let args = args.to_string();
                    let ref_call_id = self
                        .func_call_ids
                        .get(&tc_idx)
                        .cloned()
                        .or_else(|| new_call_id.clone());
                    if let Some(ref_call_id) = ref_call_id {
                        let item_id = format!("fc_{ref_call_id}");
                        self.emit(out, "response.function_call_arguments.delta", json!({
                            "type": "response.function_call_arguments.delta",
                            "item_id": item_id,
                            "output_index": tc_idx,
                            "delta": args
                        }));
                    }
                    self.func_args_buf
                        .entry(tc_idx)
                        .or_default()
                        .push_str(&args);
                }
            }
        }

        // Handle finish_reason
        if choice
            .get("finish_reason")
            .map(js_truthy)
            .unwrap_or(false)
        {
            let msg_keys: Vec<i64> = self.msg_item_added.keys().copied().collect();
            for i in msg_keys {
                self.close_message(out, i);
            }
            self.close_reasoning(out);
            let call_keys: Vec<i64> = self.func_call_ids.keys().copied().collect();
            for i in call_keys {
                self.close_tool_call(out, i);
            }
            self.send_completed(out);
        }
    }

    /// `transform(chunk, controller)` asal: decode chunk bytes, split
    /// buffer pada `\n\n`, proses tiap pesan lengkap. Mengembalikan byte
    /// yang di-`enqueue` pada panggilan ini.
    pub fn push_chunk(&mut self, chunk: &[u8]) -> Vec<u8> {
        let mut out = Vec::new();
        // TextDecoder().decode(chunk) asal (non-streaming per chunk).
        let text = String::from_utf8_lossy(chunk).into_owned();
        if let Some(logger) = self.logger.as_mut() {
            logger.log_input(text.trim());
        }
        self.buffer.push_str(&text);

        let buf = std::mem::take(&mut self.buffer);
        let mut messages: Vec<String> = buf.split("\n\n").map(str::to_string).collect();
        self.buffer = messages.pop().unwrap_or_default();

        for msg in &messages {
            self.process_message(&mut out, msg);
        }
        out
    }

    /// Varian teks dari [`push_chunk`](Self::push_chunk) untuk wiring yang
    /// sudah memegang `&str` utuh (chunk `&[u8]` tetap menjadi jalur utama).
    pub fn push_text(&mut self, text: &str) -> Vec<u8> {
        self.push_chunk(text.as_bytes())
    }

    /// `flush(controller)` asal: tutup message/reasoning/tool-call,
    /// kirim `response.completed`, lalu `data: [DONE]`, lalu flush logger.
    pub fn flush(&mut self) -> Vec<u8> {
        let mut out = Vec::new();

        let msg_keys: Vec<i64> = self.msg_item_added.keys().copied().collect();
        for i in msg_keys {
            self.close_message(&mut out, i);
        }
        self.close_reasoning(&mut out);
        let call_keys: Vec<i64> = self.func_call_ids.keys().copied().collect();
        for i in call_keys {
            self.close_tool_call(&mut out, i);
        }
        self.send_completed(&mut out);

        if let Some(logger) = self.logger.as_mut() {
            logger.log_output("data: [DONE]");
        }
        out.extend_from_slice(b"data: [DONE]\n\n");
        if let Some(logger) = self.logger.as_ref() {
            logger.flush();
        }
        out
    }
}

/// `createResponsesApiTransformStream(logger = null)` asal.
pub fn create_responses_api_transform_stream(
    logger: Option<ResponsesLogger>,
) -> ResponsesApiTransformStream {
    ResponsesApiTransformStream::with_logger(logger)
}

pub fn module_name() -> &'static str {
    "open-sse/transformer/responsesTransformer.js"
}

#[cfg(test)]
mod transform_checks {
    use super::*;

    // Satu self-check port 1:1: urutan event/state transform murni
    // (reasoning_content -> <think> -> teks -> finish -> flush [DONE]).
    // Jalankan: cargo test --bin 9router-rs transform_checks
    #[test]
    fn reasoning_think_text_finish_sequence() {
        let mut t = create_responses_api_transform_stream(None);
        let mut out = String::new();
        out.push_str(std::str::from_utf8(&t.push_chunk(
            b"data: {\"id\":\"chatcmpl-1\",\"choices\":[{\"index\":0,\"delta\":{\"reasoning_content\":\"think \"},\"finish_reason\":null}]}\n\n",
        )).unwrap());
        out.push_str(std::str::from_utf8(&t.push_chunk(
            b"data: {\"choices\":[{\"index\":0,\"delta\":{\"content\":\"<think>more</think>Hello\"},\"finish_reason\":null}]}\n\n",
        )).unwrap());
        out.push_str(std::str::from_utf8(&t.push_chunk(
            b"data: {\"choices\":[{\"index\":0,\"delta\":{\"content\":\" world\"},\"finish_reason\":\"stop\"}]}\n\ndata: [DONE]\n\n",
        )).unwrap());
        out.push_str(std::str::from_utf8(&t.flush()).unwrap());

        let events: Vec<&str> = out
            .lines()
            .filter_map(|l| l.strip_prefix("event: "))
            .collect();
        assert_eq!(
            events,
            [
                "response.created",
                "response.in_progress",
                "response.output_item.added",
                "response.reasoning_summary_part.added",
                "response.reasoning_summary_text.delta",
                "response.reasoning_summary_text.delta",
                "response.reasoning_summary_text.done",
                "response.reasoning_summary_part.done",
                "response.output_item.done",
                "response.output_item.added",
                "response.content_part.added",
                "response.output_text.delta",
                "response.output_text.delta",
                "response.output_text.done",
                "response.content_part.done",
                "response.output_item.done",
                "response.completed",
            ]
        );
        assert!(out.contains("\"id\":\"resp_chatcmpl-1\""));
        assert!(out.contains("\"id\":\"rs_resp_chatcmpl-1_0\""));
        assert!(out.contains("\"text\":\"think more\""));
        assert!(out.contains("\"text\":\"Hello world\""));
        assert!(out.contains("\"sequence_number\":17"));
        assert!(out.ends_with("data: [DONE]\n\n"));
    }
}
