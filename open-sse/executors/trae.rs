//! Port dari 9router `open-sse/executors/trae.js` (339 baris).
//!
//! `TraeExecutor extends BaseExecutor("trae", PROVIDERS.trae)` — SOLO remote
//! agent API, flow dua tahap:
//! 1. POST `{base}/chat_sessions` -> `{code:0, data:{chat_session_id, message_id}}`
//! 2. GET `{base}/chat_sessions/{id}/events?reply_to_message_id={message_id}`
//!    (SSE: `plan_item.thought` kumulatif per id, `token_usage`, `done`, `error`).
//!
//! Auth adalah header `Authorization: Cloud-IDE-JWT <jwt>` dari
//! `credentials.accessToken` apa adanya (executor tidak membuat/memvalidasi
//! JWT; token tidak pernah masuk log). Fetch lewat
//! `crate::open_sse_utils_proxy_fetch::proxy_aware_fetch` (pola `vertex.rs`);
//! ponytail (signal): token abort `req.abort` dari trait `execute_*`
//! di-thread `Option<CancellationToken>` (`Some(req.abort.clone())`) ke
//! `execute_common` → `create_session`, `drive_to_completion`, dan
//! `stream_response`/loop stream: cek kepala loop (setelah cek timeout
//! deadline nol — timeout tetap menang) + race tiap tunggu
//! fetch/baca-body/chunk vs `cancelled()` pola `sleep_or_abort`
//! (`base.rs` privat, inline lokal), error konstan values-free
//! "Request aborted" (SECURITY: tanpa token sesi/cookie/URL); di
//! `execute_common` abort diteruskan sebagai `Err`, bukan response
//! 502. `None` = perilaku lama persis. Timeout stream tetap via
//! `TRAE_STREAM_TIMEOUT_MS` (deadline `tokio::time`) persis asal.
//!
//! Perbedaan yang dipaksa port:
//! - Pesan error `JSON.parse`/`thrown` JS berbentuk string runtime JS; di
//!   Rust pesan `serde_json`/reqwest dipakai apa adanya (status mapping sama:
//!   semua kegagalan create-session dan non-stream menjadi 502 `api_error`).
//! - Panjang `thought` dibandingkan dalam byte Rust, bukan unit UTF-16 JS;
//!   untuk teks kumulatif ASCII/UTF-8 valid hasilnya sama.
//! - `proxyOptions` belum ada di kontrak `ExecutorRequest` chatCore, jadi
//!   selalu `None` (direct/env proxy), sama seperti asal yang mengirim `null`.
//!
//! Nama fungsi mengikuti mapping JS: `flattenQuery -> flatten_query`,
//! `buildHeaders -> build_headers`, `resolveMode -> resolve_mode`,
//! `commonParams -> common_params`, `createSession -> create_session`,
//! `streamEvents -> stream_events` (dipecah `SseParser` + `TurnState`),
//! `renderNewText -> PlanRenderer::render_new_text`.

#![allow(dead_code)]

use std::collections::HashMap;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use futures_util::StreamExt;
use serde_json::{json, Map, Value as JsonValue};

use super::base::{credential_str, strip_one_trailing_slash, BaseExecutor, Headers};
use super::default_executor::registry_value_to_json;

// SCRATCH-BEGIN (fungsi murni: blok ini diekstrak apa adanya ke scratch harness)

/// `TRAE_UA` asal.
pub const TRAE_UA: &str = "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/149.0.0.0 Safari/537.36";

/// `SSE_DONE` (utils/sseConstants.js asal; nilai sama dengan
/// `crate::open_sse_utils_stream_helpers::SSE_DONE`).
pub const SSE_DONE: &str = "data: [DONE]\n\n";

/// `STREAM_TIMEOUT_MS` asal: `parseInt(process.env.TRAE_STREAM_TIMEOUT_MS || "300000", 10)`.
/// Env kosong = default (JS `||`); parseInt gagal (NaN) -> setTimeout(NaN)
/// berlaku 0ms di JS, di sini 0.
pub fn stream_timeout_ms() -> u64 {
    match std::env::var("TRAE_STREAM_TIMEOUT_MS") {
        Err(_) => 300_000,
        Ok(v) if v.is_empty() => 300_000,
        Ok(v) => match parse_int10_prefix(&v) {
            Some(n) if n > 0 => n as u64,
            _ => 0,
        },
    }
}

/// `parseInt(s, 10)`: whitespace awal + tanda opsional + digit prefix.
fn parse_int10_prefix(s: &str) -> Option<i64> {
    let t = s.trim_start();
    let bytes = t.as_bytes();
    let mut i = 0usize;
    if i < bytes.len() && (bytes[i] == b'+' || bytes[i] == b'-') {
        i += 1;
    }
    let digits_start = i;
    while i < bytes.len() && bytes[i].is_ascii_digit() {
        i += 1;
    }
    if i == digits_start {
        return None;
    }
    t[..i].parse::<i64>().ok()
}

/// String JS dari number (`String(n)`): float integral dicetak tanpa `.0`.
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

/// `String(value)` JS untuk nilai JSON (untuk `[object Object]`, array join ",").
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

/// `flattenQuery(messages)` asal — port 1:1: content string apa adanya,
/// content array digabung tanpa separator (part string, part object dari
/// `String(p.text ?? "")`), role system/assistant dibungkus prefix, semua
/// pesan digabung `\n\n` lalu dibungkus JSON string typed-block.
pub fn flatten_query(messages: &[JsonValue]) -> String {
    let mut parts: Vec<String> = Vec::new();
    for m in messages {
        let content = message_content(m);
        match m.get("role").and_then(JsonValue::as_str) {
            Some("system") => parts.push(format!("[System]\n{content}")),
            Some("assistant") => parts.push(format!("[Assistant]\n{content}")),
            _ => parts.push(content),
        }
    }
    // Trae expects query as a JSON-encoded string of typed content blocks.
    serde_json::to_string(&json!([{ "type": "text", "data": { "content": parts.join("\n\n") } }]))
        .unwrap_or_default()
}

/// Isi `content` satu pesan seperti `flattenQuery` asal.
fn message_content(m: &JsonValue) -> String {
    match m.get("content") {
        Some(JsonValue::String(s)) => s.clone(),
        Some(JsonValue::Array(parts)) => parts
            .iter()
            .map(|p| match p {
                JsonValue::String(s) => s.clone(),
                JsonValue::Object(_) => match p.get("text") {
                    None | Some(JsonValue::Null) => String::new(),
                    Some(v) => js_stringify(Some(v)),
                },
                _ => String::new(),
            })
            .collect(),
        _ => String::new(),
    }
}

/// Hasil `resolveMode(model)` asal.
pub struct ResolvedMode {
    pub mode: String,
    pub strategy: String,
    pub model_name: String,
}

/// `resolveMode(model)` asal: "work"/"auto-work"/"solo-work" -> lane work;
/// kosong/"auto" -> code+auto; selain itu code+manual dengan model mentah.
pub fn resolve_mode(model: &str) -> ResolvedMode {
    let m = model.trim().to_lowercase();
    if m == "work" || m == "auto-work" || m == "solo-work" {
        return ResolvedMode {
            mode: "work".to_string(),
            strategy: "auto".to_string(),
            model_name: String::new(),
        };
    }
    let auto = m.is_empty() || m == "auto";
    ResolvedMode {
        mode: "code".to_string(),
        strategy: if auto { "auto".into() } else { "manual".into() },
        model_name: if auto { String::new() } else { model.to_string() },
    }
}

/// `psd[key] || fallback` JS (string non-kosong; number/true distringify).
fn psd_or(psd: &JsonValue, key: &str, fallback: &str) -> String {
    match psd.get(key) {
        Some(v) if js_truthy_value(v) => match v {
            JsonValue::String(s) => s.clone(),
            other => js_stringify(Some(other)),
        },
        _ => fallback.to_string(),
    }
}

/// `commonParams(psd, mode)` asal — JSON string dengan urutan field sama.
/// Asal memanggilnya tanpa `sessionId`, jadi `biz_session_id` tidak pernah
/// terisi (parameter mati di JS dipertahankan dengan tidak adanya di sini).
pub fn common_params(psd: &JsonValue, mode: &str) -> String {
    let mut cp = Map::new();
    let mut put = |k: &str, v: JsonValue| {
        cp.insert(k.to_string(), v);
    };
    put("language", json!("en-us"));
    put("app_language", json!(psd_or(psd, "appLanguage", "en")));
    put("quality", json!("stable"));
    put("app_version", json!(psd_or(psd, "appVersion", "1.0.0.1229")));
    put("web_id", json!(psd_or(psd, "webId", "")));
    put("user_identity", json!(psd_or(psd, "userIdentity", "Free")));
    put("is_freshman", json!("0"));
    put("biz_user_id", json!(psd_or(psd, "bizUserId", "")));
    put("user_unique_id", json!(psd_or(psd, "userUniqueId", "")));
    put("scope", json!(psd_or(psd, "scope", "marscode-us")));
    put("tenant", json!(psd_or(psd, "tenant", "marscode")));
    put("region", json!(psd_or(psd, "region", "US-East")));
    let ai_region = psd_or(psd, "aiRegion", "");
    let region = psd_or(psd, "region", "US-East");
    put("aiRegion", json!(if ai_region.is_empty() { region } else { ai_region }));
    put("is_privacy_mode", json!(0));
    put("privacy_mode", json!("off"));
    put("solo_chat_mode", json!(mode));
    serde_json::to_string(&JsonValue::Object(cp)).unwrap_or_default()
}

/// Body `POST /chat_sessions` asal (objek sebelum `JSON.stringify`).
pub fn session_body(query: &str, model: &str, psd: &JsonValue) -> JsonValue {
    let resolved = resolve_mode(model);
    json!({
        "mode": resolved.mode,
        "environment_id": "default",
        "initial_message": {
            "chat_session_id": "",
            "content": [],
            "query": query,
            "model_name": resolved.model_name,
            "agent_type": "solo_agent_remote",
            "model_selection_strategy": resolved.strategy,
            "common_params": common_params(psd, &resolved.mode),
        },
        "env": "remote",
        "auto_create_project": false,
        "origin": "web",
    })
}

/// `encodeURIComponent` JS.
pub fn encode_uri_component(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for b in s.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'!' | b'~' | b'*'
            | b'\'' | b'(' | b')' => out.push(b as char),
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

/// URL GET events asal (`streamEvents`): session id mentah, reply di-encode.
pub fn events_url(base: &str, session_id: &str, reply_to: &str) -> String {
    format!("{base}/chat_sessions/{session_id}/events?reply_to_message_id={}", encode_uri_component(reply_to))
}

/// Id plan-item sebagai key object JS (`String(data.id)`), None bila JS falsy.
fn plan_item_key(data: &JsonValue) -> Option<String> {
    match data.get("id") {
        Some(v) if js_truthy_value(v) => Some(js_stringify(Some(v))),
        _ => None,
    }
}

/// State `renderNewText` asal: `thought` kumulatif per plan-item id
/// (terpanjang menang), teks gabungan di-stream sebagai delta berurutan.
#[derive(Debug, Default)]
pub struct PlanRenderer {
    order: Vec<String>,
    thoughts: HashMap<String, String>,
    sent: usize,
}

impl PlanRenderer {
    /// `renderNewText(data)` asal — port 1:1, mengembalikan potongan baru.
    pub fn render_new_text(&mut self, data: &JsonValue) -> String {
        let Some(pid) = plan_item_key(data) else {
            return String::new();
        };
        if !self.thoughts.contains_key(&pid) {
            self.order.push(pid.clone());
        }
        let t = data.get("thought").and_then(JsonValue::as_str).unwrap_or("");
        let current_len = self.thoughts.get(&pid).map(|s| s.len()).unwrap_or(0);
        if t.len() >= current_len {
            self.thoughts.insert(pid, t.to_string());
        }
        let full = self.full_text();
        if self.sent >= full.len() {
            self.sent = full.len();
            return String::new();
        }
        let piece = full.get(self.sent..).unwrap_or("").to_string();
        self.sent = full.len();
        piece
    }

    /// `order.map((i) => thoughts[i]).join("")` asal.
    pub fn full_text(&self) -> String {
        self.order
            .iter()
            .filter_map(|i| self.thoughts.get(i))
            .cloned()
            .collect()
    }
}

/// State per-turn bersama asal (`usage`, `errorEvent`, renderer).
#[derive(Debug, Default)]
pub struct TurnState {
    pub renderer: PlanRenderer,
    pub usage: Option<JsonValue>,
    pub error: Option<JsonValue>,
}

impl TurnState {
    /// Callback `onEvent(ev, data)` asal: mengembalikan `(stop, piece)` —
    /// stop=true persis saat asal mengembalikan `true` (`error` atau `done`).
    pub fn apply(&mut self, ev: Option<&str>, data: &JsonValue) -> (bool, String) {
        if ev == Some("error") {
            self.error = Some(data.clone());
            return (true, String::new());
        }
        if ev == Some("token_usage") {
            self.usage = Some(data.clone());
        }
        let mut piece = String::new();
        if ev == Some("plan_item") {
            piece = self.renderer.render_new_text(data);
        }
        (ev == Some("done"), piece)
    }
}

/// `usage.prompt_tokens || 0` dst. asal (nilai truthy diteruskan apa adanya).
fn or_zero(value: Option<&JsonValue>) -> JsonValue {
    match value {
        Some(v) if js_truthy_value(v) => v.clone(),
        _ => json!(0),
    }
}

/// Mapping `token_usage` -> usage OpenAI asal.
pub fn map_usage(usage: &JsonValue) -> JsonValue {
    json!({
        "prompt_tokens": or_zero(usage.get("prompt_tokens")),
        "completion_tokens": or_zero(usage.get("completion_tokens")),
        "total_tokens": or_zero(usage.get("total_tokens")),
    })
}

/// `value || ""` lalu template-string JS (`trae ${code}: ${message}` asal).
fn js_or_empty(value: Option<&JsonValue>) -> String {
    match value {
        Some(v) if js_truthy_value(v) => js_stringify(Some(v)),
        _ => String::new(),
    }
}

/// Pesan error asal: `` `trae ${errorEvent.code || ""}: ${errorEvent.message || ""}` ``.
pub fn trae_error_message(data: &JsonValue) -> String {
    format!("trae {}: {}", js_or_empty(data.get("code")), js_or_empty(data.get("message")))
}

/// `data: {json}\n\n` asal (`emit` di stream JS).
pub fn sse_frame(obj: &JsonValue) -> String {
    format!("data: {}\n\n", serde_json::to_string(obj).unwrap_or_default())
}

/// Chunk role pertama stream asal.
pub fn role_frame(response_id: &str, created: u64, model: &str) -> String {
    sse_frame(&json!({
        "id": response_id,
        "object": "chat.completion.chunk",
        "created": created,
        "model": model,
        "choices": [{ "index": 0, "delta": { "role": "assistant" }, "finish_reason": null }],
    }))
}

/// Chunk delta konten stream asal.
pub fn content_frame(response_id: &str, created: u64, model: &str, piece: &str) -> String {
    sse_frame(&json!({
        "id": response_id,
        "object": "chat.completion.chunk",
        "created": created,
        "model": model,
        "choices": [{ "index": 0, "delta": { "content": piece }, "finish_reason": null }],
    }))
}

/// Frame akhir stream asal: chunk error (bila ada `errorEvent`) atau chunk
/// stop (+ chunk usage bila ada), selalu diakhiri `data: [DONE]\n\n`.
pub fn final_frames(state: &TurnState, response_id: &str, created: u64, model: &str) -> String {
    let mut out = String::new();
    if let Some(error) = &state.error {
        out.push_str(&sse_frame(&json!({
            "id": response_id,
            "object": "chat.completion.chunk",
            "created": created,
            "model": model,
            "choices": [],
            "error": { "message": trae_error_message(error), "type": "api_error" },
        })));
    } else {
        out.push_str(&sse_frame(&json!({
            "id": response_id,
            "object": "chat.completion.chunk",
            "created": created,
            "model": model,
            "choices": [{ "index": 0, "delta": {}, "finish_reason": "stop" }],
        })));
        if let Some(usage) = &state.usage {
            out.push_str(&sse_frame(&json!({
                "id": response_id,
                "object": "chat.completion.chunk",
                "created": created,
                "model": model,
                "choices": [],
                "usage": map_usage(usage),
            })));
        }
    }
    out.push_str(SSE_DONE);
    out
}

/// Parser baris SSE `streamEvents` asal: buffer teks, proses per baris
/// lengkap (sisanya ditahan); `event:` menyetel nama event, `data:` emit
/// `(ev, JSON.parse(payload) | {_raw})`, baris kosong mereset event.
/// Sisa buffer tanpa `\n` di akhir stream dibuang, sama seperti asal.
#[derive(Debug, Default)]
pub struct SseParser {
    buffer: String,
    ev: Option<String>,
}

impl SseParser {
    pub fn push(&mut self, text: &str) -> Vec<(Option<String>, JsonValue)> {
        self.buffer.push_str(text);
        let mut out = Vec::new();
        while let Some(nl) = self.buffer.find('\n') {
            let mut line: String = self.buffer.drain(..=nl).collect();
            line.pop(); // '\n'
            if line.ends_with('\r') {
                line.pop();
            }
            if let Some(rest) = line.strip_prefix("event:") {
                self.ev = Some(rest.trim().to_string());
            } else if let Some(rest) = line.strip_prefix("data:") {
                let payload = rest.trim();
                let data: JsonValue = serde_json::from_str(payload)
                    .unwrap_or_else(|_| json!({ "_raw": payload }));
                out.push((self.ev.clone(), data));
            } else if line.is_empty() {
                self.ev = None;
            }
        }
        out
    }
}

/// Decode pending bytes seperti `TextDecoder.decode(chunk, {stream:true})`:
/// tahan tail UTF-8 tak lengkap (pola `github.rs::decode_pending`).
fn decode_pending(pending: &mut Vec<u8>) -> String {
    let mut end = pending.len();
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
    let text = String::from_utf8_lossy(&pending[..end]).into_owned();
    pending.drain(..end);
    text
}

// SCRATCH-END

/// `TraeExecutor` (trae.js) — `BaseExecutor("trae", PROVIDERS.trae)`.
#[derive(Clone)]
pub struct TraeExecutor {
    pub provider: String,
    pub base: BaseExecutor,
}

impl TraeExecutor {
    /// `constructor()`.
    pub fn new() -> Self {
        let config = crate::registry::by_id("trae")
            .and_then(|d| d.transport())
            .map(registry_value_to_json);
        TraeExecutor {
            provider: "trae".to_string(),
            base: BaseExecutor::new("trae", config),
        }
    }

    pub fn get_provider(&self) -> &str {
        &self.provider
    }

    /// `base()` asal: `config.baseUrl` registry atau literal fallback,
    /// satu trailing slash dibuang.
    pub fn base_url(&self) -> String {
        let raw = self
            .base
            .cfg_str("baseUrl")
            .filter(|s| !s.is_empty())
            .unwrap_or("https://core-normal.trae.ai/api/remote/v1");
        strip_one_trailing_slash(raw).to_string()
    }

    /// `buildHeaders(credentials, stream = true)` — port 1:1, urutan persis
    /// asal. Token kosong tetap menghasilkan `Cloud-IDE-JWT ` seperti JS.
    pub fn build_headers(&self, credentials: &JsonValue, stream: bool) -> Headers {
        let token = credential_str(credentials, "accessToken").unwrap_or("");
        let psd = credentials
            .get("providerSpecificData")
            .cloned()
            .unwrap_or(JsonValue::Null);
        let mut headers = Headers::new();
        headers.set("Authorization", &format!("Cloud-IDE-JWT {token}"));
        headers.set("Content-Type", "application/json");
        headers.set("X-Trae-Client-Type", "web");
        headers.set("X-Preferenced-Language", &psd_or(&psd, "appLanguage", "en"));
        headers.set("x-user-region", &psd_or(&psd, "userRegion", "US"));
        headers.set("Referer", "https://solo.trae.ai/");
        headers.set("User-Agent", TRAE_UA);
        headers.set(
            "Accept",
            if stream { "text/event-stream" } else { "application/json" },
        );
        headers
    }

    /// `createSession(headers, query, model, psd, signal)` asal — POST
    /// `/chat_sessions` lewat `proxy_aware_fetch`. Mengembalikan
    /// `(chat_session_id, message_id)` (id non-string distringify JS).
    /// `signal` kini dibawa sebagai token abort `abort`: cek kepala +
    /// race fetch & baca body vs `cancelled()` (pola inline
    /// `sleep_or_abort`); cancelled → `Err("Request aborted")` konstan
    /// values-free. `None` = perilaku lama persis.
    pub async fn create_session(
        &self,
        headers: &Headers,
        query: &str,
        model: &str,
        psd: &JsonValue,
        abort: Option<tokio_util::sync::CancellationToken>,
    ) -> Result<(String, String), String> {
        if is_aborted(&abort) {
            return Err(ERR_ABORTED.to_string());
        }
        let url = format!("{}/chat_sessions", self.base_url());
        let body = session_body(query, model, psd);
        let options = crate::open_sse_utils_proxy_fetch::ProxyAwareFetchOptions::new(
            headers.clone(),
            Some(
                serde_json::to_string(&body)
                    .map_err(|e| format!("serialize request body: {e}"))?
                    .into_bytes(),
            ),
        );
        let res = match &abort {
            Some(token) => tokio::select! {
                biased;
                _ = token.cancelled() => return Err(ERR_ABORTED.to_string()),
                result = crate::open_sse_utils_proxy_fetch::proxy_aware_fetch(&url, &options, None) => result?,
            },
            None => crate::open_sse_utils_proxy_fetch::proxy_aware_fetch(&url, &options, None).await?,
        };
        let status = res.status().as_u16();
        let text = match &abort {
            Some(token) => tokio::select! {
                biased;
                _ = token.cancelled() => return Err(ERR_ABORTED.to_string()),
                result = res.text() => result.map_err(|e| e.to_string())?,
            },
            None => res.text().await.map_err(|e| e.to_string())?,
        };
        if !res_status_ok(status) {
            return Err(format!("[{status}] {text}"));
        }
        let json: JsonValue = serde_json::from_str(&text).map_err(|e| e.to_string())?;
        if json.get("code").and_then(JsonValue::as_f64) != Some(0.0) {
            return Err(format!("Trae create_session: {json}"));
        }
        // JS: `json.data.chat_session_id` — data null/hilang melempar.
        let data = json
            .get("data")
            .filter(|d| !d.is_null())
            .ok_or_else(|| "Cannot read properties of undefined (reading 'chat_session_id')".to_string())?;
        Ok((js_stringify(data.get("chat_session_id")), js_stringify(data.get("message_id"))))
    }

    /// `streamEvents` jalur non-streaming: GET events dibaca sampai
    /// `done`/`error`/EOF/timeout, state turn dikembalikan. Error mapping
    /// status persis asal (`[{status}] events stream failed`). Token
    /// `abort`: cek kepala + race fetch & tunggu body vs `cancelled()`;
    /// cancelled → `Err("Request aborted")` konstan. `None` = lama.
    async fn drive_to_completion(
        &self,
        headers: &Headers,
        session_id: &str,
        reply_to: &str,
        timeout_ms: u64,
        abort: Option<tokio_util::sync::CancellationToken>,
    ) -> Result<TurnState, String> {
        if is_aborted(&abort) {
            return Err(ERR_ABORTED.to_string());
        }
        let url = events_url(&self.base_url(), session_id, reply_to);
        let mut options = crate::open_sse_utils_proxy_fetch::ProxyAwareFetchOptions::new(
            headers.clone(),
            None,
        );
        options.method = Some("GET".to_string());
        let res = match &abort {
            Some(token) => tokio::select! {
                biased;
                _ = token.cancelled() => return Err(ERR_ABORTED.to_string()),
                result = crate::open_sse_utils_proxy_fetch::proxy_aware_fetch(&url, &options, None) => result?,
            },
            None => crate::open_sse_utils_proxy_fetch::proxy_aware_fetch(&url, &options, None).await?,
        };
        let status = res.status().as_u16();
        if !res_status_ok(status) {
            return Err(format!("[{status}] events stream failed"));
        }
        // Arm timeout dulu (`biased`): seri timeout vs abort dimenangkan
        // timeout, semantik timeout lama tidak berubah.
        let bytes = match &abort {
            Some(token) => tokio::select! {
                biased;
                result = tokio::time::timeout(Duration::from_millis(timeout_ms), res.bytes()) => result
                    .map_err(|_| "trae stream timeout".to_string())?
                    .map_err(|e| e.to_string())?,
                _ = token.cancelled() => return Err(ERR_ABORTED.to_string()),
            },
            None => tokio::time::timeout(Duration::from_millis(timeout_ms), res.bytes())
                .await
                .map_err(|_| "trae stream timeout".to_string())?
                .map_err(|e| e.to_string())?,
        };
        let text = String::from_utf8_lossy(&bytes);
        let mut parser = SseParser::default();
        let mut turn = TurnState::default();
        for (ev, data) in parser.push(&text) {
            let (stop, _) = turn.apply(ev.as_deref(), &data);
            if stop {
                break;
            }
        }
        Ok(turn)
    }

    /// `execute({model, body, stream, credentials, signal})` asal — port 1:1
    /// ke kontrak `ChatExecutor`: kegagalan create-session dan (non-stream)
    /// kegagalan stream dikembalikan sebagai response 502 `api_error` Ok,
    /// bukan `Err` (persis `errResponse` JS). Jalur stream mengembalikan
    /// SSE OpenAI yang dibangun dari events. `signal` kini dibawa sebagai
    /// token abort `abort` ke `create_session`/`drive_to_completion`/
    /// `stream_response`: abort diteruskan sebagai `Err("Request aborted")`
    /// konstan, bukan response 502; kegagalan lain tetap 502. `None` = lama.
    pub async fn execute_common(
        &self,
        model: &str,
        body: &JsonValue,
        stream: bool,
        credentials: &JsonValue,
        abort: Option<tokio_util::sync::CancellationToken>,
    ) -> Result<reqwest::Response, String> {
        let headers = self.build_headers(credentials, stream);
        let psd = credentials
            .get("providerSpecificData")
            .cloned()
            .unwrap_or(JsonValue::Null);
        let messages: &[JsonValue] = body
            .get("messages")
            .and_then(JsonValue::as_array)
            .map(|a| a.as_slice())
            .unwrap_or(&[]);
        let query = flatten_query(messages);

        let now_ms = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_millis())
            .unwrap_or(0);
        let response_id = format!("chatcmpl-trae-{now_ms}");
        let created = (now_ms / 1000) as u64;
        let timeout_ms = stream_timeout_ms();

        let (session_id, message_id) = match self.create_session(&headers, &query, model, &psd, abort.clone()).await {
            Ok(pair) => pair,
            Err(e) if e.as_str() == ERR_ABORTED => return Err(e),
            Err(e) => return Ok(err_response(502, &e)),
        };

        if stream {
            return Ok(self.stream_response(
                &headers,
                &session_id,
                &message_id,
                &response_id,
                created,
                model,
                timeout_ms,
                abort.clone(),
            ).await);
        }

        let turn = match self
            .drive_to_completion(&headers, &session_id, &message_id, timeout_ms, abort.clone())
            .await
        {
            Ok(turn) => turn,
            Err(e) if e.as_str() == ERR_ABORTED => return Err(e),
            Err(e) => return Ok(err_response(502, &e)),
        };
        if let Some(error) = &turn.error {
            return Ok(err_response(502, &trae_error_message(error)));
        }
        let content = turn.renderer.full_text();
        let mut out = json!({
            "id": response_id,
            "object": "chat.completion",
            "created": created,
            "model": model,
            "choices": [{ "index": 0, "message": { "role": "assistant", "content": content }, "finish_reason": "stop" }],
        });
        if let Some(usage) = &turn.usage {
            if let Some(obj) = out.as_object_mut() {
                obj.insert("usage".to_string(), map_usage(usage));
            }
        }
        let body_text = serde_json::to_string(&out).unwrap_or_default();
        Ok(build_json_response(200, body_text))
    }

    /// Bangun response SSE streaming (`ReadableStream` start asal): frame
    /// role selalu pertama, lalu delta `plan_item`, frame akhir + `[DONE]`.
    /// GET events yang gagal sebelum stream mulai menjadi error item setelah
    /// frame role (JS: `controller.error(err)` setelah emit role).
    async fn stream_response(
        &self,
        headers: &Headers,
        session_id: &str,
        reply_to: &str,
        response_id: &str,
        created: u64,
        model: &str,
        timeout_ms: u64,
        abort: Option<tokio_util::sync::CancellationToken>,
    ) -> reqwest::Response {
        let url = events_url(&self.base_url(), session_id, reply_to);
        let deadline = tokio::time::Instant::now() + Duration::from_millis(timeout_ms);
        let mut options = crate::open_sse_utils_proxy_fetch::ProxyAwareFetchOptions::new(
            headers.clone(),
            None,
        );
        options.method = Some("GET".to_string());
        // Race fetch awal vs token (tanpa timeout di titik ini): abort
        // menjadi `pending_error` konstan, pola error item yang sama
        // seperti kegagalan GET lain di bawah. `None` = fetch polos.
        let fetch = match &abort {
            Some(token) => tokio::select! {
                biased;
                _ = token.cancelled() => Err(ERR_ABORTED.to_string()),
                result = crate::open_sse_utils_proxy_fetch::proxy_aware_fetch(&url, &options, None) => result,
            },
            None => crate::open_sse_utils_proxy_fetch::proxy_aware_fetch(&url, &options, None).await,
        };
        let (upstream, pending_error) = match fetch {
            Ok(res) if res_status_ok(res.status().as_u16()) => (
                Some(Box::pin(res.bytes_stream()) as TraeUpstream),
                None,
            ),
            Ok(res) => (
                None,
                Some(format!("[{}] events stream failed", res.status().as_u16())),
            ),
            Err(e) => (None, Some(e)),
        };

        let state = TraeStreamState {
            upstream,
            pending: Vec::new(),
            parser: SseParser::default(),
            turn: TurnState::default(),
            response_id: response_id.to_string(),
            created,
            model: model.to_string(),
            started: false,
            finished: false,
            deadline,
            pending_error,
            abort,
        };
        let stream = futures_util::StreamExt::fuse(futures_util::stream::unfold(state, |mut st: TraeStreamState| async move {
            if st.finished {
                return None;
            }
            if !st.started {
                st.started = true;
                let frame = role_frame(&st.response_id, st.created, &st.model);
                return Some((Ok::<_, String>(axum::body::Bytes::from(frame.into_bytes())), st));
            }
            if let Some(e) = st.pending_error.take() {
                st.finished = true;
                return Some((Err(e), st));
            }
            loop {
                let remaining = st.deadline.saturating_duration_since(tokio::time::Instant::now());
                if remaining.is_zero() {
                    st.finished = true;
                    return Some((Err("trae stream timeout".to_string()), st));
                }
                // Kepala loop: timeout nol di atas tetap menang; abort
                // dicek setelahnya, lalu di-race saat tunggu chunk.
                if is_aborted(&st.abort) {
                    st.finished = true;
                    return Some((Err(ERR_ABORTED.to_string()), st));
                }
                let abort_token = st.abort.clone();
                let next = match st.upstream.as_mut() {
                    Some(up) => match &abort_token {
                        // Arm timeout dulu (`biased`): seri timeout vs
                        // abort dimenangkan timeout. `None` = sentinel
                        // abort (tanpa return saat `up` masih terpinjam).
                        Some(token) => tokio::select! {
                            biased;
                            result = tokio::time::timeout(remaining, up.next()) => Some(result),
                            _ = token.cancelled() => None,
                        },
                        None => Some(tokio::time::timeout(remaining, up.next()).await),
                    },
                    None => {
                        st.finished = true;
                        let out = final_frames(&st.turn, &st.response_id, st.created, &st.model);
                        return Some((Ok(axum::body::Bytes::from(out.into_bytes())), st));
                    }
                };
                let next = match next {
                    Some(next) => next,
                    None => {
                        st.finished = true;
                        return Some((Err(ERR_ABORTED.to_string()), st));
                    }
                };
                match next {
                    Err(_) => {
                        st.finished = true;
                        return Some((Err("trae stream timeout".to_string()), st));
                    }
                    Ok(None) => {
                        // Stream berakhir tanpa `done`: JS menyelesaikan
                        // streamEvents lalu memfinalkan seperti `done`.
                        st.finished = true;
                        let out = final_frames(&st.turn, &st.response_id, st.created, &st.model);
                        return Some((Ok(axum::body::Bytes::from(out.into_bytes())), st));
                    }
                    Ok(Some(Err(e))) => {
                        st.finished = true;
                        return Some((Err(e.to_string()), st));
                    }
                    Ok(Some(Ok(bytes))) => {
                        st.pending.extend_from_slice(&bytes);
                        let text = decode_pending(&mut st.pending);
                        let events = st.parser.push(&text);
                        let mut out = String::new();
                        let mut stopped = false;
                        for (ev, data) in &events {
                            let (stop, piece) = st.turn.apply(ev.as_deref(), data);
                            if !piece.is_empty() {
                                out.push_str(&content_frame(
                                    &st.response_id,
                                    st.created,
                                    &st.model,
                                    &piece,
                                ));
                            }
                            if stop {
                                stopped = true;
                                break;
                            }
                        }
                        if stopped {
                            out.push_str(&final_frames(
                                &st.turn,
                                &st.response_id,
                                st.created,
                                &st.model,
                            ));
                            st.finished = true;
                            return Some((
                                Ok(axum::body::Bytes::from(out.into_bytes())),
                                st,
                            ));
                        }
                        if !out.is_empty() {
                            return Some((
                                Ok(axum::body::Bytes::from(out.into_bytes())),
                                st,
                            ));
                        }
                        // Belum ada frame baru: baca chunk berikut.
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

    /// `refreshCredentials` asal: placeholder — selalu `None` (refresh
    /// Cloud-IDE-JWT ~14 hari via ExchangeToken di luar executor ini).
    pub async fn refresh_credentials(&self, _credentials: &JsonValue) -> Option<JsonValue> {
        None
    }
}

impl Default for TraeExecutor {
    fn default() -> Self {
        TraeExecutor::new()
    }
}

/// Stream body upstream events.
type TraeUpstream =
    std::pin::Pin<Box<dyn futures_util::Stream<Item = Result<axum::body::Bytes, reqwest::Error>> + Send>>;

/// State `futures_util::stream::unfold` jalur streaming.
struct TraeStreamState {
    upstream: Option<TraeUpstream>,
    pending: Vec<u8>,
    parser: SseParser,
    turn: TurnState,
    response_id: String,
    created: u64,
    model: String,
    started: bool,
    finished: bool,
    deadline: tokio::time::Instant,
    pending_error: Option<String>,
    abort: Option<tokio_util::sync::CancellationToken>,
}

/// Pesan abort konstan values-free (SECURITY: tanpa token sesi/cookie/URL).
const ERR_ABORTED: &str = "Request aborted";

/// `true` bila token abort terpasang dan sudah ter-cancel;
/// `abort: None` = tidak ada polling abort (perilaku lama persis).
fn is_aborted(abort: &Option<tokio_util::sync::CancellationToken>) -> bool {
    abort.as_ref().is_some_and(|t| t.is_cancelled())
}

/// `res.ok` JS (status 2xx).
fn res_status_ok(status: u16) -> bool {
    (200..300).contains(&status)
}

/// `errResponse(status, message)` asal.
fn err_response(status: u16, message: &str) -> reqwest::Response {
    let body = serde_json::to_string(&json!({
        "error": { "message": message, "type": "api_error", "code": "" },
    }))
    .unwrap_or_default();
    build_json_response(status, body)
}

/// Response JSON `reqwest::Response` (pola `claude.rs::rebuild_response`).
fn build_json_response(status: u16, body: String) -> reqwest::Response {
    let http_response = axum::http::Response::builder()
        .status(status)
        .header("Content-Type", "application/json")
        .body(body)
        .expect("valid response builder");
    reqwest::Response::from(http_response)
}

impl crate::open_sse_handlers::chat_core::ChatExecutor for TraeExecutor {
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
    "open-sse/executors/trae.js"
}
