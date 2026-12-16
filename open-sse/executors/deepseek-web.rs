
//! Port dari 9router `open-sse/executors/deepseek-web.js` (1123 baris).
//!
//! `DeepSeekWebExecutor` — chat.deepseek.com web API (Bearer userToken,
//! PoW-gated). Endpoint web hanya menerima `prompt` string datar yang
//! dijaga header proof-of-work DeepSeekHashV1; auth adalah `userToken`
//! dari localStorage DeepSeek yang ditukar menjadi access token
//! short-lived via `/users/current`.
//!
//! Tool contract (tersambung batch 5): `translator/deepseekWebTools.js`
//! sudah terport (`crate::open_sse_translator::deepseek_web_tools` +
//! `deepseek_web_tool_binding`). `execute` menerjemahkan `tools[]` ke
//! kontrak `<tool>` (serialize/build prompt), mem-parse balasan ke
//! OpenAI `tool_calls`, dan melakukan retry repair sekali untuk envelope
//! malformed persis asal — tidak ada lagi seam 400.
//!
//! ponytail (PoW solver): JS memakai worker pool (`lib/deepseek-pow.js`).
//! Di port ini solver sinkron dipakai langsung (lihat
//! `deepseek-web/pow-solver.rs`); batas difficulty membatasi persis asal.
//!
//! ponytail (stream/signal/log): `AbortSignal` JS kini dibawa sebagai
//! `Option<CancellationToken>` dari `req.abort` (clone di trait
//! `execute_streaming`/`execute_json`) dan dipoll di kepala loop
//! stream/collect + titik masuk helper sesi/token (`None` = perilaku
//! lama, mis. `test_connection`); abort klien menghasilkan error
//! konstan `"Request aborted"` values-free. Di catch `execute`,
//! klasifikasi 499 memakai exact match `"Request aborted"` (atau
//! suffix `": Request aborted"`); deteksi substring `AbortError`
//! dipertahankan sebagai klasifikasi error upstream/network. Fetch challenge PoW di
//! subfile `pow.rs` tidak di-race (read-only di wave ini) — abort
//! terlihat pada cek sebelum/sesudahnya. `log` JS diganti `tracing`
//! target `"DEEPSEEK-WEB"` persis asal.
//! Streaming asal memakai `transformSSE` per-delta over `ReadableStream`;
//! di port ini pola `perplexity-web.rs`/`muse-web.rs`: seluruh stream
//! upstream dibaca, ditransformasikan, dan body SSE dibangun sebagai
//! String penuh lalu dibungkus `reqwest::Response` (buffered, bukan
//! sukses palsu — konten berasal dari upstream nyata).
//!
//! Nama mengikuti mapping JS: `extractUserToken -> extract_user_token`,
//! `messagesToPrompt -> messages_to_prompt`, `transformSSE ->
//! transform_sse`, `collectSSEContent -> collect_sse_content`,
//! `acquireAccessToken -> acquire_access_token`, `createSession ->
//! create_session`, `deleteSessionOnDeepSeek ->
//! delete_session_on_deepseek`, `generateFakeCookie -> generate_fake_cookie`,
//! `buildToolAwareOpenAIResult -> build_tool_aware_open_ai_result`,
//! `testConnection -> test_connection`, `execute -> execute`.
//!
//! Keamanan: userToken/accessToken TIDAK pernah masuk log.
//! Header `X-Client-Timezone-Offset` memakai offset lokal host — nilai
//! konfigurasi lingkungan, bukan input client.

#![allow(dead_code)]

use std::collections::HashMap;
use std::sync::Mutex;
use std::time::{SystemTime, UNIX_EPOCH};

use futures_util::StreamExt;
use serde_json::{json, Value as JsonValue};

use super::base::{credential_str, BaseExecutor, Headers};
use super::deepseek_web_done_terminator::{
    create_finish_once_guard, create_finished_drain_scheduler,
};
use super::open_sse_utils_sse::sse_chunk;
use super::open_sse_utils_sse_constants::{SSE_DONE, SSE_HEADERS_NO_BUFFER};
use super::open_sse_utils_zstd_compat::ACCEPT_ENCODING;

#[path = "deepseek-web/stream-format.rs"]
pub mod streamFormat;

#[path = "deepseek-web/pow.rs"]
pub mod pow;

#[path = "deepseek-web/pow-solver.rs"]
pub mod powSolver;

use pow::PowChallengeOptions;
use streamFormat::{append_search_citations, format_stream_content, is_search_model, is_thinking_model};

/// `DEEPSEEK_WEB_BASE` asal.
pub const DEEPSEEK_WEB_BASE: &str = "https://chat.deepseek.com";
const DEEPSEEK_API_BASE: &str = "https://chat.deepseek.com/api";
const COMPLETION_URL: &str = "https://chat.deepseek.com/api/v0/chat/completion";

/// `DEFAULT_AUTO_HISTORY_WINDOW` asal.
const DEFAULT_AUTO_HISTORY_WINDOW: usize = 20;
/// `CACHE_MAX_SIZE` asal.
const CACHE_MAX_SIZE: usize = 100;

/// Pesan seam tool-contract (translator DeepSeek belum terport — lihat header).
/// Pesan seam lama dipertahankan sebagai konstanta untuk kompatibilitas
/// pemakai yang mengimpornya; cabang tool kini berjalan penuh via translator.
pub const DEEPSEEK_TOOLS_SEAM_MESSAGE: &str =
    "DeepSeek Web tool calling is not available in this build (translator/deepseekWebTools is not ported yet)";

/// `FAKE_HEADERS` asal (urutan sisip persis).
fn fake_headers() -> Vec<(String, String)> {
    vec![
        ("Accept".to_string(), "*/*".to_string()),
        ("Accept-Encoding".to_string(), ACCEPT_ENCODING.to_string()),
        ("Accept-Language".to_string(), "en-US,en;q=0.9".to_string()),
        ("Origin".to_string(), DEEPSEEK_WEB_BASE.to_string()),
        ("Referer".to_string(), format!("{DEEPSEEK_WEB_BASE}/")),
        (
            "User-Agent".to_string(),
            "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/149.0.0.0 Safari/537.36".to_string(),
        ),
        ("X-Client-Bundle-Id".to_string(), "com.deepseek.chat".to_string()),
        ("X-Client-Locale".to_string(), "en-US".to_string()),
        ("X-Client-Platform".to_string(), "web".to_string()),
        ("X-Client-Version".to_string(), "2.0.0".to_string()),
    ]
}

// --- token/session cache (keyed by userToken) -----------------------------

struct TokenEntry {
    access_token: String,
    expires_at: i64,
}

struct SessionEntry {
    session_id: String,
    #[allow(dead_code)]
    created_at: u128,
}

static TOKEN_CACHE: Mutex<Option<HashMap<String, TokenEntry>>> = Mutex::new(None);
static SESSION_CACHE: Mutex<Option<HashMap<String, SessionEntry>>> = Mutex::new(None);

fn now_ms() -> u128 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0)
}

fn now_sec() -> i64 {
    (now_ms() / 1000) as i64
}

/// `true` bila token abort klien sudah ter-cancel; `None` = tidak pernah
/// abort (perilaku lama persis).
fn is_aborted(abort: &Option<tokio_util::sync::CancellationToken>) -> bool {
    abort.as_ref().is_some_and(|t| t.is_cancelled())
}

fn cache_with<R>(
    cache: &'static Mutex<Option<HashMap<String, R>>>,
    f: impl FnOnce(&mut HashMap<String, R>) -> (),
) {
    let mut guard = cache.lock().unwrap_or_else(|e| e.into_inner());
    let map = guard.get_or_insert_with(HashMap::new);
    f(map);
}

fn evict_oldest<V>(map: &mut HashMap<String, V>) {
    if map.len() >= CACHE_MAX_SIZE {
        if let Some(first) = map.keys().next().cloned() {
            map.remove(&first);
        }
    }
}

fn cached_token(user_token: &str) -> Option<String> {
    let mut guard = TOKEN_CACHE.lock().unwrap_or_else(|e| e.into_inner());
    let map = guard.as_mut()?;
    match map.get(user_token) {
        Some(e) if e.expires_at > now_sec() => Some(e.access_token.clone()),
        _ => None,
    }
}

fn store_token(user_token: &str, access_token: String) {
    cache_with(&TOKEN_CACHE, |map| {
        evict_oldest(map);
        map.insert(
            user_token.to_string(),
            TokenEntry {
                access_token,
                expires_at: now_sec() + 3600,
            },
        );
    });
}

fn delete_token(user_token: &str) {
    cache_with(&TOKEN_CACHE, |map| {
        map.remove(user_token);
    });
}

fn cached_session(user_token: &str) -> Option<String> {
    let guard = SESSION_CACHE.lock().unwrap_or_else(|e| e.into_inner());
    guard
        .as_ref()
        .and_then(|m| m.get(user_token))
        .map(|e| e.session_id.clone())
}

fn store_session(user_token: &str, session_id: String) {
    cache_with(&SESSION_CACHE, |map| {
        evict_oldest(map);
        map.insert(
            user_token.to_string(),
            SessionEntry {
                session_id,
                created_at: now_ms(),
            },
        );
    });
}

fn delete_session(user_token: &str) {
    cache_with(&SESSION_CACHE, |map| {
        map.remove(user_token);
    });
}

// --- helpers ----------------------------------------------------------------

/// `extractUserToken(credentials)` asal.
pub fn extract_user_token(credentials: &JsonValue) -> Option<String> {
    let raw = credential_str(credentials, "apiKey")
        .or_else(|| credential_str(credentials, "accessToken"))?;
    // Handle JSON-wrapped tokens (DeepSeek stores token as {"value":"..."})
    if let Ok(parsed) = serde_json::from_str::<JsonValue>(raw) {
        if let Some(v) = parsed.get("value").and_then(JsonValue::as_str) {
            return Some(v.to_string());
        }
    }
    Some(raw.to_string())
}

fn error_response(status: u16, message: &str, ds_code: Option<&str>) -> reqwest::Response {
    let code = ds_code
        .map(str::to_string)
        .unwrap_or_else(|| format!("HTTP_{status}"));
    let body = json!({
        "error": {
            "message": message,
            "type": "upstream_error",
            "code": code,
        }
    });
    rebuild_response(
        status,
        &[("Content-Type", "application/json")],
        body.to_string(),
    )
}

fn rebuild_response(status: u16, headers: &[(&str, &str)], body: String) -> reqwest::Response {
    let mut builder = axum::http::Response::builder().status(status);
    for (name, value) in headers {
        builder = builder.header(*name, *value);
    }
    let http_response = builder.body(body).expect("valid response builder");
    reqwest::Response::from(http_response)
}

/// `resolveModelOptions(model, bodyObj)` asal.
#[derive(Debug, Clone, PartialEq)]
pub struct ModelOptions {
    pub model_type: String,
    pub thinking_enabled: bool,
    pub search_enabled: bool,
}

fn js_truthy_number(value: &JsonValue) -> bool {
    // `!!bodyObj?.reasoning_effort` — truthiness JS.
    match value {
        JsonValue::Null => false,
        JsonValue::Bool(b) => *b,
        JsonValue::Number(n) => n.as_f64().map(|f| f != 0.0).unwrap_or(false),
        JsonValue::String(s) => !s.is_empty(),
        _ => true,
    }
}

fn resolve_model_options(model: &str, body_obj: &JsonValue) -> ModelOptions {
    let m = model.to_lowercase();
    let model_type = if m.contains("pro") || m.contains("expert") {
        "expert"
    } else {
        "default"
    }
    .to_string();
    let thinking_enabled = m.contains("r1")
        || m.contains("think")
        || m.contains("reason")
        || body_obj.get("thinking_enabled").and_then(JsonValue::as_bool) == Some(true)
        || body_obj.get("thinking").and_then(JsonValue::as_bool) == Some(true)
        || body_obj
            .get("reasoning_effort")
            .map(js_truthy_number)
            .unwrap_or(false);
    let search_enabled = m.contains("search")
        || body_obj.get("search_enabled").and_then(JsonValue::as_bool) == Some(true)
        || body_obj.get("search").and_then(JsonValue::as_bool) == Some(true)
        || body_obj.get("web_search").and_then(JsonValue::as_bool) == Some(true);
    ModelOptions {
        model_type,
        thinking_enabled,
        search_enabled,
    }
}

/// `generateFakeCookie()` asal.
pub fn generate_fake_cookie() -> String {
    let ts = now_ms();
    let hex = |n: usize| -> String {
        let mut s = String::with_capacity(n);
        let mut state = now_ms() as u64 ^ (std::process::id() as u64) << 32;
        for _ in 0..n {
            // LCG sederhana — nilai acak persis asal tidak penting (cookie palsu).
            state = state
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            let r = ((state >> 59) & 0xF) as u32;
            s.push(char::from_digit(r, 16).unwrap_or('0'));
        }
        s
    };
    let uid = || {
        let u = uuid::Uuid::new_v4().to_string();
        u
    };
    format!(
        "intercom-HWWAFSESTIME={ts}; HWWAFSESID={}; Hm_lvt_{}={}; _frid={}",
        hex(18),
        uid(),
        ts / 1000,
        uid()
    )
}

/// `solvePow(challenge, signal)` asal — `signal` kini dipoll di kepala
/// (token dari `req.abort` jalur trait; `None` = perilaku lama).
async fn solve_pow(
    challenge: &JsonValue,
    abort: &Option<tokio_util::sync::CancellationToken>,
) -> Result<String, String> {
    if is_aborted(abort) {
        return Err("Request aborted".to_string());
    }
    let difficulty = challenge.get("difficulty").cloned().unwrap_or(JsonValue::Null);
    let expire_at = challenge.get("expire_at").cloned().unwrap_or(JsonValue::Null);
    let answer = powSolver::solve_deepseek_pow_async(
        challenge.get("algorithm").and_then(JsonValue::as_str).unwrap_or(""),
        challenge.get("challenge").and_then(JsonValue::as_str).unwrap_or(""),
        challenge.get("salt").and_then(JsonValue::as_str).unwrap_or(""),
        &difficulty,
        &expire_at,
    )
    .await?;
    if answer < 0 {
        return Err("PoW solver failed".to_string());
    }
    use base64::Engine;
    let payload = json!({
        "algorithm": challenge.get("algorithm").cloned().unwrap_or(JsonValue::Null),
        "challenge": challenge.get("challenge").cloned().unwrap_or(JsonValue::Null),
        "salt": challenge.get("salt").cloned().unwrap_or(JsonValue::Null),
        "answer": answer,
        "signature": challenge.get("signature").cloned().unwrap_or(JsonValue::Null),
        "target_path": challenge.get("target_path").cloned().unwrap_or(JsonValue::Null),
    });
    Ok(base64::engine::general_purpose::STANDARD.encode(payload.to_string().as_bytes()))
}

// --- SSE transform / collect (satu line-processor, dua mode) ----------------

struct SseState {
    content: String,
    reasoning: String,
    current_path: String,
    saw_finished: bool,
    search_results: Vec<JsonValue>,
}

impl SseState {
    fn new() -> Self {
        SseState {
            content: String::new(),
            reasoning: String::new(),
            current_path: String::new(),
            saw_finished: false,
            search_results: Vec::new(),
        }
    }
}

enum LineOutcome {
    Continue,
    DoneNow, // "[DONE]" payload (stream mode)
}

struct LineProcessor<'a> {
    stream_model: &'a str,
    thinking_model: bool,
    on_text: Box<dyn FnMut(&str, &str) + Send + 'a>, // (formatted_text, path) — Send: future executor wajib Send (trait chatCore)
}

impl<'a> LineProcessor<'a> {
    fn send_by_path(&mut self, state: &mut SseState, raw: &str) {
        let text = format_stream_content(raw, self.stream_model);
        if text.is_empty() {
            return;
        }
        let mut path = state.current_path.clone();
        if path.is_empty() && self.thinking_model {
            path = "thinking".to_string();
        } else if path.is_empty() && is_search_model(self.stream_model) {
            path = "content".to_string();
        }
        (self.on_text)(&text, &path);
        if path == "thinking" {
            state.reasoning.push_str(&text);
        } else {
            state.content.push_str(&text);
        }
    }

    fn apply_fragment_type(state: &mut SseState, frag: &JsonValue) {
        let t = frag
            .get("type")
            .and_then(JsonValue::as_str)
            .unwrap_or("")
            .to_uppercase();
        if t == "THINK" {
            state.current_path = "thinking".to_string();
        } else if t == "ANSWER" || t == "RESPONSE" {
            state.current_path = "content".to_string();
        }
    }

    fn handle_fragment(&mut self, state: &mut SseState, frag: &JsonValue, set_path_from_type: bool) {
        if set_path_from_type {
            Self::apply_fragment_type(state, frag);
        }
        let content = match frag.get("content") {
            Some(JsonValue::String(s)) if !s.is_empty() => s.clone(),
            _ => return,
        };
        if !set_path_from_type {
            Self::apply_fragment_type(state, frag);
        }
        self.send_by_path(state, &content);
    }

    fn process_line(&mut self, state: &mut SseState, line: &str, stream_mode: bool) -> LineOutcome {
        if !line.starts_with("data: ") && !line.starts_with("data:") {
            return LineOutcome::Continue;
        }
        // `/^data:\s*/` — buang prefix lalu trim.
        let payload = line
            .trim_start_matches("data:")
            .trim_start_matches(|c: char| c.is_whitespace())
            .trim();
        if payload == "[DONE]" && stream_mode {
            return LineOutcome::DoneNow;
        }
        let Ok(data) = serde_json::from_str::<JsonValue>(payload) else {
            return LineOutcome::Continue;
        };
        let p = data.get("p").and_then(JsonValue::as_str).map(str::to_string);
        let o = data.get("o").and_then(JsonValue::as_str).map(str::to_string);
        let v = data.get("v").cloned().unwrap_or(JsonValue::Null);

        if v.is_object() {
            if let Some(resp) = v.get("response") {
                if resp.get("thinking_enabled").and_then(JsonValue::as_bool) == Some(true) {
                    state.current_path = "thinking".to_string();
                } else if resp.get("thinking_enabled").and_then(JsonValue::as_bool) == Some(false) {
                    state.current_path = "content".to_string();
                }
                if let Some(fragments) = resp.get("fragments").and_then(JsonValue::as_array) {
                    for frag in fragments.clone() {
                        self.handle_fragment(state, &frag, false);
                    }
                }
            }
        }

        if p.as_deref() == Some("response/fragments") {
            if let Some(arr) = v.as_array() {
                for frag in arr.clone() {
                    self.handle_fragment(state, &frag, true);
                }
            } else if v.is_object() {
                self.handle_fragment(state, &v, true);
            }
        }

        if p.as_deref() == Some("response") {
            if let Some(arr) = v.as_array() {
                for entry in arr {
                    if entry.get("p").and_then(JsonValue::as_str) == Some("response")
                        && entry
                            .get("v")
                            .and_then(|v| v.get("thinking_enabled"))
                            .and_then(JsonValue::as_bool)
                            == Some(true)
                    {
                        state.current_path = "thinking".to_string();
                    }
                }
            }
        }

        if p.as_deref() == Some("response/search_status") {
            return LineOutcome::Continue;
        }

        if p.as_deref() == Some("response/search_results") {
            if let Some(arr) = v.as_array() {
                if o.as_deref() != Some("BATCH") {
                    state.search_results = arr.clone();
                } else {
                    for op in arr {
                        let path = op.get("p").and_then(JsonValue::as_str).unwrap_or("");
                        if let Some(idx) = parse_cite_index_path(path) {
                            if let Some(slot) = state.search_results.get_mut(idx) {
                                if let Some(obj) = slot.as_object_mut() {
                                    obj.insert(
                                        "cite_index".to_string(),
                                        op.get("v").cloned().unwrap_or(JsonValue::Null),
                                    );
                                }
                            }
                        }
                    }
                }
            }
            return LineOutcome::Continue;
        }

        if let JsonValue::String(s) = &v {
            self.send_by_path(state, s);
        } else if p.as_deref() == Some("response") {
            if let Some(arr) = v.as_array() {
                for entry in arr {
                    if let Some(items) = entry.get("v").and_then(JsonValue::as_array) {
                        let joined: String = items
                            .iter()
                            .map(|item| item.get("content").and_then(JsonValue::as_str).unwrap_or(""))
                            .collect();
                        if !joined.is_empty() {
                            self.send_by_path(state, &joined);
                        }
                    }
                }
            }
        }

        if p.as_deref() == Some("response/status") && v.as_str() == Some("FINISHED") {
            state.saw_finished = true;
        }
        LineOutcome::Continue
    }
}

/// `/^(\d+)\/cite_index$/`
fn parse_cite_index_path(path: &str) -> Option<usize> {
    let (digits, suffix) = path.split_once('/')?;
    if suffix != "cite_index" || digits.is_empty() || !digits.chars().all(|c| c.is_ascii_digit()) {
        return None;
    }
    digits.parse::<usize>().ok()
}

fn split_lines(buffer: &mut String) -> Vec<String> {
    let mut lines = Vec::new();
    loop {
        match buffer.find('\n') {
            Some(i) => {
                let line: String = buffer.drain(..=i).collect();
                lines.push(line.trim_end_matches(['\n', '\r']).to_string());
            }
            None => break,
        }
    }
    lines
}

/// `transformSSE(deepseekStream, model)` asal — buffered (pola port):
/// baca seluruh upstream, transformasikan per-delta, bangun body SSE.
/// Drain 750ms asal dipertahankan semantiknya lewat
/// `create_finished_drain_scheduler` di atas guard: setelah FINISHED,
/// sisa payload (termasuk search_results) tetap diolah sebelum finish
/// di-emit; di build buffered ini drain berarti scheduler dijadwalkan
/// dan finish hanya dieksekusi sekali lewat guard yang sama.
pub async fn transform_sse(
    stream: reqwest::Response,
    model: &str,
    abort: Option<tokio_util::sync::CancellationToken>,
) -> String {
    let stream_model = if model.is_empty() { "deepseek-web" } else { model };
    let id = format!("chatcmpl-{}-{}", now_ms(), short_random());
    let created = now_sec();

    let mut out = String::new();
    let thinking_model = is_thinking_model(stream_model);

    // Guard sekali-jalan + drain scheduler persis asal: callback finish
    // menutup stream (citations + stop + [DONE]); scheduler menunda
    // pemanggilannya 750ms setelah FINISHED agar search_results telat
    // masih tertangkap sebelum close. Di build buffered, pemanggilan
    // finish dilakukan eksplisit di akhir; scheduler dipakai untuk
    // menandai jendela drain (semantik schedule/clear dipertahankan).
    let guard = create_finish_once_guard(|| {});
    let scheduler = create_finished_drain_scheduler({
        let g = guard.clone();
        move || g.finish_once()
    });

    // Processor nyata (emit chunk sinkron ke buffer output).
    let mut proc = Processor {
        stream_model,
        thinking_model,
        out: String::new(),
        emitted_role: false,
        id: id.clone(),
        created,
        state: SseState::new(),
    };

    let mut upstream = stream.bytes_stream();
    let mut buffer = String::new();
    let mut done_now = false;
    loop {
        if is_aborted(&abort) {
            break;
        }
        let Some(chunk) = upstream.next().await else { break };
        let chunk = match chunk {
            Ok(c) => c,
            Err(_) => break,
        };
        buffer.push_str(&String::from_utf8_lossy(&chunk));
        for line in split_lines(&mut buffer) {
            match proc.process_line(&line) {
                LineOutcome::DoneNow => {
                    done_now = true;
                    break;
                }
                LineOutcome::Continue => {}
            }
            if proc.state.saw_finished {
                scheduler.schedule_finish_after_drain();
            }
        }
        if done_now {
            break;
        }
    }

    // Finish sekali (citations bila ada, role, stop, [DONE]) — persis
    // callback `finishStream` asal. Scheduler dibersihkan agar timer
    // drain tidak memanggil finish kedua (guard juga menolak duplikat).
    scheduler.clear_finished_drain();
    guard.finish_once();
    proc.finish(&mut out);
    out
}

fn short_random() -> String {
    let mut s = String::with_capacity(6);
    let mut state = now_ms() as u64 ^ (std::process::id() as u64) << 17;
    for _ in 0..6 {
        state = state.wrapping_mul(2862933555777941757).wrapping_add(3037000493);
        let r = ((state >> 33) % 36) as u32;
        s.push(char::from_digit(r, 36).unwrap_or('0'));
    }
    s
}

fn chunk_json(id: &str, created: i64, model: &str, delta: JsonValue, finish: Option<&str>) -> JsonValue {
    json!({
        "id": id,
        "object": "chat.completion.chunk",
        "created": created,
        "model": model,
        "system_fingerprint": JsonValue::Null,
        "choices": [{
            "index": 0,
            "delta": delta,
            "finish_reason": finish.map(|f| JsonValue::String(f.to_string())).unwrap_or(JsonValue::Null),
            "logprobs": JsonValue::Null,
        }],
    })
}

/// Processor per-line dengan output kumulatif — dipakai `transform_sse`
/// (stream): meng-emit chunk OpenAI saat teks tiba.
struct Processor<'a> {
    stream_model: &'a str,
    thinking_model: bool,
    out: String,
    emitted_role: bool,
    id: String,
    created: i64,
    state: SseState,
}

impl<'a> Processor<'a> {
    fn ensure_role(&mut self) {
        if !self.emitted_role {
            self.emitted_role = true;
            let c = chunk_json(&self.id, self.created, self.stream_model, json!({"role": "assistant", "content": ""}), None);
            self.out.push_str(&sse_chunk(&c));
        }
    }

    fn emit(&mut self, delta: JsonValue, finish: Option<&str>) {
        let c = chunk_json(&self.id, self.created, self.stream_model, delta, finish);
        self.out.push_str(&sse_chunk(&c));
    }

    fn send_by_path(&mut self, raw: &str) {
        let text = format_stream_content(raw, self.stream_model);
        if text.is_empty() {
            return;
        }
        self.ensure_role();
        let mut path = self.state.current_path.clone();
        if path.is_empty() && self.thinking_model {
            path = "thinking".to_string();
        } else if path.is_empty() && is_search_model(self.stream_model) {
            path = "content".to_string();
        }
        if path == "thinking" {
            self.state.reasoning.push_str(&text);
            self.emit(json!({"reasoning_content": text}), None);
        } else {
            self.state.content.push_str(&text);
            self.emit(json!({"content": text}), None);
        }
    }

    fn apply_fragment_type(&mut self, frag: &JsonValue) {
        let t = frag.get("type").and_then(JsonValue::as_str).unwrap_or("").to_uppercase();
        if t == "THINK" {
            self.state.current_path = "thinking".to_string();
        } else if t == "ANSWER" || t == "RESPONSE" {
            self.state.current_path = "content".to_string();
        }
    }

    fn handle_fragment(&mut self, frag: &JsonValue, set_path_from_type: bool) {
        if set_path_from_type {
            self.apply_fragment_type(frag);
        }
        let content = match frag.get("content") {
            Some(JsonValue::String(s)) if !s.is_empty() => s.clone(),
            _ => return,
        };
        if !set_path_from_type {
            self.apply_fragment_type(frag);
        }
        self.send_by_path(&content);
    }

    fn process_line(&mut self, line: &str) -> LineOutcome {
        // Jalur stream terpisah dari `LineProcessor` (jalur collect)
        // agar emit chunk terjadi sinkron ke buffer.
        process_line_stream(self, line)
    }

    fn finish(&mut self, out: &mut String) {
        let citations = append_search_citations(&self.state.search_results, self.stream_model);
        if !citations.is_empty() {
            self.ensure_role();
            self.emit(json!({"content": format!("\n\n{citations}")}), None);
        }
        self.ensure_role();
        self.emit(json!({}), Some("stop"));
        self.out.push_str(SSE_DONE);
        out.push_str(&self.out);
    }
}

fn process_line_stream(proc: &mut Processor, line: &str) -> LineOutcome {
    if !line.starts_with("data: ") && !line.starts_with("data:") {
        return LineOutcome::Continue;
    }
    let payload = line
        .trim_start_matches("data:")
        .trim_start_matches(|c: char| c.is_whitespace())
        .trim();
    if payload == "[DONE]" {
        return LineOutcome::DoneNow;
    }
    let Ok(data) = serde_json::from_str::<JsonValue>(payload) else {
        return LineOutcome::Continue;
    };
    let p = data.get("p").and_then(JsonValue::as_str).map(str::to_string);
    let o = data.get("o").and_then(JsonValue::as_str).map(str::to_string);
    let v = data.get("v").cloned().unwrap_or(JsonValue::Null);

    if v.is_object() {
        if let Some(resp) = v.get("response") {
            if resp.get("thinking_enabled").and_then(JsonValue::as_bool) == Some(true) {
                proc.state.current_path = "thinking".to_string();
            } else if resp.get("thinking_enabled").and_then(JsonValue::as_bool) == Some(false) {
                proc.state.current_path = "content".to_string();
            }
            if let Some(fragments) = resp.get("fragments").and_then(JsonValue::as_array) {
                for frag in fragments.clone() {
                    proc.handle_fragment(&frag, false);
                }
            }
        }
    }

    if p.as_deref() == Some("response/fragments") {
        if let Some(arr) = v.as_array() {
            for frag in arr.clone() {
                proc.handle_fragment(&frag, true);
            }
        } else if v.is_object() {
            proc.handle_fragment(&v, true);
        }
    }

    if p.as_deref() == Some("response") {
        if let Some(arr) = v.as_array() {
            for entry in arr {
                if entry.get("p").and_then(JsonValue::as_str) == Some("response")
                    && entry.get("v").and_then(|x| x.get("thinking_enabled")).and_then(JsonValue::as_bool) == Some(true)
                {
                    proc.state.current_path = "thinking".to_string();
                }
            }
        }
    }

    if p.as_deref() == Some("response/search_status") {
        return LineOutcome::Continue;
    }

    if p.as_deref() == Some("response/search_results") {
        if let Some(arr) = v.as_array() {
            if o.as_deref() != Some("BATCH") {
                proc.state.search_results = arr.clone();
            } else {
                for op in arr {
                    let path = op.get("p").and_then(JsonValue::as_str).unwrap_or("");
                    if let Some(idx) = parse_cite_index_path(path) {
                        if let Some(slot) = proc.state.search_results.get_mut(idx) {
                            if let Some(obj) = slot.as_object_mut() {
                                obj.insert("cite_index".to_string(), op.get("v").cloned().unwrap_or(JsonValue::Null));
                            }
                        }
                    }
                }
            }
        }
        return LineOutcome::Continue;
    }

    if let JsonValue::String(s) = &v {
        proc.send_by_path(s);
    } else if p.as_deref() == Some("response") {
        if let Some(arr) = v.as_array() {
            for entry in arr {
                if let Some(items) = entry.get("v").and_then(JsonValue::as_array) {
                    let joined: String = items
                        .iter()
                        .map(|item| item.get("content").and_then(JsonValue::as_str).unwrap_or(""))
                        .collect();
                    if !joined.is_empty() {
                        proc.send_by_path(&joined);
                    }
                }
            }
        }
    }

    if p.as_deref() == Some("response/status") && v.as_str() == Some("FINISHED") {
        proc.state.saw_finished = true;
    }
    LineOutcome::Continue
}

/// `collectSSEContent(deepseekStream, model)` asal → `{content, reasoningContent}`.
pub async fn collect_sse_content(
    stream: reqwest::Response,
    model: &str,
    abort: Option<tokio_util::sync::CancellationToken>,
) -> Result<(String, String), String> {
    let stream_model = if model.is_empty() { "deepseek-web" } else { model };
    let thinking_model = is_thinking_model(stream_model);
    let mut state = SseState::new();
    let mut processor = LineProcessor {
        stream_model,
        thinking_model,
        on_text: Box::new(|_t: &str, _p: &str| {}),
    };
    let mut upstream = stream.bytes_stream();
    let mut buffer = String::new();
    loop {
        if is_aborted(&abort) {
            return Err("Request aborted".to_string());
        }
        let Some(chunk) = upstream.next().await else { break };
        let chunk = match chunk {
            Ok(c) => c,
            Err(_) => break,
        };
        buffer.push_str(&String::from_utf8_lossy(&chunk));
        for line in split_lines(&mut buffer) {
            processor.process_line(&mut state, &line, false);
        }
    }
    let citations = append_search_citations(&state.search_results, stream_model);
    if !citations.is_empty() {
        state.content.push_str(&format!("\n\n{citations}"));
    }
    if !state.saw_finished {
        return Err(
            "DeepSeek web session ended before completion (no FINISHED signal received) — \
             likely a dropped cookie session or network interruption upstream. Retry the request."
                .to_string(),
        );
    }
    Ok((state.content, state.reasoning))
}

// --- prompt builder ---------------------------------------------------------

fn extract_message_text(content: &JsonValue) -> String {
    match content {
        JsonValue::Array(items) => items
            .iter()
            .filter(|item| item.get("type").and_then(JsonValue::as_str) == Some("text"))
            .filter_map(|item| item.get("text").and_then(JsonValue::as_str))
            .collect::<Vec<_>>()
            .join("\n"),
        JsonValue::String(s) => s.clone(),
        JsonValue::Null => String::new(),
        other => other.to_string(),
    }
}

/// `messagesToPrompt(messages, historyWindow = 0)` asal.
pub fn messages_to_prompt(messages: &[JsonValue], history_window: usize) -> String {
    if messages.is_empty() {
        return String::new();
    }
    let mut system_parts: Vec<String> = Vec::new();
    let mut conversation: Vec<(String, String)> = Vec::new();
    let mut call_name_by_id: HashMap<String, String> = HashMap::new();
    let mut last_user_content = String::new();
    for m in messages {
        let role = m.get("role").and_then(JsonValue::as_str).unwrap_or("");
        let text = extract_message_text(m.get("content").unwrap_or(&JsonValue::Null)).trim().to_string();
        if role == "system" {
            if !text.is_empty() {
                system_parts.push(text);
            }
        } else if role == "user" || role == "assistant" {
            if !text.is_empty() {
                conversation.push((role.to_string(), text.clone()));
            }
            if role == "user" {
                last_user_content = text.clone();
            }
            if let Some(calls) = m.get("tool_calls").and_then(JsonValue::as_array) {
                for c in calls {
                    if let (Some(id), Some(name)) = (
                        c.get("id").and_then(JsonValue::as_str),
                        c.get("function").and_then(|f| f.get("name")).and_then(JsonValue::as_str),
                    ) {
                        call_name_by_id.insert(id.to_string(), name.to_string());
                    }
                }
            }
        } else if role == "tool" {
            if !text.is_empty() {
                let name = m
                    .get("tool_call_id")
                    .and_then(JsonValue::as_str)
                    .and_then(|id| call_name_by_id.get(id).cloned())
                    .or_else(|| m.get("name").and_then(JsonValue::as_str).map(str::to_string))
                    .unwrap_or_else(|| "tool".to_string());
                conversation.push(("tool".to_string(), format!("({name}) {text}")));
            }
        }
    }

    let mut parts: Vec<String> = Vec::new();
    if !system_parts.is_empty() {
        parts.push(system_parts.join("\n\n"));
    }
    let effective_window = if history_window > 0 {
        history_window
    } else if conversation.len() > 1 {
        DEFAULT_AUTO_HISTORY_WINDOW
    } else {
        0
    };
    if effective_window > 0 && conversation.len() > 1 {
        let start = conversation.len().saturating_sub(effective_window);
        let transcript = conversation[start..]
            .iter()
            .map(|(role, text)| {
                if role == "assistant" {
                    format!("Assistant: {text}")
                } else if role == "tool" {
                    format!("Tool result {text}")
                } else {
                    format!("User: {text}")
                }
            })
            .collect::<Vec<_>>()
            .join("\n\n");
        parts.push(transcript);
    } else if !last_user_content.is_empty() {
        parts.push(last_user_content);
    }
    strip_markdown_images(&parts.join("\n\n"))
}

/// `/!\[.*?\]\(.*?\)/g` — penghapusan manual gambar markdown.
fn strip_markdown_images(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let bytes = text.as_bytes();
    let mut i = 0usize;
    while i < bytes.len() {
        if bytes[i] == b'!' && bytes.get(i + 1) == Some(&b'[') {
            if let Some(close_bracket) = text[i + 2..].find(']') {
                let after = i + 2 + close_bracket;
                if bytes.get(after + 1) == Some(&b'(') {
                    if let Some(close_paren) = text[after + 2..].find(')') {
                        i = after + 2 + close_paren + 1;
                        continue;
                    }
                }
            }
        }
        let b = bytes[i];
        let len = if b < 0x80 { 1 } else if b >= 0xf0 { 4 } else if b >= 0xe0 { 3 } else { 2 };
        let end = (i + len).min(bytes.len());
        out.push_str(&text[i..end]);
        i = end;
    }
    out
}

// --- DeepSeek API calls ------------------------------------------------------

/// `acquireAccessToken(userToken, signal, log)` asal — `signal` kini
/// dipoll di kepala (token dari `req.abort`; `None` = perilaku lama).
pub async fn acquire_access_token(
    user_token: &str,
    abort: &Option<tokio_util::sync::CancellationToken>,
) -> Result<String, String> {
    if is_aborted(abort) {
        return Err("Request aborted".to_string());
    }
    if let Some(cached) = cached_token(user_token) {
        return Ok(cached);
    }
    tracing::info!(target: "DEEPSEEK-WEB", "Acquiring access token from /users/current...");
    let client = reqwest::Client::new();
    let mut request = client.get(format!("{DEEPSEEK_API_BASE}/v0/users/current"));
    for (k, v) in fake_headers() {
        request = request.header(k, v);
    }
    request = request.header("Authorization", format!("Bearer {user_token}"));
    let resp = request.send().await.map_err(|e| e.to_string())?;
    let status = resp.status().as_u16();
    if status == 401 || status == 403 {
        return Err("Token invalid or expired — get a new userToken from DeepSeek localStorage".to_string());
    }
    if !resp.status().is_success() {
        return Err(format!("users/current HTTP {status}"));
    }
    let json: JsonValue = resp.json().await.map_err(|e| e.to_string())?;
    if let Some(code) = json.get("code").and_then(JsonValue::as_i64) {
        if code != 0 {
            let err_msg = json
                .get("msg")
                .and_then(JsonValue::as_str)
                .map(str::to_string)
                .or_else(|| {
                    json.get("data")
                        .and_then(|d| d.get("biz_msg"))
                        .and_then(JsonValue::as_str)
                        .map(str::to_string)
                })
                .unwrap_or_else(|| format!("error code {code}"));
            delete_token(user_token);
            return Err(format!("DeepSeek rejected token: {err_msg}"));
        }
    }
    let biz_data = json
        .get("data")
        .and_then(|d| d.get("biz_data"))
        .or_else(|| json.get("biz_data"));
    let access_token = biz_data.and_then(|b| b.get("token")).and_then(JsonValue::as_str);
    let Some(access_token) = access_token else {
        let err_msg = json
            .get("msg")
            .and_then(JsonValue::as_str)
            .map(str::to_string)
            .or_else(|| {
                json.get("data")
                    .and_then(|d| d.get("biz_msg"))
                    .and_then(JsonValue::as_str)
                    .map(str::to_string)
            })
            .unwrap_or_else(|| "Unknown error".to_string());
        return Err(format!("Failed to acquire token: {err_msg}"));
    };
    let access_token = access_token.to_string();
    // JS hanya mencatat panjang, tidak pernah token itu sendiri.
    tracing::info!(target: "DEEPSEEK-WEB", "Access token acquired ({} chars)", access_token.len());
    store_token(user_token, access_token.clone());
    Ok(access_token)
}

/// Payload error DeepSeek (`parseDeepSeekErrorPayload`) → `(code, message)`.
fn parse_deepseek_error_payload(payload: &JsonValue) -> Option<(i64, String)> {
    if !payload.is_object() {
        return None;
    }
    let code = payload.get("code").and_then(JsonValue::as_i64);
    let msg = payload.get("msg").and_then(JsonValue::as_str);
    let biz_msg = payload
        .get("data")
        .and_then(|d| d.get("biz_msg"))
        .and_then(JsonValue::as_str);
    let message_raw = msg.or(biz_msg).unwrap_or("").to_string();
    match code {
        Some(c) if c != 0 => Some((c, {
            if message_raw.is_empty() {
                format!("DeepSeek error {c}")
            } else {
                message_raw
            }
        })),
        _ => None,
    }
}

/// `createSession(accessToken, signal)` asal — `signal` dipoll di kepala.
async fn create_session(
    access_token: &str,
    abort: &Option<tokio_util::sync::CancellationToken>,
) -> Result<String, String> {
    if is_aborted(abort) {
        return Err("Request aborted".to_string());
    }
    let client = reqwest::Client::new();
    let mut request = client.post(format!("{DEEPSEEK_API_BASE}/v0/chat_session/create"));
    for (k, v) in fake_headers() {
        request = request.header(k, v);
    }
    request = request
        .header("Content-Type", "application/json")
        .header("Authorization", format!("Bearer {access_token}"))
        .header("Cookie", generate_fake_cookie())
        .body("{}");
    let resp = request.send().await.map_err(|e| e.to_string())?;
    if !resp.status().is_success() {
        return Err(format!("chat_session/create HTTP {}", resp.status().as_u16()));
    }
    let json: JsonValue = resp.json().await.map_err(|e| e.to_string())?;
    let biz_data = json
        .get("data")
        .and_then(|d| d.get("biz_data"))
        .or_else(|| json.get("biz_data"));
    let id = biz_data
        .and_then(|b| b.get("chat_session").and_then(|s| s.get("id")))
        .and_then(JsonValue::as_str);
    match id {
        Some(id) => Ok(id.to_string()),
        None => Err(format!(
            "No session id: code={}",
            json.get("code").map(|c| c.to_string()).unwrap_or_else(|| "undefined".to_string())
        )),
    }
}

/// `deleteSessionOnDeepSeek(accessToken, sessionId)` asal — best-effort.
async fn delete_session_on_deepseek(access_token: &str, session_id: &str) {
    let client = reqwest::Client::new();
    let mut request = client.post(format!("{DEEPSEEK_API_BASE}/v0/chat_session/delete"));
    for (k, v) in fake_headers() {
        request = request.header(k, v);
    }
    let body = json!({ "chat_session_id": session_id }).to_string();
    let _ = request
        .header("Content-Type", "application/json")
        .header("Authorization", format!("Bearer {access_token}"))
        .body(body)
        .send()
        .await;
}

/// `getPowChallenge(accessToken, signal, targetPath)` asal — `signal`
/// dipoll di kepala; fetch internal `pow.rs` tidak di-race (titik putus
/// wave ini, lihat catatan modul).
async fn get_pow_challenge(
    access_token: &str,
    abort: &Option<tokio_util::sync::CancellationToken>,
) -> Result<JsonValue, String> {
    if is_aborted(abort) {
        return Err("Request aborted".to_string());
    }
    pow::request_deepseek_pow_challenge(&PowChallengeOptions {
        headers: fake_headers(),
        access_token: access_token.to_string(),
        target_path: "/api/v0/chat/completion".to_string(),
    })
    .await
}

// --- tool-aware result (tanpa tool_calls; dipakai cabang non-tool) ----------

/// `buildToolAwareOpenAIResult(opts)` asal — kini menerima `tool_calls`
/// hasil `parseDeepSeekToolCalls` (None/kosong = jalur plain persis asal).
#[allow(clippy::too_many_arguments)]
fn build_tool_aware_open_ai_result(
    stream: bool,
    client_model: &str,
    content: &str,
    reasoning_content: &str,
    tool_calls: Option<&[JsonValue]>,
    req_headers: &Headers,
    request_payload: &JsonValue,
) -> ExecuteResultOut {
    let has_calls = tool_calls.is_some_and(|c| !c.is_empty());
    let id = format!("chatcmpl-{}", now_ms());
    let created = now_sec();
    if stream {
        let mut out = String::new();
        let emit = |out: &mut String, delta: JsonValue, finish: Option<&str>| {
            out.push_str(&sse_chunk(&chunk_json(&id, created, client_model, delta, finish)));
        };
        emit(&mut out, json!({"role": "assistant", "content": ""}), None);
        if !reasoning_content.is_empty() {
            emit(&mut out, json!({"reasoning_content": reasoning_content}), None);
        }
        if !content.is_empty() {
            emit(&mut out, json!({"content": content}), None);
        }
        if has_calls {
            let calls: Vec<JsonValue> = tool_calls
                .unwrap()
                .iter()
                .enumerate()
                .map(|(idx, tc)| {
                    json!({
                        "index": idx,
                        "id": tc.get("id").cloned().unwrap_or(JsonValue::Null),
                        "type": "function",
                        "function": {
                            "name": tc.get("function").and_then(|f| f.get("name")).cloned().unwrap_or(JsonValue::Null),
                            "arguments": tc.get("function").and_then(|f| f.get("arguments")).cloned().unwrap_or(JsonValue::Null),
                        },
                    })
                })
                .collect();
            emit(&mut out, json!({"tool_calls": calls}), None);
        }
        emit(&mut out, json!({}), Some(if has_calls { "tool_calls" } else { "stop" }));
        out.push_str(SSE_DONE);
        let mut builder = axum::http::Response::builder().status(200);
        for (k, v) in SSE_HEADERS_NO_BUFFER {
            builder = builder.header(*k, *v);
        }
        let http_response = builder.body(out).expect("valid response builder");
        return ExecuteResultOut {
            response: reqwest::Response::from(http_response),
            url: COMPLETION_URL.to_string(),
            headers: req_headers.clone(),
            transformed_body: request_payload.clone(),
        };
    }
    let mut message = json!({"role": "assistant", "content": content});
    if !reasoning_content.is_empty() {
        message["reasoning_content"] = JsonValue::String(reasoning_content.to_string());
    }
    if has_calls {
        message["tool_calls"] = JsonValue::Array(tool_calls.unwrap().to_vec());
        if content.is_empty() {
            message["content"] = JsonValue::Null;
        }
    }
    let body = json!({
        "id": id,
        "object": "chat.completion",
        "created": created,
        "model": client_model,
        "choices": [{"index": 0, "message": message, "finish_reason": if has_calls { "tool_calls" } else { "stop" }, "logprobs": JsonValue::Null}],
        "usage": {"prompt_tokens": 0, "completion_tokens": 0, "total_tokens": 0},
    });
    ExecuteResultOut {
        response: rebuild_response(200, &[("Content-Type", "application/json")], body.to_string()),
        url: COMPLETION_URL.to_string(),
        headers: req_headers.clone(),
        transformed_body: request_payload.clone(),
    }
}

/// Hasil `execute` JS (`{ response, url, headers, transformedBody }`).
#[derive(Debug)]
pub struct ExecuteResultOut {
    pub response: reqwest::Response,
    pub url: String,
    pub headers: Headers,
    pub transformed_body: JsonValue,
}

fn result_out(
    response: reqwest::Response,
    url: &str,
    headers: Headers,
    transformed_body: &JsonValue,
) -> ExecuteResultOut {
    ExecuteResultOut {
        response,
        url: url.to_string(),
        headers,
        transformed_body: transformed_body.clone(),
    }
}

// --- executor -----------------------------------------------------------------

/// `DeepSeekWebExecutor extends BaseExecutor` asal.
#[derive(Clone)]
pub struct DeepSeekWebExecutor {
    pub base: BaseExecutor,
}

impl Default for DeepSeekWebExecutor {
    fn default() -> Self {
        Self::new()
    }
}

impl DeepSeekWebExecutor {
    /// `constructor()`: `super("deepseek-web", { baseUrl: DEEPSEEK_WEB_BASE })`.
    pub fn new() -> Self {
        DeepSeekWebExecutor {
            base: BaseExecutor::new(
                "deepseek-web",
                Some(json!({ "baseUrl": DEEPSEEK_WEB_BASE })),
            ),
        }
    }

    pub fn get_provider(&self) -> &str {
        &self.base.provider
    }

    /// `testConnection(credentials, signal)` asal — async: hanya cek token
    /// dapat ditukar (`acquireAccessToken`), bukan validasi format.
    pub async fn test_connection(&self, credentials: &JsonValue) -> bool {
        let Some(user_token) = extract_user_token(credentials) else {
            return false;
        };
        acquire_access_token(&user_token, &None).await.map(|t| !t.is_empty()).unwrap_or(false)
    }

    /// `execute({ model, body, stream, credentials, signal, log })` asal.
    /// Signature publik dipertahankan (delegasi tanpa token = perilaku
    /// lama); jalur trait memakai `execute_with_abort` dengan
    /// `Some(req.abort.clone())`.
    pub async fn execute(
        &self,
        model: &str,
        body: &JsonValue,
        stream: bool,
        credentials: &JsonValue,
    ) -> ExecuteResultOut {
        self.execute_with_abort(model, body, stream, credentials, None).await
    }

    async fn execute_with_abort(
        &self,
        model: &str,
        body: &JsonValue,
        stream: bool,
        credentials: &JsonValue,
        abort: Option<tokio_util::sync::CancellationToken>,
    ) -> ExecuteResultOut {
        let body_obj = body.clone();
        let requested_tools: Vec<JsonValue> = body_obj
            .get("tools")
            .and_then(JsonValue::as_array)
            .cloned()
            .unwrap_or_default();
        let has_tools = !requested_tools.is_empty();
        // Kontrak tool asal (`serializeDeepSeekToolPrompt`) — kosong bila
        // tanpa tools; dipakai untuk prompt + parsing balasan di bawah.
        let tool_system_prompt = if has_tools {
            crate::open_sse_translator::deepseek_web_tools::serialize_deepseek_tool_prompt(
                Some(&requested_tools),
            )
        } else {
            String::new()
        };
        let requested_tools_for_inner = requested_tools.clone();

        let messages: Vec<JsonValue> = body_obj
            .get("messages")
            .and_then(JsonValue::as_array)
            .cloned()
            .unwrap_or_default();
        let raw_creds = credentials.clone();

        let Some(user_token) = extract_user_token(&raw_creds) else {
            return result_out(
                error_response(
                    400,
                    "Missing userToken — paste it from DeepSeek localStorage (DevTools → Application → Local Storage → chat.deepseek.com → userToken)",
                    None,
                ),
                COMPLETION_URL,
                Headers::new(),
                body,
            );
        };

        let opts = resolve_model_options(model, &body_obj);
        let psd = raw_creds
            .get("providerSpecificData")
            .cloned()
            .unwrap_or(JsonValue::Null);
        let persist_session = psd.get("persistSession").and_then(JsonValue::as_bool) == Some(true);
        let history_window = psd
            .get("historyWindow")
            .and_then(JsonValue::as_u64)
            .filter(|n| *n > 0)
            .unwrap_or(0) as usize;

        match self
            .execute_inner(
                model,
                &body_obj,
                &messages,
                history_window,
                persist_session,
                &opts,
                &user_token,
                stream,
                has_tools.then_some(&requested_tools_for_inner),
                &tool_system_prompt,
                abort,
            )
            .await
        {
            Ok(out) => out,
            Err(e) => {
                // mapping catch asal: AbortError -> 499, lain -> 502.
                // Abort klien dari token adalah error konstan
                // "Request aborted" (atau terbingkus format internal
                // "...: Request aborted"): exact match, bukan substring
                // `aborted` bebas pada seluruh error upstream.
                if e.contains("AbortError")
                    || e == "Request aborted"
                    || e.ends_with(": Request aborted")
                {
                    result_out(
                        error_response(499, "Request cancelled", None),
                        COMPLETION_URL,
                        Headers::new(),
                        body,
                    )
                } else {
                    result_out(
                        error_response(502, &format!("DeepSeek error: {e}"), None),
                        COMPLETION_URL,
                        Headers::new(),
                        body,
                    )
                }
            }
        }
    }

    async fn execute_inner(
        &self,
        model: &str,
        body_obj: &JsonValue,
        messages: &[JsonValue],
        history_window: usize,
        persist_session: bool,
        opts: &ModelOptions,
        user_token: &str,
        stream: bool,
        requested_tools: Option<&[JsonValue]>,
        tool_system_prompt: &str,
        abort: Option<tokio_util::sync::CancellationToken>,
    ) -> Result<ExecuteResultOut, String> {
        if is_aborted(&abort) {
            return Err("Request aborted".to_string());
        }
        let t0 = now_ms();
        let access_token = acquire_access_token(user_token, &abort).await?;
        tracing::info!(target: "DEEPSEEK-WEB", "Token acquired in {}ms", now_ms() - t0);

        // Tool (agentic): replay seluruh trajectory incl. tool results;
        // plain chat mempertahankan perilaku legacy window.
        let prompt = if let Some(tools) = requested_tools {
            let _ = tools;
            crate::open_sse_translator::deepseek_web_tools::build_tool_conversation_prompt(
                messages,
                tool_system_prompt,
            )
        } else {
            messages_to_prompt(messages, history_window)
        };
        tracing::info!(
            target: "DEEPSEEK-WEB",
            "model_type={}, thinking={}, search={}, stream={}, persist={}, window={}",
            opts.model_type, opts.thinking_enabled, opts.search_enabled, stream, persist_session, history_window
        );

        // Satu percobaan completion terhadap session id tertentu.
        let perform = |access_token: String,
                       sid: String,
                       prompt: String,
                       opts: ModelOptions,
                       ref_file_ids: JsonValue,
                       tz_offset: i64,
                       abort: Option<tokio_util::sync::CancellationToken>|
         -> futures_util::future::BoxFuture<'static, Result<(reqwest::Response, Headers, JsonValue), String>> {
            Box::pin(async move {
                let challenge = get_pow_challenge(&access_token, &abort).await?;
                let pow_answer = solve_pow(&challenge, &abort).await?;
                let mut req_headers = Headers::new();
                for (k, v) in fake_headers() {
                    req_headers.0.push((k, v));
                }
                req_headers.set("Content-Type", "application/json");
                req_headers.set("Authorization", &format!("Bearer {access_token}"));
                req_headers.set("X-Ds-Pow-Response", &pow_answer);
                req_headers.set("X-Client-Timezone-Offset", &tz_offset.to_string());
                req_headers.set("Cookie", &generate_fake_cookie());
                let request_payload = json!({
                    "chat_session_id": sid,
                    "parent_message_id": JsonValue::Null,
                    "model_type": opts.model_type,
                    "prompt": prompt,
                    "ref_file_ids": ref_file_ids,
                    "thinking_enabled": opts.thinking_enabled,
                    "search_enabled": opts.search_enabled,
                    "preempt": false,
                });
                let client = reqwest::Client::new();
                let mut request = client.post(COMPLETION_URL);
                for (k, v) in &req_headers.0 {
                    request = request.header(k.as_str(), v.as_str());
                }
                let resp = request.body(request_payload.to_string()).send().await.map_err(|e| e.to_string())?;
                Ok((resp, req_headers, request_payload))
            })
        };

        let ref_file_ids = body_obj
            .get("ref_file_ids")
            .cloned()
            .unwrap_or_else(|| JsonValue::Array(Vec::new()));
        let tz_offset = local_tz_offset_seconds();

        // Acquire session (persist: reuse per userToken; else fresh).
        let t0 = now_ms();
        let (mut session_id, mut reused_session) = if persist_session {
            match cached_session(user_token) {
                Some(id) => (id, true),
                None => {
                    let created = create_session(&access_token, &abort).await?;
                    store_session(user_token, created.clone());
                    (created, false)
                }
            }
        } else {
            (create_session(&access_token, &abort).await?, false)
        };
        tracing::info!(
            target: "DEEPSEEK-WEB",
            "Session {} in {}ms",
            if reused_session { "reused" } else { "created" },
            now_ms() - t0
        );

        let t0 = now_ms();
        tracing::info!(target: "DEEPSEEK-WEB", "POST {COMPLETION_URL}");
        let (mut resp, mut req_headers, mut request_payload) = perform(
            access_token.clone(),
            session_id.clone(),
            prompt.clone(),
            opts.clone(),
            ref_file_ids.clone(),
            tz_offset,
            abort.clone(),
        )
        .await?;
        tracing::info!(
            target: "DEEPSEEK-WEB",
            "Completion response in {}ms, status={}",
            now_ms() - t0,
            resp.status().as_u16()
        );

        // Session reuse yang gagal kemungkinan stale — retry sekali fresh.
        if !resp.status().is_success() && persist_session && reused_session {
            tracing::warn!(target: "DEEPSEEK-WEB", "Reused session failed — retrying with a fresh session");
            delete_session(user_token);
            session_id = create_session(&access_token, &abort).await?;
            store_session(user_token, session_id.clone());
            reused_session = false;
            let r = perform(
                access_token.clone(),
                session_id.clone(),
                prompt.clone(),
                opts.clone(),
                ref_file_ids.clone(),
                tz_offset,
                abort.clone(),
            )
            .await?;
            resp = r.0;
            req_headers = r.1;
            request_payload = r.2;
        }

        if !resp.status().is_success() {
            let status = resp.status().as_u16();
            let mut err_msg = format!("DeepSeek API error ({status})");
            if status == 401 || status == 403 {
                delete_token(user_token);
                err_msg = "DeepSeek token expired — get a fresh userToken from localStorage.".to_string();
            } else if status == 429 {
                err_msg = "DeepSeek rate limited. Wait and retry.".to_string();
            }
            tracing::warn!(target: "DEEPSEEK-WEB", "{err_msg}");
            if let Ok(err_body) = resp.json::<JsonValue>().await {
                if let Some(code) = err_body.get("code") {
                    let code_s = code.to_string();
                    if code_s != "0" && !code.is_null() {
                        let msg_s = err_body.get("msg").and_then(JsonValue::as_str).unwrap_or("");
                        err_msg = format!("DeepSeek error {}: {}", code_s, msg_s);
                    }
                }
            }
            if persist_session {
                delete_session(user_token);
            }
            delete_session_on_deepseek(&access_token, &session_id).await;
            return Ok(result_out(
                error_response(status, &err_msg, None),
                COMPLETION_URL,
                req_headers,
                &request_payload,
            ));
        }

        // HTTP 200 dengan error JSON DeepSeek?
        let ct = resp
            .headers()
            .get("content-type")
            .and_then(|v| v.to_str().ok())
            .unwrap_or("")
            .to_string();
        if ct.contains("application/json") {
            // Body perlu dibaca penuh untuk cek; clone tidak tersedia untuk
            // stream — body dibaca sekali di sini (resp berpindah).
            let text = resp.text().await.unwrap_or_default();
            if let Ok(parsed_json) = serde_json::from_str::<JsonValue>(&text) {
                if let Some((code, message)) = parse_deepseek_error_payload(&parsed_json) {
                    let err_msg = format!("DeepSeek error {code}: {message}");
                    tracing::warn!(target: "DEEPSEEK-WEB", "{err_msg}");
                    let status: u16 = if code == 40003 {
                        401
                    } else if code == 40002 {
                        429
                    } else {
                        502
                    };
                    if code == 40003 {
                        delete_token(user_token);
                    }
                    if persist_session {
                        delete_session(user_token);
                    }
                    delete_session_on_deepseek(&access_token, &session_id).await;
                    return Ok(result_out(
                        error_response(status, &err_msg, Some(&code.to_string())),
                        COMPLETION_URL,
                        req_headers,
                        &request_payload,
                    ));
                }
                if !persist_session {
                    delete_session_on_deepseek(&access_token, &session_id).await;
                }
                return Ok(result_out(
                    rebuild_response(200, &[("Content-Type", "application/json")], text),
                    COMPLETION_URL,
                    req_headers,
                    &request_payload,
                ));
            }
            // bukan JSON valid — lanjut sebagai stream kosong (asal: catch kosong).
            return Ok(result_out(
                rebuild_response(200, &[("Content-Type", "application/json")], text),
                COMPLETION_URL,
                req_headers,
                &request_payload,
            ));
        }

        // Cleanup: sesi persistent dipertahankan; non-persistent dihapus
        // setelah stream selesai dibaca (buffered: langsung di sini).
        let cleanup = |access_token: String, session_id: String, persist: bool| async move {
            if !persist {
                delete_session_on_deepseek(&access_token, &session_id).await;
            }
        };

        let client_model = if model.trim().is_empty() {
            "deepseek-web"
        } else {
            model.trim()
        };

        // Cabang tool (persis asal): buffer balasan penuh, parse menjadi
        // OpenAI tool_calls; envelope malformed -> repair sekali di sesi
        // fresh, kegagalan kedua -> 502 eksplisit.
        if let Some(tools) = requested_tools {
            let binding =
                crate::open_sse_translator::deepseek_web_tool_binding::module_name();
            let _ = binding;
            let (mut content, reasoning_content) =
                collect_sse_content(resp, client_model, abort.clone()).await?;
            let id_seed = format!("call-{}", now_ms());
            let mut parsed =
                crate::open_sse_translator::deepseek_web_tools::parse_deepseek_tool_calls(
                    Some(&content),
                    &id_seed,
                    Some(tools),
                );
            if crate::open_sse_translator::deepseek_web_tool_binding::has_malformed_deepseek_tool_intent(
                &parsed.content,
                tools,
            ) {
                tracing::warn!(target: "DEEPSEEK-WEB", "Malformed tool envelope — retrying once with nonce binding");
                delete_session(user_token);
                delete_session_on_deepseek(&access_token, &session_id).await;
                session_id = create_session(&access_token, &abort).await?;
                if persist_session {
                    store_session(user_token, session_id.clone());
                }
                let repair_prompt = format!(
                    "{prompt}\n\nYour previous response used an invalid tool envelope and was rejected.\n\nRetry the requested next action from scratch. Follow the client tool contract exactly, including its _nonce binding and argument schema. Do not emit bare JSON or unbound DSML."
                );
                let r = perform(
                    access_token.clone(),
                    session_id.clone(),
                    repair_prompt,
                    opts.clone(),
                    ref_file_ids.clone(),
                    tz_offset,
                    abort.clone(),
                )
                .await?;
                resp = r.0;
                req_headers = r.1;
                request_payload = r.2;
                if !resp.status().is_success() {
                    cleanup(access_token.clone(), session_id.clone(), persist_session).await;
                    return Ok(result_out(
                        error_response(502, "DeepSeek tool-call repair request failed.", None),
                        COMPLETION_URL,
                        req_headers,
                        &request_payload,
                    ));
                }
                (content, _) = collect_sse_content(resp, client_model, abort.clone()).await?;
                let id_seed2 = format!("call-{}", now_ms());
                parsed =
                    crate::open_sse_translator::deepseek_web_tools::parse_deepseek_tool_calls(
                        Some(&content),
                        &id_seed2,
                        Some(tools),
                    );
                if crate::open_sse_translator::deepseek_web_tool_binding::has_malformed_deepseek_tool_markup(
                    &parsed.content,
                ) {
                    cleanup(access_token.clone(), session_id.clone(), persist_session).await;
                    return Ok(result_out(
                        error_response(502, "DeepSeek emitted an invalid tool call after repair.", None),
                        COMPLETION_URL,
                        req_headers,
                        &request_payload,
                    ));
                }
            }
            cleanup(access_token.clone(), session_id.clone(), persist_session).await;
            let _ = reused_session;
            return Ok(build_tool_aware_open_ai_result(
                stream,
                client_model,
                &parsed.content,
                &reasoning_content,
                parsed.tool_calls.as_deref(),
                &req_headers,
                &request_payload,
            ));
        }

        if stream {
            let body_sse = transform_sse(resp, client_model, abort.clone()).await;
            if is_aborted(&abort) {
                cleanup(access_token.clone(), session_id.clone(), persist_session).await;
                return Err("Request aborted".to_string());
            }
            cleanup(access_token.clone(), session_id.clone(), persist_session).await;
            let mut builder = axum::http::Response::builder().status(200);
            for (k, v) in SSE_HEADERS_NO_BUFFER {
                builder = builder.header(*k, *v);
            }
            let http_response = builder.body(body_sse).expect("valid response builder");
            return Ok(result_out(
                reqwest::Response::from(http_response),
                COMPLETION_URL,
                req_headers,
                &request_payload,
            ));
        }

        let (content, reasoning_content) = collect_sse_content(resp, client_model, abort).await?;
        cleanup(access_token.clone(), session_id.clone(), persist_session).await;
        let _ = reused_session;
        Ok(build_tool_aware_open_ai_result(
            false,
            client_model,
            &content,
            &reasoning_content,
            None,
            &req_headers,
            &request_payload,
        ))
    }
}

fn local_tz_offset_seconds() -> i64 {
    // JS: `new Date().getTimezoneOffset() * -60` — detik di timur UTC.
    // chrono::Local::now().offset().local_minus_utc().
    chrono::Local::now().offset().local_minus_utc() as i64
}

impl crate::open_sse_handlers::chat_core::ChatExecutor for DeepSeekWebExecutor {
    async fn execute_streaming(
        &self,
        req: crate::open_sse_handlers::chat_core::ExecutorRequest,
    ) -> Result<reqwest::Response, String> {
        Ok(self
            .execute_with_abort(&req.model, &req.body, true, &req.credentials, Some(req.abort.clone()))
            .await
            .response)
    }

    async fn execute_json(
        &self,
        req: crate::open_sse_handlers::chat_core::ExecutorRequest,
    ) -> Result<reqwest::Response, String> {
        Ok(self
            .execute_with_abort(&req.model, &req.body, false, &req.credentials, Some(req.abort.clone()))
            .await
            .response)
    }
}

/// `export const deepseekWebExecutor = new DeepSeekWebExecutor()` asal.
pub fn deepseek_web_executor() -> DeepSeekWebExecutor {
    DeepSeekWebExecutor::new()
}

pub fn module_name() -> &'static str {
    "open-sse/executors/deepseek-web.js"
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extract_token_variants() {
        assert_eq!(
            extract_user_token(&json!({"apiKey": "abc"})),
            Some("abc".to_string())
        );
        assert_eq!(
            extract_user_token(&json!({"accessToken": "t"}) ),
            Some("t".to_string())
        );
        assert_eq!(
            extract_user_token(&json!({"apiKey": "{\"value\":\"wrapped\"}"})),
            Some("wrapped".to_string())
        );
        assert_eq!(extract_user_token(&json!({})), None);
        assert_eq!(extract_user_token(&json!({"apiKey": ""})), None);
    }

    #[test]
    fn model_options_mapping() {
        let o = resolve_model_options("deepseek-v3-pro-search", &json!({}));
        assert_eq!(o.model_type, "expert");
        assert!(o.search_enabled);
        let o = resolve_model_options("deepseek-r1", &json!({"search": true}));
        assert_eq!(o.model_type, "default");
        assert!(o.thinking_enabled && o.search_enabled);
        let o = resolve_model_options("deepseek-chat", &json!({"reasoning_effort": "high"}));
        assert!(o.thinking_enabled);
    }

    #[test]
    fn prompt_single_and_multi() {
        let msgs = vec![json!({"role": "user", "content": "hello"})];
        assert_eq!(messages_to_prompt(&msgs, 0), "hello");
        let msgs = vec![
            json!({"role": "system", "content": "SYS"}),
            json!({"role": "user", "content": "q1"}),
            json!({"role": "assistant", "content": "a1"}),
            json!({"role": "user", "content": "q2"}),
        ];
        let p = messages_to_prompt(&msgs, 0);
        assert!(p.starts_with("SYS"), "{p}");
        assert!(p.contains("User: q1") && p.contains("Assistant: a1") && p.contains("User: q2"), "{p}");
        // Markdown image strip.
        let msgs = vec![json!({"role": "user", "content": "look ![alt](http://x/y.png) here"})];
        assert_eq!(messages_to_prompt(&msgs, 0), "look  here");
    }

    #[test]
    fn prompt_tool_fold() {
        let msgs = vec![
            json!({"role": "user", "content": "q"}),
            json!({"role": "assistant", "content": "", "tool_calls": [{"id": "c1", "function": {"name": "search", "arguments": "{}"}}]}),
            json!({"role": "tool", "tool_call_id": "c1", "content": "result text"}),
        ];
        let p = messages_to_prompt(&msgs, 0);
        assert!(p.contains("Tool result (search) result text"), "{p}");
    }

    #[test]
    fn error_payload_mapping() {
        let v = parse_deepseek_error_payload(&json!({"code": 40003, "msg": "bad"}));
        assert_eq!(v, Some((40003, "bad".to_string())));
        assert_eq!(parse_deepseek_error_payload(&json!({"code": 0})), None);
        assert_eq!(parse_deepseek_error_payload(&json!({"code": 5})), Some((5, "DeepSeek error 5".to_string())));
        assert_eq!(parse_deepseek_error_payload(&json!("x")), None);
    }

    #[test]
    fn fake_cookie_shape() {
        let c = generate_fake_cookie();
        assert!(c.starts_with("intercom-HWWAFSESTIME="), "{c}");
        assert!(c.contains("HWWAFSESID=") && c.contains("Hm_lvt_") && c.contains("_frid="), "{c}");
    }

    #[tokio::test]
    async fn missing_token_400_and_tools_route() {
        let exec = DeepSeekWebExecutor::new();
        let out = exec
            .execute("deepseek-chat", &json!({"messages": [{"role": "user", "content": "hi"}]}), false, &json!({}))
            .await;
        assert_eq!(out.response.status().as_u16(), 400);
        let text = out.response.text().await.unwrap();
        assert!(text.contains("Missing userToken"), "{text}");

        // Dengan tools + token: cabang kini berjalan via translator
        // (koordinator batch 5). Tanpa upstream DeepSeek nyata di test,
        // hasil berupa error transport 502 dari performCompletion —
        // yang penting BUKAN lagi seam 400 "tool calling is not available".
        let out = exec
            .execute(
                "deepseek-chat",
                &json!({"tools": [{"type": "function", "function": {"name": "search", "parameters": {"type": "object"}}}], "messages": [{"role": "user", "content": "hi"}]}),
                false,
                &json!({"apiKey": "t"}),
            )
            .await;
        let text = out.response.text().await.unwrap();
        assert!(
            !text.contains("tool calling is not available"),
            "seam lama masih aktif: {text}"
        );
    }
}
