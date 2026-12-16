//! Port dari 9router `open-sse/executors/grok-web.js` (617 baris).
//!
//! `GrokWebExecutor extends BaseExecutor("grok-web", PROVIDERS["grok-web"])`.
//! Seluruh routing tabel model asal (`MODEL_MAP`) mengarah ke satu
//! `modelName` yang masih diterima endpoint `conversations/new`
//! (`grok-4-1-thinking-1129`) dengan `modelMode` berbeda per nama model.
//!
//! ponytail (TLS fail-closed — inti slice ini): fetch upstream asal lewat
//! `grokTlsFetch` (wreq-js Chrome TLS). Di Rust, client TLS-impersonation
//! itu tidak punya padanan dan `services/grokTlsClient.rs` SELALU
//! mengembalikan `GrokTlsUnavailableError` fail-closed (lihat file itu);
//! executor ini memakai error itu persis seperti asal: HTTP 503
//! `configuration_error` / `TLS_CLIENT_UNAVAILABLE` dengan pesan error.
//! Tidak ada fetch reqwest biasa sebagai pengganti diam-diam. Upgrade
//! path terpusat di `grok_tls_fetch`.
//!
//! ponytail (bentuk respons): asal mengembalikan
//! `{ response, url, headers, transformedBody }` di semua cabang; kontrak
//! `ChatExecutor` port hanya membawa `reqwest::Response`. Cabang 400 di
//! asal mengembalikan `headers: {}` — response JSON-nya sama persis;
//! cabang sukses memakai `SSE_HEADERS_NO_BUFFER` / JSON persis asal.
//! `generateMedia` asal melempar `Error` untuk semua kegagalan; di sini
//! mengembalikan `Err(String)` dengan pesan verbatim yang sama.
//!
//! ponytail (`thinkOpened`): flag ini tidak pernah di-set `true` di asal
//! (hanya `let thinkOpened = false` dan cabang baca-nya) — cabang
//! `thinking` di `extract_content` adalah dead code asal; dipertahankan
//! persis (flag tetap false) agar tidak mengarang perilaku thinking yang
//! tidak pernah aktif di JS.
//!
//! ponytail (`signal`/`log`): AbortSignal JS kini dibawa sebagai
//! `Option<CancellationToken>` dari `req.abort` (clone di trait) dan
//! dipoll di kepala loop streaming/non-streaming jalur chat
//! `execute_common` + kepala loop iterasi `generate_media`;
//! `None` = perilaku lama. Loop framing sinkron
//! (`GrokNdjsonReader::feed`, `strip_tool_call_markup`) tidak dipoll —
//! abort terlihat pada cek loop pemanggilnya. `log` JS diganti
//! `tracing` target `"GROK-WEB"` persis asal. Regex asal
//! direplikasi manual (tanpa crate regex): `/^\d{1,2}:\d{1,2}$/` di
//! `build_grok_video_payload`, `/\.mp4(\?|#|$)/i` dan pemangkasan
//! `<tool_call>...</tool_call>` di non-streaming.
//!
//! ponytail (`AbortSignal.timeout`): timeout asal per-call diteruskan ke
//! `GrokTlsFetchOptions.timeout_ms` agar permukaan sama; karena
//! `grok_tls_fetch` fail-closed sebelum jaringan, nilai itu belum
//! dipakai.
//!
//! Mapping nama: `buildGrokVideoPayload -> build_grok_video_payload`,
//! `findGrokVideoUrl -> find_grok_video_url`, `randomString ->
//! random_string`, `generateStatsigId -> generate_statsig_id`,
//! `randomHex -> random_hex`, `parseOpenAIMessages ->
//! parse_openai_messages`, `readGrokNdjsonEvents -> GrokNdjsonReader`,
//! `extractContent -> ExtractState`, `buildStreamingResponse ->
//! build_streaming_body`, `buildNonStreamingResponse ->
//! build_non_streaming_response`, `generateMedia -> generate_media`.
//! Konstanta `MODEL_MAP`, `GROK_CHAT_API`, `IMAGE_TURN_TIMEOUT_MS`,
//! `GROK_VIDEO_RESOLUTION`, `VIDEO_TURN_TIMEOUT_MS` tetap nama asal
//! (MODEL_MAP sebagai slice `&[(&str, ModelInfo)]`).
//!
//! Keamanan: cookie grok (`sso`/`sso-rw`/`cf_clearance`/`__cf_bm` dari
//! `credentials.apiKey`) hanya masuk header Cookie; tidak pernah masuk
//! log/tracing/error text. Log hanya prefix/provider/status/panjang
//! query persis asal.

#![allow(dead_code)]

use std::time::{SystemTime, UNIX_EPOCH};

use base64::{engine::general_purpose::STANDARD as BASE64_STANDARD, Engine as _};
use futures_util::StreamExt;
use serde_json::{json, Map, Value as JsonValue};

use super::base::{credential_str, BaseExecutor, Headers};
use super::default_executor::registry_value_to_json;
use super::grok_web_tools::{
    build_grok_message, build_tool_registry, has_open_tool_call_markup, map_native_tool_card,
    parse_client_tool_call_markup, ToolRegistry,
};
use super::open_sse_services_grok_tls_client as grok_tls;
use super::open_sse_utils_sse_constants::{SSE_DONE, SSE_HEADERS_NO_BUFFER};
use super::open_sse_utils_web_cookie_auth::build_grok_cookie_header;
use super::open_sse_utils_zstd_compat::ACCEPT_ENCODING;

/// `IMAGE_TURN_TIMEOUT_MS` asal.
pub const IMAGE_TURN_TIMEOUT_MS: u64 = 170_000;
/// `VIDEO_TURN_TIMEOUT_MS` asal.
pub const VIDEO_TURN_TIMEOUT_MS: u64 = 300_000;
/// `GROK_VIDEO_RESOLUTION` asal.
pub const GROK_VIDEO_RESOLUTION: &str = "480p";

/// Satu entri `MODEL_MAP` asal: `{ grokModel, modelMode, isThinking }`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ModelInfo {
    pub grok_model: &'static str,
    pub model_mode: &'static str,
    pub is_thinking: bool,
}

/// `MODEL_MAP` asal — semua entri mengarah ke `grok-4-1-thinking-1129`.
pub const MODEL_MAP: &[(&str, ModelInfo)] = &[
    ("grok-3", ModelInfo { grok_model: "grok-4-1-thinking-1129", model_mode: "MODEL_MODE_FAST", is_thinking: false }),
    ("grok-3-mini", ModelInfo { grok_model: "grok-4-1-thinking-1129", model_mode: "MODEL_MODE_GROK_4_1_MINI_THINKING", is_thinking: true }),
    ("grok-3-thinking", ModelInfo { grok_model: "grok-4-1-thinking-1129", model_mode: "MODEL_MODE_GROK_4_1_THINKING", is_thinking: true }),
    ("grok-4", ModelInfo { grok_model: "grok-4-1-thinking-1129", model_mode: "MODEL_MODE_FAST", is_thinking: false }),
    ("grok-4-mini", ModelInfo { grok_model: "grok-4-1-thinking-1129", model_mode: "MODEL_MODE_GROK_4_1_MINI_THINKING", is_thinking: true }),
    ("grok-4-thinking", ModelInfo { grok_model: "grok-4-1-thinking-1129", model_mode: "MODEL_MODE_GROK_4_1_THINKING", is_thinking: true }),
    ("grok-4-heavy", ModelInfo { grok_model: "grok-4-1-thinking-1129", model_mode: "MODEL_MODE_EXPERT", is_thinking: true }),
    ("grok-4.1-mini", ModelInfo { grok_model: "grok-4-1-thinking-1129", model_mode: "MODEL_MODE_GROK_4_1_MINI_THINKING", is_thinking: true }),
    ("grok-4.1-fast", ModelInfo { grok_model: "grok-4-1-thinking-1129", model_mode: "MODEL_MODE_FAST", is_thinking: false }),
    ("grok-4.1-expert", ModelInfo { grok_model: "grok-4-1-thinking-1129", model_mode: "MODEL_MODE_EXPERT", is_thinking: true }),
    ("grok-4.1-thinking", ModelInfo { grok_model: "grok-4-1-thinking-1129", model_mode: "MODEL_MODE_GROK_4_1_THINKING", is_thinking: true }),
    ("grok-4.2", ModelInfo { grok_model: "grok-4-1-thinking-1129", model_mode: "MODEL_MODE_GROK_420", is_thinking: false }),
    ("grok-4.20", ModelInfo { grok_model: "grok-4-1-thinking-1129", model_mode: "MODEL_MODE_GROK_420", is_thinking: false }),
    ("grok-4.20-beta", ModelInfo { grok_model: "grok-4-1-thinking-1129", model_mode: "MODEL_MODE_GROK_420", is_thinking: false }),
];

/// `true` bila token abort klien sudah ter-cancel; `None` = tidak pernah
/// abort (perilaku lama persis).
fn is_aborted(abort: &Option<tokio_util::sync::CancellationToken>) -> bool {
    abort.as_ref().is_some_and(|t| t.is_cancelled())
}

fn model_map_get(model: &str) -> Option<ModelInfo> {
    MODEL_MAP.iter().find(|(k, _)| *k == model).map(|(_, v)| *v)
}

/// `GROK_CHAT_API` asal = `PROVIDERS["grok-web"].baseUrl`, dibaca dari
/// registry (entry `grok-web.rs` transport.baseUrl =
/// `https://grok.com/rest/app-chat/conversations/new`) — bukan hardcode.
pub fn grok_chat_api() -> String {
    crate::registry::by_id("grok-web")
        .and_then(|d| d.transport_base_url())
        .map(str::to_string)
        .unwrap_or_else(|| "https://grok.com/rest/app-chat/conversations/new".to_string())
}

/// `/^\d{1,2}:\d{1,2}$/.test(String(size || ""))` asal (manual).
fn is_size_ratio(size: Option<&str>) -> bool {
    let Some(s) = size else { return false };
    let Some((a, b)) = s.split_once(':') else {
        return false;
    };
    !a.is_empty()
        && a.len() <= 2
        && a.bytes().all(|c| c.is_ascii_digit())
        && !b.is_empty()
        && b.len() <= 2
        && b.bytes().all(|c| c.is_ascii_digit())
}

/// `buildGrokVideoPayload({ prompt, size, duration })` asal — keys/nilai
/// verbatim. `duration` JS: `Number(duration)` finite & >0 ? Number : 6;
/// nilai kos/kosong/absen/non-number mengarah ke 6 persis asal.
pub fn build_grok_video_payload(
    prompt: &str,
    size: Option<&str>,
    duration: Option<&JsonValue>,
) -> JsonValue {
    let aspect_ratio: &str = if is_size_ratio(size) {
        size.unwrap_or("")
    } else {
        "16:9"
    };
    let duration_num: f64 = match duration {
        Some(v) => js_number(v).unwrap_or(f64::NAN),
        None => f64::NAN,
    };
    let secs: JsonValue = if duration_num.is_finite() && duration_num > 0.0 {
        js_number_value(duration_num)
    } else {
        json!(6)
    };
    json!({
        "modelName": "imagine-video-gen",
        "message": format!("{prompt} --mode=custom"),
        "enableImageStreaming": true,
        "enableSideBySide": true,
        "sendFinalMetadata": true,
        "responseMetadata": { "experiments": [], "modelConfigOverride": { "modelMap": {} } },
        "mediaGenInput": {
            "textToVideo": {
                "prompt": prompt,
                "aspectRatio": aspect_ratio,
                "duration": secs,
                "resolutionName": GROK_VIDEO_RESOLUTION,
            },
        },
        "kind": "CONVERSATION_KIND_IMAGINE",
    })
}

/// JS `Number(value)` untuk nilai JSON: number -> f64, string numerik ->
/// parse, bool -> 1/0, null/undefined/array/object -> NaN (kecuali
/// `Number([])`=0 dan `Number([n])`; pemanggil media mengirim number/
/// string/absen, jadi jalur array tidak teramati — diperlakukan NaN).
fn js_number(value: &JsonValue) -> Option<f64> {
    match value {
        JsonValue::Number(n) => n.as_f64(),
        JsonValue::String(s) => {
            let t = s.trim();
            if t.is_empty() {
                Some(0.0)
            } else {
                t.parse::<f64>().ok()
            }
        }
        JsonValue::Bool(b) => Some(if *b { 1.0 } else { 0.0 }),
        _ => None,
    }
}

/// Serialisasi number JS ke JSON: integer tampil tanpa `.0`
/// (`JSON.stringify(6)` -> `6`); pecahan via shortest round-trip serde.
fn js_number_value(n: f64) -> JsonValue {
    if n.fract() == 0.0 && n.abs() <= (i64::MAX as f64) {
        json!(n as i64)
    } else {
        serde_json::Number::from_f64(n).map(JsonValue::Number).unwrap_or(JsonValue::Null)
    }
}

/// `findGrokVideoUrl(text)` asal: deep-scan NDJSON per baris `{...}`;
/// kumpulkan string yang cocok `/\.mp4(\?|#|$)/i` (maks 9 karena guard
/// `found.length > 8` berhenti di entri ke-9), parse stringified JSON
/// `{...}`/`[...]` rekursif; kembalikan yang TERAKHIR atau null.
pub fn find_grok_video_url(text: &str) -> Option<String> {
    let mut found: Vec<String> = Vec::new();
    for line in text.split('\n') {
        let trimmed = line.trim();
        if !trimmed.starts_with('{') {
            continue;
        }
        if let Ok(value) = serde_json::from_str::<JsonValue>(trimmed) {
            visit_video_value(&value, &mut found);
        }
    }
    found.into_iter().last()
}

fn visit_video_value(value: &JsonValue, found: &mut Vec<String>) {
    if found.len() > 8 {
        return;
    }
    match value {
        JsonValue::String(s) => {
            if is_mp4_string(s) {
                found.push(s.clone());
                return;
            }
            let trimmed = s.trim();
            if trimmed.starts_with('{') || trimmed.starts_with('[') {
                if let Ok(inner) = serde_json::from_str::<JsonValue>(trimmed) {
                    visit_video_value(&inner, found);
                }
            }
        }
        JsonValue::Array(items) => {
            for item in items {
                visit_video_value(item, found);
            }
        }
        JsonValue::Object(obj) => {
            for v in obj.values() {
                visit_video_value(v, found);
            }
        }
        _ => {}
    }
}

/// `/\.mp4(\?|#|$)/i.test(value)` manual (case-insensitive).
fn is_mp4_string(s: &str) -> bool {
    let bytes = s.as_bytes();
    if bytes.len() < 4 {
        return false;
    }
    let mut i = 0;
    while i + 3 < bytes.len() {
        if bytes[i] == b'.'
            && bytes[i + 1].eq_ignore_ascii_case(&b'm')
            && bytes[i + 2].eq_ignore_ascii_case(&b'p')
            && bytes[i + 3].eq_ignore_ascii_case(&b'4')
        {
            let after = i + 4;
            return after >= bytes.len() || bytes[after] == b'?' || bytes[after] == b'#';
        }
        i += 1;
    }
    false
}

// --- util kecil asal ---

const RANDOM_CHARS_ALPHA: &[u8] = b"abcdefghijklmnopqrstuvwxyz";
const RANDOM_CHARS_ALNUM: &[u8] = b"abcdefghijklmnopqrstuvwxyz0123456789";

/// `randomString(length, alphanumeric)` asal; `Math.random` ->
/// `uuid` v4 bytes (crate sudah ada di Cargo.toml; `getrandom` 0.3
/// tidak mengekspor fn `getrandom()`).
pub fn random_string(length: usize, alphanumeric: bool) -> String {
    let chars: &[u8] = if alphanumeric {
        RANDOM_CHARS_ALNUM
    } else {
        RANDOM_CHARS_ALPHA
    };
    let mut buf = vec![0u8; length];
    fill_random_bytes(&mut buf);
    buf.iter()
        .map(|b| chars[(*b as usize) % chars.len()] as char)
        .collect()
}

/// `generateStatsigId()` asal: `btoa(msg)` — standard base64 engine.
pub fn generate_statsig_id() -> String {
    let msg = if thread_rng_coin() {
        format!(
            "x1:TypeError: Cannot read properties of null (reading 'children[\"{}\"]')",
            random_string(5, true)
        )
    } else {
        format!(
            "x1:TypeError: Cannot read properties of undefined (reading '{}')",
            random_string(10, false)
        )
    };
    BASE64_STANDARD.encode(msg.as_bytes())
}

/// Satu byte acak untuk cabang 50/50 `Math.random() < 0.5` asal.
fn thread_rng_coin() -> bool {
    let mut b = [0u8; 1];
    fill_random_bytes(&mut b);
    b[0] % 2 == 0
}

/// `crypto.getRandomValues` / `Math.random` asal -> byte UUID v4.
fn fill_random_bytes(buf: &mut [u8]) {
    if buf.is_empty() {
        return;
    }
    let mut filled = 0;
    while filled < buf.len() {
        let bytes = uuid::Uuid::new_v4().into_bytes();
        let take = (buf.len() - filled).min(bytes.len());
        buf[filled..filled + take].copy_from_slice(&bytes[..take]);
        filled += take;
    }
}

/// `randomHex(bytes)` asal: `crypto.getRandomValues` -> UUID v4 bytes,
/// output hex lowercase dua char per byte.
pub fn random_hex(bytes: usize) -> String {
    let mut buf = vec![0u8; bytes];
    fill_random_bytes(&mut buf);
    let mut out = String::with_capacity(bytes * 2);
    for b in &buf {
        out.push_str(&format!("{b:02x}"));
    }
    out
}

/// `parseOpenAIMessages(messages)` asal (non-tool registry path):
/// string content apa adanya; array content hanya part `type==="text"`
/// di-join `String(c.text || "")` dengan spasi; pesan kosong dibuang;
/// semua kecuali user TERAKHIR diprefix `${role}: `; join `"\n\n"`.
/// `role` asal `String(msg.role || "user")`, `developer` -> `system`.
pub fn parse_openai_messages(messages: &[JsonValue]) -> String {
    let mut extracted: Vec<(String, String)> = Vec::new();
    for msg in messages {
        let mut role = js_truthy_str(msg.get("role")).unwrap_or_else(|| "user".to_string());
        if role == "developer" {
            role = "system".to_string();
        }
        let content = openai_message_content(msg);
        if content.trim().is_empty() {
            continue;
        }
        extracted.push((role, content));
    }

    let mut last_user_idx: i64 = -1;
    for i in (0..extracted.len()).rev() {
        if extracted[i].0 == "user" {
            last_user_idx = i as i64;
            break;
        }
    }

    let parts: Vec<String> = extracted
        .into_iter()
        .enumerate()
        .map(|(i, (role, text))| {
            if i as i64 == last_user_idx {
                text
            } else {
                format!("{role}: {text}")
            }
        })
        .collect();
    parts.join("\n\n")
}

fn openai_message_content(msg: &JsonValue) -> String {
    match msg.get("content") {
        Some(JsonValue::String(s)) => s.clone(),
        Some(JsonValue::Array(parts)) => parts
            .iter()
            .filter(|c| c.get("type").and_then(JsonValue::as_str) == Some("text"))
            .map(|c| match c.get("text") {
                Some(v) if js_truthy_value(v) => js_string_value(v),
                _ => String::new(),
            })
            .collect::<Vec<_>>()
            .join(" "),
        _ => String::new(),
    }
}

/// JS `String(msg.role || "user")`: nilai falsy (null/absen/false/0/"")
/// -> `"user"`; truthy non-string di-stringify.
fn js_truthy_str(value: Option<&JsonValue>) -> Option<String> {
    match value {
        Some(v) if js_truthy_value(v) => Some(js_string_value(v)),
        _ => None,
    }
}

/// JS truthiness untuk nilai JSON (`""`/`0`/`false`/`null` falsy).
fn js_truthy_value(value: &JsonValue) -> bool {
    match value {
        JsonValue::Null => false,
        JsonValue::Bool(b) => *b,
        JsonValue::Number(n) => n.as_f64().map(|f| f != 0.0).unwrap_or(false),
        JsonValue::String(s) => !s.is_empty(),
        _ => true,
    }
}

/// JS `String(value)` untuk nilai JSON yang teramati di jalur ini
/// (string/number/bool); object/array via JSON.stringify padanan.
fn js_string_value(value: &JsonValue) -> String {
    match value {
        JsonValue::String(s) => s.clone(),
        JsonValue::Number(n) => n.to_string(),
        JsonValue::Bool(b) => b.to_string(),
        JsonValue::Null => "null".to_string(),
        other => serde_json::to_string(other).unwrap_or_default(),
    }
}

// --- NDJSON reader (readGrokNdjsonEvents) ---

/// State framing `readGrokNdjsonEvents` asal: buffer teks + sisa byte
/// UTF-8 tak lengkap. `feed` mengembalikan semua event JSON selesai
/// dari satu potongan upstream; `finish` mengembalikan event sisa
/// (baris terakhir tanpa newline) seperti decode final asal.
pub struct GrokNdjsonReader {
    buffer: String,
    pending: Vec<u8>,
    done: bool,
}

impl Default for GrokNdjsonReader {
    fn default() -> Self {
        GrokNdjsonReader::new()
    }
}

impl GrokNdjsonReader {
    pub fn new() -> Self {
        GrokNdjsonReader {
            buffer: String::new(),
            pending: Vec::new(),
            done: false,
        }
    }

    pub fn feed(&mut self, bytes: &[u8]) -> Vec<JsonValue> {
        if self.done {
            return Vec::new();
        }
        self.pending.extend_from_slice(bytes);
        let text = decode_pending_utf8(&mut self.pending, false);
        self.buffer.push_str(&text);
        let mut events = Vec::new();
        loop {
            let Some(idx) = self.buffer.find('\n') else {
                break;
            };
            let raw_line: String = self.buffer.drain(..idx).collect();
            self.buffer.remove(0); // '\n'
            let line = raw_line.trim().to_string();
            if line.is_empty() {
                continue;
            }
            if let Ok(v) = serde_json::from_str::<JsonValue>(&line) {
                events.push(v);
            }
        }
        events
    }

    pub fn finish(&mut self) -> Vec<JsonValue> {
        if self.done {
            return Vec::new();
        }
        self.done = true;
        self.buffer.push_str(&decode_pending_utf8(&mut self.pending, true));
        let remaining = self.buffer.trim().to_string();
        if remaining.is_empty() {
            return Vec::new();
        }
        match serde_json::from_str::<JsonValue>(&remaining) {
            Ok(v) => vec![v],
            Err(_) => Vec::new(),
        }
    }

    pub fn is_done(&self) -> bool {
        self.done
    }
}

/// `TextDecoder.decode(chunk, {stream:true})` asal: tahan tail UTF-8 tak
/// lengkap kecuali final (lossy U+FFFD) — pola sama dengan perplexity-web.
fn decode_pending_utf8(pending: &mut Vec<u8>, final_: bool) -> String {
    let mut end = pending.len();
    if !final_ {
        let mut i = pending.len();
        while i > 0 && (pending[i - 1] & 0xC0) == 0x80 {
            i -= 1;
        }
        if i > 0 {
            let lead = pending[i - 1];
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
            let have = pending.len() - (i - 1);
            if have < need && lead >= 0xC0 {
                end = i - 1;
            }
        }
    }
    let text = String::from_utf8_lossy(&pending[..end]).into_owned();
    pending.drain(..end);
    text
}

// --- extractContent ---

/// Chunk hasil `extractContent` asal (`{ error|thinking|delta|fullMessage|
/// toolCard, fingerprint, responseId, done }`).
#[derive(Debug, Clone)]
pub struct ContentChunk {
    pub error: Option<String>,
    pub thinking: Option<String>,
    pub delta: Option<String>,
    pub full_message: Option<String>,
    pub tool_card: Option<JsonValue>,
    pub tool_card_id: Option<String>,
    pub fingerprint: String,
    pub response_id: String,
    pub done: bool,
}

impl ContentChunk {
    fn empty(fp: &str, rid: &str) -> Self {
        ContentChunk {
            error: None,
            thinking: None,
            delta: None,
            full_message: None,
            tool_card: None,
            tool_card_id: None,
            fingerprint: fp.to_string(),
            response_id: rid.to_string(),
            done: false,
        }
    }
}

/// State `extractContent` asal; `push_event` mengembalikan chunk yang
/// di-yield asal untuk satu event; `finish` adalah yield final asal
/// `{ done: true, fingerprint, responseId }`. `stopped` menandai
/// `return` pada error asal. `think_opened` tidak pernah true (dead code
/// asal — lihat catatan modul) sehingga cabang thinking tidak pernah
/// terpicu, persis JS.
pub struct ExtractState {
    fingerprint: String,
    response_id: String,
    think_opened: bool,
    stopped: bool,
    is_thinking_model: bool,
}

impl ExtractState {
    pub fn new(is_thinking_model: bool) -> Self {
        ExtractState {
            fingerprint: String::new(),
            response_id: String::new(),
            think_opened: false,
            stopped: false,
            is_thinking_model,
        }
    }

    pub fn push_event(&mut self, event: &JsonValue) -> Vec<ContentChunk> {
        let mut out: Vec<ContentChunk> = Vec::new();
        if self.stopped {
            return out;
        }
        if js_truthy_value_opt(event.get("error")) {
            let message = event
                .get("error")
                .and_then(|e| e.get("message"))
                .filter(|v| js_truthy_value(v))
                .map(js_string_value)
                .unwrap_or_else(|| {
                    let code = event
                        .get("error")
                        .and_then(|e| e.get("code"))
                        .map(js_string_value)
                        .unwrap_or_else(|| "undefined".to_string());
                    format!("Grok error: {code}")
                });
            let mut ch = ContentChunk::empty(&self.fingerprint, &self.response_id);
            ch.error = Some(message);
            ch.done = true;
            out.push(ch);
            self.stopped = true;
            return out;
        }

        let Some(resp) = event.get("result").and_then(|r| r.get("response")) else {
            return out;
        };

        if let Some(hash) = resp
            .get("llmInfo")
            .and_then(|l| l.get("modelHash"))
            .filter(|v| js_truthy_value(v))
        {
            if self.fingerprint.is_empty() {
                self.fingerprint = js_string_value(hash);
            }
        }
        if let Some(rid) = resp.get("responseId").filter(|v| js_truthy_value(v)) {
            self.response_id = js_string_value(rid);
        }

        if let Some(card) = resp.get("toolUsageCard").filter(|v| !v.is_null()) {
            let mut ch = ContentChunk::empty(&self.fingerprint, &self.response_id);
            ch.tool_card = Some(card.clone());
            ch.tool_card_id = resp
                .get("toolUsageCardId")
                .filter(|v| js_truthy_value(v))
                .map(js_string_value);
            out.push(ch);
            return out;
        }

        if let Some(mr) = resp.get("modelResponse") {
            if self.think_opened && self.is_thinking_model {
                if let Some(m) = mr.get("message").filter(|v| js_truthy_value(v)) {
                    let mut th = ContentChunk::empty(&self.fingerprint, &self.response_id);
                    th.thinking = Some(js_string_value(m));
                    out.push(th);
                }
                self.think_opened = false;
            }
            if let Some(m) = mr.get("message").filter(|v| js_truthy_value(v)) {
                let mut fm = ContentChunk::empty(&self.fingerprint, &self.response_id);
                // JS: `if (mr.message) yield { fullMessage, fingerprint, ... }`
                // dengan fingerprint LAMA (sebelum update metadata di bawah,
                // urutan asal) — ContentChunk membawa salinan state saat ini.
                fm.full_message = Some(js_string_value(m));
                out.push(fm);
            }
            if let Some(hash) = mr
                .get("metadata")
                .and_then(|m| m.get("llm_info"))
                .and_then(|l| l.get("modelHash"))
                .filter(|v| js_truthy_value(v))
            {
                self.fingerprint = js_string_value(hash);
            }
            return out;
        }

        if let Some(token) = resp.get("token") {
            if !token.is_null() {
                let mut ch = ContentChunk::empty(&self.fingerprint, &self.response_id);
                ch.delta = Some(js_string_value(token));
                out.push(ch);
            }
        }
        out
    }

    /// Yield final asal: `{ done: true, fingerprint, responseId }`.
    pub fn finish(&self) -> ContentChunk {
        let mut ch = ContentChunk::empty(&self.fingerprint, &self.response_id);
        ch.done = true;
        ch
    }

    pub fn is_stopped(&self) -> bool {
        self.stopped
    }
}

fn js_truthy_value_opt(value: Option<&JsonValue>) -> bool {
    value.map(js_truthy_value).unwrap_or(false)
}

// --- response building ---

/// `id` frame asal: `chatcmpl-grok-<uuid v4 12 char pertama>`.
fn grok_completion_id() -> String {
    let uuid = uuid::Uuid::new_v4().to_string();
    format!("chatcmpl-grok-{}", &uuid[..12.min(uuid.len())])
}

fn now_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

/// Frame OpenAI chunk executor ini (bukan `chat_chunk_sse` util): urutan
/// key + `system_fingerprint` + `logprobs` persis asal, dibangun manual
/// (serde Map tanpa `preserve_order` mengurutkan abjad — lihat catatan
/// util `sse`).
fn grok_chunk_frame(
    cid: &str,
    created: u64,
    model: &str,
    fingerprint: Option<&str>,
    delta: &JsonValue,
    finish_reason: Option<&str>,
) -> String {
    let ser = |v: &JsonValue| serde_json::to_string(v).unwrap_or_else(|_| "null".to_string());
    let fp = match fingerprint {
        Some(f) if !f.is_empty() => JsonValue::String(f.to_string()),
        _ => JsonValue::Null,
    };
    let finish = finish_reason.map(|f| JsonValue::String(f.to_string())).unwrap_or(JsonValue::Null);
    format!(
        "data: {{\"id\":{},\"object\":\"chat.completion.chunk\",\"created\":{},\"model\":{},\"system_fingerprint\":{},\"choices\":[{{\"index\":0,\"delta\":{},\"finish_reason\":{},\"logprobs\":null}}]}}\n\n",
        ser(&JsonValue::String(cid.to_string())),
        created,
        ser(&JsonValue::String(model.to_string())),
        ser(&fp),
        ser(delta),
        ser(&finish),
    )
}

/// Response JSON error (pola perplexity-web.rs: `axum::http::Response` ->
/// `reqwest::Response::from`).
fn json_response(status: u16, body: &JsonValue) -> reqwest::Response {
    let text = serde_json::to_string(body).unwrap_or_default();
    let http_response = axum::http::Response::builder()
        .status(status)
        .header("Content-Type", "application/json")
        .body(text)
        .expect("valid response builder");
    reqwest::Response::from(http_response)
}

/// Satu iterasi loop `buildStreamingResponse` asal untuk satu chunk
/// `extractContent`. Mengembalikan true bila loop asal `break`
/// (error/done — catatan: pada error asal break SETELAH enqueue dan
/// melewati tool-extraction; lihat penutup di `build_streaming_body`).
struct StreamingState {
    fp: String,
    pending: String,
    holding: bool,
    tool_calls: Vec<JsonValue>,
    broke_on_error: bool,
}

impl StreamingState {
    fn new() -> Self {
        StreamingState {
            fp: String::new(),
            pending: String::new(),
            holding: false,
            tool_calls: Vec::new(),
            broke_on_error: false,
        }
    }

    fn apply(
        &mut self,
        chunk: &ContentChunk,
        out: &mut String,
        cid: &str,
        created: u64,
        model: &str,
        tool_registry: Option<&ToolRegistry>,
    ) -> bool {
        if !chunk.fingerprint.is_empty() {
            self.fp = chunk.fingerprint.clone();
        }
        if let Some(err) = &chunk.error {
            out.push_str(&grok_chunk_frame(
                cid,
                created,
                model,
                Some(&self.fp),
                &json!({ "content": format!("[Error: {err}]") }),
                None,
            ));
            self.broke_on_error = true;
            return true;
        }
        if let Some(thinking) = &chunk.thinking {
            out.push_str(&grok_chunk_frame(
                cid,
                created,
                model,
                Some(&self.fp),
                &json!({ "reasoning_content": thinking }),
                None,
            ));
            return false;
        }
        if chunk.tool_card.is_some() && tool_registry.is_some() {
            let registry = tool_registry.expect("checked above");
            let call = map_native_tool_card(
                chunk.tool_card.as_ref().expect("checked above"),
                chunk.tool_card_id.as_deref(),
                registry,
            );
            if let Some(call) = call {
                self.tool_calls.push(call);
            }
            return false;
        }
        if chunk.done {
            return true;
        }
        if let Some(delta) = &chunk.delta {
            if let Some(registry) = tool_registry.filter(|r| r.enabled) {
                let _ = registry;
                self.pending.push_str(delta);
                if has_open_tool_call_markup(&self.pending) {
                    self.holding = true;
                    return false;
                }
                if self.holding {
                    return false;
                }
                let keep = self.pending.chars().count().min(12);
                let flush_len = self.pending.len() - byte_offset_of_char_from_end(&self.pending, keep);
                if flush_len > 0 {
                    let flush = self.pending[..flush_len].to_string();
                    out.push_str(&grok_chunk_frame(
                        cid,
                        created,
                        model,
                        Some(&self.fp),
                        &json!({ "content": flush }),
                        None,
                    ));
                    self.pending = self.pending[flush_len..].to_string();
                }
            } else {
                out.push_str(&grok_chunk_frame(
                    cid,
                    created,
                    model,
                    Some(&self.fp),
                    &json!({ "content": delta }),
                    None,
                ));
            }
        }
        if let (Some(full), Some(registry)) = (&chunk.full_message, tool_registry.filter(|r| r.enabled)) {
            let _ = registry;
            self.pending = full.clone();
        }
        false
    }
}

/// JS `.slice(0, len - keep)` / `.slice(len - keep)` memakai satuan
/// UTF-16 code unit; untuk teks tool-call ASCII praktis sama dengan char.
/// Helper ini menghitung byte offset `keep` char dari akhir.
fn byte_offset_of_char_from_end(s: &str, keep: usize) -> usize {
    if keep == 0 {
        return 0;
    }
    let mut count = 0usize;
    for (idx, _) in s.char_indices().rev() {
        count += 1;
        if count == keep {
            return s.len() - idx;
        }
    }
    s.len()
}

/// Penutup stream asal setelah loop `extractContent` selesai TANPA error:
/// tool-extraction (markup mengalahkan native card) lalu frame finish
/// + SSE_DONE. Pada error-break asal melewati blok ini dan SSE_DONE
/// langsung menyusul frame error.
fn close_stream_frames(
    out: &mut String,
    state: &StreamingState,
    cid: &str,
    created: u64,
    model: &str,
    tool_registry: Option<&ToolRegistry>,
) {
    if state.broke_on_error {
        out.push_str(SSE_DONE);
        return;
    }
    let markup_calls: Option<Vec<JsonValue>> = tool_registry
        .filter(|r| r.enabled)
        .and_then(|r| parse_client_tool_call_markup(&state.pending, r));
    let calls: Option<&[JsonValue]> = match &markup_calls {
        Some(c) => Some(c.as_slice()),
        None => {
            if state.tool_calls.is_empty() {
                None
            } else {
                Some(state.tool_calls.as_slice())
            }
        }
    };
    if let Some(calls) = calls.filter(|c| !c.is_empty()) {
        for (i, call) in calls.iter().enumerate() {
            let mut delta = Map::new();
            delta.insert("tool_calls".to_string(), JsonValue::Array(vec![merge_index_call(i, call)]));
            out.push_str(&grok_chunk_frame(
                cid,
                created,
                model,
                Some(&state.fp),
                &JsonValue::Object(delta),
                None,
            ));
        }
        out.push_str(&grok_chunk_frame(
            cid,
            created,
            model,
            Some(&state.fp),
            &json!({}),
            Some("tool_calls"),
        ));
    } else {
        if !state.pending.is_empty() {
            out.push_str(&grok_chunk_frame(
                cid,
                created,
                model,
                Some(&state.fp),
                &json!({ "content": state.pending }),
                None,
            ));
        }
        out.push_str(&grok_chunk_frame(
            cid,
            created,
            model,
            Some(&state.fp),
            &json!({}),
            Some("stop"),
        ));
    }
    out.push_str(SSE_DONE);
}

/// `{ index: i, ...call }` asal (spread setelah index: key `index` pada
/// call yang sudah terisi menimpa — bentuk call dari grok-web-tools tidak
/// membawa `index`, jadi hasil selalu membawa `index` pemanggil).
fn merge_index_call(i: usize, call: &JsonValue) -> JsonValue {
    let mut obj = Map::new();
    obj.insert("index".to_string(), json!(i));
    if let Some(call_obj) = call.as_object() {
        for (k, v) in call_obj {
            obj.insert(k.clone(), v.clone());
        }
    }
    JsonValue::Object(obj)
}

type StreamingTuple = (
    futures_util::stream::BoxStream<'static, Result<axum::body::Bytes, reqwest::Error>>,
    GrokNdjsonReader,
    ExtractState,
    StreamingState,
    bool,
    bool,
    String,
    String,
    u64,
    Option<ToolRegistry>,
    Option<tokio_util::sync::CancellationToken>,
);

/// `buildStreamingResponse(eventStream, ...)` asal sebagai stream.
/// Urutan frame persis asal: role chunk -> loop extractContent
/// (error/thinking/toolCard/delta/fullMessage) -> tool-extraction ->
/// finish -> SSE_DONE. Kegagalan stream upstream di tengah jalan
/// menghasilkan frame `[Stream error: ...]` + finish "stop" + SSE_DONE
/// persis catch asal (tool-extraction tidak dijalankan).
pub fn build_streaming_body(
    upstream: reqwest::Response,
    model: String,
    cid: String,
    created: u64,
    is_thinking_model: bool,
    tool_registry: ToolRegistry,
    abort: Option<tokio_util::sync::CancellationToken>,
) -> reqwest::Body {
    let upstream_stream: futures_util::stream::BoxStream<
        'static,
        Result<axum::body::Bytes, reqwest::Error>,
    > = Box::pin(upstream.bytes_stream());
    let init: StreamingTuple = (
        upstream_stream,
        GrokNdjsonReader::new(),
        ExtractState::new(is_thinking_model),
        StreamingState::new(),
        false,
        false,
        model,
        cid,
        created,
        Some(tool_registry),
        abort,
    );
    let stream = futures_util::StreamExt::fuse(futures_util::stream::unfold(init, |state| async move {
        let (
            mut upstream,
            mut reader,
            mut extract,
            mut streaming,
            mut started,
            mut finished,
            model,
            cid,
            created,
            tool_registry,
            abort,
        ) = state;
        if finished {
            return None;
        }
        let mut out = String::new();
        if !started {
            started = true;
            out.push_str(&grok_chunk_frame(
                &cid,
                created,
                &model,
                None,
                &json!({ "role": "assistant" }),
                None,
            ));
        }
        loop {
            if is_aborted(&abort) {
                // SECURITY: pesan konstan values-free; buffer parsial
                // dibuang, bukan EOF bersih (pola windsurf/trae).
                finished = true;
                let next: StreamingTuple = (
                    upstream, reader, extract, streaming, started, finished, model, cid, created, tool_registry, abort,
                );
                return Some((Err("Request aborted".to_string()), next));
            }
            if extract.is_stopped() {
                close_stream_frames(&mut out, &streaming, &cid, created, &model, tool_registry.as_ref());
                finished = true;
                let next: StreamingTuple = (
                    upstream, reader, extract, streaming, started, finished, model, cid, created, tool_registry, abort,
                );
                if out.is_empty() {
                    return None;
                }
                return Some((Ok::<_, String>(axum::body::Bytes::from(out.into_bytes())), next));
            }
            let abort_token = abort.clone();
            let next_item = match abort_token {
                Some(token) => tokio::select! {
                    biased;
                    _ = token.cancelled() => {
                        finished = true;
                        let next: StreamingTuple = (
                            upstream, reader, extract, streaming, started, finished, model, cid, created, tool_registry, abort,
                        );
                        return Some((Err("Request aborted".to_string()), next));
                    }
                    item = upstream.next() => item,
                },
                None => upstream.next().await,
            };
            match next_item {
                Some(Ok(bytes)) => {
                    let events = reader.feed(&bytes);
                    let mut brk = false;
                    for ev in &events {
                        for ch in extract.push_event(ev) {
                            if streaming.apply(&ch, &mut out, &cid, created, &model, tool_registry.as_ref()) {
                                brk = true;
                                break;
                            }
                        }
                        if brk || extract.is_stopped() {
                            break;
                        }
                    }
                    if brk {
                        close_stream_frames(&mut out, &streaming, &cid, created, &model, tool_registry.as_ref());
                        finished = true;
                        let next: StreamingTuple = (
                            upstream, reader, extract, streaming, started, finished, model, cid, created, tool_registry, abort,
                        );
                        return Some((Ok::<_, String>(axum::body::Bytes::from(out.into_bytes())), next));
                    }
                }
                Some(Err(e)) => {
                    // catch asal: [Stream error: ...] finish stop + SSE_DONE.
                    out.push_str(&grok_chunk_frame(
                        &cid,
                        created,
                        &model,
                        None,
                        &json!({ "content": format!("[Stream error: {e}]") }),
                        Some("stop"),
                    ));
                    out.push_str(SSE_DONE);
                    finished = true;
                    let next: StreamingTuple = (
                        upstream, reader, extract, streaming, started, finished, model, cid, created, tool_registry, abort,
                    );
                    return Some((Ok::<_, String>(axum::body::Bytes::from(out.into_bytes())), next));
                }
                None => {
                    let tail = reader.finish();
                    let mut brk = false;
                    for ev in &tail {
                        for ch in extract.push_event(ev) {
                            if streaming.apply(&ch, &mut out, &cid, created, &model, tool_registry.as_ref()) {
                                brk = true;
                                break;
                            }
                        }
                        if brk || extract.is_stopped() {
                            break;
                        }
                    }
                    if !brk && !extract.is_stopped() {
                        let fin = extract.finish();
                        let _ = streaming.apply(&fin, &mut out, &cid, created, &model, tool_registry.as_ref());
                    }
                    close_stream_frames(&mut out, &streaming, &cid, created, &model, tool_registry.as_ref());
                    finished = true;
                    let next: StreamingTuple = (
                        upstream, reader, extract, streaming, started, finished, model, cid, created, tool_registry, abort,
                    );
                    if out.is_empty() {
                        return None;
                    }
                    return Some((Ok::<_, String>(axum::body::Bytes::from(out.into_bytes())), next));
                }
            }
            if !out.is_empty() {
                let next: StreamingTuple = (
                    upstream, reader, extract, streaming, started, finished, model, cid, created, tool_registry, abort,
                );
                return Some((Ok::<_, String>(axum::body::Bytes::from(out.into_bytes())), next));
            }
        }
    }));
    reqwest::Body::wrap_stream(stream)
}

/// `buildNonStreamingResponse(eventStream, ...)` asal — port 1:1.
/// Body upstream dibaca penuh sebagai teks lalu di-parse per baris NDJSON
/// (bentuk `extractContent` atas string yang sama); error chunk ->
/// Response 502 `{ error: { message, type: "upstream_error", code:
/// "GROK_ERROR" } }` persis asal.
pub async fn build_non_streaming_response(
    upstream: reqwest::Response,
    model: &str,
    cid: &str,
    created: u64,
    is_thinking_model: bool,
    tool_registry: &ToolRegistry,
    abort: &Option<tokio_util::sync::CancellationToken>,
) -> reqwest::Response {
    if is_aborted(abort) {
        return json_response(
            499,
            &json!({
                "error": { "message": "Request aborted", "type": "upstream_error", "code": "GROK_ERROR" }
            }),
        );
    }
    let text = upstream
        .text()
        .await
        .unwrap_or_default();
    let mut extract = ExtractState::new(is_thinking_model);
    let mut full_content = String::new();
    let mut fingerprint = String::new();
    let mut thinking_parts: Vec<String> = Vec::new();
    let mut tool_calls: Vec<JsonValue> = Vec::new();
    let mut reader = GrokNdjsonReader::new();
    let mut events = reader.feed(text.as_bytes());
    events.extend(reader.finish());

    for event in &events {
        if is_aborted(abort) {
            return json_response(
                499,
                &json!({
                    "error": { "message": "Request aborted", "type": "upstream_error", "code": "GROK_ERROR" }
                }),
            );
        }
        let chunks = extract.push_event(event);
        let mut stop = false;
        for chunk in &chunks {
            if !chunk.fingerprint.is_empty() {
                fingerprint = chunk.fingerprint.clone();
            }
            if let Some(err) = &chunk.error {
                return json_response(
                    502,
                    &json!({
                        "error": { "message": err, "type": "upstream_error", "code": "GROK_ERROR" }
                    }),
                );
            }
            if let Some(thinking) = &chunk.thinking {
                thinking_parts.push(thinking.clone());
                continue;
            }
            if chunk.tool_card.is_some() {
                if let Some(call) = map_native_tool_card(
                    chunk.tool_card.as_ref().expect("checked above"),
                    chunk.tool_card_id.as_deref(),
                    tool_registry,
                ) {
                    tool_calls.push(call);
                }
                continue;
            }
            if chunk.done {
                stop = true;
                break;
            }
            if let Some(full) = &chunk.full_message {
                full_content = full.clone();
            } else if let Some(delta) = &chunk.delta {
                full_content.push_str(delta);
            }
        }
        if stop || extract.is_stopped() {
            break;
        }
    }

    let mut msg = Map::new();
    msg.insert("role".to_string(), JsonValue::String("assistant".to_string()));
    msg.insert("content".to_string(), JsonValue::String(full_content.clone()));
    if !thinking_parts.is_empty() {
        msg.insert(
            "reasoning_content".to_string(),
            JsonValue::String(thinking_parts.join("\n")),
        );
    }

    let markup_calls: Option<Vec<JsonValue>> = if tool_registry.enabled {
        parse_client_tool_call_markup(&full_content, tool_registry)
    } else {
        None
    };
    let calls: Option<&[JsonValue]> = match &markup_calls {
        Some(c) if !c.is_empty() => Some(c.as_slice()),
        _ => {
            if tool_calls.is_empty() {
                None
            } else {
                Some(tool_calls.as_slice())
            }
        }
    };
    let mut finish_reason = "stop";
    if let Some(calls) = calls.filter(|c| !c.is_empty()) {
        let stripped = strip_tool_call_markup(&full_content);
        msg.insert("content".to_string(), JsonValue::String(stripped.trim().to_string()));
        msg.insert("tool_calls".to_string(), JsonValue::Array(calls.to_vec()));
        finish_reason = "tool_calls";
    }

    // JS length = UTF-16 code units; Math.ceil(len/4) untuk keduanya.
    let units = full_content.encode_utf16().count() as u64;
    let prompt_tokens = units.div_ceil(4);
    let completion_tokens = units.div_ceil(4);

    let fp_value = if fingerprint.is_empty() {
        JsonValue::Null
    } else {
        JsonValue::String(fingerprint)
    };
    json_response(
        200,
        &json!({
            "id": cid,
            "object": "chat.completion",
            "created": created,
            "model": model,
            "system_fingerprint": fp_value,
            "choices": [{
                "index": 0,
                "message": JsonValue::Object(msg),
                "finish_reason": finish_reason,
                "logprobs": JsonValue::Null,
            }],
            "usage": {
                "prompt_tokens": prompt_tokens,
                "completion_tokens": completion_tokens,
                "total_tokens": prompt_tokens + completion_tokens,
            },
        }),
    )
}

/// `fullContent.replace(/<tool_call>[\s\S]*?<\/tool_call>/g, "")` asal:
/// hapus blok `<tool_call>` ... `</tool_call>` non-greedy global (lazily
/// sampai close pertama; blok tak tertutup dibiarkan persis regex).
fn strip_tool_call_markup(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    loop {
        let Some(open) = rest.find("<tool_call>") else {
            out.push_str(rest);
            break;
        };
        let after_open = open + "<tool_call>".len();
        let Some(close_rel) = rest[after_open..].find("</tool_call>") else {
            out.push_str(rest);
            break;
        };
        out.push_str(&rest[..open]);
        rest = &rest[after_open + close_rel + "</tool_call>".len()..];
    }
    out
}

/// Payload chat `conversations/new` asal (`grokPayload` di `execute`) —
/// keys/nilai verbatim. Diekstrak agar bisa diuji tanpa network.
pub fn build_grok_payload(grok_model: &str, model_mode: &str, message: &str) -> JsonValue {
    json!({
        "temporary": true,
        "modelName": grok_model,
        "modelMode": model_mode,
        "message": message,
        "fileAttachments": [],
        "imageAttachments": [],
        "disableSearch": false,
        "enableImageGeneration": false,
        "returnImageBytes": false,
        "returnRawGrokInXaiRequest": false,
        "enableImageStreaming": false,
        "imageGenerationCount": 0,
        "forceConcise": false,
        "toolOverrides": {},
        "enableSideBySide": true,
        "sendFinalMetadata": true,
        "isReasoning": false,
        "disableTextFollowUps": false,
        "disableMemory": true,
        "forceSideBySide": false,
        "isAsyncChat": false,
        "disableSelfHarmShortCircuit": false,
        "deviceEnvInfo": {
            "darkModeEnabled": false,
            "devicePixelRatio": 2,
            "screenWidth": 2056,
            "screenHeight": 1329,
            "viewportWidth": 2056,
            "viewportHeight": 1083,
        },
    })
}

/// Header chat asal (`headers` di `execute`) TANPA Cookie — Cookie
/// ditambahkan pemanggil hanya bila `build_grok_cookie_header` non-kosong,
/// persis cabang asal. `traceparent` memakai trace/span acak hex asal.
pub fn build_grok_headers() -> Headers {
    let trace_id = random_hex(16);
    let span_id = random_hex(8);
    let mut headers = Headers::new();
    headers.set("Accept", "*/*");
    headers.set("Accept-Encoding", ACCEPT_ENCODING);
    headers.set("Accept-Language", "en-US,en;q=0.9");
    headers.set(
        "Baggage",
        "sentry-environment=production,sentry-release=d6add6fb0460641fd482d767a335ef72b9b6abb8,sentry-public_key=b311e0f2690c81f25e2c4cf6d4f7ce1c",
    );
    headers.set("Cache-Control", "no-cache");
    headers.set("Content-Type", "application/json");
    headers.set("Origin", "https://grok.com");
    headers.set("Pragma", "no-cache");
    headers.set("Referer", "https://grok.com/");
    headers.set("Sec-Ch-Ua", "\"Chromium\";v=\"146\", \"Not(A:Brand\";v=\"24\"");
    headers.set("Sec-Ch-Ua-Mobile", "?0");
    headers.set("Sec-Ch-Ua-Platform", "\"macOS\"");
    headers.set("Sec-Fetch-Dest", "empty");
    headers.set("Sec-Fetch-Mode", "cors");
    headers.set("Sec-Fetch-Site", "same-origin");
    headers.set("User-Agent", grok_tls::GROK_TLS_USER_AGENT);
    headers.set("x-statsig-id", &generate_statsig_id());
    headers.set("Browser-Id", &uuid::Uuid::new_v4().to_string());
    headers.set("x-xai-request-id", &uuid::Uuid::new_v4().to_string());
    headers.set("traceparent", &format!("00-{trace_id}-{span_id}-00"));
    headers
}

/// Argumen `generateMedia({...})` asal.
#[derive(Debug, Clone)]
pub struct GenerateMediaArgs {
    pub prompt: String,
    pub kind: String,
    pub size: Option<String>,
    pub duration: Option<JsonValue>,
    pub n: u32,
}

impl Default for GenerateMediaArgs {
    fn default() -> Self {
        GenerateMediaArgs {
            prompt: String::new(),
            kind: "image".to_string(),
            size: None,
            duration: None,
            n: 1,
        }
    }
}

/// Satu hasil `generateMedia` asal: `{ b64, mime }`.
#[derive(Debug, Clone)]
pub struct GeneratedMedia {
    pub b64: String,
    pub mime: String,
}

/// Pesan `generateMedia` untuk payload image asal.
fn build_image_payload(prompt: &str, size: Option<&str>) -> JsonValue {
    let message = match size {
        Some(s) if !s.is_empty() => format!("Generate an image ({s}): {prompt}"),
        _ => format!("Generate an image: {prompt}"),
    };
    json!({
        "temporary": true,
        "modelName": "grok-4-1-thinking-1129",
        "modelMode": "MODEL_MODE_FAST",
        "message": message,
        "fileAttachments": [],
        "imageAttachments": [],
        "disableSearch": false,
        "enableImageGeneration": true,
        "returnImageBytes": false,
        "returnRawGrokInXaiRequest": false,
        "enableImageStreaming": true,
        "imageGenerationCount": 1,
        "forceConcise": false,
        "toolOverrides": {},
        "enableSideBySide": true,
        "sendFinalMetadata": true,
        "isReasoning": false,
        "disableTextFollowUps": false,
        "disableMemory": true,
        "forceSideBySide": false,
        "isAsyncChat": false,
        "disableSelfHarmShortCircuit": false,
        "deviceEnvInfo": {
            "darkModeEnabled": false,
            "devicePixelRatio": 2,
            "screenWidth": 2056,
            "screenHeight": 1329,
            "viewportWidth": 2056,
            "viewportHeight": 1083,
        },
    })
}

/// Header media asal (per iterasi; `Browser-Id`/`x-xai-request-id` memakai
/// satu UUID yang sama persis asal). Cookie sudah final di sini.
fn build_media_headers(request_id: &str, cookie_header: &str) -> Headers {
    let mut headers = Headers::new();
    headers.set("Content-Type", "application/json");
    headers.set("Accept", "text/event-stream");
    headers.set("User-Agent", grok_tls::GROK_TLS_USER_AGENT);
    headers.set("Sec-Ch-Ua", "\"Chromium\";v=\"146\", \"Not(A:Brand\";v=\"24\"");
    headers.set("Sec-Ch-Ua-Mobile", "?0");
    headers.set("Sec-Ch-Ua-Platform", "\"macOS\"");
    headers.set("Origin", "https://grok.com");
    headers.set("Referer", "https://grok.com/");
    headers.set("Browser-Id", request_id);
    headers.set("x-xai-request-id", request_id);
    headers.set("x-statsig-id", &generate_statsig_id());
    headers.set("Cookie", cookie_header);
    headers
}

fn build_download_headers(cookie_header: &str) -> Headers {
    let mut headers = Headers::new();
    headers.set("User-Agent", grok_tls::GROK_TLS_USER_AGENT);
    headers.set("Referer", "https://grok.com/");
    headers.set("Cookie", cookie_header);
    headers
}

/// `GrokWebExecutor extends BaseExecutor` (`super("grok-web",
/// PROVIDERS["grok-web"])`).
#[derive(Clone)]
pub struct GrokWebExecutor {
    pub base: BaseExecutor,
}

impl Default for GrokWebExecutor {
    fn default() -> Self {
        GrokWebExecutor::new()
    }
}

impl GrokWebExecutor {
    /// `constructor()`: `super("grok-web", PROVIDERS["grok-web"])` —
    /// config transport dari registry (pola perplexity-web.rs).
    pub fn new() -> Self {
        let config = crate::registry::by_id("grok-web")
            .and_then(|d| d.transport())
            .map(registry_value_to_json);
        GrokWebExecutor {
            base: BaseExecutor::new("grok-web", config),
        }
    }

    pub fn get_provider(&self) -> &str {
        &self.base.provider
    }

    /// `execute({ model, body, stream, credentials, signal, log })` asal —
    /// port 1:1, mengembalikan `reqwest::Response` (kontrak ChatExecutor).
    /// `signal` kini dibawa sebagai `abort` dari `req.abort` (clone di
    /// trait; `None` = perilaku lama); `log` diganti tracing target
    /// `"GROK-WEB"`. Cookie grok hanya masuk header Cookie, tidak pernah di-log.
    pub async fn execute_common(
        &self,
        model: &str,
        body: &JsonValue,
        stream: bool,
        credentials: &JsonValue,
        abort: Option<tokio_util::sync::CancellationToken>,
    ) -> Result<reqwest::Response, String> {
        if is_aborted(&abort) {
            return Err("Request aborted".to_string());
        }
        let chat_api = grok_chat_api();
        let messages = body.get("messages").and_then(JsonValue::as_array);
        let Some(messages) = messages.filter(|m| !m.is_empty()) else {
            return Ok(json_response(
                400,
                &json!({
                    "error": { "message": "Missing or empty messages array", "type": "invalid_request" }
                }),
            ));
        };

        let model_info = match model_map_get(model) {
            Some(info) => info,
            None => {
                tracing::info!(target: "GROK-WEB", "Unmapped model {model}, defaulting to grok-4.1-fast");
                model_map_get("grok-4.1-fast").expect("MODEL_MAP static fallback")
            }
        };
        let grok_model = model_info.grok_model;
        let model_mode = model_info.model_mode;
        let is_thinking = model_info.is_thinking;

        let tool_registry = build_tool_registry(body);
        let tool_choice = body
            .get("tool_choice")
            .cloned()
            .unwrap_or_else(|| JsonValue::String("auto".to_string()));
        let message = if tool_registry.enabled {
            build_grok_message(messages, &tool_registry, &tool_choice)
        } else {
            parse_openai_messages(messages)
        };
        if message.trim().is_empty() {
            return Ok(json_response(
                400,
                &json!({
                    "error": { "message": "Empty query after processing", "type": "invalid_request" }
                }),
            ));
        }

        let grok_payload = build_grok_payload(grok_model, model_mode, &message);

        let mut headers = build_grok_headers();
        if let Some(api_key) = credential_str(credentials, "apiKey") {
            let cookie_header = build_grok_cookie_header(api_key);
            if !cookie_header.is_empty() {
                headers.set("Cookie", &cookie_header);
            }
        }

        tracing::info!(target: "GROK-WEB", "Query to {model} (grok={grok_model}, mode={model_mode}), len={}", message.len());

        let payload_bytes = match serde_json::to_vec(&grok_payload) {
            Ok(b) => b,
            Err(e) => return Err(format!("serialize request body: {e}")),
        };
        let options = grok_tls::GrokTlsFetchOptions::post(headers.clone(), payload_bytes)
            .with_timeout_ms(120_000);
        let response = match grok_tls::grok_tls_fetch(&chat_api, options).await {
            Ok(r) => r,
            Err(err) => {
                // `err instanceof GrokTlsUnavailableError` asal -> 503;
                // selain itu log error + 502. Di port ini grok_tls_fetch
                // hanya bisa gagal dengan GrokTlsUnavailableError.
                let _ = &chat_api;
                return Ok(json_response(
                    503,
                    &json!({
                        "error": {
                            "message": err.to_string(),
                            "type": "configuration_error",
                            "code": "TLS_CLIENT_UNAVAILABLE",
                        }
                    }),
                ));
            }
        };

        if !response.status().is_success() {
            let status = response.status().as_u16();
            let cloned_text = response
                .text()
                .await
                .unwrap_or_default();
            let err_msg = if grok_tls::is_cloudflare_challenge(&cloned_text) {
                "Grok returned a Cloudflare challenge — cf_clearance in the pasted Cookie header no longer matches this machine. Re-copy the full Cookie header from a logged-in grok.com browser on this machine."
            } else if status == 401 || status == 403 {
                "Grok auth failed — SSO cookie may be expired. Re-paste your sso cookie value from grok.com."
            } else if status == 429 {
                "Grok rate limited. Wait a moment and retry, or rotate cookies."
            } else {
                // tetap diformat di sini agar cabang warn persis asal
                let owned = format!("Grok returned HTTP {status}");
                tracing::warn!(target: "GROK-WEB", "{owned}");
                return Ok(json_response(
                    status,
                    &json!({
                        "error": { "message": owned, "type": "upstream_error", "code": format!("HTTP_{status}") }
                    }),
                ));
            };
            tracing::warn!(target: "GROK-WEB", "{err_msg}");
            return Ok(json_response(
                status,
                &json!({
                    "error": { "message": err_msg, "type": "upstream_error", "code": format!("HTTP_{status}") }
                }),
            ));
        }

        // ponytail: `response.body` null asal -> 502 "empty response body".
        // reqwest Response selalu punya body (mungkin kosong); stream
        // kosong mengalir sebagai stream tanpa frame konten persis
        // perilaku ReadableStream kosong asal, jadi cabang ini tidak
        // direplikasi — lihat catatan execute di header modul.
        let cid = grok_completion_id();
        let created = now_secs();

        if stream {
            let body = build_streaming_body(
                response,
                model.to_string(),
                cid.clone(),
                created,
                is_thinking,
                tool_registry.clone(),
                abort.clone(),
            );
            let mut builder = axum::http::Response::builder().status(200);
            for (k, v) in SSE_HEADERS_NO_BUFFER {
                builder = builder.header(*k, *v);
            }
            let http_response = builder
                .body(body)
                .map_err(|e| format!("invalid response builder: {e}"))?;
            Ok(reqwest::Response::from(http_response))
        } else {
            Ok(build_non_streaming_response(
                response,
                model,
                &cid,
                created,
                is_thinking,
                &tool_registry,
                &abort,
            )
            .await)
        }
    }

    /// `generateMedia({ prompt, kind, size, duration, n, credentials,
    /// signal, log })` asal — port 1:1. Semua kegagalan asal `throw Error`
    /// menjadi `Err(String)` pesan verbatim. `signal` dibawa sebagai
    /// `abort` (cek awal + kepala loop iterasi).
    ///
    /// ponytail (fail-closed): setiap fetch media lewat `grok_tls_fetch`
    /// yang selalu menolak dengan `GrokTlsUnavailableError`; asal
    /// meneruskan error itu mentah ke caller (bukan dibungkus) sehingga
    /// pesan fail-closed muncul apa adanya. Urutan validasi persis asal:
    /// kind -> prompt kosong -> cookie kosong; loop berhenti di fetch
    /// pertama.
    pub async fn generate_media(
        &self,
        args: &GenerateMediaArgs,
        credentials: &JsonValue,
        abort: Option<tokio_util::sync::CancellationToken>,
    ) -> Result<Vec<GeneratedMedia>, String> {
        if abort.as_ref().is_some_and(|t| t.is_cancelled()) {
            return Err("Request aborted".to_string());
        }
        if args.kind != "image" && args.kind != "video" {
            return Err("Grok Web supports image and video generation only".to_string());
        }
        if args.prompt.trim().is_empty() {
            return Err("prompt is required for media generation".to_string());
        }
        let iterations = if args.kind == "video" {
            1
        } else {
            args.n.max(1)
        };

        let raw_key = credentials
            .get("apiKey")
            .and_then(JsonValue::as_str)
            .unwrap_or_default();
        let cookie_header = build_grok_cookie_header(&raw_key);
        if cookie_header.is_empty() {
            return Err(
                "Grok Web requires the grok.com Cookie header (sso) pasted into the connection"
                    .to_string(),
            );
        }

        let chat_api = grok_chat_api();
        let mut results: Vec<GeneratedMedia> = Vec::new();
        for _i in 0..iterations {
            if is_aborted(&abort) {
                return Err("Request aborted".to_string());
            }
            let request_id = uuid::Uuid::new_v4().to_string();
            let headers = build_media_headers(&request_id, &cookie_header);
            let payload = if args.kind == "video" {
                build_grok_video_payload(&args.prompt, args.size.as_deref(), args.duration.as_ref())
            } else {
                build_image_payload(&args.prompt, args.size.as_deref())
            };
            let payload_bytes = serde_json::to_vec(&payload)
                .map_err(|e| format!("serialize media payload: {e}"))?;
            let timeout_ms = if args.kind == "video" {
                VIDEO_TURN_TIMEOUT_MS
            } else {
                IMAGE_TURN_TIMEOUT_MS
            };
            let options = grok_tls::GrokTlsFetchOptions::post(headers, payload_bytes)
                .with_timeout_ms(timeout_ms);
            // Asal: error grokTlsFetch diteruskan mentah (tanpa catch).
            let res = grok_tls::grok_tls_fetch(&chat_api, options)
                .await
                .map_err(|e| e.to_string())?;
            let status = res.status().as_u16();
            let text = text_lossy_of(res).await;
            if !(status >= 200 && status < 300) || grok_tls::is_cloudflare_challenge(&text) {
                return Err(if grok_tls::is_cloudflare_challenge(&text) {
                    "Grok returned a Cloudflare challenge — re-copy the full Cookie header (with cf_clearance) from a logged-in grok.com browser on this machine".to_string()
                } else {
                    format!("grok {} request failed: HTTP {} {}", args.kind, status, utf16_slice(&text, 0, 200))
                });
            }
            if args.kind == "video" {
                let Some(video_url) = find_grok_video_url(&text) else {
                    let tail = utf16_slice(&text, text.encode_utf16().count().saturating_sub(300), usize::MAX);
                    tracing::warn!(target: "GROK-WEB", "no video URL in stream, tail: {tail}");
                    return Err("grok returned no video asset — quota may be exhausted (1 video/day) or the prompt was moderated".to_string());
                };
                let download_url = if video_url.starts_with("http") {
                    video_url.clone()
                } else {
                    format!("https://assets.grok.com/{video_url}")
                };
                let dl_options = grok_tls::GrokTlsFetchOptions::get()
                    .with_method("GET")
                    .with_timeout_ms(120_000);
                let mut dl_options = dl_options;
                dl_options.headers = build_download_headers(&cookie_header);
                let dl = grok_tls::grok_tls_fetch(&download_url, dl_options)
                    .await
                    .map_err(|e| e.to_string())?;
                if !dl.status().is_success() {
                    return Err(format!("video download failed: HTTP {}", dl.status().as_u16()));
                }
                let buf = dl.bytes().await.map_err(|e| e.to_string())?;
                results.push(GeneratedMedia {
                    b64: BASE64_STANDARD.encode(&buf),
                    mime: "video/mp4".to_string(),
                });
                break;
            }
            let mut final_chunk: Option<JsonValue> = None;
            for line in text.split('\n') {
                if !line.trim().starts_with('{') {
                    continue;
                }
                let Ok(outer) = serde_json::from_str::<JsonValue>(line) else {
                    continue;
                };
                let Some(card) = outer
                    .get("result")
                    .and_then(|r| r.get("response"))
                    .and_then(|r| r.get("cardAttachment"))
                    .and_then(|r| r.get("jsonData"))
                    .and_then(JsonValue::as_str)
                else {
                    continue;
                };
                let Ok(inner) = serde_json::from_str::<JsonValue>(card) else {
                    continue;
                };
                let Some(chunk) = inner.get("image_chunk") else {
                    continue;
                };
                let progress_ok = chunk
                    .get("progress")
                    .and_then(JsonValue::as_f64)
                    .map(|p| p >= 100.0)
                    .unwrap_or(false);
                let has_url = chunk
                    .get("imageUrl")
                    .and_then(JsonValue::as_str)
                    .map(|u| !u.is_empty())
                    .unwrap_or(false);
                if progress_ok && has_url {
                    final_chunk = Some(chunk.clone());
                }
            }
            let Some(chunk) = final_chunk else {
                return Err("grok returned no completed image chunk — prompt may have been moderated or image generation is unavailable for this account".to_string());
            };
            let image_url = chunk
                .get("imageUrl")
                .and_then(JsonValue::as_str)
                .unwrap_or_default()
                .to_string();
            let mime = chunk
                .get("mimeType")
                .and_then(JsonValue::as_str)
                .filter(|m| !m.is_empty())
                .unwrap_or("image/jpeg")
                .to_string();
            let download_url = format!("https://assets.grok.com/{image_url}");
            let mut dl_options = grok_tls::GrokTlsFetchOptions::get().with_timeout_ms(60_000);
            dl_options.headers = build_download_headers(&cookie_header);
            let dl = grok_tls::grok_tls_fetch(&download_url, dl_options)
                .await
                .map_err(|e| e.to_string())?;
            if !dl.status().is_success() {
                return Err(format!("image download failed: HTTP {}", dl.status().as_u16()));
            }
            let buf = dl.bytes().await.map_err(|e| e.to_string())?;
            results.push(GeneratedMedia {
                b64: BASE64_STANDARD.encode(&buf),
                mime,
            });
        }
        tracing::info!(target: "GROK-WEB", "{} generation completed ({} item(s))", args.kind, results.len());
        Ok(results)
    }
}

impl crate::open_sse_handlers::chat_core::ChatExecutor for GrokWebExecutor {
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

/// `res.text()` lossy — kegagalan decode menghasilkan string kosong
/// (asal `await res.text()` tidak pernah null; di sini error stream
/// dipetakan ke teks kosong agar cabang HTTP/Cloudflare tetap berjalan).
async fn text_lossy_of(response: reqwest::Response) -> String {
    response.text().await.unwrap_or_default()
}

/// JS `.slice(start, end)` berbasis UTF-16 code unit (lihat perplexity).
fn utf16_slice(s: &str, start: usize, end: usize) -> String {
    let units: Vec<u16> = s.encode_utf16().collect();
    if start >= units.len() {
        return String::new();
    }
    let e = end.min(units.len());
    String::from_utf16_lossy(&units[start..e])
}

pub fn module_name() -> &'static str {
    "open-sse/executors/grok-web.js"
}
