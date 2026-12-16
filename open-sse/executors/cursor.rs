//! Port dari 9router `open-sse/executors/cursor.js` (1621 baris).
//!
//! `CursorExecutor extends BaseExecutor("cursor")`: dua jalur upstream —
//! AgentService (`agent.api5.cursor.sh/agent.v1.AgentService/Run`, HTTP/2-only,
//! protobuf) untuk request text-only, dan jalur legacy ChatService
//! (`api2.cursor.sh/aiserver.v1.ChatService/StreamUnifiedChatWithTools`,
//! protobuf framed) untuk sisanya (image parts). Urutan logika, JSON key,
//! status code, dan error string dipertahankan 1:1 dari JS asal.
//!
//! JS name mapping: `isAgentCapableRequest -> is_agent_capable_request`,
//! `buildAgentRunFrame -> build_agent_run_frame`,
//! `encodeKvClientMessage -> encode_kv_client_message`,
//! `tailOnlyCursorMessages -> tail_only_cursor_messages`,
//! `transformProtobufToSSE/JSON -> transform_protobuf_to_sse/json`,
//! `refreshCredentials -> refresh_credentials`.
//!
//! ponytail (perbedaan yang dipaksa bahasa, upgrade path):
//! - HTTP/2 via crate `h2` + tokio-rustls (`open_sse_utils_http2_client`):
//!   unary `makeHttp2Request` dan duplex `openAgentHttp2Stream` nyata.
//!   Proxy strict pada jalur agent tetap fail-closed persis asal (duplex
//!   tidak bisa naik proxy); proxy strict yang ter-resolve ditunnel di
//!   logika asal dan TIDAK dibuka diam-diam — pesan error asal
//!   dipertahankan bila transport tidak bisa menunnel. Perbedaan sadar:
//!   `signal` JS dipetakan dari `req.abort` dan dipoll terbatas di jalur
//!   agent + legacy (lihat ponytail `execute_agent`); timeout headers
//!   stream memakai `HTTP2_TIMEOUT_MS`.
//! - Jalur agent di-buffer penuh per turn (events dikumpulkan via
//!   [`AgentTurnState::feed`]) lalu di-render SSE/JSON; retry empty-turn
//!   bekerja pada buffer yang sama (error ditahan saat retry tersedia,
//!   persis `runWithRetry` asal). Upgrade path: stream chunk SSE langsung
//!   saat event datang.
//! - `ExecutorRequest` Rust tidak membawa `signal`/`log`/`proxyOptions`
//!   sebagai field JS: `proxyOptions` dibaca dari
//!   `credentials["proxyOptions"]` bila pemanggil menaruhnya di sana
//!   (precedent `bedrock.rs`/`commandcode.rs`), `signal` dipetakan dari
//!   `req.abort` (`Option<CancellationToken>`, pola `antigravity.rs`),
//!   dan `log` menjadi no-op (log agent memakai `tracing` existing
//!   bila perlu).
//! - gzip via `flate2` (rust_backend) di `cursorProtobuf::gzip/gunzip`.
//! - `crate::open_sse_utils_sse` belum terdaftar di `src/main.rs` (hanya
//!   `open_sse_utils_sse_constants` yang ada). File ini memakai
//!   `crate::open_sse_utils_sse::{sse_chunk, chat_chunk_sse}`; koordinator
//!   mendaftarkan `open-sse/utils/sse.rs` sebagai `open_sse_utils_sse` di
//!   main.rs, atau meng-hoist deklarasi lokal `open_sse_utils_sse` dari
//!   `executors/index.rs` ke crate root.
//! - `refresh_credentials` mengadaptasi signature Rust
//!   `cursor_session::refresh_cursor_session(token, dpop_jwk, token_url,
//!   now_ms, send)` (berbeda dari JS object-param): closure `send` memakai
//!   `proxy_aware_fetch` bila `providerSpecificData.connectionProxyUrl`
//!   ada, selain itu `reqwest::Client` POST JSON biasa. JS mengembalikan
//!   `{accessToken, refreshToken, expiresIn}`; Rust mengembalikan
//!   `Option<JsonValue>` dengan key camelCase yang sama.
//!
//! Aman: token/kredensial tidak pernah di-log. Header cursor dibangun dari
//! `build_cursor_headers` (checksum) tanpa menulis access token ke log.

#![allow(dead_code)]

use std::collections::{HashMap, HashSet};
use std::time::{SystemTime, UNIX_EPOCH};

use serde_json::{json, Value as JsonValue};

use crate::open_sse_executors::base::{BaseExecutor, Headers};
use crate::open_sse_handlers::chat_core::ChatExecutor;
use crate::open_sse_translator::formats::FORMATS;
use crate::open_sse_translator::schema::{OPENAI_BLOCK, ROLE};
use crate::open_sse_utils_cursor_checksum::build_cursor_headers;
use crate::open_sse_utils_cursor_protobuf::{
    decode_mcp_args, decode_message, encode_field, encode_field_varint, encode_mcp_tools,
    extract_text_from_response, generate_cursor_body, wrap_connect_rpc_frame, DecodedValue,
    FieldValue,
};
use crate::open_sse_utils_cursor_session::{
    cursor_connect_trailer_error, cursor_session_needs_refresh, is_encrypted_cursor_secret,
    refresh_cursor_session, CursorTrailerError,
};
use crate::open_sse_utils_proxy_fetch::{
    proxy_aware_fetch, resolve_connection_proxy_url, ProxyAwareFetchOptions, ProxyOptions,
};
use crate::open_sse_executors::open_sse_utils_sse::{chat_chunk_sse, sse_chunk};
use crate::open_sse_utils_sse_constants::{SSE_DONE, SSE_HEADERS};
use crate::open_sse_utils_usage_tracking::estimate_usage;

// --- konstanta asal ---

const AGENT_RUN_PATH: &str = "/agent.v1.AgentService/Run";
const PROTOBUF_LEN: u64 = 2;
const PROTOBUF_VARINT: u64 = 0;
const HTTP2_TIMEOUT_MS: u64 = 60_000;

mod compress_flag {
    pub const NONE: u8 = 0x00;
    pub const GZIP: u8 = 0x01;
    pub const TRAILER: u8 = 0x02;
    pub const GZIP_TRAILER: u8 = 0x03;
}

/// `EXEC_RESULT_FIELD` asal: ExecServerMessage variant -> result field.
const EXEC_RESULT_FIELD: &[(u64, u64)] = &[
    (2, 2),
    (3, 3),
    (4, 4),
    (5, 5),
    (7, 7),
    (8, 8),
    (9, 9),
    (16, 16),
    (20, 20),
    (23, 23),
];

fn exec_result_field(variant: u64) -> Option<u64> {
    EXEC_RESULT_FIELD.iter().find(|(v, _)| *v == variant).map(|(_, f)| *f)
}

/// `crypto.randomUUID()` — v4 random dari sistem waktu + counter proses.
fn random_uuid() -> String {
    use std::sync::atomic::{AtomicU64, Ordering};
    static COUNTER: AtomicU64 = AtomicU64::new(0);
    let n = COUNTER.fetch_add(1, Ordering::SeqCst);
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos() as u64)
        .unwrap_or(0);
    // xorshift64* untuk menghindari urutan berdekatan.
    let mut state = now ^ n.wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ 0xA076_1D64_78BD_642F;
    let mut b = [0u8; 16];
    for chunk in b.chunks_mut(8) {
        state ^= state >> 12;
        state ^= state << 25;
        state ^= state >> 27;
        let v = state.wrapping_mul(0x2545_F491_4F6C_DD1D);
        chunk.copy_from_slice(&v.to_le_bytes()[..chunk.len()]);
    }
    b[6] = (b[6] & 0x0f) | 0x40;
    b[8] = (b[8] & 0x3f) | 0x80;
    format!(
        "{:02x}{:02x}{:02x}{:02x}-{:02x}{:02x}-{:02x}{:02x}-{:02x}{:02x}-{:02x}{:02x}{:02x}{:02x}{:02x}{:02x}",
        b[0], b[1], b[2], b[3], b[4], b[5], b[6], b[7], b[8], b[9], b[10], b[11], b[12], b[13], b[14], b[15]
    )
}

fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

/// `CURSOR_STREAM_DEBUG === "1"` asal.
fn cursor_stream_debug() -> bool {
    std::env::var("CURSOR_STREAM_DEBUG").as_deref() == Ok("1")
}

macro_rules! debug_log {
    ($($arg:tt)*) => {
        if cursor_stream_debug() {
            eprintln!($($arg)*);
        }
    };
}

/// Baca env numerik JS (`Number(process.env[KEY])`): unset/NaN -> default.
/// JS `Number("")`/`Number("  ")` adalah 0 — dipertahankan. `Infinity`
/// ditolak (Number.isFinite) -> default.
fn env_js_number(key: &str, default: f64, accept: impl Fn(f64) -> bool) -> f64 {
    let raw = match std::env::var(key) {
        Ok(v) => v,
        Err(_) => return default,
    };
    let trimmed = raw.trim();
    let value: f64 = if trimmed.is_empty() {
        0.0
    } else {
        match trimmed.parse::<f64>() {
            Ok(v) => v,
            Err(_) => return default,
        }
    };
    if value.is_finite() && accept(value) {
        value.floor()
    } else {
        default
    }
}

/// `process.env.CURSOR_EMPTY_TURN_MAX_RETRIES` asal (default 1, floor, >=0).
fn cursor_empty_turn_max_retries() -> usize {
    env_js_number("CURSOR_EMPTY_TURN_MAX_RETRIES", 1.0, |v| v >= 0.0) as usize
}

/// `process.env.CURSOR_TAIL_ONLY_THRESHOLD` asal (default 80, floor, >0).
fn cursor_tail_only_threshold() -> usize {
    env_js_number("CURSOR_TAIL_ONLY_THRESHOLD", 80.0, |v| v > 0.0) as usize
}

/// `process.env.CURSOR_EMPTY_TURN_RETRY_DELAY_MS` asal (default 400, floor, >=0).
fn cursor_empty_turn_retry_delay_ms() -> u64 {
    env_js_number("CURSOR_EMPTY_TURN_RETRY_DELAY_MS", 400.0, |v| v >= 0.0) as u64
}

/// Token abort klien sudah ter-cancel? `None` (pemanggil internal/test
/// tanpa token) = tidak pernah abort — perilaku lama persis.
fn abort_cancelled(abort: &Option<tokio_util::sync::CancellationToken>) -> bool {
    abort.as_ref().map_or(false, |token| token.is_cancelled())
}

fn concat_buffers(parts: &[Vec<u8>]) -> Vec<u8> {
    let mut out = Vec::with_capacity(parts.iter().map(|p| p.len()).sum());
    for part in parts {
        out.extend_from_slice(part);
    }
    out
}

fn agent_string(field: u64, value: &str) -> Vec<u8> {
    encode_field(field, PROTOBUF_LEN, &FieldValue::from(value))
}

fn agent_message(field: u64, value: &[u8]) -> Vec<u8> {
    encode_field(field, PROTOBUF_LEN, &FieldValue::Bytes(value.to_vec()))
}

fn agent_bool(field: u64, value: bool) -> Vec<u8> {
    encode_field_varint(field, PROTOBUF_VARINT, if value { 1 } else { 0 })
}

/// `textFromContent(content)` asal.
fn text_from_content(content: Option<&JsonValue>) -> String {
    match content {
        Some(JsonValue::String(s)) => s.clone(),
        Some(JsonValue::Array(parts)) => parts
            .iter()
            .filter(|part| {
                part.get("type").and_then(JsonValue::as_str) == Some(OPENAI_BLOCK::TEXT)
                    && part.get("text").and_then(JsonValue::as_str).is_some()
            })
            .filter_map(|part| part.get("text").and_then(JsonValue::as_str).map(str::to_string))
            .collect::<Vec<_>>()
            .join("\n"),
        _ => String::new(),
    }
}

/// `isTextPart(part)` asal.
fn is_text_part(part: Option<&JsonValue>) -> bool {
    match part {
        None => true,
        Some(JsonValue::String(_)) => true,
        Some(v) => v.get("type").and_then(JsonValue::as_str).map(|t| t == OPENAI_BLOCK::TEXT).unwrap_or(false),
    }
}

/// `isAgentCapableRequest(body)` asal (export).
pub fn is_agent_capable_request(body: &JsonValue) -> bool {
    let Some(messages) = body.get("messages").and_then(JsonValue::as_array) else {
        return false;
    };
    if messages.is_empty() {
        return false;
    }
    messages.iter().all(|message| {
        let content = message.get("content");
        match content {
            Some(JsonValue::Array(parts)) => parts.iter().all(|p| is_text_part(Some(p))),
            Some(JsonValue::String(_)) => true,
            // JS: message.content == null (null/undefined) -> true, selain itu false.
            _ => content.map(|c| c.is_null()).unwrap_or(true),
        }
    })
}

/// `encodeHistoryMessage(message)` asal.
fn encode_history_message(message: &JsonValue) -> Option<Vec<u8>> {
    let content = text_from_content(message.get("content"));
    let mut extras: Vec<String> = Vec::new();
    let role = message.get("role").and_then(JsonValue::as_str).unwrap_or("");
    if role == ROLE::ASSISTANT {
        if let Some(tool_calls) = message.get("tool_calls").and_then(JsonValue::as_array) {
            if !tool_calls.is_empty() {
                for tc in tool_calls {
                    let id = tc.get("id").and_then(JsonValue::as_str).unwrap_or("");
                    let name = tc
                        .get("function")
                        .and_then(|f| f.get("name"))
                        .and_then(JsonValue::as_str)
                        .unwrap_or("tool");
                    let args = tc
                        .get("function")
                        .and_then(|f| f.get("arguments"))
                        .and_then(JsonValue::as_str)
                        .unwrap_or("{}");
                    extras.push(format!("[tool_call id={id} name={name} args={args}]"));
                }
            }
        }
    }
    if role == ROLE::TOOL {
        let id = message.get("tool_call_id").and_then(JsonValue::as_str).unwrap_or("");
        extras.push(format!("[tool_result id={id}]"));
    }
    let mut body_parts: Vec<String> = Vec::new();
    if !content.is_empty() {
        body_parts.push(content);
    }
    body_parts.extend(extras);
    let text_body = body_parts.join("\n");
    if text_body.is_empty() {
        return None;
    }
    let text = agent_string(1, &text_body);
    if role == ROLE::ASSISTANT {
        Some(agent_message(2, &agent_message(1, &agent_message(1, &text))))
    } else {
        Some(agent_message(1, &agent_message(1, &agent_message(1, &text))))
    }
}

/// `buildAgentRunFrame(messages, model, tools, reasoningEffort)` asal (export).
pub fn build_agent_run_frame(
    messages: &[JsonValue],
    model: &str,
    tools: &[JsonValue],
    reasoning_effort: Option<&str>,
) -> Result<Vec<u8>, String> {
    // custom_system_prompt (RunRequest field 8) makes AgentService return an
    // empty turn. Fold system text into the current user message instead.
    let system: Vec<String> = messages
        .iter()
        .filter(|m| m.get("role").and_then(JsonValue::as_str) == Some(ROLE::SYSTEM))
        .map(|m| text_from_content(m.get("content")))
        .filter(|s| !s.is_empty())
        .collect();
    let system = system.join("\n\n");
    let chat_messages: Vec<&JsonValue> = messages
        .iter()
        .filter(|m| m.get("role").and_then(JsonValue::as_str) != Some(ROLE::SYSTEM))
        .collect();
    let current_index = chat_messages
        .iter()
        .rposition(|m| m.get("role").and_then(JsonValue::as_str) == Some(ROLE::USER));
    let current: Option<&JsonValue> = match current_index {
        Some(i) => chat_messages.get(i).copied(),
        None => chat_messages.last().copied(),
    };
    let history_end = current_index.unwrap_or_else(|| chat_messages.len().saturating_sub(1));
    let history: Vec<Vec<u8>> = chat_messages[..history_end.min(chat_messages.len())]
        .iter()
        .filter_map(|m| encode_history_message(m))
        .collect();
    let raw_user = current
        .map(|m| text_from_content(m.get("content")))
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "Continue.".to_string());
    let user_text = if system.is_empty() {
        raw_user
    } else {
        format!("{system}\n\n{raw_user}")
    };

    // agent.v1.UserMessageAction.user_message and its optional history.
    // selected_context (3) + mode=1 (4) match cursor-agent's wire format; without
    // them the server may accept the RPC and stream an empty turn.
    let user_message = concat_buffers(&[
        agent_string(1, &user_text),
        agent_string(2, &random_uuid()),
        agent_message(3, &[]),
        encode_field_varint(4, PROTOBUF_VARINT, 1),
    ]);
    let conversation_history = if history.is_empty() {
        None
    } else {
        Some(concat_buffers(
            &history.iter().map(|entry| agent_message(1, entry)).collect::<Vec<_>>(),
        ))
    };
    let mut user_action_parts: Vec<Vec<u8>> = vec![agent_message(1, &user_message)];
    if let Some(ch) = &conversation_history {
        user_action_parts.push(agent_message(7, ch));
    }
    let user_action = concat_buffers(&user_action_parts);
    let conversation_action = agent_message(1, &user_action);
    let effort = reasoning_effort.unwrap_or("").to_lowercase();
    let effort_value = if effort == "ultra" {
        "max"
    } else if effort == "minimal" {
        "low"
    } else {
        effort.as_str()
    };
    let parameter = if !effort_value.is_empty() && effort_value != "none" {
        Some(agent_message(
            3,
            &concat_buffers(&[
                agent_string(1, if model.to_lowercase().contains("gpt-") { "reasoning" } else { "effort" }),
                agent_string(2, effort_value),
            ]),
        ))
    } else {
        None
    };
    let mut requested_parts: Vec<Vec<u8>> = vec![agent_string(1, model), agent_bool(7, true)];
    if let Some(p) = &parameter {
        requested_parts.push(p.clone());
    }
    let requested_model = concat_buffers(&requested_parts);
    // ModelDetails (field 3): thinking variants (Composer, Grok, *-thinking)
    // return an empty turn when only RequestedModel (field 9) is set.
    let model_details = concat_buffers(&[
        agent_string(1, model),
        agent_string(3, model),
        agent_string(4, model),
    ]);
    let mcp_tools = encode_mcp_tools(tools);
    let mut run_request_parts: Vec<Vec<u8>> = vec![
        // An empty ConversationStateStructure starts a fresh local agent session.
        agent_message(1, &[]),
        agent_message(2, &conversation_action),
        agent_message(3, &model_details),
    ];
    if !mcp_tools.is_empty() {
        run_request_parts.push(agent_message(4, &mcp_tools));
    }
    run_request_parts.push(agent_message(9, &requested_model));
    let run_request = concat_buffers(&run_request_parts);

    // agent.v1.AgentClientMessage.run_request.
    wrap_connect_rpc_frame(&agent_message(1, &run_request), false)
        .map_err(|e| format!("buildAgentRunFrame: {e}"))
}

/// `extractAgentString(message, field)` asal.
fn extract_agent_string(message: &HashMap<u64, Vec<(u64, DecodedValue)>>, field: u64) -> String {
    match message.get(&field).and_then(|v| v.first()) {
        Some((_, DecodedValue::Bytes(bytes))) => String::from_utf8_lossy(bytes).to_string(),
        _ => String::new(),
    }
}

fn field_bytes<'a>(
    message: &'a HashMap<u64, Vec<(u64, DecodedValue)>>,
    field: u64,
) -> Option<&'a [u8]> {
    message.get(&field).and_then(|v| v.first()).and_then(|(_, value)| match value {
        DecodedValue::Bytes(bytes) => Some(bytes.as_slice()),
        _ => None,
    })
}

fn field_varint(message: &HashMap<u64, Vec<(u64, DecodedValue)>>, field: u64) -> Option<u64> {
    message.get(&field).and_then(|v| v.first()).and_then(|(_, value)| match value {
        DecodedValue::Varint(v) => Some(*v),
        _ => None,
    })
}

/// `decodeAgentFrames(buffer, onFrame, onTrailer)` asal: pecah buffer connect
/// RPC; frame gzip di-gunzip (gagal -> payload mentah, pola catch asal),
/// frame trailer diteruskan ke `on_trailer`.
fn decode_agent_frames<F, G>(mut pending: Vec<u8>, mut on_frame: F, mut on_trailer: G) -> Vec<u8>
where
    F: FnMut(&[u8]),
    G: FnMut(CursorTrailerError),
{
    while pending.len() >= 5 {
        let flags = pending[0];
        let length = u32::from_be_bytes([pending[1], pending[2], pending[3], pending[4]]) as usize;
        if pending.len() < 5 + length {
            break;
        }
        let mut payload = pending[5..5 + length].to_vec();
        pending.drain(..5 + length);
        if flags & compress_flag::GZIP != 0 {
            if let Some(decompressed) = crate::open_sse_utils_cursor_protobuf::gunzip(&payload) {
                payload = decompressed;
            }
        }
        if flags & compress_flag::TRAILER != 0 {
            if let Some(trailer) = cursor_connect_trailer_error(Some(&payload)) {
                on_trailer(trailer);
            }
            continue;
        }
        on_frame(&payload);
    }
    pending
}

/// `execIds(execRequest)` asal.
fn exec_ids(exec_request: &HashMap<u64, Vec<(u64, DecodedValue)>>) -> (u64, String) {
    let id = field_varint(exec_request, 1).unwrap_or(0);
    let exec_id = extract_agent_string(exec_request, 15);
    (id, exec_id)
}

/// `wrapExecClientMessage(execMsgId, execId, resultField, resultPayload)` asal.
fn wrap_exec_client_message(
    exec_msg_id: u64,
    exec_id: &str,
    result_field: u64,
    result_payload: &[u8],
) -> Result<Vec<u8>, String> {
    let mut parts: Vec<Vec<u8>> = Vec::new();
    if exec_msg_id != 0 {
        parts.push(encode_field_varint(1, PROTOBUF_VARINT, exec_msg_id));
    }
    parts.push(agent_string(15, exec_id));
    parts.push(encode_field(result_field, PROTOBUF_LEN, &FieldValue::Bytes(result_payload.to_vec())));
    wrap_connect_rpc_frame(&agent_message(2, &concat_buffers(&parts)), false)
}

/// `createRequestContextResponse(execRequest)` asal.
fn create_request_context_response(
    exec_request: &HashMap<u64, Vec<(u64, DecodedValue)>>,
) -> Result<Vec<u8>, String> {
    // Tools already go out on AgentRunRequest.mcp_tools. Echoing them again on
    // this ack makes AgentService stall silently (0 SSE bytes until abort).
    let (id, exec_id) = exec_ids(exec_request);
    let request_context_success = agent_message(1, &[]);
    let request_context_result = agent_message(1, &request_context_success);
    wrap_exec_client_message(id, &exec_id, 10, &request_context_result)
}

/// `rejectExecRequest(execRequest)` asal.
fn reject_exec_request(
    exec_request: &HashMap<u64, Vec<(u64, DecodedValue)>>,
) -> Result<Option<Vec<u8>>, String> {
    let (id, exec_id) = exec_ids(exec_request);
    let variant = exec_request.keys().copied().find(|f| *f != 1 && *f != 15);
    let Some(variant) = variant else { return Ok(None) };
    let Some(result_field) = exec_result_field(variant) else {
        return Ok(None);
    };
    // Diagnostics has no rejected variant — empty success unblocks the stream.
    if variant == 9 {
        return wrap_exec_client_message(id, &exec_id, 9, &[]).map(Some);
    }
    let rejected = agent_message(
        2,
        &agent_string(2, "Tool not available in this environment. Use the MCP tools provided instead."),
    );
    wrap_exec_client_message(id, &exec_id, result_field, &rejected).map(Some)
}

/// `encodeKvClientMessage(kvId, resultField, resultPayload, metadata)` asal (export).
pub fn encode_kv_client_message(
    kv_id: u64,
    result_field: u64,
    result_payload: &[u8],
    metadata: Option<&[u8]>,
) -> Result<Vec<u8>, String> {
    let mut parts: Vec<Vec<u8>> = Vec::new();
    if kv_id != 0 {
        parts.push(encode_field_varint(1, PROTOBUF_VARINT, kv_id));
    }
    parts.push(encode_field(result_field, PROTOBUF_LEN, &FieldValue::Bytes(result_payload.to_vec())));
    if let Some(md) = metadata {
        if !md.is_empty() {
            parts.push(encode_field(4, PROTOBUF_LEN, &FieldValue::Bytes(md.to_vec())));
        }
    }
    wrap_connect_rpc_frame(&agent_message(3, &concat_buffers(&parts)), false)
}

// --- proxy intent (agent path) ---

/// `proxyIntended(proxyOptions)` asal.
fn proxy_intended(proxy_options: &ProxyOptions) -> bool {
    proxy_options.is_proxy_intended()
}

/// `strictAgentProxyUrl(proxyOptions, targetUrl)` asal.
fn strict_agent_proxy_url(proxy_options: Option<&ProxyOptions>, target_url: &str) -> Option<String> {
    let opts = proxy_options?;
    if !opts.strict_proxy {
        return None;
    }
    if opts
        .vercel_relay_url
        .as_deref()
        .map(|s| !s.trim().is_empty())
        .unwrap_or(false)
    {
        return None;
    }
    if !proxy_intended(opts) {
        return None;
    }
    let mut clone = opts.clone();
    clone.enabled = true;
    resolve_connection_proxy_url(target_url, Some(&clone))
}

/// `proxyIntentFailed(proxyOptions, targetUrl)` asal.
fn proxy_intent_failed(proxy_options: Option<&ProxyOptions>, target_url: &str) -> bool {
    let Some(opts) = proxy_options else { return false };
    if !opts.strict_proxy {
        return false;
    }
    if !proxy_intended(opts) {
        return false;
    }
    if opts
        .vercel_relay_url
        .as_deref()
        .map(|s| !s.trim().is_empty())
        .unwrap_or(false)
    {
        return false;
    }
    strict_agent_proxy_url(Some(opts), target_url).is_none()
}

/// `isComposerModel(model)` asal.
fn is_composer_model(model: &str) -> bool {
    let model_id = model.rsplit('/').next().unwrap_or("");
    let lower = model_id.to_lowercase();
    lower == "composer" || lower.starts_with("composer-")
}

/// `visibleComposerContentFromThinking(thinking)` asal.
fn visible_composer_content_from_thinking(thinking: &str) -> String {
    let end_tag = "</think>";
    match thinking.rfind(end_tag) {
        Some(idx) => thinking[idx + end_tag.len()..].trim_start().to_string(),
        None => String::new(),
    }
}

/// `decompressPayload(payload, flags)` asal.
fn decompress_payload(payload: &[u8], flags: u8) -> Vec<u8> {
    // Check if payload is JSON error (starts with {"error")
    if payload.len() > 10 && payload[0] == 0x7b && payload[1] == 0x22 {
        if let Ok(text) = std::str::from_utf8(payload) {
            if text.starts_with("{\"error\"") {
                debug_log!("[DECOMPRESS] Detected JSON error, skipping decompression");
                return payload.to_vec();
            }
        }
    }

    if flags == compress_flag::GZIP || flags == compress_flag::TRAILER || flags == compress_flag::GZIP_TRAILER {
        // Primary: try gzip decompression (standard gzip header 0x1f 0x8b)
        // Fallback: TRAILER/GZIP_TRAILER frames sometimes use raw zlib
        // deflate format; last resort raw deflate (no zlib header) —
        // rantai gunzip -> inflate -> inflate_raw -> payload mentah
        // persis upstream `decompressPayload` (cursor.js:307-329).
        if let Some(decompressed) = crate::open_sse_utils_cursor_protobuf::gunzip(payload) {
            return decompressed;
        }
        if let Some(decompressed) = crate::open_sse_utils_cursor_protobuf::inflate(payload) {
            return decompressed;
        }
        if let Some(decompressed) = crate::open_sse_utils_cursor_protobuf::inflate_raw(payload) {
            return decompressed;
        }
        debug_log!("[DECOMPRESS ERROR] flags={flags}, payloadSize={}", payload.len());
        return payload.to_vec();
    }
    payload.to_vec()
}

struct CursorFrame {
    status: &'static str,
    payload: Vec<u8>,
    offset: usize,
}

/// `readCursorFrame(buffer, offset, frameNum, tag)` asal.
fn read_cursor_frame(buffer: &[u8], offset: usize, frame_num: usize, tag: &str) -> CursorFrame {
    if offset + 5 > buffer.len() {
        debug_log!("[CURSOR BUFFER{tag}] Reached end, offset={offset}, remaining={}", buffer.len().saturating_sub(offset));
        return CursorFrame { status: "done", payload: Vec::new(), offset };
    }
    let flags = buffer[offset];
    let length = u32::from_be_bytes([buffer[offset + 1], buffer[offset + 2], buffer[offset + 3], buffer[offset + 4]]) as usize;
    debug_log!("[CURSOR BUFFER{tag}] Frame {}: flags=0x{flags:02x}, length={length}", frame_num + 1);
    if offset + 5 + length > buffer.len() {
        debug_log!("[CURSOR BUFFER{tag}] Incomplete frame, offset={offset}, length={length}, buffer.length={}", buffer.len());
        return CursorFrame { status: "done", payload: Vec::new(), offset };
    }
    let raw_payload = buffer[offset + 5..offset + 5 + length].to_vec();
    let new_offset = offset + 5 + length;
    let payload = decompress_payload(&raw_payload, flags);
    if payload.is_empty() && !raw_payload.is_empty() {
        // decompressPayload asal tidak pernah mengembalikan null di jalur ini
        // (fallback terakhir mengembalikan payload mentah) — dipertahankan
        // untuk kesetiaan bentuk status.
        debug_log!("[CURSOR BUFFER{tag}] Frame {}: decompression failed, skipping", frame_num + 1);
        return CursorFrame { status: "skip", payload, offset: new_offset };
    }
    CursorFrame { status: "ok", payload, offset: new_offset }
}

/// `createErrorResponse(jsonError)` asal.
fn create_error_response(json_error: &JsonValue) -> (u16, JsonValue) {
    let details0 = json_error
        .get("error")
        .and_then(|e| e.get("details"))
        .and_then(JsonValue::as_array)
        .and_then(|a| a.first());
    let debug_details = details0.and_then(|d| d.get("debug")).and_then(|d| d.get("details"));
    let error_msg = debug_details
        .and_then(|d| d.get("title"))
        .and_then(JsonValue::as_str)
        .or_else(|| debug_details.and_then(|d| d.get("detail")).and_then(JsonValue::as_str))
        .or_else(|| {
            json_error
                .get("error")
                .and_then(|e| e.get("message"))
                .and_then(JsonValue::as_str)
        })
        .filter(|s| !s.is_empty())
        .unwrap_or("API Error")
        .to_string();

    let is_rate_limit =
        json_error.get("error").and_then(|e| e.get("code")).and_then(JsonValue::as_str) == Some("resource_exhausted");

    let code = details0
        .and_then(|d| d.get("debug"))
        .and_then(|d| d.get("error"))
        .and_then(JsonValue::as_str)
        .filter(|s| !s.is_empty())
        .unwrap_or("unknown")
        .to_string();

    (
        if is_rate_limit { 429 } else { 400 },
        json!({
            "error": {
                "message": error_msg,
                "type": if is_rate_limit { "rate_limit_error" } else { "api_error" },
                "code": code,
            }
        }),
    )
}

/// `tailOnlyCursorMessages(messages)` asal (export).
pub fn tail_only_cursor_messages(messages: &[JsonValue]) -> Vec<JsonValue> {
    if messages.is_empty() {
        return Vec::new();
    }
    let system_messages: Vec<JsonValue> = messages
        .iter()
        .filter(|m| {
            m.get("role").and_then(JsonValue::as_str) == Some(ROLE::SYSTEM)
                && !m.get("content")
                    .map(|c| match c {
                        JsonValue::String(s) => s.clone(),
                        _ => c.to_string(),
                    })
                    .unwrap_or_default()
                    .contains("[9router]")
        })
        .cloned()
        .collect();
    let chat_messages: Vec<&JsonValue> = messages
        .iter()
        .filter(|m| m.get("role").and_then(JsonValue::as_str) != Some(ROLE::SYSTEM))
        .collect();
    let mut anchor = chat_messages.len().saturating_sub(1);
    for i in (0..chat_messages.len()).rev() {
        let role = chat_messages[i].get("role").and_then(JsonValue::as_str);
        if role == Some(ROLE::USER) || role == Some(ROLE::TOOL) {
            anchor = i;
            break;
        }
    }
    let tail_start = if anchor > 0
        && chat_messages.get(anchor - 1).and_then(|m| m.get("role")).and_then(JsonValue::as_str)
            == Some(ROLE::ASSISTANT)
    {
        anchor - 1
    } else {
        anchor
    };
    let tail: Vec<JsonValue> = chat_messages[tail_start.min(chat_messages.len())..]
        .iter()
        .map(|m| (*m).clone())
        .collect();
    let note = json!({
        "role": ROLE::SYSTEM,
        "content": format!(
            "[9router] Long session: {} messages trimmed to the latest turn. Answer the current request; re-read files if needed.",
            messages.len()
        ),
    });
    let mut out = system_messages;
    out.push(note);
    out.extend(tail);
    out
}

/// `shouldRetryEmptyTurn(messageCount)` asal.
fn should_retry_empty_turn(message_count: usize) -> bool {
    message_count >= cursor_tail_only_threshold()
}

/// `agentEndpoint` dari registry `oauth.agentEndpoint` (PROVIDER_OAUTH.cursor asal).
fn agent_endpoint() -> Option<String> {
    crate::registry::by_id("cursor")
        .and_then(|d| d.jget(&["oauth", "agentEndpoint"]))
        .and_then(|v| match v {
            crate::registry::Value::Str(s) => Some((*s).to_string()),
            _ => None,
        })
        .filter(|s| !s.is_empty())
}

/// Bangun `reqwest::Response` dari status/headers/body (pola commandcode.rs).
fn build_response(status: u16, headers: &[(&str, &str)], body: Vec<u8>) -> reqwest::Response {
    let mut builder = axum::http::Response::builder().status(status);
    for (name, value) in headers {
        builder = builder.header(*name, *value);
    }
    reqwest::Response::from(builder.body(axum::body::Bytes::from(body)).expect("valid response builder"))
}

fn json_body_response(status: u16, value: &JsonValue) -> reqwest::Response {
    let body = serde_json::to_vec(value).unwrap_or_default();
    build_response(status, &[("Content-Type", "application/json")], body)
}

/// Event internal jalur agent (padanan `onEvent` JS asal).
#[derive(Debug, Clone)]
enum AgentEvent {
    Text(String),
    /// `thinking` event JS asal (tidak pernah di-emit jalur agent saat ini;
    /// cabang render dipertahankan untuk kelengkapan seam).
    Thinking(String),
    ToolCall { id: String, name: String, arguments: String },
    Error { message: String, auth: bool },
    Done { finish_reason: Option<String> },
}

/// State satu turn AgentService — padanan variabel closure `consume`/
/// `runAgentTurn`/`runWithRetry` JS asal (finished/emittedText/thinkingAcc/
/// emittedVisible/protocolError/pending/outputStarted), tanpa I/O: pemanggil
/// menyuplai bytes frame dan menerima (events, writes) untuk session duplex
/// h2. Dipakai saat crate `h2` tersedia; saat ini hanya jalur fold murni
/// yang bisa diuji tanpa jaringan (lihat ponytail header modul).
struct AgentTurnState {
    composer_model: bool,
    finished: bool,
    emitted_text: bool,
    thinking_acc: String,
    emitted_visible: usize,
    protocol_error: Option<CursorTrailerError>,
    pending: Vec<u8>,
    output_started: bool,
}

#[derive(Default)]
struct AgentFeedOutput {
    events: Vec<AgentEvent>,
    writes: Vec<Vec<u8>>,
}

impl AgentTurnState {
    fn new(composer_model: bool) -> Self {
        AgentTurnState {
            composer_model,
            finished: false,
            emitted_text: false,
            thinking_acc: String::new(),
            emitted_visible: 0,
            protocol_error: None,
            pending: Vec::new(),
            output_started: false,
        }
    }

    /// `flushThinkingFallback(onEvent)` asal.
    fn flush_thinking_fallback(&mut self, out: &mut AgentFeedOutput) {
        if self.emitted_text || self.thinking_acc.is_empty() {
            return;
        }
        let fallback = if self.composer_model {
            visible_composer_content_from_thinking(&self.thinking_acc)
        } else {
            self.thinking_acc.trim().to_string()
        };
        if !fallback.is_empty() {
            self.emitted_text = true;
            out.events.push(AgentEvent::Text(fallback));
        }
    }

    /// `finishTurn()` asal.
    fn finish_turn(&mut self, out: &mut AgentFeedOutput) {
        self.flush_thinking_fallback(out);
        self.finished = true;
        if self.emitted_text {
            out.events.push(AgentEvent::Done { finish_reason: None });
        } else if let Some(err) = &self.protocol_error {
            out.events.push(AgentEvent::Error { message: err.message.clone(), auth: err.auth });
        } else {
            out.events.push(AgentEvent::Error {
                message: "Cursor AgentService returned an empty turn".to_string(),
                auth: false,
            });
        }
    }

    fn push_event(&mut self, out: &mut AgentFeedOutput, event: AgentEvent) {
        // `makeWrappedEvent` asal: output nyata menandai retry tidak aman.
        if matches!(event, AgentEvent::Text(_) | AgentEvent::Thinking(_) | AgentEvent::ToolCall { .. }) {
            self.output_started = true;
        }
        out.events.push(event);
    }

    /// Satu payload frame non-trailer — isi `onFrame` di `decodeAgentFrames`
    /// JS asal (urutan field 1 -> 4 -> 2 sama persis).
    fn handle_payload(&mut self, payload: &[u8], out: &mut AgentFeedOutput) {
        // A single read can carry several frames; once the turn is over the
        // rest of the batch must not reach the already-closed controller.
        if self.finished {
            return;
        }
        let server_message = decode_message(payload);

        // agent.v1.AgentServerMessage.interaction_update
        if let Some(bytes) = field_bytes(&server_message, 1) {
            let update = decode_message(bytes);
            if let Some(inner) = field_bytes(&update, 1) {
                let text_delta = extract_agent_string(&decode_message(inner), 1);
                if !text_delta.is_empty() {
                    self.emitted_text = true;
                    self.push_event(out, AgentEvent::Text(text_delta));
                }
            }
            // thinking_delta (field 4). Composer (and some Grok variants) put
            // the visible answer after </think> here and never send text_delta.
            if let Some(inner) = field_bytes(&update, 4) {
                let thinking_delta = extract_agent_string(&decode_message(inner), 1);
                if !thinking_delta.is_empty() {
                    self.thinking_acc.push_str(&thinking_delta);
                    if self.composer_model {
                        let visible = visible_composer_content_from_thinking(&self.thinking_acc);
                        if visible.len() > self.emitted_visible {
                            let delta_content = visible[self.emitted_visible..].to_string();
                            self.emitted_visible = visible.len();
                            self.emitted_text = true;
                            self.push_event(out, AgentEvent::Text(delta_content));
                        }
                    }
                }
            }
            // Keep unsigned reasoning upstream-only for Anthropic clients.
            if update.contains_key(&14) {
                self.finish_turn(out);
                if self.finished {
                    return;
                }
            }
        }

        // KvServerMessage (field 4): get/set blob. Ack so the stream proceeds.
        if let Some(bytes) = field_bytes(&server_message, 4) {
            let kv = decode_message(bytes);
            let kv_id = field_varint(&kv, 1).unwrap_or(0);
            let metadata = field_bytes(&kv, 4).map(|b| b.to_vec());
            if kv.contains_key(&2) {
                if let Ok(frame) = encode_kv_client_message(kv_id, 2, &agent_message(1, &[]), metadata.as_deref()) {
                    out.writes.push(frame);
                }
            } else if kv.contains_key(&3) {
                if let Ok(frame) = encode_kv_client_message(kv_id, 3, &[], metadata.as_deref()) {
                    out.writes.push(frame);
                }
            }
        }

        // AgentService requests IDE context before producing a response.
        if let Some(bytes) = field_bytes(&server_message, 2) {
            let exec_request = decode_message(bytes);
            if exec_request.contains_key(&10) {
                tracing::info!(target: "CURSOR", "AgentService request_context ack");
                if let Ok(frame) = create_request_context_response(&exec_request) {
                    out.writes.push(frame);
                }
            } else if let Some(mcp_bytes) = field_bytes(&exec_request, 11) {
                let mcp = decode_mcp_args(mcp_bytes);
                let name = if !mcp.tool_name.is_empty() { mcp.tool_name.clone() } else { mcp.name.clone() };
                if !name.is_empty() {
                    tracing::info!(target: "CURSOR", "AgentService MCP tool_call {name}");
                    self.finished = true;
                    let id = if !mcp.tool_call_id.is_empty() {
                        mcp.tool_call_id.clone()
                    } else {
                        format!("call_{}", random_uuid())
                    };
                    self.push_event(
                        out,
                        AgentEvent::ToolCall {
                            id,
                            name,
                            arguments: serde_json::to_string(&mcp.args).unwrap_or_else(|_| "{}".to_string()),
                        },
                    );
                    self.push_event(out, AgentEvent::Done { finish_reason: Some("tool_calls".to_string()) });
                } else {
                    debug_log!("[CURSOR AGENT] Unsupported exec request fields: {}", exec_request.keys().map(|k| k.to_string()).collect::<Vec<_>>().join(","));
                    self.finished = true;
                    self.push_event(
                        out,
                        AgentEvent::Error {
                            message: "Cursor AgentService requested an unsupported IDE tool".to_string(),
                            auth: false,
                        },
                    );
                }
            } else {
                // Auto/Composer often probe IDE builtins (shell/read/…). Reject
                // them so the model can continue with MCP tools or a text answer
                // instead of stalling the h2 stream.
                match reject_exec_request(&exec_request) {
                    Ok(Some(rejection)) => {
                        tracing::info!(target: "CURSOR", "AgentService rejected IDE exec fields={}", exec_request.keys().map(|k| k.to_string()).collect::<Vec<_>>().join(","));
                        out.writes.push(rejection);
                    }
                    _ => {
                        debug_log!("[CURSOR AGENT] Unsupported exec request fields: {}", exec_request.keys().map(|k| k.to_string()).collect::<Vec<_>>().join(","));
                        self.finished = true;
                        self.push_event(
                            out,
                            AgentEvent::Error {
                                message: "Cursor AgentService requested an unsupported IDE tool".to_string(),
                                auth: false,
                            },
                        );
                    }
                }
            }
        }
    }

    /// `consume` JS asal untuk satu chunk bytes dari session: decode frame,
    /// proses payload, kembalikan events + writes. Trailer disimpan sebagai
    /// `protocol_error` (dipakai `finish_turn`).
    fn feed(&mut self, chunk: &[u8], end_of_stream: bool) -> AgentFeedOutput {
        let mut out = AgentFeedOutput::default();
        self.pending.extend_from_slice(chunk);
        // Kumpulkan frame dulu (decode_agent_frames adalah fungsi murni atas
        // Vec<u8>) lalu proses berurutan — menghindari borrow state di closure.
        let pending = std::mem::take(&mut self.pending);
        let mut frames: Vec<Vec<u8>> = Vec::new();
        let mut trailers: Vec<CursorTrailerError> = Vec::new();
        self.pending = decode_agent_frames(pending, |payload| frames.push(payload.to_vec()), |trailer| {
            trailers.push(trailer);
        });
        for trailer in trailers {
            self.protocol_error = Some(trailer);
        }
        for payload in &frames {
            self.handle_payload(payload, &mut out);
        }
        if end_of_stream && !self.finished {
            self.finish_turn(&mut out);
        }
        out
    }

    /// `runAgentTurn` asal: reset per-attempt lalu feed sampai stream selesai.
    fn reset_turn(&mut self) {
        self.finished = false;
        self.emitted_text = false;
        self.thinking_acc = String::new();
        self.emitted_visible = 0;
        self.protocol_error = None;
        self.pending = Vec::new();
    }

    /// Syarat retry empty-turn persis `runWithRetry` JS asal.
    fn can_retry_empty_turn(&self, original_message_count: usize, attempt: usize) -> bool {
        !self.output_started
            && should_retry_empty_turn(original_message_count)
            && attempt < cursor_empty_turn_max_retries()
    }
}

/// Render events turn agent sebagai SSE (stream === true JS asal:
/// ReadableStream dengan chatChunkSse/sseChunk + SSE_DONE).
fn render_agent_events_sse(
    events: &[AgentEvent],
    response_id: &str,
    created: i64,
    model: &str,
) -> String {
    let id_v = JsonValue::String(response_id.to_string());
    let created_v = JsonValue::Number(created.into());
    let model_v = JsonValue::String(model.to_string());
    let mut out = String::new();
    for event in events {
        match event {
            AgentEvent::Text(value) => {
                out.push_str(&chat_chunk_sse(&id_v, &created_v, &model_v, &json!({ "content": value }), None));
            }
            AgentEvent::Thinking(value) => {
                out.push_str(&chat_chunk_sse(&id_v, &created_v, &model_v, &json!({ "reasoning_content": value }), None));
            }
            AgentEvent::ToolCall { id, name, arguments } => {
                out.push_str(&chat_chunk_sse(
                    &id_v,
                    &created_v,
                    &model_v,
                    &json!({
                        "tool_calls": [{
                            "index": 0,
                            "id": id,
                            "type": "function",
                            "function": { "name": name, "arguments": arguments },
                        }],
                    }),
                    None,
                ));
            }
            AgentEvent::Error { message, .. } => {
                out.push_str(&sse_chunk(&json!({ "error": { "message": message, "type": "api_error" } })));
                out.push_str(SSE_DONE);
            }
            AgentEvent::Done { finish_reason } => {
                let finish = JsonValue::String(finish_reason.clone().unwrap_or_else(|| "stop".to_string()));
                out.push_str(&chat_chunk_sse(&id_v, &created_v, &model_v, &json!({}), Some(&finish)));
                out.push_str(SSE_DONE);
            }
        }
    }
    out
}

/// Lipat events turn agent sebagai JSON completion (stream === false JS asal).
fn fold_agent_events_json(
    events: &[AgentEvent],
    response_id: &str,
    created: i64,
    model: &str,
    body: &JsonValue,
) -> Result<reqwest::Response, (u16, JsonValue)> {
    let mut content = String::new();
    let mut reasoning = String::new();
    let mut tool_calls: Vec<JsonValue> = Vec::new();
    let mut finish_reason = "stop".to_string();
    for event in events {
        match event {
            AgentEvent::Text(value) => content.push_str(value),
            AgentEvent::Thinking(value) => reasoning.push_str(value),
            AgentEvent::ToolCall { id, name, arguments } => {
                tool_calls.push(json!({
                    "id": id,
                    "type": "function",
                    "function": { "name": name, "arguments": arguments },
                }));
                finish_reason = "tool_calls".to_string();
            }
            AgentEvent::Error { message, auth } => {
                return Err((
                    if *auth { 401 } else { 400 },
                    json!({ "error": { "message": message, "type": "api_error" } }),
                ));
            }
            AgentEvent::Done { finish_reason: fr } => {
                if let Some(fr) = fr {
                    finish_reason = fr.clone();
                }
            }
        }
    }
    let mut message = json!({
        "role": "assistant",
        "content": if content.is_empty() { JsonValue::Null } else { JsonValue::String(content.clone()) },
    });
    if !reasoning.is_empty() {
        message["reasoning_content"] = JsonValue::String(reasoning);
    }
    if !tool_calls.is_empty() {
        message["tool_calls"] = JsonValue::Array(tool_calls);
    }
    let usage = estimate_usage(Some(body), content.len() as i64, FORMATS::OPENAI);
    Ok(build_response(
        200,
        &[("Content-Type", "application/json")],
        serde_json::to_vec(&json!({
            "id": response_id,
            "object": "chat.completion",
            "created": created,
            "model": model,
            "choices": [{ "index": 0, "message": message, "finish_reason": finish_reason }],
            "usage": usage,
        }))
        .unwrap_or_default(),
    ))
}

/// `CursorExecutor` (cursor.js) — `BaseExecutor("cursor", PROVIDERS.cursor)`.
#[derive(Clone)]
pub struct CursorExecutor {
    pub base: BaseExecutor,
}

impl CursorExecutor {
    /// `constructor()`: `super("cursor", PROVIDERS.cursor)`.
    pub fn new() -> Self {
        let config = crate::registry::by_id("cursor")
            .and_then(|d| d.transport())
            .map(crate::open_sse_executors::default_executor::registry_value_to_json);
        CursorExecutor {
            base: BaseExecutor::new("cursor", config),
        }
    }

    pub fn get_provider(&self) -> &str {
        &self.base.provider
    }

    /// `buildUrl()` asal: `${config.baseUrl}${config.chatPath}`.
    pub fn build_url(&self) -> String {
        let base = self.base.cfg_str("baseUrl").unwrap_or("");
        let path = self.base.cfg_str("chatPath").unwrap_or("");
        format!("{base}{path}")
    }

    /// `buildHeaders(credentials)` asal.
    ///
    /// JS melempar `Machine ID is required for Cursor API` bila machineId
    /// kosong; header JSON asal dari `buildCursorHeaders` adalah object
    /// terurut — di sini dikonversi ke [`Headers`] terurut tanpa mengubah
    /// urutan (pasangan `(name, value)` dipertahankan persis).
    pub fn build_headers(&self, credentials: &JsonValue) -> Result<Headers, String> {
        let access_token = credentials.get("accessToken").and_then(JsonValue::as_str).unwrap_or("");
        let machine_id = credentials
            .get("providerSpecificData")
            .and_then(|d| d.get("machineId"))
            .and_then(JsonValue::as_str)
            .filter(|s| !s.is_empty());
        let ghost_mode = credentials
            .get("providerSpecificData")
            .and_then(|d| d.get("ghostMode"))
            .and_then(JsonValue::as_bool)
            .map(|b| b != false)
            .unwrap_or(true);

        if machine_id.is_none() {
            return Err("Machine ID is required for Cursor API".to_string());
        }
        let pairs = build_cursor_headers(access_token, machine_id, ghost_mode)?;
        let mut headers = Headers::new();
        for (key, value) in pairs {
            headers.set(&key, &value);
        }
        Ok(headers)
    }

    /// `transformRequest(model, body, stream, credentials)` asal: pesan sudah
    /// diterjemahkan chatCore; jangan terjemahkan ulang.
    pub fn transform_request(
        &self,
        model: &str,
        body: &JsonValue,
        _stream: bool,
        credentials: &JsonValue,
    ) -> Vec<u8> {
        let messages = body.get("messages").and_then(JsonValue::as_array).cloned().unwrap_or_default();
        let tools = body.get("tools").and_then(JsonValue::as_array).cloned().unwrap_or_default();
        let reasoning_effort = body
            .get("reasoning_effort")
            .and_then(JsonValue::as_str)
            .filter(|s| !s.is_empty())
            .map(str::to_string);
        // Detect Claude Code UA to force Agent mode (issue #643)
        let ua = credentials
            .get("rawHeaders")
            .and_then(|h| h.get("user-agent"))
            .and_then(JsonValue::as_str)
            .unwrap_or("");
        let force_agent_mode = ua.contains("claude-cli") || ua.contains("claude-code") || ua.contains("Claude Code");
        generate_cursor_body(&messages, model, &tools, reasoning_effort.as_deref(), force_agent_mode)
    }

    /// `makeFetchRequest(url, headers, body, signal, proxyOptions)` asal:
    /// `proxyAwareFetch` POST; body dibaca penuh sebagai bytes.
    async fn make_fetch_request(
        &self,
        url: &str,
        headers: &Headers,
        body: &[u8],
        proxy_options: Option<&ProxyOptions>,
    ) -> Result<(u16, Vec<u8>), String> {
        let options = ProxyAwareFetchOptions {
            method: Some("POST".to_string()),
            headers: headers.clone(),
            body: Some(body.to_vec()),
            ..Default::default()
        };
        let response = proxy_aware_fetch(url, &options, proxy_options).await?;
        let status = response.status().as_u16();
        let bytes = response.bytes().await.map_err(|e| format!("read upstream body: {e}"))?;
        Ok((status, bytes.to_vec()))
    }

    /// `makeHttp2Request(url, headers, body, signal)` asal.
    ///
    /// `makeHttp2Request(url, headers, body, signal)` asal via shared
    /// `open_sse_utils_http2_client` (timeout `HTTP2_TIMEOUT_MS`).
    async fn make_http2_request(
        &self,
        url: &str,
        headers: &Headers,
        body: &[u8],
    ) -> Result<(u16, HashMap<String, String>, Vec<u8>), String> {
        crate::open_sse_utils_http2_client::http2_post_proto(url, &headers.0, body, HTTP2_TIMEOUT_MS).await
    }

    /// `openAgentHttp2Stream(url, headers, signal)` asal via shared
    /// `open_sse_utils_http2_client::open_http2_duplex` (frame awal =
    /// `buildAgentRunFrame`, headers response eager). Pemanggil membungkus
    /// error sebagai `Cursor AgentService request failed: ...` persis JS.
    async fn open_agent_stream(
        url: &str,
        headers: &Headers,
        initial_frame: &[u8],
    ) -> Result<crate::open_sse_utils_http2_client::H2Duplex, String> {
        crate::open_sse_utils_http2_client::open_http2_duplex(
            url,
            &headers.0,
            initial_frame,
            false,
            HTTP2_TIMEOUT_MS,
        )
        .await
    }

    /// `executeAgent({model, body, stream, credentials, signal, log, proxyOptions})` asal.
    ///
    /// Duplex h2 nyata: urutan endpoint -> strict proxy -> buildHeaders ->
    /// auto-model -> buka sesi+tulis frame -> headers status -> consume
    /// (feed/write balik) -> retry empty-turn tail-only -> render
    /// SSE/JSON, persis JS. ponytail: turn di-buffer penuh (events
    /// dikumpulkan) sebelum render. `signal` JS dipetakan dari
    /// `req.abort` (clone `Option<CancellationToken>`, pola
    /// `antigravity.rs::execute_common`) dan dipoll di: kepala loop
    /// attempt, race buka sesi, race `read_chunk` loop consume utama +
    /// loop drain body error, dan race sleep empty-turn (pola inline
    /// `sleep_or_abort` base.rs — helper itu privat di base.rs, tidak
    /// terlihat dari sini). Abort = `Err("Request aborted")` konstan
    /// values-free; sesi di-drop. `abort: None` = tanpa polling,
    /// perilaku lama persis. Belum terjangkau polling: await
    /// `resolve_cursor_models` auto-model sebelum loop (cancel selama
    /// itu baru terdeteksi di kepala attempt pertama) dan pemrosesan
    /// sinkron satu batch `feed` per chunk. Timeout headers buka sesi
    /// tetap `HTTP2_TIMEOUT_MS`.
    async fn execute_agent(
        &self,
        model: &str,
        body: &JsonValue,
        stream: bool,
        credentials: &JsonValue,
        proxy_options: Option<&ProxyOptions>,
        abort: Option<tokio_util::sync::CancellationToken>,
    ) -> Result<reqwest::Response, String> {
        let Some(agent_endpoint) = agent_endpoint() else {
            return Err("Cursor AgentService endpoint is not configured".to_string());
        };
        let url = format!("{agent_endpoint}{AGENT_RUN_PATH}");
        // Policy guard asal: strict proxy gagal resolve -> fail closed,
        // jangan bocorkan IP host lewat koneksi langsung.
        if proxy_intent_failed(proxy_options, &url) {
            return Err(
                "Cursor AgentService requires a strict proxy that this HTTP/2 transport cannot honor; refusing to open a direct connection"
                    .to_string(),
            );
        }
        // JS: buildHeaders setelah strict-proxy check; error-nya melempar
        // keluar executeAgent (execute membungkus connection_error 500).
        let headers = self.build_headers(credentials)?;
        let original_messages: Vec<JsonValue> = body
            .get("messages")
            .and_then(JsonValue::as_array)
            .cloned()
            .unwrap_or_default();
        let tools: Vec<JsonValue> = body.get("tools").and_then(JsonValue::as_array).cloned().unwrap_or_default();
        let reasoning_effort = body
            .get("reasoning_effort")
            .and_then(JsonValue::as_str)
            .filter(|s| !s.is_empty())
            .map(str::to_string)
            .or_else(|| {
                body.get("reasoning")
                    .and_then(|r| r.get("effort"))
                    .and_then(JsonValue::as_str)
                    .filter(|s| !s.is_empty())
                    .map(str::to_string)
            });
        // "Auto (Server Picks)" / "default" is a picker alias, bukan
        // model id AgentService — resolve dari katalog live sebelum Run.
        let mut run_model = model.to_string();
        if model == "default" || model == "auto" {
            let catalog = crate::open_sse_services_cursor_models::resolve_cursor_models(Some(credentials), false).await;
            let selection = crate::open_sse_services_cursor_models::resolve_auto_model_selection(
                catalog.as_ref().and_then(|c| c.get("models")),
            );
            if let Some(selection) = selection {
                if let Some(id) = selection.get("modelId").and_then(JsonValue::as_str) {
                    if !id.is_empty() {
                        tracing::info!(target: "CURSOR", "auto model resolved: {model} → {id} ({})", selection.get("matchedBy").and_then(JsonValue::as_str).unwrap_or(""));
                        run_model = id.to_string();
                    }
                }
            }
        }

        let response_id = format!("chatcmpl-msg_{}", now_ms());
        let created = (now_ms() / 1000) as i64;

        // --- runWithRetry: attempt loop dengan sesi h2 segar per attempt ---
        let mut events: Vec<AgentEvent> = Vec::new();
        let mut attempt: usize = 0;
        let mut working_messages: Vec<JsonValue> = original_messages.clone();
        let mut saw_content = false;
        loop {
            if abort_cancelled(&abort) {
                return Err("Request aborted".to_string());
            }
            // openAgentSession(workingMessages): buka + tulis Run frame.
            let frame = build_agent_run_frame(
                &working_messages,
                &run_model,
                &tools,
                reasoning_effort.as_deref(),
            )
            .map_err(|e| format!("Cursor AgentService request failed: {e}"))?;
            let open_result = match &abort {
                Some(token) => tokio::select! {
                    biased;
                    _ = token.cancelled() => return Err("Request aborted".to_string()),
                    result = Self::open_agent_stream(&url, &headers, &frame) => result,
                },
                None => Self::open_agent_stream(&url, &headers, &frame).await,
            };
            let mut session = open_result.map_err(|e| format!("Cursor AgentService request failed: {e}"))?;
            if session.status != 200 {
                // JS: baca seluruh body error lalu Response JSON status tsb.
                let mut error_text = String::new();
                loop {
                    if abort_cancelled(&abort) {
                        session.end();
                        return Err("Request aborted".to_string());
                    }
                    let chunk_result = match &abort {
                        Some(token) => tokio::select! {
                            biased;
                            _ = token.cancelled() => return Err("Request aborted".to_string()),
                            result = session.read_chunk() => result,
                        },
                        None => session.read_chunk().await,
                    };
                    match chunk_result {
                        Ok(Some(chunk)) => error_text.push_str(&String::from_utf8_lossy(&chunk)),
                        Ok(None) => break,
                        Err(_) => break,
                    }
                }
                session.end();
                let status = if session.status == 0 { 500 } else { session.status };
                return Ok(json_body_response(
                    status,
                    &json!({ "error": { "message": format!("Cursor AgentService {}: {}", status, if error_text.is_empty() { "request failed".to_string() } else { error_text }), "type": "api_error" } }),
                ));
            }

            // consume on this session: feed chunks, tulis balik writes.
            let mut state = AgentTurnState::new(is_composer_model(model));
            let mut turn_events: Vec<AgentEvent> = Vec::new();
            let mut stream_error: Option<String> = None;
            loop {
                if abort_cancelled(&abort) {
                    session.end();
                    return Err("Request aborted".to_string());
                }
                let chunk_result = match &abort {
                    Some(token) => tokio::select! {
                        biased;
                        _ = token.cancelled() => return Err("Request aborted".to_string()),
                        result = session.read_chunk() => result,
                    },
                    None => session.read_chunk().await,
                };
                match chunk_result {
                    Ok(Some(chunk)) => {
                        let out = state.feed(&chunk, false);
                        for w in &out.writes {
                            session.write(w);
                        }
                        turn_events.extend(out.events);
                        if state.finished {
                            break;
                        }
                    }
                    Ok(None) => {
                        let out = state.feed(&[], true);
                        for w in &out.writes {
                            session.write(w);
                        }
                        turn_events.extend(out.events);
                        break;
                    }
                    Err(e) => {
                        // JS: session.read throw -> consume finally end/close,
                        // lalu error naik ke ReadableStream controller.error /
                        // runWithRetry await -> executeAgent throw. Di sini
                        // diteruskan sebagai request failed (bukan turn error).
                        stream_error = Some(e);
                        break;
                    }
                }
            }
            session.end();
            if let Some(e) = stream_error {
                return Err(format!("Cursor AgentService request failed: {e}"));
            }
            saw_content = state.emitted_text;

            // Pisahkan error turn; retry empty-turn menahan error (JS asal).
            let mut turn_error: Option<AgentEvent> = None;
            let mut kept: Vec<AgentEvent> = Vec::new();
            for ev in turn_events {
                match ev {
                    AgentEvent::Error { .. } => {
                        if turn_error.is_none() {
                            turn_error = Some(ev);
                        }
                    }
                    other => kept.push(other),
                }
            }
            let can_retry = turn_error.is_some()
                && !state.output_started
                && should_retry_empty_turn(original_messages.len())
                && attempt < cursor_empty_turn_max_retries();
            if can_retry {
                attempt += 1;
                tracing::info!(target: "CURSOR", "empty_turn on {}-message session; retry {attempt}/{} with tail-only frame", original_messages.len(), cursor_empty_turn_max_retries());
                working_messages = tail_only_cursor_messages(&original_messages);
                // JS: sesi retry dibuka di dalam loop; headers != 200 ->
                // error lama di-emit. Di sini percobaan berikut membuka
                // sesi baru; status dicek di awal loop berikutnya.
                // Inline pola `sleep_or_abort` base.rs (privat di sana):
                // race sleep vs token; `None` = sleep polos, perilaku lama.
                let retry_delay_ms = cursor_empty_turn_retry_delay_ms();
                if retry_delay_ms > 0 {
                    match &abort {
                        Some(token) => tokio::select! {
                            biased;
                            _ = token.cancelled() => return Err("Request aborted".to_string()),
                            _ = tokio::time::sleep(std::time::Duration::from_millis(retry_delay_ms)) => {}
                        },
                        None => {
                            tokio::time::sleep(std::time::Duration::from_millis(retry_delay_ms)).await;
                        }
                    }
                }
                events = kept;
                continue;
            }
            events = kept;
            if let Some(te) = turn_error {
                events.push(te);
            }
            break;
        }
        let _ = saw_content;

        if !stream {
            // JS stream === false: content/reasoning/toolCalls dilipat;
            // agentError -> 400 api_error.
            return match fold_agent_events_json(&events, &response_id, created, model, body) {
                Ok(resp) => Ok(resp),
                Err((status, value)) => Ok(json_body_response(status, &value)),
            };
        }
        // JS streaming: ReadableStream SSE_HEADERS + chatChunkSse/sseChunk.
        // Di-buffer per turn (lihat header): error turn dirender sebagai
        // frame SSE api_error + [DONE], bukan delta konten (JS asal).
        let sse = render_agent_events_sse(&events, &response_id, created, model);
        Ok(build_response(200, SSE_HEADERS, sse.into_bytes()))
    }

    /// `sessionFailure(body, message, status)` asal.
    fn session_failure(&self, body: &JsonValue, message: &str, status: u16) -> reqwest::Response {
        let typ = if status == 401 { "auth_error" } else { "invalid_request_error" };
        json_body_response(status, &json!({ "error": { "message": message, "type": typ, "code": "" } }))
    }

    /// `execute({model, body, stream, credentials, ...})` asal, dispatch ke
    /// jalur agent / legacy. Mengembalikan `reqwest::Response` siap kirim.
    async fn execute_common(&self, req: &crate::open_sse_handlers::chat_core::ExecutorRequest) -> Result<reqwest::Response, String> {
        let model = req.model.as_str();
        let body = &req.body;
        let credentials = &req.credentials;
        let proxy_options_value = credentials.get("proxyOptions").cloned();
        let proxy_options = proxy_options_value.as_ref().map(|v| ProxyOptions::from_json(Some(v)));

        if is_encrypted_cursor_secret(credentials.get("accessToken").and_then(JsonValue::as_str)) {
            return Ok(self.session_failure(
                body,
                "Cursor access token is still encrypted at rest (cursor-safe-storage). Import the decrypted session.",
                400,
            ));
        }
        if cursor_session_needs_refresh(credentials, now_ms()) {
            return Ok(self.session_failure(body, "Cursor session expired", 401));
        }
        if is_agent_capable_request(body) {
            return match self
                .execute_agent(
                    model,
                    body,
                    req.stream,
                    credentials,
                    proxy_options.as_ref(),
                    Some(req.abort.clone()),
                )
                .await
            {
                Ok(resp) => Ok(resp),
                // Abort klien bukan connection_error upstream: teruskan
                // sebagai Err konstan (pola bedrock/antigravity), bukan 500.
                Err(_) if req.abort.is_cancelled() => Err("Request aborted".to_string()),
                Err(e) => Ok(json_body_response(
                    500,
                    &json!({ "error": { "message": e, "type": "connection_error", "code": "" } }),
                )),
            };
        }

        let url = self.build_url();
        let headers = self.build_headers(credentials)?;
        let transformed_body = self.transform_request(model, body, req.stream, credentials);

        // JS: http2 tersedia dan bukan forceFetch -> makeHttp2Request;
        // selain itu makeFetchRequest. Persis asal.
        let should_force_fetch = proxy_options
            .as_ref()
            .map(|o| o.enabled || o.connection_proxy_enabled || o.vercel_relay_url.is_some())
            .unwrap_or(false);
        let transport_future = async {
            if should_force_fetch {
                self.make_fetch_request(&url, &headers, &transformed_body, proxy_options.as_ref()).await
            } else {
                self.make_http2_request(&url, &headers, &transformed_body).await.map(|(s, _h, b)| (s, b))
            }
        };
        // Token abort klien vs transport legacy (pola bedrock.rs):
        // `biased` — cancel yang sudah ter-set menang atas hasil transport.
        let transport_result: Result<(u16, Vec<u8>), String> = tokio::select! {
            biased;
            _ = req.abort.cancelled() => return Err("Request aborted".to_string()),
            result = transport_future => result,
        };

        match transport_result {
            Ok((status, resp_body)) => {
                if status != 200 {
                    let error_text = if resp_body.is_empty() {
                        "Unknown error".to_string()
                    } else {
                        String::from_utf8_lossy(&resp_body).to_string()
                    };
                    return Ok(json_body_response(
                        status,
                        &json!({
                            "error": {
                                "message": format!("[{status}]: {error_text}"),
                                "type": "invalid_request_error",
                                "code": "",
                            }
                        }),
                    ));
                }
                if req.stream {
                    Ok(self.transform_protobuf_to_sse(&resp_body, model, body))
                } else {
                    Ok(self.transform_protobuf_to_json(&resp_body, model, body))
                }
            }
            Err(e) => Ok(json_body_response(
                500,
                &json!({ "error": { "message": e, "type": "connection_error", "code": "" } }),
            )),
        }
    }

    /// `transformProtobufToJSON(buffer, model, body)` asal.
    pub fn transform_protobuf_to_json(&self, buffer: &[u8], model: &str, body: &JsonValue) -> reqwest::Response {
        let response_id = format!("chatcmpl-cursor-{}", now_ms());
        let created = (now_ms() / 1000) as i64;

        let mut offset: usize = 0;
        let mut total_content = String::new();
        let mut total_thinking = String::new();
        // toolCallsMap: id -> {id, type, function{name, arguments}, isLast}
        let mut tool_calls_map: Vec<(String, JsonValue)> = Vec::new();
        let mut tool_calls: Vec<JsonValue> = Vec::new();
        let mut finalized_ids: HashSet<String> = HashSet::new();
        let mut frame_count: usize = 0;

        debug_log!("[CURSOR BUFFER] Total length: {} bytes", buffer.len());

        while offset < buffer.len() {
            let frame = read_cursor_frame(buffer, offset, frame_count, "");
            if frame.status == "done" {
                break;
            }
            offset = frame.offset;
            frame_count += 1;
            if frame.status == "skip" {
                continue;
            }
            let payload = &frame.payload;

            // Check for JSON error frames (byte guard: skip toString on non-JSON frames)
            if !payload.is_empty() && payload[0] == 0x7b {
                let text = String::from_utf8_lossy(payload).to_string();
                if text.contains("\"error\"") {
                    let has_content = !total_content.is_empty() || !tool_calls_map.is_empty();
                    debug_log!("[CURSOR BUFFER] Error frame (hasContent={has_content}): {}", text.chars().take(500).collect::<String>());
                    if has_content {
                        break;
                    }
                    let parsed: JsonValue = serde_json::from_str(&text).unwrap_or(JsonValue::Null);
                    let (status, value) = create_error_response(&parsed);
                    return json_body_response(status, &value);
                }
            }

            let result = extract_text_from_response(payload);
            debug_log!("[CURSOR DECODED] Frame {frame_count}: {result:?}");

            if let Some(err_msg) = &result.error {
                let has_content = !total_content.is_empty() || !tool_calls_map.is_empty();
                debug_log!("[CURSOR BUFFER] Decoded error (hasContent={has_content}): {err_msg}");
                if has_content {
                    break;
                }
                return json_body_response(
                    429,
                    &json!({
                        "error": {
                            "message": err_msg,
                            "type": "rate_limit_error",
                            "code": "rate_limited",
                        }
                    }),
                );
            }

            if let Some(tc) = &result.tool_call {
                let tc_id = tc.get("id").and_then(JsonValue::as_str).unwrap_or("").to_string();
                let tc_is_last = tc.get("isLast").and_then(JsonValue::as_bool).unwrap_or(false);
                let tc_args = tc
                    .get("function")
                    .and_then(|f| f.get("arguments"))
                    .and_then(JsonValue::as_str)
                    .unwrap_or("")
                    .to_string();

                if let Some((_, existing)) = tool_calls_map.iter_mut().find(|(id, _)| *id == tc_id) {
                    let cur_args = existing
                        .get("function")
                        .and_then(|f| f.get("arguments"))
                        .and_then(JsonValue::as_str)
                        .unwrap_or("")
                        .to_string();
                    if let Some(fobj) = existing.get_mut("function").and_then(JsonValue::as_object_mut) {
                        fobj.insert("arguments".to_string(), JsonValue::String(format!("{cur_args}{tc_args}")));
                    }
                    if let Some(obj) = existing.as_object_mut() {
                        obj.insert("isLast".to_string(), JsonValue::Bool(tc_is_last));
                    }
                } else {
                    tool_calls_map.push((tc_id.clone(), tc.clone()));
                }

                // Push to final array when isLast is true
                if tc_is_last {
                    if let Some((_, final_tc)) = tool_calls_map.iter().find(|(id, _)| *id == tc_id) {
                        finalized_ids.insert(tc_id.clone());
                        tool_calls.push(json!({
                            "id": final_tc.get("id").cloned().unwrap_or(JsonValue::Null),
                            "type": final_tc.get("type").cloned().unwrap_or(JsonValue::Null),
                            "function": {
                                "name": final_tc.get("function").and_then(|f| f.get("name")).cloned().unwrap_or(JsonValue::Null),
                                "arguments": final_tc.get("function").and_then(|f| f.get("arguments")).cloned().unwrap_or(JsonValue::Null),
                            },
                        }));
                    }
                }
            }

            if let Some(text) = &result.text {
                total_content.push_str(text);
            }
            if let Some(thinking) = &result.thinking {
                total_thinking.push_str(thinking);
            }
        }

        let visible_composer_content = if is_composer_model(model) {
            visible_composer_content_from_thinking(&total_thinking)
        } else {
            String::new()
        };
        let final_content = if total_content.is_empty() {
            visible_composer_content
        } else {
            total_content.clone()
        };

        debug_log!("[CURSOR BUFFER] Parsed {frame_count} frames, toolCallsMap size: {}, finalized toolCalls: {}", tool_calls_map.len(), tool_calls.len());

        // Finalize all remaining tool calls in map (in case stream ended without isLast=true)
        for (id, tc) in &tool_calls_map {
            if !finalized_ids.contains(id) {
                debug_log!("[CURSOR BUFFER] Finalizing incomplete tool call: {id}, isLast={}", tc.get("isLast").and_then(JsonValue::as_bool).unwrap_or(false));
                tool_calls.push(json!({
                    "id": tc.get("id").cloned().unwrap_or(JsonValue::Null),
                    "type": tc.get("type").cloned().unwrap_or(JsonValue::Null),
                    "function": {
                        "name": tc.get("function").and_then(|f| f.get("name")).cloned().unwrap_or(JsonValue::Null),
                        "arguments": tc.get("function").and_then(|f| f.get("arguments")).cloned().unwrap_or(JsonValue::Null),
                    },
                }));
            }
        }

        debug_log!("[CURSOR BUFFER] Final toolCalls count: {}", tool_calls.len());

        let mut message = json!({
            "role": "assistant",
            "content": if final_content.is_empty() { JsonValue::Null } else { JsonValue::String(final_content.clone()) },
        });
        if !tool_calls.is_empty() {
            message["tool_calls"] = JsonValue::Array(tool_calls.clone());
        }

        let usage = estimate_usage(Some(body), final_content.len() as i64, FORMATS::OPENAI);

        let completion = json!({
            "id": response_id,
            "object": "chat.completion",
            "created": created,
            "model": model,
            "choices": [{
                "index": 0,
                "message": message,
                "finish_reason": if tool_calls.is_empty() { "stop" } else { "tool_calls" },
            }],
            "usage": usage,
        });

        build_response(200, &[("Content-Type", "application/json")], serde_json::to_vec(&completion).unwrap_or_default())
    }

    /// `transformProtobufToSSE(buffer, model, body)` asal.
    pub fn transform_protobuf_to_sse(&self, buffer: &[u8], model: &str, body: &JsonValue) -> reqwest::Response {
        let response_id = format!("chatcmpl-cursor-{}", now_ms());
        let created = (now_ms() / 1000) as i64;
        let response_id_v = JsonValue::String(response_id.clone());
        let created_v = JsonValue::Number(created.into());
        let model_v = JsonValue::String(model.to_string());

        let mut chunks: Vec<String> = Vec::new();
        let mut offset: usize = 0;
        let mut total_content = String::new();
        let mut total_thinking = String::new();
        let mut emitted_composer_thinking_content_length: usize = 0;
        // toolCalls: urutan finalisasi; toolCallsMap: id -> tc (+index)
        let mut tool_calls: Vec<JsonValue> = Vec::new();
        let mut tool_calls_map: Vec<(String, JsonValue)> = Vec::new();
        let mut finalized_ids: HashSet<String> = HashSet::new();
        let mut emitted_tool_call_ids: HashSet<String> = HashSet::new();
        let mut frame_count: usize = 0;

        debug_log!("[CURSOR BUFFER SSE] Total length: {} bytes", buffer.len());

        while offset < buffer.len() {
            let frame = read_cursor_frame(buffer, offset, frame_count, " SSE");
            if frame.status == "done" {
                break;
            }
            offset = frame.offset;
            frame_count += 1;
            if frame.status == "skip" {
                continue;
            }
            let payload = &frame.payload;

            // Check for JSON error frames (byte-guard: only decode if starts with '{')
            if !payload.is_empty() && payload[0] == 0x7b {
                let text = String::from_utf8_lossy(payload).to_string();
                if text.contains("\"error\"") {
                    let has_content = !chunks.is_empty() || !total_content.is_empty() || !tool_calls_map.is_empty();
                    debug_log!("[CURSOR BUFFER SSE] Error frame (hasContent={has_content}): {}", text.chars().take(500).collect::<String>());
                    if has_content {
                        break;
                    }
                    let parsed: JsonValue = serde_json::from_str(&text).unwrap_or(JsonValue::Null);
                    let (status, value) = create_error_response(&parsed);
                    return json_body_response(status, &value);
                }
            }

            let result = extract_text_from_response(payload);
            debug_log!("[CURSOR DECODED SSE] Frame {frame_count}: {result:?}");

            if let Some(err_msg) = &result.error {
                let has_content = !chunks.is_empty() || !total_content.is_empty() || !tool_calls_map.is_empty();
                debug_log!("[CURSOR BUFFER SSE] Decoded error (hasContent={has_content}): {err_msg}");
                if has_content {
                    break;
                }
                return json_body_response(
                    429,
                    &json!({
                        "error": {
                            "message": err_msg,
                            "type": "rate_limit_error",
                            "code": "rate_limited",
                        }
                    }),
                );
            }

            if let Some(tc) = &result.tool_call {
                let tc_id = tc.get("id").and_then(JsonValue::as_str).unwrap_or("").to_string();
                let tc_name = tc
                    .get("function")
                    .and_then(|f| f.get("name"))
                    .and_then(JsonValue::as_str)
                    .unwrap_or("")
                    .to_string();
                let tc_args = tc
                    .get("function")
                    .and_then(|f| f.get("arguments"))
                    .and_then(JsonValue::as_str)
                    .unwrap_or("")
                    .to_string();
                let tc_is_last = tc.get("isLast").and_then(JsonValue::as_bool).unwrap_or(false);

                if chunks.is_empty() {
                    chunks.push(chat_chunk_sse(
                        &response_id_v,
                        &created_v,
                        &model_v,
                        &json!({ "role": "assistant", "content": "" }),
                        None,
                    ));
                }

                if let Some((_, existing)) = tool_calls_map.iter_mut().find(|(id, _)| *id == tc_id) {
                    let existing_index = existing.get("index").and_then(JsonValue::as_i64).unwrap_or(0);
                    let cur_args = existing
                        .get("function")
                        .and_then(|f| f.get("arguments"))
                        .and_then(JsonValue::as_str)
                        .unwrap_or("")
                        .to_string();
                    if let Some(fobj) = existing.get_mut("function").and_then(JsonValue::as_object_mut) {
                        fobj.insert("arguments".to_string(), JsonValue::String(format!("{cur_args}{tc_args}")));
                    }
                    if let Some(obj) = existing.as_object_mut() {
                        obj.insert("isLast".to_string(), JsonValue::Bool(tc_is_last));
                    }

                    // Stream the delta arguments
                    if !tc_args.is_empty() {
                        emitted_tool_call_ids.insert(tc_id.clone());
                        chunks.push(chat_chunk_sse(
                            &response_id_v,
                            &created_v,
                            &model_v,
                            &json!({
                                "tool_calls": [{
                                    "index": existing_index,
                                    "id": tc_id,
                                    "type": "function",
                                    "function": { "name": tc_name, "arguments": tc_args },
                                }],
                            }),
                            None,
                        ));
                    }
                } else {
                    // New tool call - assign index and add to map
                    let tool_call_index = tool_calls.len() as i64;
                    finalized_ids.insert(tc_id.clone());
                    let mut stored = tc.clone();
                    if let Some(obj) = stored.as_object_mut() {
                        obj.insert("index".to_string(), JsonValue::Number(tool_call_index.into()));
                    }
                    tool_calls.push(stored.clone());
                    tool_calls_map.push((tc_id.clone(), stored));

                    // Stream initial tool call with name
                    emitted_tool_call_ids.insert(tc_id.clone());
                    chunks.push(chat_chunk_sse(
                        &response_id_v,
                        &created_v,
                        &model_v,
                        &json!({
                            "tool_calls": [{
                                "index": tool_call_index,
                                "id": tc_id,
                                "type": "function",
                                "function": { "name": tc_name, "arguments": tc_args },
                            }],
                        }),
                        None,
                    ));
                }
            }

            if let Some(text) = &result.text {
                total_content.push_str(text);
                let delta = if chunks.is_empty() && tool_calls.is_empty() {
                    json!({ "role": "assistant", "content": text })
                } else {
                    json!({ "content": text })
                };
                chunks.push(chat_chunk_sse(&response_id_v, &created_v, &model_v, &delta, None));
            }

            if is_composer_model(model) {
                if let Some(thinking) = &result.thinking {
                    total_thinking.push_str(thinking);
                    let visible_content = visible_composer_content_from_thinking(&total_thinking);
                    if visible_content.len() > emitted_composer_thinking_content_length {
                        // Byte-offset slice persis JS (string slice UTF-16);
                        // dipertahankan apa adanya (thinking umumnya ASCII).
                        let delta_content = visible_content[emitted_composer_thinking_content_length..].to_string();
                        emitted_composer_thinking_content_length = visible_content.len();
                        total_content.push_str(&delta_content);
                        let delta = if chunks.is_empty() && tool_calls.is_empty() {
                            json!({ "role": "assistant", "content": delta_content })
                        } else {
                            json!({ "content": delta_content })
                        };
                        chunks.push(chat_chunk_sse(&response_id_v, &created_v, &model_v, &delta, None));
                    }
                }
            }
        }

        debug_log!("[CURSOR BUFFER SSE] Parsed {frame_count} frames, toolCallsMap size: {}, toolCalls array: {}", tool_calls_map.len(), tool_calls.len());

        // Finalize all remaining tool calls in map (stream may have ended without isLast=true)
        for (id, tc) in &tool_calls_map {
            if !finalized_ids.contains(id) {
                debug_log!("[CURSOR BUFFER SSE] Finalizing incomplete tool call: {id}, isLast={}", tc.get("isLast").and_then(JsonValue::as_bool).unwrap_or(false));
                let tool_call_index = tool_calls.len() as i64;
                tool_calls.push(json!({
                    "id": tc.get("id").cloned().unwrap_or(JsonValue::Null),
                    "type": tc.get("type").cloned().unwrap_or(JsonValue::Null),
                    "index": tool_call_index,
                    "function": {
                        "name": tc.get("function").and_then(|f| f.get("name")).cloned().unwrap_or(JsonValue::Null),
                        "arguments": tc.get("function").and_then(|f| f.get("arguments")).cloned().unwrap_or(JsonValue::Null),
                    },
                }));

                // Emit SSE chunk for the finalized tool call if not already emitted
                if !emitted_tool_call_ids.contains(id) {
                    chunks.push(chat_chunk_sse(
                        &response_id_v,
                        &created_v,
                        &model_v,
                        &json!({
                            "tool_calls": [{
                                "index": tool_call_index,
                                "id": tc.get("id").cloned().unwrap_or(JsonValue::Null),
                                "type": "function",
                                "function": {
                                    "name": tc.get("function").and_then(|f| f.get("name")).cloned().unwrap_or(JsonValue::Null),
                                    "arguments": tc.get("function").and_then(|f| f.get("arguments")).cloned().unwrap_or(JsonValue::Null),
                                },
                            }],
                        }),
                        None,
                    ));
                }
            }
        }

        if chunks.is_empty() && tool_calls.is_empty() {
            chunks.push(chat_chunk_sse(
                &response_id_v,
                &created_v,
                &model_v,
                &json!({ "role": "assistant", "content": "" }),
                None,
            ));
        }

        let usage = estimate_usage(Some(body), total_content.len() as i64, FORMATS::OPENAI);

        let final_frame = json!({
            "id": response_id,
            "object": "chat.completion.chunk",
            "created": created,
            "model": model,
            "choices": [{
                "index": 0,
                "delta": {},
                "finish_reason": if tool_calls.is_empty() { "stop" } else { "tool_calls" },
            }],
            "usage": usage,
        });
        // Key order persis JS: id, object, created, model, choices, usage
        // (serde_json tanpa preserve_order mengurutkan abjad — dibangun
        // manual seperti sse.rs::frame_to_sse_ordered).
        let ser = |v: &JsonValue| serde_json::to_string(v).unwrap_or_else(|_| "null".to_string());
        let choices_v = final_frame.get("choices").cloned().unwrap_or(JsonValue::Null);
        let final_frame_ordered = format!(
            "{{\"id\":{},\"object\":{},\"created\":{},\"model\":{},\"choices\":{},\"usage\":{}}}",
            ser(&final_frame.get("id").cloned().unwrap_or(JsonValue::Null)),
            ser(&final_frame.get("object").cloned().unwrap_or(JsonValue::Null)),
            ser(&final_frame.get("created").cloned().unwrap_or(JsonValue::Null)),
            ser(&final_frame.get("model").cloned().unwrap_or(JsonValue::Null)),
            ser(&choices_v),
            ser(&final_frame.get("usage").cloned().unwrap_or(JsonValue::Null)),
        );
        chunks.push(format!("data: {final_frame_ordered}\n\n"));
        chunks.push(SSE_DONE.to_string());

        let body_text = chunks.join("");
        let mut builder = axum::http::Response::builder().status(200);
        for (name, value) in SSE_HEADERS {
            builder = builder.header(*name, *value);
        }
        reqwest::Response::from(builder.body(axum::body::Bytes::from(body_text)).expect("valid response builder"))
    }

    /// `refreshCredentials(credentials, log)` asal.
    ///
    /// Mengadaptasi signature Rust `refresh_cursor_session(refresh_token,
    /// dpop_jwk, token_url, now_ms, send)` — lihat header modul. JS
    /// mengembalikan `{accessToken, refreshToken, expiresIn}` (camelCase)
    /// atau `null` bila gagal; di sini `Some(json!({camelCase}))` / `None`.
    /// `providerSpecificData` tidak disentuh (JS: leave untouched).
    pub async fn refresh_credentials(&self, credentials: &JsonValue) -> Option<JsonValue> {
        let psd = credentials.get("providerSpecificData").cloned().unwrap_or(JsonValue::Null);
        let refresh_token = credentials.get("refreshToken").and_then(JsonValue::as_str).map(str::to_string);
        let dpop_jwk = psd.get("dpopJwk").cloned();
        let connection_proxy_url = psd
            .get("connectionProxyUrl")
            .and_then(JsonValue::as_str)
            .filter(|s| !s.is_empty())
            .map(str::to_string);

        let proxy_options: Option<ProxyOptions> = connection_proxy_url.as_ref().map(|url| {
            let mut opts = ProxyOptions::default();
            opts.connection_proxy_enabled = psd
                .get("connectionProxyEnabled")
                .and_then(JsonValue::as_bool)
                .map(|b| b != false)
                .unwrap_or(true);
            opts.connection_proxy_url = Some(url.clone());
            opts.connection_no_proxy = psd
                .get("connectionNoProxy")
                .and_then(JsonValue::as_str)
                .filter(|s| !s.is_empty())
                .map(str::to_string);
            opts.strict_proxy = psd.get("strictProxy").and_then(JsonValue::as_bool).unwrap_or(false);
            opts
        });

        let refreshed = refresh_cursor_session(
            refresh_token.as_deref(),
            dpop_jwk.as_ref(),
            None,
            now_ms(),
            move |url: String, headers: Vec<(String, String)>, body: String| {
                let proxy_options = proxy_options.clone();
                async move {
                    let mut hdrs = Headers::new();
                    for (k, v) in headers {
                        hdrs.set(&k, &v);
                    }
                    let options = ProxyAwareFetchOptions {
                        method: Some("POST".to_string()),
                        headers: hdrs,
                        body: Some(body.into_bytes()),
                        ..Default::default()
                    };
                    let response = proxy_aware_fetch(&url, &options, proxy_options.as_ref())
                        .await
                        .map_err(|e| e)?;
                    let status = response.status().as_u16();
                    let text = response
                        .text()
                        .await
                        .map_err(|e| format!("read refresh response: {e}"))?;
                    let value: JsonValue = serde_json::from_str(&text).unwrap_or(JsonValue::Null);
                    Ok::<(u16, JsonValue), String>((status, value))
                }
            },
        )
        .await;

        match refreshed {
            Ok(Some(session)) => {
                if session.access_token.is_empty() {
                    return None;
                }
                // Leave providerSpecificData untouched. It holds the DPoP key, and the
                // request-time proxy fields must not be written back onto the connection.
                Some(json!({
                    "accessToken": session.access_token,
                    "refreshToken": session.refresh_token,
                    "expiresIn": session.expires_in,
                }))
            }
            Ok(None) => None,
            Err(e) => {
                tracing::warn!(target: "CURSOR", "session refresh failed: {e}");
                None
            }
        }
    }
}

impl ChatExecutor for CursorExecutor {
    async fn execute_streaming(
        &self,
        req: crate::open_sse_handlers::chat_core::ExecutorRequest,
    ) -> Result<reqwest::Response, String> {
        self.execute_common(&req).await
    }

    async fn execute_json(
        &self,
        req: crate::open_sse_handlers::chat_core::ExecutorRequest,
    ) -> Result<reqwest::Response, String> {
        self.execute_common(&req).await
    }
}

pub fn module_name() -> &'static str {
    "open-sse/executors/cursor.js"
}

#[cfg(test)]
mod tests {
    use super::*;

    // Satu self-check murni (tanpa jaringan): tailOnly + isAgentCapable +
    // buildAgentRunFrame shape. Jalankan via harness koordinator.
    #[test]
    fn pure_helpers_shape() {
        // isAgentCapableRequest: pesan teks saja -> true; ada image part -> false.
        let text_body = json!({"messages": [{"role": "user", "content": "hi"}]});
        assert!(is_agent_capable_request(&text_body));
        let image_body = json!({"messages": [{"role": "user", "content": [
            {"type": "text", "text": "hi"},
            {"type": "image_url", "image_url": {"url": "data:image/png;base64,AA=="}},
        ]}]});
        assert!(!is_agent_capable_request(&image_body));
        let empty_body = json!({"messages": []});
        assert!(!is_agent_capable_request(&empty_body));

        // tailOnlyCursorMessages: system non-[9router] dipertahankan, note disisipkan.
        let messages = vec![
            json!({"role": "system", "content": "sys"}),
            json!({"role": "user", "content": "u1"}),
            json!({"role": "assistant", "content": "a1"}),
            json!({"role": "user", "content": "u2"}),
        ];
        let tail = tail_only_cursor_messages(&messages);
        assert_eq!(tail.len(), 4);
        assert_eq!(tail[0]["content"], json!("sys"));
        assert!(tail[1]["content"].as_str().unwrap_or("").contains("[9router] Long session: 4 messages"));
        assert_eq!(tail[3]["content"], json!("u2"));

        // buildAgentRunFrame: frame connect valid (flags 0, length cocok).
        let frame = build_agent_run_frame(&messages, "gpt-5", &[], None).expect("frame");
        assert_eq!(frame[0], 0x00);
        let length = u32::from_be_bytes([frame[1], frame[2], frame[3], frame[4]]) as usize;
        assert_eq!(length, frame.len() - 5);
        let fields = decode_message(&frame[5..]);
        assert!(fields.contains_key(&1));
    }

    #[test]
    fn decompress_payload_raw_deflate_round_trip() {
        use std::io::Write;
        let original = b"cursor raw deflate payload";
        let mut enc =
            flate2::write::DeflateEncoder::new(Vec::new(), flate2::Compression::default());
        enc.write_all(original).unwrap();
        let compressed = enc.finish().unwrap();
        // Rantai fallback: gunzip/inflate gagal, inflate_raw memulihkan.
        assert_eq!(
            decompress_payload(&compressed, compress_flag::TRAILER),
            original.to_vec()
        );
        assert_eq!(
            decompress_payload(&compressed, compress_flag::GZIP_TRAILER),
            original.to_vec()
        );
        // Semua gagal -> payload mentah dipertahankan.
        let junk = b"not compressed at all!!!";
        assert_eq!(
            decompress_payload(junk, compress_flag::GZIP),
            junk.to_vec()
        );
    }
}
