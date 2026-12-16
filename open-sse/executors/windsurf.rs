//! Port dari 9router `open-sse/executors/windsurf.js` (588 baris).
//!
//! `WindsurfExecutor extends BaseExecutor("windsurf", PROVIDERS.windsurf)` —
//! Codeium gRPC-web chat: request protobuf biner `GetChatMessage` dibingkai
//! gRPC-web, response-nya frame-frame `CompletionChunk` protobuf yang
//! diubah menjadi SSE OpenAI di sini (mirror `transformToSSE` asal).
//!
//! Auth: `credentials.accessToken || credentials.apiKey` masuk protobuf
//! `Metadata.api_key` (field 1) DAN header `Authorization: Bearer`.
//! Token tidak pernah masuk log (hanya model + jumlah pesan, persis asal).
//!
//! Perbedaan yang dipaksa port:
//! - ponytail: `proxy_aware_fetch` final hanya menerima body `String`,
//!   tidak bisa membawa protobuf biner. Fetch memakai helper publik
//!   `crate::open_sse_utils_proxy_fetch::{resolve_proxy_url,
//!   get_or_create_client}` (proxy env + client ter-cache yang sama);
//!   jalur TLS-fallback/stale-replay/Vercel-relay milik proxyFetch tidak
//!   terpakai untuk body biner ini. Upgrade path: tambah varian body
//!   bytes di `proxyFetch.rs` lalu pakai `proxy_aware_fetch` langsung.
//! - `signal` abort JS kini terhubung: `req.abort` (CancellationToken
//!   di kontrak `ExecutorRequest` chatCore) di-thread sebagai
//!   `Option<CancellationToken>` clone lewat `execute_common` (cek
//!   kepala) ke `fetch_binary` (race `send`) dan `transform_to_sse`
//!   (field `abort` `WsStreamState`: cek kepala loop unfold + race
//!   `upstream.next()`). Abort = `Err("Request aborted")` konstan
//!   values-free; `abort: None` (pemanggil internal tanpa token) =
//!   tanpa polling, perilaku lama persis. File ini tidak punya
//!   `tokio::time::sleep`, jadi helper `sleep_or_abort` lokal (base.rs
//!   privat) tidak diperlukan. `log`, `upstreamExtraHeaders`,
//!   `proxyOptions` JS tidak ada di kontrak: log -> `tracing` target
//!   `"WS"`, extra headers/proxyOptions selalu kosong (pola `trae.rs`).
//!   Titik tersisa tanpa polling: pemrosesan sinkron antar-chunk
//!   (`drain_frames`/`handle_frame` satu batch dan build protobuf di
//!   `execute_common`; cancel baru terlihat di await/iterasi
//!   berikutnya), konstruksi proxy/client sinkron di `fetch_binary`
//!   sebelum race `send`, dan jalur non-2xx yang diteruskan apa adanya
//!   (`Ok(upstream)`) — body-nya dibaca pemanggil di luar file ini.
//! - `decodeURIComponent` JS pada `grpc-message` melempar URIError untuk
//!   `%` rusak; di sini decode persen lossy (urutan lain sama).
//! - Hook subclass `executor.constructor.decodeCompletionChunk`:
//!   pemanggilan langsung [`decode_completion_chunk`] (tidak ada
//!   inheritance di port).
//! - `execute` JS selalu mengonversi ke SSE (param `stream` tidak
//!   dipakai), jadi `execute_streaming` dan `execute_json` sama.
//!
//! Nama fungsi mengikuti mapping JS: `resolveWsModelId ->
//! resolve_ws_model_id`, `encodeVarint -> encode_varint`,
//! `buildGetChatMessageRequest -> build_get_chat_message_request`,
//! `grpcWebFrame -> grpc_web_frame`, `decodeCompletionChunk ->
//! decode_completion_chunk`, `openAIMessagesToWs ->
//! open_ai_messages_to_ws`, `buildHeaders -> build_headers`,
//! `transformToSSE -> transform_to_sse`, `refreshCredentials ->
//! refresh_credentials`.

#![allow(dead_code)]

use std::pin::Pin;
use std::time::{SystemTime, UNIX_EPOCH};

use futures_util::StreamExt;
use serde_json::{json, Value as JsonValue};

use super::base::{BaseExecutor, Headers};
use super::default_executor::registry_value_to_json;

// SCRATCH-BEGIN (fungsi murni: blok ini diekstrak apa adanya ke scratch harness)

/// `WS_BASE_URL` asal.
pub const WS_BASE_URL: &str = "https://server.codeium.com";
/// `WS_SERVICE` asal.
pub const WS_SERVICE: &str = "exa.language_server_pb.LanguageServerService";
/// `WS_METHOD_CHAT` asal.
pub const WS_METHOD_CHAT: &str = "GetChatMessage";
/// `WS_CHAT_URL` asal: `${WS_BASE_URL}/${WS_SERVICE}/${WS_METHOD_CHAT}`.
pub const WS_CHAT_URL: &str =
    "https://server.codeium.com/exa.language_server_pb.LanguageServerService/GetChatMessage";

/// `WS_IDE_NAME` asal.
pub const WS_IDE_NAME: &str = "windsurf";
/// `WS_IDE_VERSION` asal.
pub const WS_IDE_VERSION: &str = "3.14.0";
/// `WS_EXT_VERSION` asal.
pub const WS_EXT_VERSION: &str = "3.14.0";
/// `WS_LOCALE` asal.
pub const WS_LOCALE: &str = "en-US";

/// `MODEL_ALIAS_MAP` asal (catalog name -> Windsurf wire name), urutan sama.
pub const MODEL_ALIAS_MAP: &[(&str, &str)] = &[
    // ── Cognition SWE ───────────────────────────────────────────────────────
    ("swe-1.6-fast", "swe-1-6-fast"),
    ("swe-1.6", "swe-1-6"),
    ("swe-1.5-fast", "swe-1-5-fast"),
    ("swe-1.5", "swe-1-5"),
    // ── Claude Opus 4.7 — effort-tiered ─────────────────────────────────────
    ("claude-opus-4.7-max", "claude-opus-4-7-max"),
    ("claude-opus-4.7-xhigh", "claude-opus-4-7-xhigh"),
    ("claude-opus-4.7-high", "claude-opus-4-7-high"),
    ("claude-opus-4.7-medium", "claude-opus-4-7-medium"),
    ("claude-opus-4.7-low", "claude-opus-4-7-low"),
    ("claude-opus-4.7-review", "opus-4-7-review"),
    // ── Claude Opus/Sonnet 4.6 ──────────────────────────────────────────────
    ("claude-sonnet-4.6-thinking-1m", "claude-sonnet-4-6-thinking-1m"),
    ("claude-sonnet-4.6-1m", "claude-sonnet-4-6-1m"),
    ("claude-sonnet-4.6-thinking", "claude-sonnet-4-6-thinking"),
    ("claude-sonnet-4.6", "claude-sonnet-4-6"),
    ("claude-opus-4.6-thinking", "claude-opus-4-6-thinking"),
    ("claude-opus-4.6", "claude-opus-4-6"),
    // ── Claude 4.5 ──────────────────────────────────────────────────────────
    ("claude-opus-4.5-thinking", "MODEL_CLAUDE_4_5_OPUS_THINKING"),
    ("claude-opus-4.5", "MODEL_CLAUDE_4_5_OPUS"),
    ("claude-sonnet-4.5-thinking", "MODEL_PRIVATE_3"),
    ("claude-sonnet-4.5", "MODEL_PRIVATE_2"),
    ("claude-haiku-4.5", "MODEL_PRIVATE_11"),
    // ── GPT-5.5 ─────────────────────────────────────────────────────────────
    ("gpt-5.5-xhigh-fast", "gpt-5-5-xhigh-priority"),
    ("gpt-5.5-high-fast", "gpt-5-5-high-priority"),
    ("gpt-5.5-medium-fast", "gpt-5-5-medium-priority"),
    ("gpt-5.5-low-fast", "gpt-5-5-low-priority"),
    ("gpt-5.5-none-fast", "gpt-5-5-none-priority"),
    ("gpt-5.5-xhigh", "gpt-5-5-xhigh"),
    ("gpt-5.5-high", "gpt-5-5-high"),
    ("gpt-5.5-medium", "gpt-5-5-medium"),
    ("gpt-5.5-low", "gpt-5-5-low"),
    ("gpt-5.5-none", "gpt-5-5-none"),
    ("gpt-5.5-review", "gpt-5-5-review"),
    ("gpt-5.5", "gpt-5-5-medium"),
    // ── GPT-5.4 ─────────────────────────────────────────────────────────────
    ("gpt-5.4-xhigh-fast", "gpt-5-4-xhigh-priority"),
    ("gpt-5.4-high-fast", "gpt-5-4-high-priority"),
    ("gpt-5.4-medium-fast", "gpt-5-4-medium-priority"),
    ("gpt-5.4-low-fast", "gpt-5-4-low-priority"),
    ("gpt-5.4-none-fast", "gpt-5-4-none-priority"),
    ("gpt-5.4-xhigh", "gpt-5-4-xhigh"),
    ("gpt-5.4-high", "gpt-5-4-high"),
    ("gpt-5.4-medium", "gpt-5-4-medium"),
    ("gpt-5.4-low", "gpt-5-4-low"),
    ("gpt-5.4-none", "gpt-5-4-none"),
    ("gpt-5.4-mini-xhigh", "gpt-5-4-mini-xhigh"),
    ("gpt-5.4-mini-high", "gpt-5-4-mini-high"),
    ("gpt-5.4-mini-medium", "gpt-5-4-mini-medium"),
    ("gpt-5.4-mini-low", "gpt-5-4-mini-low"),
    ("gpt-5.4", "gpt-5-4-medium"),
    // ── GPT-5.3-Codex ───────────────────────────────────────────────────────
    ("gpt-5.3-codex-xhigh-fast", "gpt-5-3-codex-xhigh-priority"),
    ("gpt-5.3-codex-high-fast", "gpt-5-3-codex-high-priority"),
    ("gpt-5.3-codex-medium-fast", "gpt-5-3-codex-medium-priority"),
    ("gpt-5.3-codex-low-fast", "gpt-5-3-codex-low-priority"),
    ("gpt-5.3-codex-xhigh", "gpt-5-3-codex-xhigh"),
    ("gpt-5.3-codex-high", "gpt-5-3-codex-high"),
    ("gpt-5.3-codex-medium", "gpt-5-3-codex-medium"),
    ("gpt-5.3-codex-low", "gpt-5-3-codex-low"),
    ("gpt-5.3-codex", "gpt-5-3-codex-medium"),
    // ── GPT-5.2 ─────────────────────────────────────────────────────────────
    ("gpt-5.2-xhigh", "MODEL_GPT_5_2_XHIGH"),
    ("gpt-5.2-high", "MODEL_GPT_5_2_HIGH"),
    ("gpt-5.2-medium", "MODEL_GPT_5_2_MEDIUM"),
    ("gpt-5.2-low", "MODEL_GPT_5_2_LOW"),
    ("gpt-5.2-none", "MODEL_GPT_5_2_NONE"),
    ("gpt-5.2", "MODEL_GPT_5_2_MEDIUM"),
    // ── GPT-5 ───────────────────────────────────────────────────────────────
    ("gpt-5", "gpt-5"),
    // ── GPT-4.1 / 4o ────────────────────────────────────────────────────────
    ("gpt-4.1", "MODEL_CHAT_GPT_4_1_2025_04_14"),
    ("gpt-4.1-mini", "gpt-4.1-mini"),
    ("gpt-4o", "MODEL_CHAT_GPT_4O_2024_08_06"),
    // ── Gemini ──────────────────────────────────────────────────────────────
    ("gemini-3.1-pro-high", "gemini-3-1-pro-high"),
    ("gemini-3.1-pro-low", "gemini-3-1-pro-low"),
    ("gemini-3.1-pro", "gemini-3-1-pro-high"),
    ("gemini-3.0-flash-high", "MODEL_GOOGLE_GEMINI_3_0_FLASH_HIGH"),
    ("gemini-3.0-flash-medium", "MODEL_GOOGLE_GEMINI_3_0_FLASH_MEDIUM"),
    ("gemini-3.0-flash-low", "MODEL_GOOGLE_GEMINI_3_0_FLASH_LOW"),
    ("gemini-3.0-flash-minimal", "MODEL_GOOGLE_GEMINI_3_0_FLASH_MINIMAL"),
    ("gemini-3.0-flash", "MODEL_GOOGLE_GEMINI_3_0_FLASH_HIGH"),
    ("gemini-2.5-pro", "MODEL_GOOGLE_GEMINI_2_5_PRO"),
    // ── Others ──────────────────────────────────────────────────────────────
    ("deepseek-v4", "deepseek-v4"),
    ("kimi-k2.6", "kimi-k2-6"),
    ("kimi-k2.5", "kimi-k2-5"),
    ("glm-5.1", "glm-5-1"),
];

/// `resolveWsModelId(model)` asal: `MODEL_ALIAS_MAP[model] ?? model`.
pub fn resolve_ws_model_id(model: &str) -> &str {
    MODEL_ALIAS_MAP
        .iter()
        .find(|(k, _)| *k == model)
        .map(|(_, v)| *v)
        .unwrap_or(model)
}

// ─── Minimal protobuf encoder ────────────────────────────────────────────────
// Wire types: 0 = varint, 2 = length-delimited.

/// `encodeVarint(value)` asal (`value >>> 0`, loop 7-bit).
pub fn encode_varint(mut v: u32) -> Vec<u8> {
    let mut bytes = Vec::new();
    while v > 0x7f {
        bytes.push((v & 0x7f) as u8 | 0x80);
        v >>= 7;
    }
    bytes.push(v as u8);
    bytes
}

/// `concatBytes(arrays)` asal.
pub fn concat_bytes(arrays: &[&[u8]]) -> Vec<u8> {
    let mut out = Vec::with_capacity(arrays.iter().map(|a| a.len()).sum());
    for a in arrays {
        out.extend_from_slice(a);
    }
    out
}

/// `encodeField(fieldNum, payload)` asal (wire type 2).
pub fn encode_field(field_num: u32, payload: &[u8]) -> Vec<u8> {
    let tag = encode_varint((field_num << 3) | 2);
    let len = encode_varint(payload.len() as u32);
    concat_bytes(&[&tag, &len, payload])
}

/// `encodeString(fieldNum, value)` asal.
pub fn encode_string(field_num: u32, value: &str) -> Vec<u8> {
    encode_field(field_num, value.as_bytes())
}

/// `encodeMessage(fieldNum, msg)` asal (= `encodeField`).
pub fn encode_message(field_num: u32, msg: &[u8]) -> Vec<u8> {
    encode_field(field_num, msg)
}

// ─── Protobuf message builders ───────────────────────────────────────────────

/// `buildMetadata(apiKey, sessionId)` asal.
pub fn build_metadata(api_key: &str, session_id: &str) -> Vec<u8> {
    concat_bytes(&[
        &encode_string(1, api_key),
        &encode_string(2, WS_IDE_NAME),
        &encode_string(3, WS_IDE_VERSION),
        &encode_string(4, WS_EXT_VERSION),
        &encode_string(5, session_id),
        &encode_string(6, WS_LOCALE),
    ])
}

/// `buildModelOrAlias(model)` asal.
pub fn build_model_or_alias(model: &str) -> Vec<u8> {
    encode_string(1, model)
}

/// Satu pesan pada wire Windsurf (`openAIMessagesToWs` output).
#[derive(Debug, Clone, PartialEq)]
pub struct WsMessage {
    pub role: String,
    pub content: String,
    pub tool_call_id: Option<String>,
}

/// `buildChatMessage(msg)` asal.
pub fn build_chat_message(msg: &WsMessage) -> Vec<u8> {
    let mut parts = vec![
        encode_string(1, &msg.role),
        encode_string(2, &msg.content),
    ];
    if let Some(tool_call_id) = &msg.tool_call_id {
        parts.push(encode_string(3, tool_call_id));
    }
    concat_bytes(&parts.iter().map(|p| p.as_slice()).collect::<Vec<_>>())
}

/// `randomUUID()` JS (node:crypto): uuid v4 (`uuid` crate sudah di Cargo.toml).
pub fn random_uuid() -> String {
    uuid::Uuid::new_v4().to_string()
}

/// `buildGetChatMessageRequest(apiKey, model, messages)` asal.
pub fn build_get_chat_message_request(api_key: &str, model: &str, messages: &[WsMessage]) -> Vec<u8> {
    let session_id = random_uuid();
    let cascade_id = random_uuid();
    build_get_chat_message_request_with_ids(api_key, model, messages, &session_id, &cascade_id)
}

/// Bentuk `buildGetChatMessageRequest` dengan id eksplisit (dipakai versi
/// publik di atas; untuk determinisme test scratch).
pub fn build_get_chat_message_request_with_ids(
    api_key: &str,
    model: &str,
    messages: &[WsMessage],
    session_id: &str,
    cascade_id: &str,
) -> Vec<u8> {
    let mut parts = vec![
        encode_message(1, &build_metadata(api_key, session_id)), // metadata
        encode_string(2, cascade_id),                            // cascade_id
        encode_message(3, &build_model_or_alias(model)),         // model_or_alias
    ];
    for msg in messages {
        parts.push(encode_message(4, &build_chat_message(msg))); // repeated messages
    }
    concat_bytes(&parts.iter().map(|p| p.as_slice()).collect::<Vec<_>>())
}

// ─── gRPC-web framing ────────────────────────────────────────────────────────

/// `grpcWebFrame(payload)` asal: flag 0x00 + panjang big-endian u32.
pub fn grpc_web_frame(payload: &[u8]) -> Vec<u8> {
    let mut frame = Vec::with_capacity(5 + payload.len());
    frame.push(0x00); // no compression
    frame.extend_from_slice(&(payload.len() as u32).to_be_bytes());
    frame.extend_from_slice(payload);
    frame
}

// ─── Protobuf response decoder ───────────────────────────────────────────────
// CompletionChunk (oneof):
//   field 1 → ContentChunk { field 1: string text }
//   field 2 → ToolCallChunk (skipped)
//   field 3 → DoneChunk    { field 1: UsageStats{ field1: prompt, field2: completion } }
//   field 4 → ErrorChunk   { field 1: string message }

/// Hasil `decodeCompletionChunk` asal (`{kind, ...}`).
#[derive(Debug, Clone, PartialEq)]
pub enum CompletionChunk {
    Content { text: String },
    Done { prompt_tokens: u32, completion_tokens: u32 },
    Error { message: String },
    Unknown,
}

/// `readVarint(buf, offset)` asal: aritmetika i32 JS (`<<` modulo 32,
/// hasil `>>> 0`). Mengembalikan nilai dan memajukan `offset`.
pub fn read_varint(buf: &[u8], offset: &mut usize) -> u32 {
    let mut result: i32 = 0;
    let mut shift: u32 = 0;
    while *offset < buf.len() {
        let b = buf[*offset];
        *offset += 1;
        result |= ((b & 0x7f) as i32).wrapping_shl(shift);
        if (b & 0x80) == 0 {
            break;
        }
        shift = shift.wrapping_add(7);
    }
    result as u32
}

/// Slice `[start, start+len)` asal yang terpotong di ujung buffer
/// (`buf.slice` JS), bersama offset lanjutan `start + len`.
fn js_slice<'a>(buf: &'a [u8], start: usize, len: usize) -> &'a [u8] {
    if start >= buf.len() {
        return &[];
    }
    let end = start.saturating_add(len).min(buf.len());
    &buf[start..end]
}

/// `decodeStringField(buf, targetField)` asal (decode UTF-8 lossy, sama
/// seperti `TextDecoder` JS).
pub fn decode_string_field(buf: &[u8], target_field: u32) -> Option<String> {
    let mut offset = 0usize;
    while offset < buf.len() {
        let tag = read_varint(buf, &mut offset);
        let field_num = tag >> 3;
        let wire_type = tag & 0x07;
        if wire_type == 2 {
            let len = read_varint(buf, &mut offset) as usize;
            let payload = js_slice(buf, offset, len);
            offset = offset.saturating_add(len);
            if field_num == target_field {
                return Some(String::from_utf8_lossy(payload).into_owned());
            }
        } else if wire_type == 0 {
            let _ = read_varint(buf, &mut offset);
        } else if wire_type == 1 {
            offset = offset.saturating_add(8);
        } else if wire_type == 5 {
            offset = offset.saturating_add(4);
        } else {
            break;
        }
    }
    None
}

/// `decodeDoneChunk(buf)` asal -> `[promptTokens, completionTokens]`.
pub fn decode_done_chunk(buf: &[u8]) -> (u32, u32) {
    // DoneChunk: field 1 = UsageStats (nested)
    // UsageStats: field 1 = prompt_tokens (varint), field 2 = completion_tokens (varint)
    let mut offset = 0usize;
    let mut usage_bytes: Option<Vec<u8>> = None;
    while offset < buf.len() {
        let tag = read_varint(buf, &mut offset);
        let field_num = tag >> 3;
        let wire_type = tag & 0x07;
        if wire_type == 2 {
            let len = read_varint(buf, &mut offset) as usize;
            if field_num == 1 {
                usage_bytes = Some(js_slice(buf, offset, len).to_vec());
            }
            offset = offset.saturating_add(len);
        } else if wire_type == 0 {
            let _ = read_varint(buf, &mut offset);
        } else {
            break;
        }
    }
    let Some(usage_bytes) = usage_bytes else { return (0, 0) };
    let mut prompt_tokens: u32 = 0;
    let mut completion_tokens: u32 = 0;
    let mut offset = 0usize;
    while offset < usage_bytes.len() {
        let tag = read_varint(&usage_bytes, &mut offset);
        let field_num = tag >> 3;
        let wire_type = tag & 0x07;
        if wire_type == 0 {
            let v = read_varint(&usage_bytes, &mut offset);
            if field_num == 1 {
                prompt_tokens = v;
            } else if field_num == 2 {
                completion_tokens = v;
            }
        } else if wire_type == 2 {
            let len = read_varint(&usage_bytes, &mut offset) as usize;
            offset = offset.saturating_add(len);
        } else {
            break;
        }
    }
    (prompt_tokens, completion_tokens)
}

/// `decodeCompletionChunk(buf)` asal.
pub fn decode_completion_chunk(buf: &[u8]) -> CompletionChunk {
    let mut offset = 0usize;
    while offset < buf.len() {
        let tag = read_varint(buf, &mut offset);
        let field_num = tag >> 3;
        let wire_type = tag & 0x07;

        if wire_type == 2 {
            let len = read_varint(buf, &mut offset) as usize;
            let payload = js_slice(buf, offset, len);
            offset = offset.saturating_add(len);

            if field_num == 1 {
                if let Some(text) = decode_string_field(payload, 1) {
                    return CompletionChunk::Content { text };
                }
            } else if field_num == 3 {
                let (prompt_tokens, completion_tokens) = decode_done_chunk(payload);
                return CompletionChunk::Done { prompt_tokens, completion_tokens };
            } else if field_num == 4 {
                let msg = decode_string_field(payload, 1);
                return CompletionChunk::Error {
                    message: msg.unwrap_or_else(|| "unknown windsurf error".to_string()),
                };
            }
            // field 2 = ToolCallChunk — not yet handled; skip
        } else if wire_type == 0 {
            let _ = read_varint(buf, &mut offset);
        } else if wire_type == 1 {
            offset = offset.saturating_add(8);
        } else if wire_type == 5 {
            offset = offset.saturating_add(4);
        } else {
            break;
        }
    }
    CompletionChunk::Unknown
}

// ─── OpenAI messages → Windsurf wire ─────────────────────────────────────────

/// `String(n)` JS untuk number JSON (float integral tanpa `.0`).
fn js_number_string(n: &serde_json::Number) -> String {
    if let Some(i) = n.as_i64() {
        return i.to_string();
    }
    if let Some(f) = n.as_f64() {
        if f.is_finite() && f.fract() == 0.0 && (i64::MIN as f64) <= f && f <= (i64::MAX as f64) {
            return (f as i64).to_string();
        }
    }
    n.to_string()
}

/// `String(value)` JS untuk nilai JSON (`[object Object]`, array join ",").
pub fn js_stringify(value: Option<&JsonValue>) -> String {
    match value {
        None => "undefined".to_string(),
        Some(JsonValue::Null) => "null".to_string(),
        Some(JsonValue::Bool(b)) => if *b { "true".into() } else { "false".into() },
        Some(JsonValue::Number(n)) => js_number_string(n),
        Some(JsonValue::String(s)) => s.clone(),
        Some(JsonValue::Array(items)) => items
            .iter()
            .map(|v| match v {
                JsonValue::Null => String::new(),
                other => js_stringify(Some(other)),
            })
            .collect::<Vec<_>>()
            .join(","),
        Some(JsonValue::Object(_)) => "[object Object]".to_string(),
    }
}

/// Truthiness JS (`value || ...`) untuk nilai JSON.
fn js_truthy_value(value: &JsonValue) -> bool {
    match value {
        JsonValue::Null => false,
        JsonValue::Bool(b) => *b,
        JsonValue::Number(n) => n.as_f64().map(|f| f != 0.0 && !f.is_nan()).unwrap_or(false),
        JsonValue::String(s) => !s.is_empty(),
        _ => true,
    }
}

/// `String(m.role || "user")` asal.
fn role_string(m: &JsonValue) -> String {
    match m.get("role") {
        Some(v) if js_truthy_value(v) => js_stringify(Some(v)),
        _ => "user".to_string(),
    }
}

/// `String(part.text || "")` asal.
fn part_text(part: &JsonValue) -> String {
    match part.get("text") {
        Some(v) if js_truthy_value(v) => js_stringify(Some(v)),
        _ => String::new(),
    }
}

/// `m.tool_call_id` untuk field 3 `buildChatMessage` (hanya bila truthy JS).
fn tool_call_id_value(m: &JsonValue) -> Option<String> {
    match m.get("tool_call_id") {
        Some(v) if js_truthy_value(v) => Some(js_stringify(Some(v))),
        _ => None,
    }
}

/// `openAIMessagesToWs(messages)` asal.
pub fn open_ai_messages_to_ws(messages: &[JsonValue]) -> Vec<WsMessage> {
    let mut out = Vec::with_capacity(messages.len());
    for m in messages {
        let role = role_string(m);
        let mut content = String::new();
        if let Some(s) = m.get("content").and_then(JsonValue::as_str) {
            content = s.to_string();
        } else if let Some(parts) = m.get("content").and_then(JsonValue::as_array) {
            for part in parts {
                if part.is_object() && part.get("type").and_then(JsonValue::as_str) == Some("text") {
                    content.push_str(&part_text(part));
                }
            }
        }
        out.push(WsMessage {
            role,
            content,
            tool_call_id: tool_call_id_value(m),
        });
    }
    out
}

// ─── Header ──────────────────────────────────────────────────────────────────

/// Pasangan header `buildHeaders(credentials)` asal (urut sisip sama):
/// token = `accessToken || apiKey || ""`; `Authorization` hanya bila token.
pub fn build_header_pairs(token: &str) -> Vec<(String, String)> {
    let mut pairs = vec![
        ("Content-Type".to_string(), "application/grpc-web+proto".to_string()),
        ("Accept".to_string(), "application/grpc-web+proto".to_string()),
    ];
    // Codeium apiKey also goes in Metadata.api_key (protobuf field) — see request body.
    if !token.is_empty() {
        pairs.push(("Authorization".to_string(), format!("Bearer {token}")));
    }
    pairs.push(("User-Agent".to_string(), format!("windsurf/{WS_IDE_VERSION}")));
    pairs.push(("X-Grpc-Web".to_string(), "1".to_string()));
    pairs
}

/// Token kredensial asal: `credentials.accessToken || credentials.apiKey || ""`
/// (string non-kosong; pemanggil tidak pernah melog nilai ini).
pub fn credential_token(credentials: &JsonValue) -> &str {
    credential_str_pure(credentials, "accessToken")
        .or_else(|| credential_str_pure(credentials, "apiKey"))
        .unwrap_or("")
}

/// `credential_str` base versi murni-scratch (salinan semantik yang sama).
fn credential_str_pure<'a>(credentials: &'a JsonValue, key: &str) -> Option<&'a str> {
    credentials
        .get(key)
        .and_then(JsonValue::as_str)
        .filter(|s| !s.is_empty())
}

// ─── SSE frames (transformToSSE) ─────────────────────────────────────────────

/// `data: {json}\n\n` asal (`emit` di stream JS).
pub fn sse_frame(obj: &JsonValue) -> String {
    format!("data: {}\n\n", serde_json::to_string(obj).unwrap_or_default())
}

/// Frame role pertama stream asal.
pub fn role_frame(response_id: &str, created: u64, model: &str) -> String {
    sse_frame(&json!({
        "id": response_id,
        "object": "chat.completion.chunk",
        "created": created,
        "model": model,
        "choices": [{ "index": 0, "delta": { "role": "assistant", "content": "" }, "finish_reason": null }],
    }))
}

/// Frame delta konten stream asal.
pub fn content_frame(response_id: &str, created: u64, model: &str, text: &str) -> String {
    sse_frame(&json!({
        "id": response_id,
        "object": "chat.completion.chunk",
        "created": created,
        "model": model,
        "choices": [{ "index": 0, "delta": { "content": text }, "finish_reason": null }],
    }))
}

/// Frame akhir stream asal: chunk `stop` (+ `usage` bila ada token),
/// tanpa `[DONE]` (pemanggil menambahkannya persis asal).
pub fn finish_frame(response_id: &str, created: u64, model: &str, prompt_tokens: u32, completion_tokens: u32) -> String {
    let mut obj = json!({
        "id": response_id,
        "object": "chat.completion.chunk",
        "created": created,
        "model": model,
        "choices": [{ "index": 0, "delta": {}, "finish_reason": "stop" }],
    });
    if prompt_tokens > 0 || completion_tokens > 0 {
        if let Some(map) = obj.as_object_mut() {
            map.insert(
                "usage".to_string(),
                json!({
                    "prompt_tokens": prompt_tokens,
                    "completion_tokens": completion_tokens,
                    "total_tokens": prompt_tokens + completion_tokens,
                }),
            );
        }
    }
    sse_frame(&obj)
}

/// Frame error upstream asal (`hadError`): type `windsurf_error` + code
/// `upstream_error`.
pub fn error_frame(message: &str) -> String {
    sse_frame(&json!({
        "error": { "message": message, "type": "windsurf_error", "code": "upstream_error" },
    }))
}

/// Frame error stream asal (catch): `` `Windsurf stream error: ${msg}` ``,
/// type `windsurf_error` tanpa code.
pub fn stream_error_frame(message: &str) -> String {
    sse_frame(&json!({
        "error": { "message": format!("Windsurf stream error: {message}"), "type": "windsurf_error" },
    }))
}

/// `data: [DONE]\n\n` asal.
pub const SSE_DONE: &str = "data: [DONE]\n\n";

// ─── gRPC-web trailer ────────────────────────────────────────────────────────

/// `decodeURIComponent` JS versi lossy: `%XX` -> byte, selain itu literal
/// (`+` tetap `+`, sama seperti decodeURIComponent). ponytail: `%` rusak
/// dibiarkan literal; JS asli melempar URIError ke catch stream.
pub fn decode_uri_component(s: &str) -> String {
    let bytes = s.as_bytes();
    let mut out: Vec<u8> = Vec::with_capacity(bytes.len());
    let mut i = 0usize;
    while i < bytes.len() {
        if bytes[i] == b'%'
            && i + 2 < bytes.len()
            && is_hex(bytes[i + 1])
            && is_hex(bytes[i + 2])
        {
            out.push(hex_val(bytes[i + 1]) * 16 + hex_val(bytes[i + 2]));
            i += 3;
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn is_hex(b: u8) -> bool {
    b.is_ascii_hexdigit()
}

fn hex_val(b: u8) -> u8 {
    match b {
        b'0'..=b'9' => b - b'0',
        b'a'..=b'f' => b - b'a' + 10,
        b'A'..=b'F' => b - b'A' + 10,
        _ => 0,
    }
}

/// Nilai setelah `tag` pada teks trailer: regex JS `tag:\s*(...)` —
/// `\s` dilewati, sisanya apa adanya (untuk status: digit).
fn trailer_after<'a>(text: &'a str, tag: &str) -> Option<&'a str> {
    let lower = text.to_lowercase();
    let idx = lower.find(tag)?;
    // tag ASCII -> idx yang sama pada teks asal
    let rest = &text[idx + tag.len()..];
    let trimmed = rest.trim_start_matches(|c: char| matches!(c, ' ' | '\t' | '\n' | '\r' | '\u{b}' | '\u{c}'));
    Some(trimmed)
}

/// Pesan error dari trailer frame (flag 0x80) asal: parse `grpc-status`,
/// non-`"0"` -> `grpc-message` ter-decode atau `gRPC status {n}`.
/// `None` bila status 0 / tidak ada (asal tidak menyetel `hadError`).
pub fn trailer_error(payload: &[u8]) -> Option<String> {
    let trailer = String::from_utf8_lossy(payload);
    let rest = trailer_after(&trailer, "grpc-status:")?;
    let digits: String = rest.chars().take_while(|c| c.is_ascii_digit()).collect();
    if digits.is_empty() || digits == "0" {
        return None;
    }
    match trailer_after(&trailer, "grpc-message:") {
        Some(raw) => {
            // regex `.+` berhenti di `\n`; JS lalu `.trim()`
            let line = raw.split('\n').next().unwrap_or("");
            let line = line.trim();
            if line.is_empty() {
                Some(format!("gRPC status {digits}"))
            } else {
                Some(decode_uri_component(line))
            }
        }
        None => Some(format!("gRPC status {digits}")),
    }
}

// ─── Frame drain + state chunk ───────────────────────────────────────────────

/// `drainFrames` asal: proses semua frame lengkap di `pending`
/// (flag byte + panjang BE u32 i32-lookahead); frame tidak lengkap
/// (termasuk len < 0) ditahan untuk chunk berikut.
pub fn drain_frames<F: FnMut(u8, &[u8])>(pending: &mut Vec<u8>, mut handler: F) {
    let mut offset = 0usize;
    while offset + 5 <= pending.len() {
        let flag = pending[offset];
        let len: i32 = ((pending[offset + 1] as i32) << 24)
            | ((pending[offset + 2] as i32) << 16)
            | ((pending[offset + 3] as i32) << 8)
            | (pending[offset + 4] as i32);
        if len < 0 || offset + 5 + len as usize > pending.len() {
            break;
        }
        let len = len as usize;
        let payload = &pending[offset + 5..offset + 5 + len];
        handler(flag, payload);
        offset += 5 + len;
    }
    if offset > 0 {
        pending.drain(..offset);
    }
}

/// State per-stream asal (`roleEmitted`, `totalText`, token, `hadError`).
#[derive(Debug)]
pub struct ChunkState {
    pub response_id: String,
    pub created: u64,
    pub model: String,
    pub role_emitted: bool,
    pub total_text: String,
    pub prompt_tokens: u32,
    pub completion_tokens: u32,
    pub had_error: Option<String>,
}

impl ChunkState {
    pub fn new(response_id: String, created: u64, model: String) -> Self {
        ChunkState {
            response_id,
            created,
            model,
            role_emitted: false,
            total_text: String::new(),
            prompt_tokens: 0,
            completion_tokens: 0,
            had_error: None,
        }
    }

    /// `handleFrame(flag, payload)` asal: trailer 0x80 -> `had_error`,
    /// flag selain 0x00 diabaikan, chunk data -> frame role/content,
    /// done -> token, error -> `had_error`. Frame SSE ditulis ke `out`.
    pub fn handle_frame(&mut self, flag: u8, payload: &[u8], out: &mut String) {
        if flag == 0x80 {
            // Trailer frame — contains grpc-status, grpc-message
            if let Some(message) = trailer_error(payload) {
                self.had_error = Some(message);
            }
            return;
        }
        if flag != 0x00 {
            return; // skip unknown flags
        }

        match decode_completion_chunk(payload) {
            CompletionChunk::Content { text } if !text.is_empty() => {
                self.total_text.push_str(&text);
                if !self.role_emitted {
                    out.push_str(&role_frame(&self.response_id, self.created, &self.model));
                    self.role_emitted = true;
                }
                out.push_str(&content_frame(&self.response_id, self.created, &self.model, &text));
            }
            CompletionChunk::Done { prompt_tokens, completion_tokens } => {
                self.prompt_tokens = prompt_tokens;
                self.completion_tokens = completion_tokens;
            }
            CompletionChunk::Error { message } => {
                self.had_error = Some(message);
            }
            _ => {}
        }
    }

    /// Finalisasi stream asal setelah reader selesai (`drainFrames` terakhir
    /// sudah dipanggil pemanggil): frame error bila `had_error`, fallback
    /// unary satu chunk, lalu frame stop + `[DONE]`.
    pub fn finish_frames(&self) -> String {
        let mut out = String::new();
        if let Some(message) = &self.had_error {
            out.push_str(&error_frame(message));
            out.push_str(SSE_DONE);
            return out;
        }

        // Unary fallback: nothing streamed but text decoded → emit as one chunk.
        if !self.role_emitted && !self.total_text.is_empty() {
            out.push_str(&role_frame(&self.response_id, self.created, &self.model));
            out.push_str(&content_frame(&self.response_id, self.created, &self.model, &self.total_text));
        }

        out.push_str(&finish_frame(
            &self.response_id,
            self.created,
            &self.model,
            self.prompt_tokens,
            self.completion_tokens,
        ));
        out.push_str(SSE_DONE);
        out
    }
}

// SCRATCH-END

/// Token abort klien sudah ter-cancel? `None` (pemanggil internal/test
/// tanpa token) = tidak pernah abort — perilaku lama persis.
fn abort_cancelled(abort: &Option<tokio_util::sync::CancellationToken>) -> bool {
    abort.as_ref().map_or(false, |token| token.is_cancelled())
}

/// `WindsurfExecutor` (windsurf.js) — `BaseExecutor("windsurf",
/// PROVIDERS.windsurf || { id: "windsurf", baseUrl: WS_CHAT_URL })`.
#[derive(Clone)]
pub struct WindsurfExecutor {
    pub provider: String,
    pub base: BaseExecutor,
}

impl WindsurfExecutor {
    /// `constructor()`.
    pub fn new() -> Self {
        let config = crate::registry::by_id("windsurf")
            .and_then(|d| d.transport())
            .map(registry_value_to_json)
            .unwrap_or_else(|| json!({ "id": "windsurf", "baseUrl": WS_CHAT_URL }));
        WindsurfExecutor {
            provider: "windsurf".to_string(),
            base: BaseExecutor::new("windsurf", Some(config)),
        }
    }

    pub fn get_provider(&self) -> &str {
        &self.provider
    }

    /// `buildUrl()` asal: selalu [`WS_CHAT_URL`] (config tidak dipakai).
    pub fn build_url(&self) -> String {
        WS_CHAT_URL.to_string()
    }

    /// `buildHeaders(credentials, stream = true)` asal — port 1:1;
    /// `stream` tidak dipakai asal.
    pub fn build_headers(&self, credentials: &JsonValue, _stream: bool) -> Headers {
        let token = credential_token(credentials);
        let mut headers = Headers::new();
        for (key, value) in build_header_pairs(token) {
            headers.set(&key, &value);
        }
        headers
    }

    /// `transformRequest()` asal: `null` (body dibangun manual di execute).
    pub fn transform_request(&self) -> JsonValue {
        JsonValue::Null
    }

    /// `execute({model, body, stream, credentials, signal, log,
    /// upstreamExtraHeaders, proxyOptions})` asal — port 1:1 ke kontrak
    /// `ChatExecutor`: response upstream non-2xx (selain persis 200)
    /// diteruskan apa adanya; sukses diubah menjadi SSE oleh
    /// [`WindsurfExecutor::transform_to_sse`] persis `transformToSSE` asal
    /// (untuk streaming maupun non-streaming). `signal` JS dipetakan dari
    /// `abort` (clone `Option<CancellationToken>` dari `req.abort` di
    /// pemanggil trait): dicek di kepala fungsi ini, di-race di
    /// `fetch_binary`, dan di-thread ke stream SSE; ter-cancel =
    /// `Err("Request aborted")` konstan values-free, `None` = tanpa
    /// polling, perilaku lama persis.
    pub async fn execute_common(
        &self,
        model: &str,
        body: &JsonValue,
        _stream: bool,
        credentials: &JsonValue,
        abort: Option<tokio_util::sync::CancellationToken>,
    ) -> Result<reqwest::Response, String> {
        if abort_cancelled(&abort) {
            return Err("Request aborted".to_string());
        }
        let api_key = credential_token(credentials);
        let ws_model = resolve_ws_model_id(model);

        let raw_messages: Vec<JsonValue> = body
            .get("messages")
            .and_then(JsonValue::as_array)
            .cloned()
            .unwrap_or_default();
        let mut ws_messages = open_ai_messages_to_ws(&raw_messages);
        if ws_messages.is_empty() {
            ws_messages.push(WsMessage {
                role: "user".to_string(),
                content: String::new(),
                tool_call_id: None,
            });
        }

        let proto_payload = build_get_chat_message_request(api_key, ws_model, &ws_messages);
        let framed_payload = grpc_web_frame(&proto_payload);

        let url = self.build_url();
        let headers = self.build_headers(credentials, true);
        // upstreamExtraHeaders tidak ada di kontrak ExecutorRequest.

        tracing::debug!(target: "WS", "Windsurf → {ws_model} ({} messages)", ws_messages.len());

        let upstream = self.fetch_binary(&url, &headers, framed_payload, &abort).await?;

        if !upstream.status().is_success() && upstream.status().as_u16() != 200 {
            return Ok(upstream);
        }

        Ok(self.transform_to_sse(upstream, model, abort))
    }

    /// POST body biner lewat client `proxyFetch` (lihat catatan modul:
    /// `proxy_aware_fetch` hanya menerima body `String`). `send`
    /// di-race terhadap token abort (pola `sleep_or_abort` base.rs,
    /// privat di sana — inline `select` identik); `abort: None` =
    /// `send` polos, perilaku lama persis.
    async fn fetch_binary(
        &self,
        url: &str,
        headers: &Headers,
        body: Vec<u8>,
        abort: &Option<tokio_util::sync::CancellationToken>,
    ) -> Result<reqwest::Response, String> {
        let proxy_url = crate::open_sse_utils_proxy_fetch::resolve_proxy_url(url, None);
        let client = crate::open_sse_utils_proxy_fetch::get_or_create_client(
            proxy_url.as_deref(),
            false,
            false,
        )?;
        let request = client.post(url).headers(headers.to_header_map()?).body(body);
        let result = match abort {
            Some(token) => tokio::select! {
                biased;
                _ = token.cancelled() => return Err("Request aborted".to_string()),
                result = request.send() => result,
            },
            None => request.send().await,
        };
        result.map_err(|e| format!("upstream request failed: {e}"))
    }

    /// `transformToSSE(upstream, model)` asal: gRPC-web biner -> stream SSE
    /// OpenAI-compatible (role, delta konten, usage dari DoneChunk, frame
    /// error untuk ErrorChunk/trailer, `[DONE]` selalu terakhir).
    /// `abort` disimpan di state stream: dicek di kepala loop unfold dan
    /// di-race terhadap `upstream.next()`; ter-cancel = item stream
    /// `Err("Request aborted")` konstan lalu berhenti, `None` = tanpa
    /// polling, perilaku lama persis.
    pub fn transform_to_sse(
        &self,
        upstream: reqwest::Response,
        model: &str,
        abort: Option<tokio_util::sync::CancellationToken>,
    ) -> reqwest::Response {
        let now_ms = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_millis())
            .unwrap_or(0);
        let response_id = format!("chatcmpl-ws-{now_ms}");
        let created = (now_ms / 1000) as u64;

        let state = WsStreamState {
            upstream: Box::pin(upstream.bytes_stream()),
            pending: Vec::new(),
            chunks: ChunkState::new(response_id, created, model.to_string()),
            finished: false,
            abort,
        };
        let stream = futures_util::StreamExt::fuse(futures_util::stream::unfold(state, |mut st: WsStreamState| async move {
            if st.finished {
                return None;
            }
            let mut out = String::new();
            loop {
                if abort_cancelled(&st.abort) {
                    st.finished = true;
                    return Some((Err("Request aborted".to_string()), st));
                }
                let abort_token = st.abort.clone();
                let next_item = match abort_token {
                    Some(token) => tokio::select! {
                        biased;
                        _ = token.cancelled() => {
                            st.finished = true;
                            return Some((Err("Request aborted".to_string()), st));
                        }
                        item = st.upstream.next() => item,
                    },
                    None => st.upstream.next().await,
                };
                match next_item {
                    Some(Ok(bytes)) => {
                        st.pending.extend_from_slice(&bytes);
                        let WsStreamState { pending, chunks, .. } = &mut st;
                        drain_frames(pending, |flag, payload| {
                            chunks.handle_frame(flag, payload, &mut out);
                        });
                        if !out.is_empty() {
                            return Some((Ok::<_, String>(axum::body::Bytes::from(out.into_bytes())), st));
                        }
                        // Belum ada frame baru: baca chunk berikut.
                    }
                    Some(Err(e)) => {
                        // catch asal: frame stream error + [DONE].
                        st.finished = true;
                        out.push_str(&stream_error_frame(&e.to_string()));
                        out.push_str(SSE_DONE);
                        return Some((Ok(axum::body::Bytes::from(out.into_bytes())), st));
                    }
                    None => {
                        // Reader selesai: drainFrames terakhir asal, lalu finalisasi.
                        st.finished = true;
                        let WsStreamState { pending, chunks, .. } = &mut st;
                        drain_frames(pending, |flag, payload| {
                            chunks.handle_frame(flag, payload, &mut out);
                        });
                        out.push_str(&chunks.finish_frames());
                        return Some((Ok(axum::body::Bytes::from(out.into_bytes())), st));
                    }
                }
            }
        }));

        let builder = axum::http::Response::builder()
            .status(200)
            .header("Content-Type", "text/event-stream")
            .header("Cache-Control", "no-cache")
            .header("Connection", "keep-alive");
        let http_response = builder
            .body(reqwest::Body::wrap_stream(stream))
            .expect("valid response builder");
        reqwest::Response::from(http_response)
    }

    /// `refreshCredentials` asal: placeholder — selalu `None` (apiKey
    /// long-lived; refresh di luar executor ini).
    pub async fn refresh_credentials(&self, _credentials: &JsonValue) -> Option<JsonValue> {
        None
    }
}

impl Default for WindsurfExecutor {
    fn default() -> Self {
        WindsurfExecutor::new()
    }
}

/// Stream body upstream gRPC-web.
type WsUpstream =
    Pin<Box<dyn futures_util::Stream<Item = Result<axum::body::Bytes, reqwest::Error>> + Send>>;

/// State `futures_util::stream::unfold` jalur `transform_to_sse`.
struct WsStreamState {
    upstream: WsUpstream,
    pending: Vec<u8>,
    chunks: ChunkState,
    finished: bool,
    /// Token abort klien (`req.abort` clone); `None` = tanpa polling.
    abort: Option<tokio_util::sync::CancellationToken>,
}

impl crate::open_sse_handlers::chat_core::ChatExecutor for WindsurfExecutor {
    async fn execute_streaming(
        &self,
        req: crate::open_sse_handlers::chat_core::ExecutorRequest,
    ) -> Result<reqwest::Response, String> {
        self.execute_common(&req.model, &req.body, true, &req.credentials, Some(req.abort.clone()))
            .await
    }

    async fn execute_json(
        &self,
        req: crate::open_sse_handlers::chat_core::ExecutorRequest,
    ) -> Result<reqwest::Response, String> {
        self.execute_common(&req.model, &req.body, false, &req.credentials, Some(req.abort.clone()))
            .await
    }
}

pub fn module_name() -> &'static str {
    "open-sse/executors/windsurf.js"
}
