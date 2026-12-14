//! Port dari 9router `open-sse/executors/muse-web.js` (676 baris).
//!
//! `MuseWebExecutor` merutekan request lewat web client Hatch muse.ai memakai
//! cookie browser + automasi DOM Playwright. Agent Hatch berjalan di VM cloud:
//! balasan chat mengalir ke agent bubble, request image/video selesai sebagai
//! attachment inline yang diunduh in-page sebagai base64.
//!
//! ponytail (browser fail-closed — inti slice ini): `services/browserPool.js`
//! (`acquireBrowserContext`/`releaseBrowserContext`) BELUM diport dan tidak ada
//! padanan Playwright di Rust. Semua jalur yang butuh browser DOM/Playwright
//! (`waitForThreadReady`, `readChatState`, `denyApprovals`, `sendPrompt`,
//! `attachImages`, `pollChat`, `waitForMedia`, `downloadMedia`, dan
//! `generate_media`) berhenti di SATU titik fail-closed yang jelas:
//! [`open_thread_page`] selalu mengembalikan
//! [`MuseWebError`] `UpstreamError` dengan
//! [`BROWSER_UNAVAILABLE_MESSAGE`] — bentuk pesan dan statusnya mengikuti
//! cabang `isMissingBrowserExecutable` di asal (503 actionable, bukan 5xx
//! retryable diam-diam, bukan sukses palsu). Klasifikasi missing-browser
//! asal dipakai langsung: pesan fail-closed sengaja mengandung frasa yang
//! terklasifikasi [`is_missing_browser_executable`] ("executable doesn't
//! exist" dari Playwright), sehingga lapisan fallback/hilir melihatnya persis
//! seperti kegagalan launch Chromium asli. Upgrade path: saat browserPool
//! diport, ganti badan [`open_thread_page`] dengan akuisisi pool +
//! `page.evaluate` script-script di `mod dom` (yang sudah diport 1:1 sebagai
//! constructor string murni); jangan ubah titik fail-closed-nya di tempat lain.
//!
//! ponytail (`webCookieAuth`): `normalizeCookieHeaderInput` adalah kontrak
//! `open-sse/utils/webCookieAuth.rs` (port worker grok-web, dideklarasikan
//! SATU tempat di tree-root executors sebagai
//! `super::open_sse_utils_web_cookie_auth`). File ini memakainya langsung;
//! saat koordinator meng-hoist deklarasinya ke `src/main.rs`, cukup ganti path
//! import satu baris di bawah.
//!
//! ponytail (stream/signal/log): `AbortSignal` tidak dibawa (konvensi port:
//! pemanggil membatalkan lewat futurenya sendiri); `log` JS diganti `tracing`
//! target `"MUSE-WEB"` persis asal. Streaming asal memakai `ReadableStream`
//! per-delta; di port ini (pola `perplexity-web.rs`) body SSE dibangun sebagai
//! String penuh lalu dibungkus `reqwest::Response` — karena jalur browser
//! fail-closed, stream hanya pernah berisi frame error (lihat catatan di
//! `execute`).
//!
//! Nama mengikuti mapping JS: `formatChatCompletion -> format_chat_completion`,
//! `formatStreamChunk -> format_stream_chunk`, `errorResponse -> error_response`,
//! `resolveMuseCookie -> resolve_muse_cookie`, `statusForError -> status_for_error`,
//! `buildMediaPrompt -> build_media_prompt`, `pickMediaUrl -> pick_media_url`,
//! `resolveImageRef -> resolve_image_ref`, `testConnection -> test_connection`,
//! `_openThreadPage -> open_thread_page`, `generateMedia -> generate_media`.
//! Konstanta `DEFAULT_MODEL_ID`, `PAGE_READY_TIMEOUT_MS`, dst. tetap nama asal.
//! Re-export `isMissingBrowserExecutable` asal menjadi
//! `pub use super::browser_executable_check::is_missing_browser_executable`
//! (nama modul Rust `browser_executable_check`; lihat `index.rs`).
//!
//! Keamanan: cookie sesi muse.ai TIDAK pernah masuk log/tracing/error text;
//! key pool adalah SHA-256 hex 16 char pertama dari cookie mentah (sama
//! seperti `createHash("sha256")...slice(0, 16)` asal) via crate `sha2` yang
//! sudah ada. Tidak ada crate baru.

#![allow(dead_code)]

use std::time::{SystemTime, UNIX_EPOCH};

use base64::{engine::general_purpose::STANDARD as BASE64_STANDARD, Engine as _};
use serde_json::{json, Map, Value as JsonValue};
use sha2::{Digest, Sha256};

use super::base::{BaseExecutor, Headers};
use super::browser_executable_check::is_missing_browser_executable;
use super::open_sse_utils_sse_constants::{SSE_DONE, SSE_HEADERS_NO_BUFFER};
use super::open_sse_utils_web_cookie_auth::normalize_cookie_header_input;

pub use super::browser_executable_check::is_missing_browser_executable as isMissingBrowserExecutable;

#[path = "muse-web/dom.rs"]
pub mod dom;

#[path = "muse-web/prompt.rs"]
pub mod prompt;

#[path = "muse-web/session.rs"]
pub mod session;

pub use prompt::flatten_messages;
pub use session::{
    MuseWebAuthError, MuseWebError, MuseWebQuotaError, MuseWebTimeoutError, MuseWebUpstreamError,
};

/// `DEFAULT_MODEL_ID` asal.
pub const DEFAULT_MODEL_ID: &str = "muse-chat";

/// `PAGE_READY_TIMEOUT_MS` asal.
pub const PAGE_READY_TIMEOUT_MS: u64 = 45_000;
/// `POLL_INTERVAL_MS` asal.
pub const POLL_INTERVAL_MS: u64 = 300;
/// `STABLE_POLLS_DONE` asal.
pub const STABLE_POLLS_DONE: u64 = 4;
/// `STABLE_POLLS_FORCE` asal.
pub const STABLE_POLLS_FORCE: u64 = 12;
/// `STALL_AFTER_MS` asal.
pub const STALL_AFTER_MS: u64 = 15_000;
/// `FIRST_TOKEN_TIMEOUT_MS` asal.
pub const FIRST_TOKEN_TIMEOUT_MS: u64 = 45_000;
/// `CHAT_TIMEOUT_MS` asal.
pub const CHAT_TIMEOUT_MS: u64 = 300_000;
/// `MEDIA_GRACE` asal.
pub const MEDIA_GRACE_VIDEO_MS: u64 = 90_000;
/// `MEDIA_GRACE.image` asal.
pub const MEDIA_GRACE_IMAGE_MS: u64 = 8_000;
/// `OVERRUN_FACTOR` asal.
pub const OVERRUN_FACTOR: f64 = 2.5;
/// `MEDIA_POLL_MS` asal.
pub const MEDIA_POLL_MS: u64 = 600;
/// `IMAGE_TIMEOUT_MS` asal.
pub const IMAGE_TIMEOUT_MS: u64 = 240_000;
/// `VIDEO_TIMEOUT_MS` asal.
pub const VIDEO_TIMEOUT_MS: u64 = 600_000;
/// `MAX_CHAT_IMAGES` asal.
pub const MAX_CHAT_IMAGES: usize = 8;

/// Ekstensi video (`VIDEO_EXT` asal).
pub const VIDEO_EXT: &[&str] = &[".mp4", ".webm", ".mov", ".m4v"];
/// Ekstensi image (`IMAGE_EXT` asal).
pub const IMAGE_EXT: &[&str] = &[".png", ".jpg", ".jpeg", ".webp", ".gif", ".avif"];
/// Host media (`MEDIA_HOSTS` asal).
pub const MEDIA_HOSTS: &[&str] = &[
    "videodelivery.net",
    "cloudflarestream.com",
    "cloudflarestorage.com",
    "amazonaws.com",
    "storage.googleapis.com",
    "blob.core.windows.net",
    "musecdn",
    "cdn.muse",
    "muse-cdn",
];
/// Segmen path media (`MEDIA_PATHS` asal).
pub const MEDIA_PATHS: &[&str] = &["/media/", "/download", "/dl/", "/video", "/attachment", "/files/"];

/// User-Agent yang sama dengan `resolveImageRef` asal (fetch gambar input).
pub const IMAGE_FETCH_USER_AGENT: &str =
    "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/150.0.0.0 Safari/537.36";

/// Pesan actionable kegagalan launch browser — persis cabang
/// `isMissingBrowserExecutable` di `execute` asal (503). Dipakai juga sebagai
/// pesan fail-closed `open_thread_page` agar klasifikasi hilir sama.
pub const BROWSER_UNAVAILABLE_MESSAGE: &str = "Muse Web needs a Chrome/Chromium binary. Install Google Chrome, set NINEROUTER_BROWSER_BIN or CHROME_PATH to an existing Chrome, or run `npx playwright-core install chromium`.";

/// Pesan internal titik fail-closed browser: mengandung frasa klasifikasi
/// `is_missing_browser_executable` ("executable doesn't exist") sehingga
/// pemetaan status di `execute` menghasilkan 503 actionable yang sama dengan
/// kegagalan launch Chromium asli di asal.
pub const BROWSER_POOL_FAIL_CLOSED_MESSAGE: &str =
    "browser pool unavailable in this build: executable doesn't exist (services/browserPool is not ported yet)";

/// `Date.now()` asal (ms).
fn now_ms() -> u128 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0)
}

/// `formatChatCompletion(content, model, finishReason = "stop")` asal.
pub fn format_chat_completion(content: &str, model: &str, finish_reason: &str) -> JsonValue {
    let mut message = Map::new();
    message.insert("role".to_string(), JsonValue::String("assistant".to_string()));
    message.insert("content".to_string(), JsonValue::String(content.to_string()));
    let mut choice = Map::new();
    choice.insert("index".to_string(), JsonValue::Number(0.into()));
    choice.insert("message".to_string(), JsonValue::Object(message));
    choice.insert(
        "finish_reason".to_string(),
        JsonValue::String(finish_reason.to_string()),
    );
    choice.insert("logprobs".to_string(), JsonValue::Null);
    let mut root = Map::new();
    root.insert(
        "id".to_string(),
        JsonValue::String(format!("chatcmpl-muw-{}", now_ms())),
    );
    root.insert(
        "object".to_string(),
        JsonValue::String("chat.completion".to_string()),
    );
    root.insert(
        "created".to_string(),
        JsonValue::Number(((now_ms() / 1000) as u64).into()),
    );
    root.insert("model".to_string(), JsonValue::String(model.to_string()));
    root.insert("choices".to_string(), JsonValue::Array(vec![JsonValue::Object(choice)]));
    let mut usage = Map::new();
    usage.insert("prompt_tokens".to_string(), JsonValue::Number(0.into()));
    usage.insert("completion_tokens".to_string(), JsonValue::Number(0.into()));
    usage.insert("total_tokens".to_string(), JsonValue::Number(0.into()));
    root.insert("usage".to_string(), JsonValue::Object(usage));
    JsonValue::Object(root)
}

/// `formatStreamChunk(content, model, finishReason = null)` asal.
pub fn format_stream_chunk(content: &str, model: &str, finish_reason: Option<&str>) -> JsonValue {
    let mut delta = Map::new();
    if !content.is_empty() {
        delta.insert("content".to_string(), JsonValue::String(content.to_string()));
    }
    let mut choice = Map::new();
    choice.insert("index".to_string(), JsonValue::Number(0.into()));
    choice.insert("delta".to_string(), JsonValue::Object(delta));
    choice.insert(
        "finish_reason".to_string(),
        finish_reason.map(|f| JsonValue::String(f.to_string())).unwrap_or(JsonValue::Null),
    );
    let mut root = Map::new();
    root.insert(
        "id".to_string(),
        JsonValue::String(format!("chatcmpl-muw-{}", now_ms())),
    );
    root.insert(
        "object".to_string(),
        JsonValue::String("chat.completion.chunk".to_string()),
    );
    root.insert(
        "created".to_string(),
        JsonValue::Number(((now_ms() / 1000) as u64).into()),
    );
    root.insert("model".to_string(), JsonValue::String(model.to_string()));
    root.insert("choices".to_string(), JsonValue::Array(vec![JsonValue::Object(choice)]));
    JsonValue::Object(root)
}

/// `errorResponse(status, error, extraHeaders)` asal — body `{ error }` JSON.
/// Di asal `error` adalah string pesan; di sini juga string (pemanggil
/// membungkus bentuk chatCore di tempat lain bila perlu).
pub fn error_response(status: u16, error: &str) -> reqwest::Response {
    let body = json!({ "error": error });
    let text = serde_json::to_string(&body).unwrap_or_default();
    let http_response = axum::http::Response::builder()
        .status(status)
        .header("Content-Type", "application/json")
        .body(text)
        .expect("valid response builder");
    reqwest::Response::from(http_response)
}

/// `errorResponse` untuk pemanggil yang butuh teks body (scratch/test).
pub fn error_response_text(status: u16, error: &str) -> (u16, String) {
    (status, serde_json::to_string(&json!({ "error": error })).unwrap_or_default())
}

/// `resolveMuseCookie(credentials)` asal — cookie langsung dari
/// `apiKey`/`cookie`, fallback `providerSpecificData.cookie`, dinormalisasi
/// lewat `normalizeCookieHeaderInput` (kontrak `webCookieAuth.rs`).
///
/// JS: `String(credentials?.apiKey ?? "").trim() || String(credentials?.cookie ?? "").trim()`
/// — nilai non-string truthy di-stringify; di Rust non-string dianggap absen
/// (bentuk credential valid selalu string). Error normalisasi dibungkus
/// `MuseWebAuthError` persis asal.
pub fn resolve_muse_cookie(credentials: &JsonValue) -> Result<String, MuseWebError> {
    let direct = credentials
        .get("apiKey")
        .and_then(JsonValue::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .or_else(|| {
            credentials
                .get("cookie")
                .and_then(JsonValue::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
        });
    let fallback = credentials
        .get("providerSpecificData")
        .filter(|d| d.is_object())
        .and_then(|d| d.get("cookie"))
        .and_then(JsonValue::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty());
    let raw = direct.or(fallback).unwrap_or("");
    normalize_cookie_header_input(raw)
        .map_err(|e| MuseWebError::Auth(MuseWebAuthError(e)))
}

/// `statusForError(error)` asal — petakan error alur ke status HTTP yang
/// dilihat lapisan fallback.
pub fn status_for_error(error: &MuseWebError) -> u16 {
    match error {
        MuseWebError::Auth(_) => 401,
        MuseWebError::Quota(_) => 429,
        MuseWebError::Timeout(_) => 504,
        MuseWebError::Upstream(_) => 502,
        MuseWebError::Plain(m) => {
            if m.to_ascii_lowercase().contains("aborted") {
                499
            } else {
                500
            }
        }
    }
}

/// `buildMediaPrompt(prompt, kind, size, duration, hasImage)` asal.
pub fn build_media_prompt(
    prompt: &str,
    kind: &str,
    size: Option<&str>,
    duration: Option<&str>,
    has_image: bool,
) -> String {
    let mut hints: Vec<String> = Vec::new();
    if let Some(size) = size.filter(|s| !s.is_empty()) {
        hints.push(format!("aspect ratio {size}"));
    }
    if let Some(duration) = duration.filter(|d| !d.is_empty()) {
        hints.push(format!("{duration} seconds long"));
    }
    let verb = if kind == "image" {
        "Generate an image"
    } else if has_image {
        "Animate the attached image into a video"
    } else {
        "Generate a video"
    };
    let suffix = if hints.is_empty() {
        String::new()
    } else {
        format!(" ({})", hints.join(", "))
    };
    format!("{verb}{suffix}: {prompt}")
}

/// `pickMediaUrl(links, kind)` asal — URL media terbaik dari reply bubble,
/// atau `None` bila tak ada yang tampak media.
pub fn pick_media_url(links: &[String], kind: &str) -> Option<String> {
    let exts: &[&str] = if kind == "video" { VIDEO_EXT } else { IMAGE_EXT };
    let score = |u: &str| -> i32 {
        let low = u.to_ascii_lowercase();
        let path = low.split('?').next().unwrap_or("").split('#').next().unwrap_or("");
        if u.starts_with("blob:") || exts.iter().any(|e| path.ends_with(e)) {
            3
        } else if MEDIA_HOSTS.iter().any(|h| low.contains(h)) {
            2
        } else if MEDIA_PATHS.iter().any(|seg| low.contains(seg)) {
            1
        } else {
            0
        }
    };
    let mut cands: Vec<&String> = links
        .iter()
        .filter(|u| !u.is_empty() && !u.starts_with("mailto:") && !u.starts_with("javascript:"))
        .collect();
    // JS `Array.sort` stabil — Rust `sort_by` juga stabil.
    cands.sort_by(|a, b| score(b).cmp(&score(a)));
    match cands.first() {
        Some(best) if score(best) > 0 => Some((*best).clone()),
        _ => None,
    }
}

/// Hasil `resolveImageRef` asal: `{ b64, mime }` | `null`.
#[derive(Debug, Clone, PartialEq)]
pub struct ResolvedImageRef {
    pub b64: String,
    pub mime: String,
}

/// `resolveImageRef(ref)` asal — bagian murni (data URI) dan fetch gambar
/// eksternal. Pemisahan ini 1:1 dengan asal (fetch network boleh gagal ->
/// `None`); pemanggil browser (`attachImages`) fail-closed sebelum titik ini
/// di port ini, jadi fungsi ini hanya dipakai harness/pemanggil non-browser
/// masa depan. Catatan keamanan: URL gambar berasal dari prompt pemanggil
/// (sama seperti asal); fetch hanya menerima `http(s):` dan memeriksa
/// content-type `image/*`.
pub async fn resolve_image_ref(reference: &str) -> Option<ResolvedImageRef> {
    if let Some(rest) = reference.strip_prefix("data:") {
        // /^data:(image\/[^;]+);base64,(.+)$/
        if let Some((mime_part, b64)) = rest.split_once(";base64,") {
            if let Some(mime) = mime_part.strip_prefix("image/") {
                if !mime.is_empty() && !b64.is_empty() {
                    // `.+` JS tidak melewati newline; data URI valid tak punya.
                    if !b64.contains('\n') {
                        return Some(ResolvedImageRef {
                            b64: b64.to_string(),
                            mime: format!("image/{mime}"),
                        });
                    }
                }
            }
        }
        return None;
    }
    let lower = reference.to_ascii_lowercase();
    if lower.starts_with("http://") || lower.starts_with("https://") {
        let client = reqwest::Client::new();
        let response = client
            .get(reference)
            .header(reqwest::header::USER_AGENT, IMAGE_FETCH_USER_AGENT)
            .header(reqwest::header::ACCEPT, "image/*")
            .timeout(std::time::Duration::from_millis(30_000))
            .send()
            .await
            .ok()?;
        if !response.status().is_success() {
            return None;
        }
        let mime_header = response
            .headers()
            .get(reqwest::header::CONTENT_TYPE)
            .and_then(|v| v.to_str().ok())
            .unwrap_or("")
            .to_string();
        let mime = mime_header
            .split(';')
            .next()
            .unwrap_or("")
            .trim()
            .to_string();
        let mime = if mime.is_empty() { "image/png".to_string() } else { mime };
        if !mime.starts_with("image/") {
            return None;
        }
        let bytes = response.bytes().await.ok()?;
        return Some(ResolvedImageRef {
            b64: BASE64_STANDARD.encode(&bytes),
            mime,
        });
    }
    None
}

/// Key pool asal: `muse-web:` + SHA-256 hex 16 char pertama dari cookie mentah.
pub fn session_pool_key(raw_cookie: &str) -> String {
    let mut hasher = Sha256::new();
    hasher.update(raw_cookie.as_bytes());
    let digest = hasher.finalize();
    let hex: String = digest.iter().map(|b| format!("{b:02x}")).collect();
    format!("muse-web:{}", &hex[..16])
}

/// ponytail fail-closed (browserPool): `_openThreadPage` asal memperbarui
/// sesi lewat HTTP lalu mengakuisisi konteks browser dari pool. Renewal HTTP
/// murni tersedia di `session::renew_session` (non-browser), tetapi langkah
/// browser berikutnya TIDAK bisa jalan tanpa Playwright/browserPool — titik
/// ini selalu gagal dengan pesan actionable yang terklasifikasi
/// `is_missing_browser_executable`, persis cabang 503 di `execute` asal.
/// Cookie yang sudah resolved TIDAK masuk log/error di titik ini.
/// Upgrade path: implementasikan akuisisi pool di sini saat
/// `services/browserPool` diport (key = [`session_pool_key`], domain
/// `.muse.ai`, executable dari `resolve_system_chrome_executable`).
pub async fn open_thread_page(
    credentials: &JsonValue,
) -> Result<(String, session::RenewedSession), MuseWebError> {
    let _raw_cookie = resolve_muse_cookie(credentials)?;
    // Langkah browserPool (acquireBrowserContext) fail-closed — lihat ponytail
    // di header modul. Renewal HTTP sengaja TIDAK dijalankan sebelum titik
    // ini: di asal renewal terjadi sebelum akuisisi browser, tetapi di port
    // fail-closed menjalankannya hanya akan menghabiskan network call menuju
    // kegagalan yang sudah pasti; pesan actionable-nya sama.
    tracing::debug!(target: "MUSE-WEB", "browser pool unavailable; execute fails closed");
    Err(MuseWebError::Upstream(MuseWebUpstreamError(
        BROWSER_POOL_FAIL_CLOSED_MESSAGE.to_string(),
    )))
}

/// Argumen `generateMedia({...})` asal.
#[derive(Debug, Clone)]
pub struct GenerateMediaArgs {
    pub prompt: String,
    pub kind: String,
    pub size: Option<String>,
    pub duration: Option<String>,
    pub n: u32,
    pub images: Vec<String>,
}

impl Default for GenerateMediaArgs {
    fn default() -> Self {
        GenerateMediaArgs {
            prompt: String::new(),
            kind: "image".to_string(),
            size: None,
            duration: None,
            n: 1,
            images: Vec::new(),
        }
    }
}

/// Satu hasil `generateMedia` asal: `{ b64, mime, width?, height? }`.
#[derive(Debug, Clone)]
pub struct GeneratedMedia {
    pub b64: String,
    pub mime: String,
    pub width: Option<u64>,
    pub height: Option<u64>,
}

/// `MuseWebExecutor` (muse-web.js).
#[derive(Clone)]
pub struct MuseWebExecutor {
    pub base: BaseExecutor,
}

impl Default for MuseWebExecutor {
    fn default() -> Self {
        Self::new()
    }
}

impl MuseWebExecutor {
    /// `constructor()`: `super("muse-web", { id: "muse-web", baseUrl:
    /// "https://muse.ai" })` — literal asal.
    pub fn new() -> Self {
        let config = json!({
            "id": "muse-web",
            "baseUrl": "https://muse.ai",
        });
        MuseWebExecutor {
            base: BaseExecutor::new("muse-web", Some(config)),
        }
    }

    pub fn get_provider(&self) -> &str {
        &self.base.provider
    }

    /// `testConnection(credentials)` asal — validasi format cookie tanpa
    /// network call / launch browser: `hatch_sess` (satu-satunya cookie
    /// identitas long-lived) wajib ada dan non-kosong.
    pub fn test_connection(&self, credentials: &JsonValue) -> bool {
        match resolve_muse_cookie(credentials) {
            Ok(raw) => {
                if raw.is_empty() {
                    return false;
                }
                session::parse_cookie_pairs(&raw)
                    .iter()
                    .any(|p| p.name == "hatch_sess" && !p.value.is_empty())
            }
            Err(_) => false,
        }
    }

    /// `execute({ model, body, stream, credentials, signal, log })` asal —
    /// bentuk tuple JS dipertahankan sebagai `(response, url, headers,
    /// transformedBody)` mengikuti pola port lain (`uc-web.rs::execute_response`).
    ///
    /// Urutan persis asal: (1) tolak `tools`/`functions` non-kosong dengan 400
    /// (agent Hatch mengabaikan kontrak tool prompt-level — diverifikasi live
    /// di asal), (2) flatten pesan dan tolak prompt kosong dengan 400,
    /// (3) fase setup browser — di port ini fail-closed di
    /// [`open_thread_page`] sehingga stream/json TIDAK pernah berisi konten
    /// assistant palsu: error dipetakan lewat cabang yang sama seperti asal
    /// (missing-browser -> 503 actionable; selain itu `status_for_error`).
    /// Signal/log asal tidak dibawa (konvensi port).
    pub fn execute(
        &self,
        model: &str,
        body: &JsonValue,
        stream: bool,
        credentials: &JsonValue,
    ) -> (reqwest::Response, String, Headers, JsonValue) {
        let _model_id = if model.is_empty() { DEFAULT_MODEL_ID } else { model };
        let url = "https://muse.ai".to_string();
        let transformed = body.clone();

        // (1) tools/functions — 400 persis asal.
        let requested_tools = body.get("tools");
        if let Some(tools) = requested_tools {
            let bad = !tools.is_array() || tools.as_array().map(|a| !a.is_empty()).unwrap_or(false);
            if !matches!(tools, JsonValue::Null) && bad {
                return (
                    error_response(400, "Muse Web does not support OpenAI function tools"),
                    url,
                    Headers::new(),
                    transformed,
                );
            }
        }
        let requested_functions = body.get("functions");
        if let Some(functions) = requested_functions {
            let bad = !functions.is_array()
                || functions.as_array().map(|a| !a.is_empty()).unwrap_or(false);
            if !matches!(functions, JsonValue::Null) && bad {
                return (
                    error_response(400, "Muse Web does not support legacy function tools"),
                    url,
                    Headers::new(),
                    transformed,
                );
            }
        }

        // (2) flatten + prompt kosong — 400 persis asal.
        let flat = flatten_messages(body.get("messages"));
        if flat.text.is_empty() {
            return (
                error_response(400, "No user message found"),
                url,
                Headers::new(),
                transformed,
            );
        }

        // (3) fase setup: fail-closed browser (lihat header modul). Karena
        // `execute` di trait kontrak sinkron terhadap resolve cookie, jalur
        // browser-nya tidak dijalankan di sini; cabang errornya direplikasi
        // persis: pesan fail-closed terklasifikasi missing-browser -> 503.
        let flow_result: Result<(), MuseWebError> = match resolve_muse_cookie(credentials) {
            Ok(raw) => {
                if raw.is_empty() {
                    Err(MuseWebError::Auth(MuseWebAuthError(
                        "Missing muse.ai cookies".to_string(),
                    )))
                } else {
                    // resolve cookie OK; browser tidak tersedia di build ini.
                    Err(MuseWebError::Upstream(MuseWebUpstreamError(
                        BROWSER_POOL_FAIL_CLOSED_MESSAGE.to_string(),
                    )))
                }
            }
            Err(e) => Err(e),
        };

        match flow_result {
            Ok(()) => unreachable!("fail-closed browser path never succeeds in this build"),
            Err(error) => {
                let message = error.to_string();
                if is_missing_browser_executable(Some(&message)) {
                    return (
                        error_response(503, BROWSER_UNAVAILABLE_MESSAGE),
                        url,
                        Headers::new(),
                        transformed,
                    );
                }
                if matches!(error, MuseWebError::Timeout(_))
                    || message.contains("waitForSelector")
                    || message.contains("actionability")
                {
                    return (error_response(400, &message), url, Headers::new(), transformed);
                }
                if stream {
                    // Cabang stream asal: error di-enqueue sebagai frame data
                    // `{ error: { message } }` lalu SSE_DONE. Karena jalur
                    // browser fail-closed sebelum polling dimulai, frame ini
                    // adalah keseluruhan body stream (tanpa konten palsu).
                    let mut out = String::new();
                    let error_frame = json!({ "error": { "message": message } });
                    out.push_str(&format!(
                        "data: {}\n\n",
                        serde_json::to_string(&error_frame).unwrap_or_default()
                    ));
                    out.push_str(SSE_DONE);
                    let mut builder = axum::http::Response::builder().status(200);
                    for (k, v) in SSE_HEADERS_NO_BUFFER {
                        builder = builder.header(*k, *v);
                    }
                    let http_response = builder.body(out).expect("valid response builder");
                    return (
                        reqwest::Response::from(http_response),
                        url,
                        Headers::new(),
                        transformed,
                    );
                }
                (
                    error_response(status_for_error(&error), &message),
                    url,
                    Headers::new(),
                    transformed,
                )
            }
        }
    }

    /// `generateMedia({...})` asal.
    ///
    /// ponytail (browser fail-closed): media selalu membuka thread baru lewat
    /// browser; tanpa browserPool titik ini selalu gagal dengan pesan
    /// actionable yang sama bentuknya dengan kegagalan launch Chromium di
    /// asal (terklasifikasi `is_missing_browser_executable`), sebelum prompt
    /// kosong dicek? — Tidak: asal memeriksa `!prompt` PERTAMA. Urutan itu
    /// dipertahankan: prompt kosong -> `MuseWebUpstreamError` "prompt is
    /// required for media generation"; selain itu fail-closed browser.
    pub async fn generate_media(
        &self,
        args: &GenerateMediaArgs,
        credentials: &JsonValue,
    ) -> Result<Vec<GeneratedMedia>, MuseWebError> {
        if args.prompt.is_empty() {
            return Err(MuseWebError::Upstream(MuseWebUpstreamError(
                "prompt is required for media generation".to_string(),
            )));
        }
        let _media_prompt = build_media_prompt(
            &args.prompt,
            &args.kind,
            args.size.as_deref(),
            args.duration.as_deref(),
            !args.images.is_empty(),
        );
        // `_openThreadPage` fail-closed (loop `for i < max(1, n)` di asal
        // berhenti di iterasi pertama).
        let _ = n_at_least_one(args.n);
        open_thread_page(credentials).await?;
        unreachable!("open_thread_page fails closed in this build")
    }
}

fn n_at_least_one(n: u32) -> u32 {
    n.max(1)
}

impl crate::open_sse_handlers::chat_core::ChatExecutor for MuseWebExecutor {
    async fn execute_streaming(
        &self,
        req: crate::open_sse_handlers::chat_core::ExecutorRequest,
    ) -> Result<reqwest::Response, String> {
        Ok(self.execute(&req.model, &req.body, true, &req.credentials).0)
    }

    async fn execute_json(
        &self,
        req: crate::open_sse_handlers::chat_core::ExecutorRequest,
    ) -> Result<reqwest::Response, String> {
        Ok(self.execute(&req.model, &req.body, false, &req.credentials).0)
    }
}

pub fn module_name() -> &'static str {
    "open-sse/executors/muse-web.js"
}
