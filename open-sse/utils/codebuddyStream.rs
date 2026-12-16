//! Port dari 9router `open-sse/utils/codebuddyStream.js` (80 baris).
//!
//! `normalizeCodeBuddyStream(body)`: TransformStream yang
//! - membuang semua baris setelah `data: [DONE]` (flag `doneSeen`),
//! - menandai error bila baris `event: error` atau chunk JSON punya
//!   `error`/`type === "error"` (errorSeen -> tanpa terminal chunk sintetis),
//! - mengingat `usage` terakhir dari chunk,
//! - mengubah `finish_reason === ""` menjadi `null` pada baris `data:`
//!   yang ter-parse (baris ditulis ulang sebagai JSON),
//! - melacak choice yang masih terbuka (belum finish) beserta apakah
//!   `delta.tool_calls` pernah terlihat, dan pilihan yang sudah finish,
//! - pada `[DONE]` tanpa error: bila masih ada choice terbuka, emit satu
//!   terminal chunk `{id, model, created, object, choices, usage}` dari
//!   `lastChunk` terakhir yang punya delta pada choice yang belum selesai,
//!   lalu emit `SSE_DONE` (`data: [DONE]\n\n`).
//!
//! Nama fungsi mengikuti mapping JS: `normalizeCodeBuddyStream ->
//! normalize_codebuddy_stream`. Rust tidak punya TransformStream; port
//! berupa stateful [`CodeBuddyStreamNormalizer`] (push bytes -> output
//! lines) + [`normalize_codebuddy_stream`] yang membungkus stream
//! reqwest (`bytes_stream`) dengan `futures_util::stream::unfold`.
//!
//! Format output mengikuti asal persis: setiap baris `line + "\n"`
//! (termasuk baris kosong dari separator SSE — asal menulis `\n` ekstra,
//! total `\n\n` untuk baris kosong), baris yang diubah ditulis sebagai
//! `data: {json}` (satu `\n`), terminal chunk sebagai
//! `data: {json}\n\n`, lalu `SSE_DONE`.
//!
//! Konstanta `OPENAI_FINISH` dibaca dari `open-sse/translator/schema/`
//! (crate path `crate::open_sse_translator::schema`); `SSE_DONE` dari
//! asal `utils/sseConstants.js` (`open-sse/utils/sseConstants.rs` masih
//! stub di tree, jadi konstanta lokal persis asal — pola yang sama
//! dipakai commandcode.rs terport).
//!
//! ponytail: deklarasi modul file ini di crate-root belum ada; pemakai
//! memuatnya lewat `#[path]` lokal (koordinator hoist ke `src/main.rs`).

#![allow(dead_code)]

use futures_util::StreamExt;
use serde_json::{json, Map, Value as JsonValue};

use crate::open_sse_translator::schema::OPENAI_FINISH;

/// `SSE_DONE` (utils/sseConstants.js asal).
pub const SSE_DONE: &str = "data: [DONE]\n\n";

/// `chunk?.error || chunk?.type === "error"` (truthiness JS).
fn chunk_is_error(chunk: &JsonValue) -> bool {
    js_truthy(chunk.get("error")) || chunk.get("type").and_then(JsonValue::as_str) == Some("error")
}

/// Truthiness JS untuk nilai JSON.
fn js_truthy(value: Option<&JsonValue>) -> bool {
    match value {
        None | Some(JsonValue::Null) | Some(JsonValue::Bool(false)) => false,
        Some(JsonValue::Number(n)) => n.as_f64().map(|f| f != 0.0).unwrap_or(false),
        Some(JsonValue::String(s)) => !s.is_empty(),
        _ => true,
    }
}

/// `choice.index ?? position` (null/undefined memilih position).
fn choice_index(choice: &JsonValue, position: usize) -> serde_json::Number {
    match choice.get("index") {
        Some(v @ JsonValue::Number(_)) => v.as_number().cloned().unwrap(),
        _ => serde_json::Number::from(position as u64),
    }
}

/// State `normalizeCodeBuddyStream` asal. `openChoices` adalah Map JS:
/// urutan iterasi = urutan sisip pertama; `set` pada key yang ada
/// mempertahankan posisi. Di Rust: Vec<(indexKey, toolCallSeen)>.
pub struct CodeBuddyStreamNormalizer {
    /// Sisa teks sejak `\n` terakhir (buffer asal).
    buffer: String,
    /// Sisa byte UTF-8 yang belum lengkap (decoder stream asal menahan
    /// hingga sequence selesai; TextDecoder mengganti byte invalid dengan
    /// U+FFFD — di sini byte invalid dipertahankan sebagai U+FFFD lewat
    /// `from_utf8_lossy` pada akhir flush/segment).
    pending: Vec<u8>,
    /// `openChoices`: (index JSON, toolCallSeen) terurut sisip.
    open_choices: Vec<(serde_json::Number, bool)>,
    /// `finishedChoices` (Set JS).
    finished_choices: Vec<serde_json::Number>,
    /// `lastChunk`: chunk terakhir yang choice-nya punya delta dan belum
    /// selesai (`lastChunk = chunk` pada cabang else-if asal).
    last_chunk: Option<JsonValue>,
    /// `usage`: nilai `chunk.usage` terakhir yang truthy.
    usage: Option<JsonValue>,
    error_seen: bool,
    done_seen: bool,
}

impl Default for CodeBuddyStreamNormalizer {
    fn default() -> Self {
        CodeBuddyStreamNormalizer::new()
    }
}

impl CodeBuddyStreamNormalizer {
    pub fn new() -> Self {
        CodeBuddyStreamNormalizer {
            buffer: String::new(),
            pending: Vec::new(),
            open_choices: Vec::new(),
            finished_choices: Vec::new(),
            last_chunk: None,
            usage: None,
            error_seen: false,
            done_seen: false,
        }
    }

    /// `transform(bytes, controller)` asal: decode stream, split `\n`,
    /// proses semua baris penuh, sisanya tetap buffer.
    /// Mengembalikan teks output (boleh kosong).
    pub fn push_bytes(&mut self, bytes: &[u8]) -> String {
        self.pending.extend_from_slice(bytes);
        self.pending_to_text(false);
        let mut out = String::new();
        loop {
            let Some(nl) = self.buffer.find('\n') else { break };
            let line: String = self.buffer.drain(..=nl).collect();
            let line = line.strip_suffix('\n').unwrap_or(&line).to_string();
            self.process_line(&line, &mut out);
        }
        out
    }

    /// `flush(controller)` asal: decode sisa, proses buffer terakhir.
    /// Mengembalikan teks output.
    pub fn finish(mut self) -> String {
        self.pending_to_text(true);
        let mut out = String::new();
        if !self.buffer.is_empty() {
            let line = std::mem::take(&mut self.buffer);
            self.process_line(&line, &mut out);
        }
        out
    }

    /// Decode `pending` ke teks (streaming: tahan tail UTF-8 tak lengkap
    /// kecuali `final`, yang menggantinya dengan U+FFFD lossy seperti
    /// `decoder.decode()` tanpa stream).
    fn pending_to_text(&mut self, final_: bool) {
        if self.pending.is_empty() {
            return;
        }
        let mut end = self.pending.len();
        if !final_ {
            // Mundur dari akhir: byte continuation 10xxxxxx.
            let mut i = self.pending.len();
            while i > 0 && (self.pending[i - 1] & 0xC0) == 0x80 {
                i -= 1;
            }
            if i > 0 {
                let lead = self.pending[i - 1];
                let need = if lead < 0x80 {
                    1
                } else if lead >= 0xF0 {
                    4
                } else if lead >= 0xE0 {
                    3
                } else if lead >= 0xC0 {
                    2
                } else {
                    1
                };
                let have = self.pending.len() - (i - 1);
                if have < need && lead >= 0xC0 {
                    end = i - 1;
                }
            }
        }
        let valid = end;
        let text = String::from_utf8_lossy(&self.pending[..valid]).into_owned();
        self.pending.drain(..valid);
        self.buffer.push_str(&text);
    }

    /// Sisipkan/timpa `openChoices` (Map JS: posisi pertama dipertahankan).
    fn set_open_choice(&mut self, index: serde_json::Number, tool_call_seen: bool) {
        if let Some((_, seen)) = self.open_choices.iter_mut().find(|(k, _)| *k == index) {
            *seen = tool_call_seen;
        } else {
            self.open_choices.push((index, tool_call_seen));
        }
    }

    fn is_finished(&self, index: &serde_json::Number) -> bool {
        self.finished_choices.iter().any(|f| f == index)
    }

    /// `processLine(line, controller)` asal — port 1:1.
    fn process_line(&mut self, line: &str, out: &mut String) {
        if self.done_seen {
            return;
        }
        let trimmed = line.trim();
        if trimmed == "event: error" {
            self.error_seen = true;
        }
        let mut emit_line = line.to_string();
        if let Some(data) = trimmed.strip_prefix("data:") {
            let data = data.trim();
            if data == "[DONE]" {
                self.done_seen = true;
                if !self.error_seen && !self.open_choices.is_empty() {
                    if let Some(last) = self.last_chunk.clone() {
                        let id = last.get("id").cloned().unwrap_or(JsonValue::Null);
                        let model = last.get("model").cloned().unwrap_or(JsonValue::Null);
                        let created = last.get("created").cloned().unwrap_or(JsonValue::Null);
                        let choices: Vec<JsonValue> = self
                            .open_choices
                            .iter()
                            .map(|(index, tool_call_seen)| {
                                json!({
                                    "index": index.clone(),
                                    "delta": {},
                                    "finish_reason": if *tool_call_seen {
                                        OPENAI_FINISH::TOOL_CALLS
                                    } else {
                                        OPENAI_FINISH::STOP
                                    },
                                })
                            })
                            .collect();
                        let mut terminal = Map::new();
                        terminal.insert("id".to_string(), id);
                        terminal.insert("model".to_string(), model);
                        terminal.insert("created".to_string(), created);
                        terminal.insert(
                            "object".to_string(),
                            JsonValue::String("chat.completion.chunk".to_string()),
                        );
                        terminal.insert("choices".to_string(), JsonValue::Array(choices));
                        terminal.insert(
                            "usage".to_string(),
                            self.usage.clone().unwrap_or(JsonValue::Null),
                        );
                        out.push_str(&format!("data: {}\n\n", JsonValue::Object(terminal)));
                    }
                }
                out.push_str(SSE_DONE);
                return;
            }
            // try { parse + mutasi } catch { biarkan handler hilir }
            let mut chunk: JsonValue = match serde_json::from_str(data) {
                Ok(v) => v,
                Err(_) => {
                    out.push_str(line);
                    out.push('\n');
                    return;
                }
            };
            if chunk_is_error(&chunk) {
                self.error_seen = true;
            }
            if js_truthy(chunk.get("usage")) {
                self.usage = chunk.get("usage").cloned();
            }
            if let Some(choices) = chunk.get("choices").and_then(JsonValue::as_array) {
                let mut changed = false;
                // Clone pilihan agar mutasi `chunk` tidak konflik borrow
                // dengan state; tulis balik hanya bila berubah (asal hanya
                // mengganti `line` bila `changed`).
                let choices_snapshot = choices.clone();
                let mut new_choices: Vec<JsonValue> = Vec::with_capacity(choices_snapshot.len());
                for (position, choice) in choices_snapshot.iter().enumerate() {
                    if !choice.is_object() {
                        new_choices.push(choice.clone());
                        continue;
                    }
                    let mut choice = choice.clone();
                    let index = choice_index(&choice, position);
                    if choice.get("finish_reason") == Some(&JsonValue::String(String::new())) {
                        if let Some(obj) = choice.as_object_mut() {
                            obj.insert("finish_reason".to_string(), JsonValue::Null);
                        }
                        changed = true;
                    }
                    if js_truthy(choice.get("finish_reason")) {
                        if !self.is_finished(&index) {
                            self.finished_choices.push(index.clone());
                        }
                        self.open_choices.retain(|(k, _)| *k != index);
                    } else if js_truthy(choice.get("delta"))
                        && !self.is_finished(&index)
                    {
                        let has_tool = choice
                            .get("delta")
                            .and_then(|d| d.get("tool_calls"))
                            .and_then(JsonValue::as_array)
                            .map(|a| !a.is_empty())
                            .unwrap_or(false);
                        let existing = self
                            .open_choices
                            .iter()
                            .find(|(k, _)| *k == index)
                            .map(|(_, seen)| *seen)
                            .unwrap_or(false);
                        self.set_open_choice(index, has_tool || existing);
                        self.last_chunk = Some(chunk.clone());
                    }
                    new_choices.push(choice);
                }
                if changed {
                    if let Some(obj) = chunk.as_object_mut() {
                        obj.insert("choices".to_string(), JsonValue::Array(new_choices));
                    }
                    emit_line = format!("data: {}", serde_json::to_string(&chunk).unwrap_or_default());
                }
            }
        }
        out.push_str(&emit_line);
        out.push('\n');
    }
}

/// `normalizeCodeBuddyStream(body)` — versi stream: bungkus stream byte
/// upstream dengan normalizer; error upstream diteruskan sebagai item Err
/// (transform asal me-reject stream pada error baca).
pub fn normalize_codebuddy_stream<S, E>(
    upstream: S,
) -> impl futures_util::Stream<Item = Result<axum::body::Bytes, E>> + Send
where
    S: futures_util::Stream<Item = Result<axum::body::Bytes, E>> + Send + 'static,
    E: Send + 'static,
{
    let state = (Box::pin(upstream), CodeBuddyStreamNormalizer::new(), false);
    futures_util::StreamExt::fuse(futures_util::stream::unfold(
        state,
        |(mut upstream, mut normalizer, flushed)| async move {
            if flushed {
                return None;
            }
            loop {
                match upstream.next().await {
                    Some(Ok(bytes)) => {
                        let out = normalizer.push_bytes(&bytes);
                        if !out.is_empty() {
                            return Some((
                                Ok(axum::body::Bytes::from(out)),
                                (upstream, normalizer, false),
                            ));
                        }
                        // baris parsial belum lengkap: baca chunk berikut
                    }
                    Some(Err(e)) => {
                        return Some((Err(e), (upstream, normalizer, true)));
                    }
                    None => {
                        let out = normalizer.finish();
                        let flushed_state = (upstream, CodeBuddyStreamNormalizer::new(), true);
                        if out.is_empty() {
                            return None;
                        }
                        return Some((Ok(axum::body::Bytes::from(out)), flushed_state));
                    }
                }
            }
        },
    ))
}

pub fn module_name() -> &'static str {
    "open-sse/utils/codebuddyStream.js"
}
