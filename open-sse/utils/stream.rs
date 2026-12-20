//! port dari 9router `open-sse/utils/stream.js` — 1:1.
//!
//! ponytail (jujur, jangan karang): Web Streams (`TransformStream` +
//! `TextDecoder`) JS dipetakan ke state machine sinkron [`SseStream`]:
//! - [`SseStream::push_chunk`] = `transform(chunk, controller)` asal;
//!   pemanggil menulis bytes yang dikembalikan ke socket.
//! - [`SseStream::flush`] = `flush(controller)` asal. Decoder JS
//!   `stream:true` meniru char multi-byte yang terbelah antar-chunk; di
//!   Rust `push_chunk(&[u8])` memakai `String::from_utf8_lossy` per chunk —
//!   chunk yang membelah char multi-byte akan menghasilkan `�` pengganti
//!   untuk byte terakhir yang tak lengkap (padanan `fatal:false` hanya
//!   untuk byte invalid, bukan split-safe). Upgrade path: tambah carry
//!   byte-incomplete bila pemanggil upstream membelah chunk di tengah char.
//! - `controller.enqueue(sharedEncoder.encode(output))` asal menjadi
//!   `String::into_bytes()` (UTF-8 identik dengan TextEncoder).
//! - `completionFlushTimer` (`setTimeout` 3000ms) asal menjadi deadline
//!   stack-local yang diperiksa lewat [`SseStream::flush_pending_completion`];
//!   pemanggil terjadwal wajib memanggilnya — sinkron murni tanpa thread.
//! - `translateResponse`/`initState` memakai `crate::open_sse_translator`
//!   (chunk null di JS = `Value::Null`); `_openaiIntermediate` di JS adalah
//!   property pada Array — di Rust dibaca dari `state.extra["_openaiIntermediate"]`
//!   sesuai kontrak translator Rust.
//! - `restoreToolNames` memakai `crate::open_sse_utils_opencode_fingerprint`
//!   (sudah terport; JS membandingkan referensi `restored !== parsed`, di
//!   Rust perbandingan nilai `restored != parsed` dipakai agar flag
//!   `toolNameRestored` setara untuk nilai yang berubah).
//! - `PROVIDERS[provider]?.quirks?.reasoningAliasFields` dibaca dari
//!   `crate::registry::by_id(provider).jget(&["transport","quirks","reasoningAliasFields"])`
//!   — registry Rust menempatkan `quirks` di bawah `transport` (periksa
//!   `open-sse/providers/registry/opencode.rs`), sedangkan JS asal membaca
//!   `PROVIDERS[provider].quirks` top-level dari `config/providers.js`
//!   hasil `buildTransport`. Bila path registry berubah, helper
//!   `provider_reasoning_alias_fields` di bawah adalah satu-satunya tempat
//!   yang perlu diubah.
//! - `trackPendingRequest(model, provider, connectionId, false)` asal
//!   dipetakan ke `crate::db::repos::usageRepo::track_pending_request`
//!   dengan argumen kosong + `error=false` persis call-site flush asal
//!   (signature DB Rust punya param `error` ekstra; lihat doc pemanggil).
//! - `appendRequestLog({ model, provider, connectionId, tokens: null, status: "200 OK" })`
//!   asal adalah `async` di JS dan diabaikan hasilnya; padanan DB Rust
//!   `crate::db::repos::usageRepo::append_request_log` saat ini no-arg async
//!   no-op (request log diturunkan dari usageHistory saat dibaca) —
//!   pemanggil di `finalize_stream` meniru fire-and-forget JS dengan
//!   `tokio::spawn` bila runtime tersedia, selain itu no-op. Gap tanda
//!   tangan dicatat di `worker_done` batch ini.
//! - `onStreamComplete` asal adalah callback `(content, usage)`; di Rust
//!   berupa `Box<dyn FnMut(StreamComplete, Option<Value>, Option<u128>)>`
//!   di [`SseStreamOptions`] agar pemanggil terjadwal bisa memasang sinkron.

#![allow(dead_code)]

use std::collections::{HashMap, HashSet};
use std::time::{Instant, SystemTime, UNIX_EPOCH};

use serde_json::{json, Number, Value};

use crate::open_sse_translator::concerns_reasoning::lift_reasoning_aliases;
use crate::open_sse_translator::formats::FORMATS;
use crate::open_sse_translator::{init_state, translate_response, TranslatorState};
use crate::open_sse_utils_debug_log::{dbg, is_debug_enabled};
use crate::open_sse_utils_opencode_fingerprint::restore_tool_names;
use crate::open_sse_utils_request_logger::RequestLogger;
use crate::open_sse_utils_responses_stream_helpers::{
    format_incomplete_openai_responses_stream_failure, get_openai_responses_event_name,
    is_openai_responses_terminal_event,
};
use crate::open_sse_utils_sse_constants::{SSE_DONE, SSE_HEADERS, SSE_HEADERS_NO_BUFFER};
use crate::open_sse_utils_stream_helpers::{
    ensure_stream_tool_call_ids, fix_invalid_id, format_sse, has_valuable_content, parse_sse_line,
};
use crate::open_sse_utils_usage_tracking::{
    add_buffer_to_usage, estimate_usage, extract_usage, filter_usage_for_format, has_valid_usage,
    log_usage, merge_usage, COLORS,
};

pub use crate::open_sse_utils_sse_constants::{SSE_DONE as SSE_DONE_REEXPORT, SSE_HEADERS as SSE_HEADERS_REEXPORT, SSE_HEADERS_NO_BUFFER as SSE_HEADERS_NO_BUFFER_REEXPORT};
pub use crate::open_sse_utils_stream_helpers::format_sse as format_sse_reexport;
pub use crate::open_sse_utils_usage_tracking::COLORS as COLORS_REEXPORT;

// Re-export nama asal persis (JS: `export { COLORS, formatSSE }` dan
// `export { SSE_DONE, SSE_HEADERS, SSE_HEADERS_NO_BUFFER }`).
pub use crate::open_sse_utils_usage_tracking::COLORS as EXPORT_COLORS;
pub use crate::open_sse_utils_stream_helpers::format_sse as EXPORT_FORMAT_SSE;

/// `STREAM_MODE` asal.
pub mod STREAM_MODE {
    /// `STREAM_MODE.TRANSLATE` — full translation between formats.
    pub const TRANSLATE: &str = "translate";
    /// `STREAM_MODE.PASSTHROUGH` — no translation, normalize output, extract usage.
    pub const PASSTHROUGH: &str = "passthrough";
}

/// `PENDING_COMPLETION_FLUSH_MS` asal (stream.js:31).
pub const PENDING_COMPLETION_FLUSH_MS: u64 = 3000;

/// Alias re-export agar pemakai lama (`crate::open_sse_utils_stream::COLORS` dll.) tetap jalan.
pub use COLORS_REEXPORT as COLORS_ALIAS;

/// Data yang diteruskan ke `onStreamComplete` asal (`{ content, thinking }`).
#[derive(Debug, Clone, PartialEq)]
pub struct StreamComplete {
    pub content: String,
    pub thinking: String,
}

/// Opsi `createSSEStream(options)` asal. Field `Option` mengikuti default
/// JS (`mode` default translate, sisanya null).
#[derive(Default)]
pub struct SseStreamOptions {
    pub mode: Option<String>,
    pub target_format: Option<String>,
    pub source_format: Option<String>,
    pub provider: Option<String>,
    pub req_logger: Option<RequestLogger>,
    pub tool_name_map: Option<HashMap<String, String>>,
    pub custom_tool_names: Option<Vec<String>>,
    pub model: Option<String>,
    pub connection_id: Option<String>,
    pub body: Option<Value>,
    pub on_stream_complete: Option<Box<dyn FnMut(StreamComplete, Option<Value>, Option<u128>)>>,
    pub api_key: Option<String>,
    pub credentials: Option<Value>,
}

fn now_ms_u128() -> u128 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0)
}

fn now_unix_s() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

/// `PROVIDERS[provider]?.quirks?.reasoningAliasFields` asal — lihat doc modul
/// untuk path registry Rust.
fn provider_reasoning_alias_fields(provider: Option<&str>) -> bool {
    let Some(provider) = provider else { return false };
    crate::registry::by_id(provider)
        .and_then(|def| def.jget(&["transport", "quirks", "reasoningAliasFields"]))
        .and_then(|v| v.as_bool())
        .unwrap_or(false)
}

/// `isOpenAIResponsesStream` asal: target format adalah openai-responses.
fn js_truthy(v: Option<&Value>) -> bool {
    match v {
        None | Some(Value::Null) | Some(Value::Bool(false)) => false,
        Some(Value::Number(n)) => n.as_f64().map(|f| f != 0.0).unwrap_or(false),
        Some(Value::String(s)) => !s.is_empty(),
        Some(_) => true,
    }
}

/// State machine sinkron padanan `TransformStream` asal di [`create_sse_stream`].
pub struct SseStream {
    mode: String,
    target_format: Option<String>,
    source_format: Option<String>,
    provider: Option<String>,
    req_logger: Option<RequestLogger>,
    tool_name_map: Option<HashMap<String, String>>,
    model: Option<String>,
    connection_id: Option<String>,
    body: Option<Value>,
    on_stream_complete: Option<Box<dyn FnMut(StreamComplete, Option<Value>, Option<u128>)>>,
    api_key: Option<String>,

    buffer: String,
    usage: Option<Value>,
    seen_tool_call_ids: HashMap<Number, String>,
    state: Option<TranslatorState>,
    total_content_length: i64,
    accumulated_content: String,
    accumulated_thinking: String,
    ttft_at: Option<u128>,
    sse_line_count: u64,
    sse_emitted_count: u64,
    event_type_counts: HashMap<String, u64>,

    current_open_ai_responses_event: Option<String>,
    open_ai_responses_terminal_seen: bool,
    open_ai_responses_done_sent: bool,
    stream_done_sent: bool,
    finalized: bool,
    completion_flush_deadline: Option<Instant>,
    lift_aliases: bool,
}

impl SseStream {
    fn target_format_str(&self) -> &str {
        self.target_format.as_deref().unwrap_or("")
    }

    fn source_format_str(&self) -> &str {
        self.source_format.as_deref().unwrap_or("")
    }

    fn is_passthrough(&self) -> bool {
        self.mode == STREAM_MODE::PASSTHROUGH
    }

    fn keeps_openai_responses_format(&self) -> bool {
        self.target_format_str() == FORMATS::OPENAI_RESPONSES
            && self.source_format_str() == FORMATS::OPENAI_RESPONSES
    }

    /// `finalizeStream()` asal — dipanggil dari transform/flush mana pun
    /// lebih dulu; idempotent persis asal.
    fn finalize_stream(&mut self) {
        self.completion_flush_deadline = None;
        if self.finalized {
            return;
        }
        self.finalized = true;

        let is_passthrough = self.is_passthrough();
        let mut final_usage: Option<Value> = if is_passthrough {
            self.usage.clone()
        } else {
            self.state.as_ref().and_then(|s| s.usage.clone())
        };

        if !has_valid_usage(final_usage.as_ref()) && self.total_content_length > 0 {
            let fmt = if is_passthrough { FORMATS::OPENAI } else { self.source_format_str() };
            let estimated = estimate_usage(self.body.as_ref(), self.total_content_length, fmt);
            final_usage = Some(estimated.clone());
            if is_passthrough {
                self.usage = Some(estimated);
            } else if let Some(state) = self.state.as_mut() {
                state.usage = Some(estimated);
            }
        }

        if has_valid_usage(final_usage.as_ref()) {
            let log_provider: Option<String> = if is_passthrough {
                self.provider.clone()
            } else {
                self.state
                    .as_ref()
                    .and_then(|s| s.extra_get("provider").and_then(|v| v.as_str()).map(str::to_string))
                    .or_else(|| self.target_format.clone())
            };
            let _ = log_usage(
                log_provider.as_deref(),
                final_usage.as_ref(),
                self.model.as_deref(),
                self.connection_id.as_deref(),
                self.api_key.as_deref(),
            );
        } else {
            // appendRequestLog({ model, provider, connectionId, tokens: null, status: "200 OK" }).catch(() => {})
            // DB Rust: no-arg async no-op — fire-and-forget bila runtime ada.
            if let Ok(handle) = tokio::runtime::Handle::try_current() {
                handle.spawn(async move {
                    crate::db::repos::usageRepo::append_request_log().await;
                });
            }
        }

        if let Some(mut callback) = self.on_stream_complete.take() {
            callback(
                StreamComplete {
                    content: self.accumulated_content.clone(),
                    thinking: self.accumulated_thinking.clone(),
                },
                final_usage,
                self.ttft_at,
            );
        } else {
            // callback sudah pernah dipanggil (take menyisakan None); finalize
            // idempotent di atas menjamin ini hanya tercapai sekali.
        }
    }

    /// `flushPendingCompletion(controller)` asal — emit chunk tertunda dari
    /// `translateResponse(..., null, state)`.
    fn flush_pending_completion(&mut self, out: &mut Vec<u8>) {
        let target = self.target_format_str().to_string();
        let source = self.source_format_str().to_string();
        let Some(state) = self.state.as_mut() else { return };
        let completed = translate_response(&target, &source, &Value::Null, state);
        for item in &completed {
            if item.is_null() {
                continue;
            }
            let output = format_sse(Some(item), self.source_format_str());
            if let Some(logger) = &self.req_logger {
                logger.append_converted_chunk(&output);
            }
            out.extend_from_slice(output.as_bytes());
            self.sse_emitted_count += 1;
        }
        self.finalize_stream();
    }

    /// `push_chunk(chunk_bytes) -> bytes` — padanan `transform(chunk, controller)`.
    /// Mengembalikan bytes yang harus di-enqueue (gabungan semua line dalam chunk ini).
    pub fn push_chunk(&mut self, chunk: &[u8]) -> Vec<u8> {
        if self.ttft_at.is_none() {
            self.ttft_at = Some(now_ms_u128());
        }
        // decoder.decode(chunk, { stream: true }) — lihat doc modul soal split char.
        let text = String::from_utf8_lossy(chunk).into_owned();
        self.buffer.push_str(&text);
        if let Some(logger) = &self.req_logger {
            logger.append_provider_chunk(&text);
        }

        let mut out: Vec<u8> = Vec::new();
        let lines: Vec<String> = self.buffer.split('\n').map(|s| s.to_string()).collect();
        let (complete_lines, rest) = match lines.split_last() {
            Some((last, head)) => (head.to_vec(), last.clone()),
            None => (Vec::new(), String::new()),
        };
        self.buffer = rest;

        for line in &complete_lines {
            let trimmed = line.trim();
            let debug_enabled = is_debug_enabled();
            if debug_enabled && !trimmed.is_empty() {
                self.sse_line_count += 1;
                if let Some(evt) = trimmed.strip_prefix("event:") {
                    let evt = evt.trim();
                    *self.event_type_counts.entry(evt.to_string()).or_insert(0) += 1;
                }
            }

            if self.mode == STREAM_MODE::TRANSLATE
                && self.target_format_str() == FORMATS::OPENAI_RESPONSES
                && trimmed.starts_with("event:")
            {
                self.current_open_ai_responses_event =
                    Some(trimmed["event:".len()..].trim().to_string());
            }

            if self.is_passthrough() {
                self.transform_passthrough_line(line, trimmed, &mut out);
                continue;
            }

            // Translate mode
            if trimmed.is_empty() {
                continue;
            }
            self.transform_translate_line(trimmed, &mut out);
        }
        out
    }

    fn transform_passthrough_line(&mut self, line: &str, trimmed: &str, out: &mut Vec<u8>) {
        let mut output: Option<String> = None;
        let mut injected_usage = false;
        let mut responses_terminal = false;

        if trimmed.starts_with("data:") && trimmed["data:".len()..].trim() == "[DONE]" {
            self.stream_done_sent = true;
        }

        if trimmed.starts_with("data:") && trimmed["data:".len()..].trim() != "[DONE]" {
            let data_str = trimmed["data:".len()..].trim();
            match serde_json::from_str::<Value>(data_str) {
                Ok(mut parsed) => {
                    // Upstream Responses SSE dapat datang terbungkus
                    // `{"event":"<nama>","data":{...}}`. Passthrough dulu
                    // meneruskan byte itu apa adanya, sehingga client yang hanya
                    // menerima framing `event: <nama>` + `data:` (Codex) putus
                    // setelah response.created lalu reconnect. Re-frame generik
                    // lewat `format_sse` — fail-open: hanya bentuk wrapper yang
                    // berubah, frame lain diteruskan seperti sebelumnya.
                    let wrapper_event = parsed
                        .get("event")
                        .and_then(Value::as_str)
                        .filter(|e| !e.is_empty())
                        .map(str::to_string);
                    if let Some(event_name) =
                        wrapper_event.filter(|_| parsed.get("data").is_some_and(Value::is_object))
                    {
                        self.current_open_ai_responses_event = Some(event_name.clone());
                        let payload = parsed.get("data").cloned().unwrap_or(Value::Null);
                        if let Some(extracted) = extract_usage(&payload) {
                            self.usage = merge_usage(self.usage.as_ref(), Some(&extracted));
                        }
                        let responses_terminal =
                            is_openai_responses_terminal_event(Some(&event_name), Some(&payload));
                        if responses_terminal {
                            self.open_ai_responses_terminal_seen = true;
                        }
                        let output = format_sse(Some(&parsed), FORMATS::OPENAI_RESPONSES);
                        if let Some(logger) = &self.req_logger {
                            logger.append_converted_chunk(&output);
                        }
                        out.extend_from_slice(output.as_bytes());
                        if responses_terminal {
                            self.finalize_stream();
                        }
                        return;
                    }

                    let id_fixed = fix_invalid_id(&mut parsed);
                    let tool_call_id_fixed = ensure_stream_tool_call_ids(&mut parsed, &mut self.seen_tool_call_ids);

                    let mut tool_name_restored = false;
                    if let Some(map) = self.tool_name_map.as_ref().filter(|m| !m.is_empty()).cloned() {
                        let restored = restore_tool_names(&parsed, &map);
                        if restored != parsed {
                            parsed = restored;
                            tool_name_restored = true;
                        }
                    }

                    let mut fields_injected = false;
                    if parsed.get("choices").is_some() {
                        let needs_object = !js_truthy(parsed.get("object"));
                        let needs_created = !js_truthy(parsed.get("created"));
                        if needs_object || needs_created {
                            if let Some(obj) = parsed.as_object_mut() {
                                if needs_object {
                                    obj.insert("object".to_string(), json!("chat.completion.chunk"));
                                }
                                if needs_created {
                                    obj.insert("created".to_string(), json!(now_unix_s()));
                                }
                            }
                            fields_injected = true;
                        }
                    }

                    if parsed.get("prompt_filter_results").is_some() {
                        if let Some(obj) = parsed.as_object_mut() {
                            obj.remove("prompt_filter_results");
                        }
                        fields_injected = true;
                    }
                    if let Some(choices) = parsed.get_mut("choices").and_then(|c| c.as_array_mut()) {
                        for choice in choices.iter_mut() {
                            if choice.get("content_filter_results").is_some()
                                && !choice.get("content_filter_results").map(|v| v.is_null()).unwrap_or(false)
                            {
                                if let Some(cobj) = choice.as_object_mut() {
                                    cobj.remove("content_filter_results");
                                }
                                fields_injected = true;
                            } else if choice.get("content_filter_results").is_some() {
                                // JS: `!== undefined` — key null juga dihapus.
                                if let Some(cobj) = choice.as_object_mut() {
                                    cobj.remove("content_filter_results");
                                }
                                fields_injected = true;
                            }
                        }
                    }

                    if self.lift_aliases {
                        if let Some(choices) = parsed.get_mut("choices").and_then(|c| c.as_array_mut()) {
                            for choice in choices.iter_mut() {
                                let delta = match choice.get_mut("delta") {
                                    Some(d) if d.is_object() => d.clone(),
                                    _ => continue,
                                };
                                let lifted = lift_reasoning_aliases(&delta);
                                if lifted != delta {
                                    if let Some(cobj) = choice.as_object_mut() {
                                        cobj.insert("delta".to_string(), lifted);
                                    }
                                    fields_injected = true;
                                }
                            }
                        }
                    }

                    if let Some(choices) = parsed.get_mut("choices").and_then(|c| c.as_array_mut()) {
                        for choice in choices.iter_mut() {
                            let has_empty_tool_calls = choice
                                .get("delta")
                                .and_then(|d| d.get("tool_calls"))
                                .and_then(|t| t.as_array())
                                .map(|a| a.is_empty())
                                .unwrap_or(false);
                            if has_empty_tool_calls {
                                if let Some(delta) = choice.get_mut("delta").and_then(|d| d.as_object_mut()) {
                                    delta.remove("tool_calls");
                                }
                                fields_injected = true;
                            }
                        }
                    }

                    if !has_valuable_content(&parsed, FORMATS::OPENAI) {
                        return;
                    }

                    let delta = parsed
                        .get("choices")
                        .and_then(|c| c.as_array())
                        .and_then(|a| a.first())
                        .and_then(|c| c.get("delta"))
                        .cloned();
                    if let Some(content) = delta.as_ref().and_then(|d| d.get("content")).and_then(|v| v.as_str()) {
                        self.total_content_length += content.chars().count() as i64;
                        self.accumulated_content.push_str(content);
                    }
                    if let Some(reasoning) = delta.as_ref().and_then(|d| d.get("reasoning_content")).and_then(|v| v.as_str()) {
                        self.total_content_length += reasoning.chars().count() as i64;
                        self.accumulated_thinking.push_str(reasoning);
                    }

                    if let Some(extracted) = extract_usage(&parsed) {
                        self.usage = merge_usage(self.usage.as_ref(), Some(&extracted));
                    }

                    responses_terminal = is_openai_responses_terminal_event(
                        self.current_open_ai_responses_event.as_deref(),
                        Some(&parsed),
                    );

                    let is_finish_chunk = js_truthy(
                        parsed
                            .get("choices")
                            .and_then(|c| c.as_array())
                            .and_then(|a| a.first())
                            .and_then(|c| c.get("finish_reason")),
                    );
                    if is_finish_chunk && !has_valid_usage(parsed.get("usage")) {
                        let estimated = estimate_usage(self.body.as_ref(), self.total_content_length, FORMATS::OPENAI);
                        let filtered = filter_usage_for_format(&estimated, FORMATS::OPENAI);
                        if let Some(obj) = parsed.as_object_mut() {
                            obj.insert("usage".to_string(), filtered);
                        }
                        output = Some(format!("data: {}\n", serde_json::to_string(&parsed).unwrap_or_default()));
                        self.usage = Some(estimated);
                        injected_usage = true;
                    } else if is_finish_chunk {
                        if let Some(ref usage_val) = self.usage {
                            let buffered = add_buffer_to_usage(usage_val);
                            let filtered = filter_usage_for_format(&buffered, FORMATS::OPENAI);
                            if let Some(obj) = parsed.as_object_mut() {
                                obj.insert("usage".to_string(), filtered);
                            }
                            output = Some(format!("data: {}\n", serde_json::to_string(&parsed).unwrap_or_default()));
                            injected_usage = true;
                        }
                    } else if id_fixed || fields_injected || tool_call_id_fixed || tool_name_restored {
                        output = Some(format!("data: {}\n", serde_json::to_string(&parsed).unwrap_or_default()));
                        injected_usage = true;
                    }
                }
                Err(_) => {
                    // Skip non-JSON data lines silently — persis catch asal.
                    return;
                }
            }
        }

        if !injected_usage {
            output = Some(if line.starts_with("data:") && !line.starts_with("data: ") {
                format!("data: {}\n", &line["data:".len()..])
            } else {
                format!("{line}\n")
            });
        }

        if let Some(output) = output {
            if let Some(logger) = &self.req_logger {
                logger.append_converted_chunk(&output);
            }
            out.extend_from_slice(output.as_bytes());
        }
        if responses_terminal {
            self.finalize_stream();
        }
    }

    fn transform_translate_line(&mut self, trimmed: &str, out: &mut Vec<u8>) {
        let Some(parsed) = parse_sse_line(trimmed, Some(self.target_format_str())) else {
            return;
        };

        let is_openai_responses_stream = self.target_format_str() == FORMATS::OPENAI_RESPONSES;
        let keeps_format = self.keeps_openai_responses_format();
        let openai_responses_event_name: Option<String> = if is_openai_responses_stream {
            get_openai_responses_event_name(
                self.current_open_ai_responses_event.as_deref(),
                Some(&parsed),
            )
            .map(str::to_string)
        } else {
            None
        };

        if is_openai_responses_stream
            && is_openai_responses_terminal_event(openai_responses_event_name.as_deref(), Some(&parsed))
        {
            self.open_ai_responses_terminal_seen = true;
        }

        if js_truthy(parsed.get("done")) && self.target_format_str() != FORMATS::OLLAMA {
            if self.target_format_str() == FORMATS::OPENAI
                && self.source_format_str() == FORMATS::OPENAI_RESPONSES
            {
                let pending = self.state.as_ref().and_then(|s| s.completion_pending).unwrap_or(false)
                    && !self.state.as_ref().and_then(|s| s.completed_sent).unwrap_or(false);
                if pending {
                    self.flush_pending_completion(out);
                }
            }

            if keeps_format && !self.open_ai_responses_terminal_seen {
                let failed_output = format_incomplete_openai_responses_stream_failure();
                if let Some(logger) = &self.req_logger {
                    logger.append_converted_chunk(&failed_output);
                }
                out.extend_from_slice(failed_output.as_bytes());
                self.open_ai_responses_terminal_seen = true;
                self.sse_emitted_count += 1;
            }

            if keeps_format && !self.stream_done_sent {
                let done_output = "data: [DONE]\n\n";
                if let Some(logger) = &self.req_logger {
                    logger.append_converted_chunk(done_output);
                }
                out.extend_from_slice(done_output.as_bytes());
            }
            self.stream_done_sent = true;
            if keeps_format {
                self.open_ai_responses_done_sent = true;
            }
            return;
        }

        // Claude format - content / thinking
        if let Some(text) = parsed.get("delta").and_then(|d| d.get("text")).and_then(|v| v.as_str()) {
            if !text.is_empty() {
                self.total_content_length += text.chars().count() as i64;
                self.accumulated_content.push_str(text);
            }
        }
        if let Some(text) = parsed.get("delta").and_then(|d| d.get("thinking")).and_then(|v| v.as_str()) {
            if !text.is_empty() {
                self.total_content_length += text.chars().count() as i64;
                self.accumulated_thinking.push_str(text);
            }
        }

        // OpenAI format - content / reasoning
        let first_delta = parsed
            .get("choices")
            .and_then(|c| c.as_array())
            .and_then(|a| a.first())
            .and_then(|c| c.get("delta"))
            .cloned();
        if let Some(content) = first_delta.as_ref().and_then(|d| d.get("content")).and_then(|v| v.as_str()) {
            if !content.is_empty() {
                self.total_content_length += content.chars().count() as i64;
                self.accumulated_content.push_str(content);
            }
        }
        if let Some(reasoning) = first_delta.as_ref().and_then(|d| d.get("reasoning_content")).and_then(|v| v.as_str()) {
            if !reasoning.is_empty() {
                self.total_content_length += reasoning.chars().count() as i64;
                self.accumulated_thinking.push_str(reasoning);
            }
        }

        // Gemini format
        if let Some(parts) = parsed
            .get("candidates")
            .and_then(|c| c.as_array())
            .and_then(|a| a.first())
            .and_then(|c| c.get("content"))
            .and_then(|c| c.get("parts"))
            .and_then(|p| p.as_array())
            .cloned()
        {
            for part in &parts {
                if let Some(text) = part.get("text").and_then(|v| v.as_str()) {
                    if !text.is_empty() {
                        self.total_content_length += text.chars().count() as i64;
                        if part.get("thought").and_then(|v| v.as_bool()) == Some(true) {
                            self.accumulated_thinking.push_str(text);
                        } else {
                            self.accumulated_content.push_str(text);
                        }
                    }
                }
            }
        }

        if let Some(extracted) = extract_usage(&parsed) {
            if let Some(state) = self.state.as_mut() {
                state.usage = merge_usage(state.usage.as_ref(), Some(&extracted));
            }
        }

        // Responses same-format passthrough: re-emit with original event framing
        if keeps_format {
            if let Some(event_name) = &openai_responses_event_name {
                let wrapper = json!({ "event": event_name, "data": parsed });
                let output = format_sse(Some(&wrapper), self.source_format_str());
                if let Some(logger) = &self.req_logger {
                    logger.append_converted_chunk(&output);
                }
                out.extend_from_slice(output.as_bytes());
                self.current_open_ai_responses_event = None;
                self.sse_emitted_count += 1;
                if self.open_ai_responses_terminal_seen {
                    self.finalize_stream();
                }
                return;
            }
        }

        self.current_open_ai_responses_event = None;

        let translated: Vec<Value> = {
            let target = self.target_format_str().to_string();
            let source = self.source_format_str().to_string();
            let Some(state) = self.state.as_mut() else { return };
            translate_response(&target, &source, &parsed, state)
        };

        // Log OpenAI intermediate chunks (state.extra["_openaiIntermediate"]).
        if let Some(state) = self.state.as_ref() {
            if let Some(intermediate) = state.extra_get("_openaiIntermediate").and_then(|v| v.as_array()).cloned() {
                for item in &intermediate {
                    let openai_output = format_sse(Some(item), FORMATS::OPENAI);
                    if let Some(logger) = &self.req_logger {
                        logger.append_openai_chunk(&openai_output);
                    }
                }
            }
        }

        for item in &translated {
            if item.is_null() {
                continue;
            }
            if !has_valuable_content(item, self.source_format_str()) {
                continue;
            }

            let mut item = item.clone();
            let is_finish_chunk = item.get("type").and_then(|v| v.as_str()) == Some("message_delta")
                || js_truthy(
                    item.get("choices")
                        .and_then(|c| c.as_array())
                        .and_then(|a| a.first())
                        .and_then(|c| c.get("finish_reason")),
                );
            let state_finish = self.state.as_ref().map(|s| s.finish_reason.is_some()).unwrap_or(false);
            if state_finish && is_finish_chunk {
                let item_has_valid = has_valid_usage(item.get("usage"));
                if !item_has_valid && self.total_content_length > 0 {
                    let estimated = estimate_usage(self.body.as_ref(), self.total_content_length, self.source_format_str());
                    let filtered = filter_usage_for_format(&estimated, self.source_format_str());
                    if let Some(obj) = item.as_object_mut() {
                        obj.insert("usage".to_string(), filtered);
                    }
                    if let Some(state) = self.state.as_mut() {
                        state.usage = Some(estimated);
                    }
                } else if let Some(state_usage) = self.state.as_ref().and_then(|s| s.usage.clone()) {
                    let buffered = add_buffer_to_usage(&state_usage);
                    let filtered = filter_usage_for_format(&buffered, self.source_format_str());
                    if let Some(obj) = item.as_object_mut() {
                        obj.insert("usage".to_string(), filtered);
                    }
                }
            }

            let output = format_sse(Some(&item), self.source_format_str());
            if let Some(logger) = &self.req_logger {
                logger.append_converted_chunk(&output);
            }
            out.extend_from_slice(output.as_bytes());
            self.sse_emitted_count += 1;
        }

        // Completion deferral watchdog: deadline lokal, diperiksa pemanggil
        // terjadwal lewat flush_pending_completion. JS memasang setTimeout
        // sekali saat completionPending baru muncul.
        if self.target_format_str() == FORMATS::OPENAI
            && self.source_format_str() == FORMATS::OPENAI_RESPONSES
        {
            let pending = self.state.as_ref().map(|s| s.completion_pending.unwrap_or(false)).unwrap_or(false)
                && !self.state.as_ref().map(|s| s.completed_sent.unwrap_or(false)).unwrap_or(false);
            if pending && self.completion_flush_deadline.is_none() {
                self.completion_flush_deadline =
                    Some(Instant::now() + std::time::Duration::from_millis(PENDING_COMPLETION_FLUSH_MS));
            }
        }
    }

    /// Periksa deadline `PENDING_COMPLETION_FLUSH_MS` asal. Pemanggil
    /// terjadwal memanggil ini; bila jatuh tempo, emit deferred
    /// response.completed persis callback `setTimeout` asal dan kembalikan
    /// bytes-nya. Mengembalikan bytes kosong bila belum jatuh tempo /
    /// sudah sent / controller sudah ditutup (catch asal menelan error).
    pub fn poll_completion_flush(&mut self) -> Vec<u8> {
        let Some(deadline) = self.completion_flush_deadline else {
            return Vec::new();
        };
        if Instant::now() < deadline {
            return Vec::new();
        }
        self.completion_flush_deadline = None;
        if self.state.as_ref().map(|s| s.completed_sent.unwrap_or(false)).unwrap_or(false) {
            return Vec::new();
        }
        let mut out = Vec::new();
        self.flush_pending_completion(&mut out);
        out
    }

    /// `flush(controller)` asal. Mengembalikan bytes akhir stream.
    pub fn flush(&mut self) -> Vec<u8> {
        let mut entries: Vec<(String, u64)> = self.event_type_counts.iter().map(|(k, v)| (k.clone(), *v)).collect();
        entries.sort_by(|a, b| a.0.cmp(&b.0));
        let evt_summary = if entries.is_empty() {
            "none".to_string()
        } else {
            entries.iter().map(|(k, v)| format!("{k}={v}")).collect::<Vec<_>>().join(",")
        };
        dbg(
            "SSE",
            &format!(
                "flush | provider={} | model={} | recvLines={} | emitted={} | events=[{}]",
                self.provider.as_deref().unwrap_or("null"),
                self.model.as_deref().unwrap_or("null"),
                self.sse_line_count,
                self.sse_emitted_count,
                evt_summary
            ),
        );
        // trackPendingRequest(model, provider, connectionId, false) asal.
        crate::db::repos::usageRepo::track_pending_request(
            self.model.as_deref().unwrap_or(""),
            self.provider.as_deref().unwrap_or(""),
            self.connection_id.as_deref().unwrap_or(""),
            false,
            false,
        );

        let mut out: Vec<u8> = Vec::new();
        // remaining decoder.decode() — chunk terakhir sudah lossy-decoded
        // di push_chunk terakhir; buffer sisa diproses apa adanya di bawah.

        if self.is_passthrough() {
            let tail = self.buffer.trim().to_string();
            let tail_is_done = tail.starts_with("data:")
                && tail["data:".len()..].trim() == "[DONE]";
            if !tail_is_done && !self.buffer.is_empty() {
                let mut output = self.buffer.clone();
                if output.starts_with("data:") && !output.starts_with("data: ") {
                    output = format!("data: {}", &output["data:".len()..]);
                }
                if let Some(logger) = &self.req_logger {
                    logger.append_converted_chunk(&output);
                }
                out.extend_from_slice(output.as_bytes());
            }

            let provider = self.provider.as_deref().unwrap_or("");
            let is_gemini_family = provider == "antigravity"
                || provider == "gemini"
                || provider == "vertex"
                || provider == "google-ai-plan";
            if !self.stream_done_sent && !is_gemini_family {
                let done_output = "data: [DONE]\n\n";
                if let Some(logger) = &self.req_logger {
                    logger.append_converted_chunk(done_output);
                }
                out.extend_from_slice(done_output.as_bytes());
            }

            self.finalize_stream();
            return out;
        }

        if !self.buffer.trim().is_empty() {
            let buffered = self.buffer.trim().to_string();
            if let Some(parsed) = parse_sse_line(&buffered, Some(self.target_format_str())) {
                let is_done_sentinel = js_truthy(parsed.get("done"))
                    && self.target_format_str() != FORMATS::OLLAMA;
                if !is_done_sentinel {
                    if let Some(extracted) = extract_usage(&parsed) {
                        if let Some(state) = self.state.as_mut() {
                            state.usage = merge_usage(state.usage.as_ref(), Some(&extracted));
                        }
                    }
                    let translated: Vec<Value> = {
                        let target = self.target_format_str().to_string();
                        let source = self.source_format_str().to_string();
                        match self.state.as_mut() {
                            Some(state) => translate_response(&target, &source, &parsed, state),
                            None => Vec::new(),
                        }
                    };
                    if let Some(state) = self.state.as_ref() {
                        if let Some(intermediate) = state.extra_get("_openaiIntermediate").and_then(|v| v.as_array()).cloned() {
                            for item in &intermediate {
                                let openai_output = format_sse(Some(item), FORMATS::OPENAI);
                                if let Some(logger) = &self.req_logger {
                                    logger.append_openai_chunk(&openai_output);
                                }
                            }
                        }
                    }
                    for item in &translated {
                        if item.is_null() {
                            continue;
                        }
                        let output = format_sse(Some(item), self.source_format_str());
                        if let Some(logger) = &self.req_logger {
                            logger.append_converted_chunk(&output);
                        }
                        out.extend_from_slice(output.as_bytes());
                    }
                }
            }
        }

        let flushed: Vec<Value> = {
            let target = self.target_format_str().to_string();
            let source = self.source_format_str().to_string();
            match self.state.as_mut() {
                Some(state) => translate_response(&target, &source, &Value::Null, state),
                None => Vec::new(),
            }
        };
        if let Some(state) = self.state.as_ref() {
            if let Some(intermediate) = state.extra_get("_openaiIntermediate").and_then(|v| v.as_array()).cloned() {
                for item in &intermediate {
                    let openai_output = format_sse(Some(item), FORMATS::OPENAI);
                    if let Some(logger) = &self.req_logger {
                        logger.append_openai_chunk(&openai_output);
                    }
                }
            }
        }
        for item in &flushed {
            if item.is_null() {
                continue;
            }
            let output = format_sse(Some(item), self.source_format_str());
            if let Some(logger) = &self.req_logger {
                logger.append_converted_chunk(&output);
            }
            out.extend_from_slice(output.as_bytes());
        }

        if self.keeps_openai_responses_format() && !self.open_ai_responses_terminal_seen {
            let failed_output = format_incomplete_openai_responses_stream_failure();
            if let Some(logger) = &self.req_logger {
                logger.append_converted_chunk(&failed_output);
            }
            out.extend_from_slice(failed_output.as_bytes());
            self.open_ai_responses_terminal_seen = true;
        }

        if self.keeps_openai_responses_format()
            && !self.open_ai_responses_done_sent
            && !self.stream_done_sent
        {
            let done_output = "data: [DONE]\n\n";
            if let Some(logger) = &self.req_logger {
                logger.append_converted_chunk(done_output);
            }
            out.extend_from_slice(done_output.as_bytes());
            self.open_ai_responses_done_sent = true;
            self.stream_done_sent = true;
        }

        self.finalize_stream();
        out
    }
}

/// `createSSEStream(options)` asal — buat state machine sinkron.
pub fn create_sse_stream(options: SseStreamOptions) -> SseStream {
    let mode = options.mode.clone().unwrap_or_else(|| STREAM_MODE::TRANSLATE.to_string());
    let is_translate = mode == STREAM_MODE::TRANSLATE;
    let state = if is_translate {
        let mut state = init_state(options.source_format.as_deref().unwrap_or(""));
        state.extra_set(
            "provider",
            options.provider.clone().map(Value::String).unwrap_or(Value::Null),
        );
        if let Some(map) = &options.tool_name_map {
            state.tool_name_map = map.clone();
        }
        let custom: Vec<Value> = options
            .custom_tool_names
            .clone()
            .unwrap_or_default()
            .into_iter()
            .map(Value::String)
            .collect::<Vec<_>>()
            .into_iter()
            .collect::<Vec<_>>()
            .into_iter()
            .map(|v| v)
            .collect();
        let _ = custom;
        // customToolNames asal adalah Set<string> pada state; field Rust
        // `custom_tool_names` hanya ada untuk format openai-responses.
        let names: Vec<String> = options.custom_tool_names.clone().unwrap_or_default();
        if state.custom_tool_names.is_some() {
            state.custom_tool_names = Some(names);
        }
        state.model = options.model.clone();
        let session_id = options
            .credentials
            .as_ref()
            .and_then(|c| c.get("_clientSessionId"))
            .and_then(|v| v.as_str())
            .map(str::to_string);
        state.extra_set(
            "sessionId",
            session_id.map(Value::String).unwrap_or(Value::Null),
        );
        state.extra_set(
            "targetFormat",
            options.target_format.clone().map(Value::String).unwrap_or(Value::Null),
        );
        Some(state)
    } else {
        None
    };

    let lift_aliases = !is_translate && provider_reasoning_alias_fields(options.provider.as_deref());

    SseStream {
        mode,
        target_format: options.target_format,
        source_format: options.source_format,
        provider: options.provider,
        req_logger: options.req_logger,
        tool_name_map: options.tool_name_map,
        model: options.model,
        connection_id: options.connection_id,
        body: options.body,
        on_stream_complete: options.on_stream_complete,
        api_key: options.api_key,
        buffer: String::new(),
        usage: None,
        seen_tool_call_ids: HashMap::new(),
        state,
        total_content_length: 0,
        accumulated_content: String::new(),
        accumulated_thinking: String::new(),
        ttft_at: None,
        sse_line_count: 0,
        sse_emitted_count: 0,
        event_type_counts: HashMap::new(),
        current_open_ai_responses_event: None,
        open_ai_responses_terminal_seen: false,
        open_ai_responses_done_sent: false,
        stream_done_sent: false,
        finalized: false,
        completion_flush_deadline: None,
        lift_aliases,
    }
}

/// `createSSETransformStreamWithLogger(...)` asal — translate mode + logger.
#[allow(clippy::too_many_arguments)]
pub fn create_sse_transform_stream_with_logger(
    target_format: &str,
    source_format: &str,
    provider: Option<&str>,
    req_logger: Option<RequestLogger>,
    tool_name_map: Option<HashMap<String, String>>,
    model: Option<&str>,
    connection_id: Option<&str>,
    body: Option<Value>,
    on_stream_complete: Option<Box<dyn FnMut(StreamComplete, Option<Value>, Option<u128>)>>,
    api_key: Option<&str>,
    custom_tool_names: Option<Vec<String>>,
    credentials: Option<Value>,
) -> SseStream {
    create_sse_stream(SseStreamOptions {
        mode: Some(STREAM_MODE::TRANSLATE.to_string()),
        target_format: Some(target_format.to_string()),
        source_format: Some(source_format.to_string()),
        provider: provider.map(str::to_string),
        req_logger,
        tool_name_map,
        custom_tool_names,
        model: model.map(str::to_string),
        connection_id: connection_id.map(str::to_string),
        body,
        on_stream_complete,
        api_key: api_key.map(str::to_string),
        credentials,
    })
}

/// `createPassthroughStreamWithLogger(...)` asal — passthrough mode + logger.
#[allow(clippy::too_many_arguments)]
pub fn create_passthrough_stream_with_logger(
    provider: Option<&str>,
    req_logger: Option<RequestLogger>,
    model: Option<&str>,
    connection_id: Option<&str>,
    body: Option<Value>,
    on_stream_complete: Option<Box<dyn FnMut(StreamComplete, Option<Value>, Option<u128>)>>,
    api_key: Option<&str>,
    tool_name_map: Option<HashMap<String, String>>,
) -> SseStream {
    create_sse_stream(SseStreamOptions {
        mode: Some(STREAM_MODE::PASSTHROUGH.to_string()),
        target_format: None,
        source_format: None,
        provider: provider.map(str::to_string),
        req_logger,
        tool_name_map,
        custom_tool_names: None,
        model: model.map(str::to_string),
        connection_id: connection_id.map(str::to_string),
        body,
        on_stream_complete,
        api_key: api_key.map(str::to_string),
        credentials: None,
    })
}

pub fn module_name() -> &'static str {
    "open-sse/utils/stream.js"
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn passthrough_forwards_and_appends_done() {
        let mut stream = create_passthrough_stream_with_logger(
            Some("openai"),
            None,
            Some("m"),
            None,
            None,
            None,
            None,
            None,
        );
        let chunk = b"data: {\"id\":\"chatcmpl-12345678\",\"object\":\"chat.completion.chunk\",\"created\":1,\"choices\":[{\"delta\":{\"content\":\"hi\"},\"finish_reason\":null}]}\n";
        let out = stream.push_chunk(chunk);
        let text = String::from_utf8_lossy(&out);
        assert!(text.contains("\"hi\""), "forwarded chunk: {text}");
        let tail = stream.flush();
        let tail_text = String::from_utf8_lossy(&tail);
        assert!(tail_text.contains("data: [DONE]"), "flush appends sentinel: {tail_text}");
    }

    #[test]
    fn passthrough_gemini_family_no_done() {
        let mut stream = create_passthrough_stream_with_logger(
            Some("gemini"),
            None,
            Some("m"),
            None,
            None,
            None,
            None,
            None,
        );
        let tail = stream.flush();
        assert!(tail.is_empty(), "gemini family must not get [DONE]: {:?}", String::from_utf8_lossy(&tail));
    }

    #[test]
    fn passthrough_normalizes_responses_wrapper_frames() {
        let mut stream = create_passthrough_stream_with_logger(
            Some("natu"),
            None,
            Some("m"),
            None,
            None,
            None,
            None,
            None,
        );
        let chunk = b"data: {\"event\":\"response.created\",\"sequence_number\":1,\"data\":{\"type\":\"response.created\",\"response\":{\"id\":\"resp_1\"}}}\n";
        let out = String::from_utf8_lossy(&stream.push_chunk(chunk)).to_string();
        assert!(out.contains("event: response.created\n"), "frame harus di-re-frame: {out}");
        assert!(out.contains("\"type\":\"response.created\""), "payload dipertahankan: {out}");
        assert!(!out.contains("\"event\":\"response.created\""), "wrapper tidak boleh lolos: {out}");

        let done = b"data: {\"event\":\"response.completed\",\"data\":{\"type\":\"response.completed\",\"response\":{\"id\":\"resp_1\",\"status\":\"completed\"}}}\n";
        let tail = String::from_utf8_lossy(&stream.push_chunk(done)).to_string();
        assert!(tail.contains("event: response.completed"), "event terminal: {tail}");
        // response.completed menutup stream (Codex berhenti di event ini).
        assert!(stream.finalized, "terminal event harus finalize stream");
    }

    #[test]
    fn passthrough_leaves_plain_frames_untouched() {
        let mut stream = create_passthrough_stream_with_logger(
            Some("natu"),
            None,
            Some("m"),
            None,
            None,
            None,
            None,
            None,
        );
        let chunk = b"data: {\"type\":\"response.output_text.delta\",\"delta\":\"hi\"}\n";
        let out = String::from_utf8_lossy(&stream.push_chunk(chunk)).to_string();
        assert!(!out.contains("event:"), "frame tanpa wrapper tidak diubah: {out}");
        assert!(out.contains("\"delta\":\"hi\""), "payload diteruskan: {out}");
    }

    #[test]
    fn modes_and_constants_match_origin() {
        assert_eq!(STREAM_MODE::TRANSLATE, "translate");
        assert_eq!(STREAM_MODE::PASSTHROUGH, "passthrough");
        assert_eq!(PENDING_COMPLETION_FLUSH_MS, 3000);
        assert_eq!(SSE_DONE, "data: [DONE]\n\n");
        assert!(!SSE_HEADERS.is_empty());
        assert!(!SSE_HEADERS_NO_BUFFER.is_empty());
        let _ = HashSet::<String>::new();
    }
}
