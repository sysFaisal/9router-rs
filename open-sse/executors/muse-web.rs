//! Port dari 9router `open-sse/executors/muse-web.js` (676 baris).
//!
//! `MuseWebExecutor` merutekan request lewat web client Hatch muse.ai memakai
//! cookie browser + automasi DOM Playwright. Agent Hatch berjalan di VM cloud:
//! balasan chat mengalir ke agent bubble, request image/video selesai sebagai
//! attachment inline yang diunduh in-page sebagai base64.
//!
//! Wiring browser nyata lewat seam pool CDP (`services/browserPool.rs`):
//! [`open_thread_page`] me-renew sesi via HTTP (`session::renew_session`),
//! mengakuisisi context ter-pool yang di-seed cookie hasil rotasi,
//! me-reseed cookie per request (fallback lepas + akuisisi ulang sekali
//! bila seeding gagal — paritas `_openThreadPage` asal), navigasi ke
//! thread baru, dan menunggu halaman siap. Script DOM di `mod dom`
//! dijalankan lewat `CdpContextHandle::evaluate`/`evaluate_with_arg`
//! persis titik `page.evaluate` asal (`waitForThreadReady`,
//! `readChatState`, `denyApprovals`, `sendPrompt`, `attachImages`,
//! `pollChat`, `waitForMedia`, `downloadMedia`).
//!
//! ponytail (context lifecycle): asal menutup page saja dan membiarkan
//! context ter-pool tetap hidup untuk reuse; di port ini
//! `release_browser_context` wajib di semua jalur keluar `execute`/
//! `generate_media` (model pool per-proses: satu target per context,
//! pelepasan menutup sesi page context sekaligus). Upgrade path: page
//! terpisah per request di atas satu proses bersama bila pool W1
//! berkembang ke model itu.
//!
//! ponytail (attachment): lampiran gambar memakai mekanisme asal sendiri
//! — script `attach_file_script` (DataTransfer in-page) via evaluate —
//! bukan padanan `page.setInputFiles`. Seam pool tidak mengekspos
//! `DOM.setFileInputFiles`/kueri node backend, jadi trusted file
//! injection belum bisa; bila UI React muse.ai mulai mengabaikan
//! `change` sintetis, upgrade path-nya tambah primitif itu di
//! browserPool (tulis file temp privat + `DOM.setFileInputFiles`).
//!
//! ponytail (Enter fallback): `sendPrompt` asal jatuh ke
//! `page.keyboard.press("Enter")` (trusted input) bila tombol send tak
//! ditemukan; di sini fallback-nya event `KeyboardEvent` sintetis
//! (`dom::SUBMIT_ENTER`) via evaluate karena seam pool tidak
//! mengekspos `Input.dispatchKeyEvent`. Upgrade path sama seperti
//! attachment: primitif input trusted di browserPool.
//!
//! ponytail (`webCookieAuth`): `normalizeCookieHeaderInput` adalah kontrak
//! `open-sse/utils/webCookieAuth.rs` (port worker grok-web, dideklarasikan
//! SATU tempat di tree-root executors sebagai
//! `super::open_sse_utils_web_cookie_auth`). File ini memakainya langsung;
//! saat koordinator meng-hoist deklarasinya ke `src/main.rs`, cukup ganti path
//! import satu baris di bawah.
//!
//! ponytail (stream/signal/log): token abort `req.abort` dari trait
//! `execute_*` di-thread ke poll internal (`wait_for_thread_ready`,
//! `send_prompt`, `attach_images`, `poll_chat`, `wait_for_media`):
//! cek kepala loop + race sleep vs cancelled, error konstan
//! "Request aborted" (499 via `status_for_error`). `None` = perilaku
//! lama persis; evaluate tunggal di luar loop tidak di-race. Jalur
//! media: token kini diteruskan pemanggil handler (image:
//! `ImageOptions.abort` via imageGenerationCore+adapter; video:
//! `VideoOptions.abort` via videoCore) ke `generate_media`; `None`
//! hanya pemanggil non-HTTP/test. `log` JS diganti `tracing`
//! target `"MUSE-WEB"` persis asal. Streaming asal memakai `ReadableStream`
//! per-delta; di port ini (pola `perplexity-web.rs`) delta dikumpulkan
//! selama `poll_chat` lalu body SSE dibangun sebagai String penuh dan
//! dibungkus `reqwest::Response` — isi frame sama, waktu kirimnya di
//! akhir polling, bukan inkremental per-delta. Bila polling gagal di
//! tengah jalan, body stream hanya berisi frame error (delta yang sudah
//! terpoll hilang) — paritas penuh butuh streaming response sejati.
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

use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use base64::{engine::general_purpose::STANDARD as BASE64_STANDARD, Engine as _};
use serde_json::{json, Map, Value as JsonValue};
use sha2::{Digest, Sha256};

use crate::open_sse_services_browser_pool::CdpContextHandle;

use super::base::{BaseExecutor, Headers};
use super::browser_executable_check::{
    is_missing_browser_executable, resolve_system_chrome_executable,
};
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
/// `isMissingBrowserExecutable` di `execute` asal (503): dipakai sebagai
/// body respons bila error alur terklasifikasi missing-browser.
pub const BROWSER_UNAVAILABLE_MESSAGE: &str = "Muse Web needs a Chrome/Chromium binary. Install Google Chrome, set NINEROUTER_BROWSER_BIN or CHROME_PATH to an existing Chrome, or run `npx playwright-core install chromium`.";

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
/// `None`); pemanggil browser-nya [`attach_images`] di modul ini.
/// Catatan keamanan: URL gambar berasal dari prompt pemanggil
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
        // URL berasal dari prompt klien: wajib lewat fetchPublic
        // (validasi DNS + literal + redirect manual per hop) dan cap
        // ukuran streaming — reqwest polos mengikuti redirect kemana
        // saja dan membaca body tanpa batas (SSRF + memory DoS).
        let init = crate::stub_shared_utils_ssrfGuard::FetchInit {
            method: Some("GET".to_string()),
            headers: vec![
                (
                    reqwest::header::USER_AGENT.as_str().to_string(),
                    IMAGE_FETCH_USER_AGENT.to_string(),
                ),
                (
                    reqwest::header::ACCEPT.as_str().to_string(),
                    "image/*".to_string(),
                ),
            ],
            body: None,
        };
        let mut response = crate::stub_shared_utils_ssrfGuard::fetch_public(
            reference,
            &init,
            5,
            &[],
            Some(30_000),
        )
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
        // Cap streaming: abort begitu melewati batas (25MB).
        const MAX_IMAGE_BYTES: usize = 25 * 1024 * 1024;
        let mut bytes: Vec<u8> = Vec::new();
        loop {
            match response.chunk().await {
                Ok(Some(chunk)) => {
                    if bytes.len().saturating_add(chunk.len()) > MAX_IMAGE_BYTES {
                        return None;
                    }
                    bytes.extend_from_slice(&chunk);
                }
                Ok(None) => break,
                Err(_) => return None,
            }
        }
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

/// Page browser ter-pool hasil [`open_thread_page`] (padanan
/// `{ key, page }` asal). `key` adalah kunci pool bare
/// (`muse-web:<sha256-16>`); pemanggil wajib melepaskannya lewat
/// `release_browser_context` di semua jalur keluar.
pub struct MuseWebPage {
    pub key: String,
    pub handle: Arc<CdpContextHandle>,
}

/// Petakan kegagalan `acquire_browser_context` ke error alur. String error
/// pool values-free terhadap cookie/token; frasa missing-browser
/// dipertahankan apa adanya supaya cabang 503 di `execute`
/// terklasifikasi [`is_missing_browser_executable`], kegagalan lain
/// diringkas generik tanpa detail internal.
fn map_acquire_error(message: String) -> MuseWebError {
    if is_missing_browser_executable(Some(&message)) {
        MuseWebError::Upstream(MuseWebUpstreamError(message))
    } else {
        MuseWebError::Upstream(MuseWebUpstreamError(
            "failed to acquire muse.ai browser context".to_string(),
        ))
    }
}

/// Petakan kegagalan `goto`: timeout navigasi menjadi
/// [`MuseWebTimeoutError`] dengan pesan `waitForThreadReady` asal,
/// kegagalan lain generik values-free.
fn map_goto_error(message: String) -> MuseWebError {
    if message.contains("timed out") {
        MuseWebError::Timeout(MuseWebTimeoutError(
            "muse.ai page did not become ready".to_string(),
        ))
    } else {
        MuseWebError::Upstream(MuseWebUpstreamError(
            "failed to navigate muse.ai thread page".to_string(),
        ))
    }
}

/// Re-seed cookie hasil rotasi ke context ter-pool (padanan
/// `pooled.context.addCookies(toMuseCookies(session.cookieHeader))`
/// asal): `acquire_browser_context` sudah men-seed context baru saat
/// pembuatan lewat `Network.setCookies`; reseed per-request ini
/// menyegarkan context reused yang jar-nya sudah basi karena rotasi.
/// Di halaman `about:blank` penugasan `document.cookie` no-op tanpa
/// error — tidak berbahaya karena pembuatan context baru sudah benar
/// dan `goto` mengikuti sesudahnya. Nilai cookie tidak pernah di-log;
/// detail error evaluate dibuang pemanggil (hanya boolean sukses).
async fn reseed_rotated_cookies(key: &str, cookie_header: &str) -> Result<(), String> {
    let assignments: Vec<JsonValue> = session::parse_cookie_pairs(cookie_header)
        .iter()
        .map(|p| JsonValue::String(dom::cookie_assignment(&p.name, &p.value)))
        .collect();
    if assignments.is_empty() {
        return Ok(());
    }
    let handle = crate::open_sse_services_browser_pool::open_page_for_key(key, true).await?;
    handle
        .evaluate_with_arg(dom::SEED_COOKIES_FN.to_string(), JsonValue::Array(assignments))
        .await
        .map(|_| ())
}

/// `_openThreadPage(credentials)` asal — renew sesi lewat HTTP, akuisisi
/// context browser ter-pool yang di-seed cookie hasil rotasi, navigasi
/// ke thread baru yang siap. Reseed per-request menyusul akuisisi;
/// bila seeding gagal context dilepas lalu akuisisi ulang sekali
/// (paritas fallback asal). Semua kegagalan sesudah akuisisi melepas
/// context sebelum error dikembalikan — tidak ada context yatim.
pub async fn open_thread_page(
    credentials: &JsonValue,
    abort: &Option<tokio_util::sync::CancellationToken>,
) -> Result<MuseWebPage, MuseWebError> {
    let raw_cookie = resolve_muse_cookie(credentials)?;
    if raw_cookie.is_empty() {
        return Err(MuseWebError::Auth(MuseWebAuthError(
            "Missing muse.ai cookies".to_string(),
        )));
    }
    let renewed =
        session::renew_session(&raw_cookie, &session::RenewSessionOptions::default()).await?;
    tracing::debug!(target: "MUSE-WEB", "session renewed");
    let key = session_pool_key(&raw_cookie);
    let launcher = crate::open_sse_services_browser_pool::default_browser_launcher();
    let options = crate::open_sse_services_browser_pool::BrowserContextOptions {
        cookie_domain: Some(".muse.ai".to_string()),
        cookie_string: Some(renewed.cookie_header.clone()),
        executable_path: resolve_system_chrome_executable()
            .map(|p| p.to_string_lossy().into_owned()),
        ..Default::default()
    };
    crate::open_sse_services_browser_pool::acquire_browser_context(&key, &options, &launcher)
        .await
        .map_err(map_acquire_error)?;
    // Re-seed cookie hasil rotasi (fresh tiap request); bila gagal,
    // lepas context lalu akuisisi ulang sekali — paritas fallback asal.
    if reseed_rotated_cookies(&key, &renewed.cookie_header).await.is_err() {
        crate::open_sse_services_browser_pool::release_browser_context(&key);
        crate::open_sse_services_browser_pool::acquire_browser_context(&key, &options, &launcher)
            .await
            .map_err(map_acquire_error)?;
    }
    let handle = match crate::open_sse_services_browser_pool::open_page_for_key(&key, true).await {
        Ok(handle) => handle,
        Err(_) => {
            crate::open_sse_services_browser_pool::release_browser_context(&key);
            return Err(MuseWebError::Upstream(MuseWebUpstreamError(
                "failed to open muse.ai browser page".to_string(),
            )));
        }
    };
    if let Err(message) = handle.goto(session::NEW_THREAD_URL, PAGE_READY_TIMEOUT_MS).await {
        crate::open_sse_services_browser_pool::release_browser_context(&key);
        return Err(map_goto_error(message));
    }
    if let Err(error) = wait_for_thread_ready(&handle, abort).await {
        crate::open_sse_services_browser_pool::release_browser_context(&key);
        return Err(error);
    }
    Ok(MuseWebPage { key, handle })
}

/// Pesan abort konstan (values-free; tanpa URL/token/prompt) — memuat
/// "aborted" supaya `status_for_error` memetakannya ke 499.
const ERR_ABORTED: &str = "Request aborted";

/// Jeda poll yang bisa diinterupsi token abort — pola `base.rs`
/// `sleep_or_abort`. `abort: None` = sleep polos (perilaku lama).
async fn sleep_or_abort(
    wait_ms: u64,
    abort: &Option<tokio_util::sync::CancellationToken>,
) -> Result<(), MuseWebError> {
    match abort {
        Some(token) => tokio::select! {
            biased;
            _ = token.cancelled() => Err(MuseWebError::Plain(ERR_ABORTED.to_string())),
            _ = tokio::time::sleep(Duration::from_millis(wait_ms)) => Ok(()),
        },
        None => {
            tokio::time::sleep(Duration::from_millis(wait_ms)).await;
            Ok(())
        }
    }
}

/// `waitForThreadReady(page)` asal — poll `dom::PAGE_STATE` sampai siap
/// atau deadline [`PAGE_READY_TIMEOUT_MS`]; error evaluate selama poll
/// ditelan (halaman sedang navigasi). Timeout dengan hint login di
/// kepala halaman menjadi auth error; selain itu timeout error asal.
async fn wait_for_thread_ready(
    handle: &CdpContextHandle,
    abort: &Option<tokio_util::sync::CancellationToken>,
) -> Result<(), MuseWebError> {
    let deadline = std::time::Instant::now() + Duration::from_millis(PAGE_READY_TIMEOUT_MS);
    let mut head = String::new();
    while std::time::Instant::now() < deadline {
        if abort.as_ref().is_some_and(|t| t.is_cancelled()) {
            return Err(MuseWebError::Plain(ERR_ABORTED.to_string()));
        }
        sleep_or_abort(250, abort).await?;
        if let Ok(state) = handle.evaluate(dom::PAGE_STATE()).await {
            if let Some(h) = state.get("head").and_then(JsonValue::as_str) {
                head = h.to_string();
            }
            if state.get("ready").and_then(JsonValue::as_bool) == Some(true) {
                return Ok(());
            }
        }
    }
    let head_lower = head.to_lowercase();
    if dom::LOGIN_HINTS.iter().any(|hint| head_lower.contains(hint)) {
        return Err(MuseWebError::Auth(MuseWebAuthError(
            "muse.ai redirected to login; cookies are no longer valid".to_string(),
        )));
    }
    Err(MuseWebError::Timeout(MuseWebTimeoutError(
        "muse.ai page did not become ready".to_string(),
    )))
}

/// Satu attachment inline (`{ tid, kind, src, w, h }` di `CHAT_STATE`).
#[derive(Debug, Clone, Default)]
struct ChatAttachment {
    tid: String,
    kind: String,
    src: String,
    w: u64,
    h: u64,
}

/// Snapshot percakapan dari `dom::CHAT_STATE` (`readChatState` asal).
#[derive(Debug, Clone, Default)]
struct ChatState {
    agent_count: u64,
    last_text: String,
    generating: bool,
    approval: bool,
    attachments: Vec<ChatAttachment>,
    tail: String,
}

/// `readChatState(page)` asal — snapshot percakapan; hint kuota hanya
/// dihitung bila reply yang sudah selesai menyebutnya (tail halaman
/// juga memuat prompt + sidebar riwayat). Pesan error kuota generik
/// tanpa cuplikan tail: cuplikan bisa memuat teks prompt pemanggil.
async fn read_chat_state(handle: &CdpContextHandle) -> Result<ChatState, MuseWebError> {
    let value = handle.evaluate(dom::CHAT_STATE()).await.map_err(|_| {
        MuseWebError::Plain("failed to read muse.ai chat state".to_string())
    })?;
    let text_of = |key: &str| -> String {
        value
            .get(key)
            .and_then(JsonValue::as_str)
            .unwrap_or_default()
            .to_string()
    };
    let attachments = value
        .get("attachments")
        .and_then(JsonValue::as_array)
        .map(|atts| {
            atts.iter()
                .map(|a| ChatAttachment {
                    tid: a.get("tid").and_then(JsonValue::as_str).unwrap_or_default().to_string(),
                    kind: a
                        .get("kind")
                        .and_then(JsonValue::as_str)
                        .unwrap_or_default()
                        .to_string(),
                    src: a.get("src").and_then(JsonValue::as_str).unwrap_or_default().to_string(),
                    w: a.get("w").and_then(JsonValue::as_u64).unwrap_or(0),
                    h: a.get("h").and_then(JsonValue::as_u64).unwrap_or(0),
                })
                .collect()
        })
        .unwrap_or_default();
    let state = ChatState {
        agent_count: value.get("agentCount").and_then(JsonValue::as_u64).unwrap_or(0),
        last_text: text_of("lastText"),
        generating: value.get("generating").and_then(JsonValue::as_bool).unwrap_or(false),
        approval: value.get("approval").and_then(JsonValue::as_bool).unwrap_or(false),
        attachments,
        tail: text_of("tail"),
    };
    let low = state.tail.to_lowercase();
    if let Some(hit) = dom::QUOTA_HINTS.iter().find(|hint| low.contains(**hint)) {
        if !state.generating && state.last_text.to_lowercase().contains(hit) {
            return Err(MuseWebError::Quota(MuseWebQuotaError(
                "muse.ai reports the account is out of quota".to_string(),
            )));
        }
    }
    Ok(state)
}

/// `denyApprovals(page)` asal — klik Deny di semua approval card pending.
async fn deny_approvals(handle: &CdpContextHandle) -> Result<(), MuseWebError> {
    handle
        .evaluate(dom::DENY_APPROVALS())
        .await
        .map(|_| ())
        .map_err(|_| MuseWebError::Plain("failed to deny muse.ai approval".to_string()))
}

/// `sendPrompt(page, prompt)` asal — isi textarea via native setter,
/// klik tombol send sampai "clicked" (deadline 5s), fallback Enter,
/// lalu verifikasi input kosong. Teks prompt hanya lewat payload
/// script in-page; tidak pernah di-log.
async fn send_prompt(
    handle: &CdpContextHandle,
    prompt: &str,
    abort: &Option<tokio_util::sync::CancellationToken>,
) -> Result<(), MuseWebError> {
    let res = handle
        .evaluate(dom::fill_input_script(prompt))
        .await
        .map_err(|_| MuseWebError::Plain("failed to fill muse.ai chat input".to_string()))?;
    if res.get("ok").and_then(JsonValue::as_bool) != Some(true) {
        let err = res.get("err").and_then(JsonValue::as_str).unwrap_or("unknown");
        return Err(MuseWebError::Upstream(MuseWebUpstreamError(format!(
            "cannot fill muse.ai chat input: {err}"
        ))));
    }
    let deadline = std::time::Instant::now() + Duration::from_millis(5_000);
    while std::time::Instant::now() < deadline {
        if abort.as_ref().is_some_and(|t| t.is_cancelled()) {
            return Err(MuseWebError::Plain(ERR_ABORTED.to_string()));
        }
        let clicked = handle.evaluate(dom::CLICK_SEND()).await.map_err(|_| {
            MuseWebError::Plain("failed to send muse.ai prompt".to_string())
        })?;
        if clicked.as_str() == Some("clicked") {
            return Ok(());
        }
        sleep_or_abort(100, abort).await?;
    }
    // Fallback Enter sintetis (lihat ponytail header modul), lalu
    // verifikasi input sudah kosong seperti asal sesudah Enter.
    let _ = handle.evaluate(dom::SUBMIT_ENTER()).await;
    sleep_or_abort(500, abort).await?;
    let empty = handle.evaluate(dom::INPUT_EMPTY()).await.map_err(|_| {
        MuseWebError::Plain("failed to verify muse.ai prompt submission".to_string())
    })?;
    if empty.as_bool() != Some(true) {
        return Err(MuseWebError::Upstream(MuseWebUpstreamError(
            "send button not found and Enter did not submit".to_string(),
        )));
    }
    Ok(())
}

/// `attachImages(page, images)` asal — resolve tiap referensi gambar
/// lalu tempel via script DataTransfer in-page (`dom::attach_file_script`,
/// mekanisme asal sendiri; bukan `setInputFiles` — lihat ponytail
/// header modul). Semua referensi gagal resolve = error cepat;
/// payload base64 hanya lewat script, tidak pernah di-log.
async fn attach_images(
    handle: &CdpContextHandle,
    images: &[String],
    abort: &Option<tokio_util::sync::CancellationToken>,
) -> Result<usize, MuseWebError> {
    if images.is_empty() {
        return Ok(0);
    }
    let mut attached = 0usize;
    let mut failed = 0usize;
    for (idx, reference) in images.iter().take(MAX_CHAT_IMAGES).enumerate() {
        if abort.as_ref().is_some_and(|t| t.is_cancelled()) {
            return Err(MuseWebError::Plain(ERR_ABORTED.to_string()));
        }
        let Some(img) = resolve_image_ref(reference).await else {
            failed += 1;
            continue;
        };
        let ext = img
            .mime
            .split('/')
            .nth(1)
            .unwrap_or("png")
            .replace("jpeg", "jpg");
        let filename = format!("input_{idx}.{ext}");
        let res = handle
            .evaluate(dom::attach_file_script(&img.b64, &img.mime, &filename))
            .await
            .map_err(|_| MuseWebError::Plain("failed to attach image".to_string()))?;
        if res.get("ok").and_then(JsonValue::as_bool) != Some(true) {
            return Err(MuseWebError::Upstream(MuseWebUpstreamError(
                "failed to attach image".to_string(),
            )));
        }
        attached += 1;
    }
    if attached == 0 && failed > 0 {
        return Err(MuseWebError::Upstream(MuseWebUpstreamError(format!(
            "could not download any input image ({failed} failed - check the URLs)"
        ))));
    }
    if attached > 0 {
        sleep_or_abort(1_000, abort).await?;
    }
    Ok(attached)
}

/// `pollChat({ page, base, onDelta })` asal — poll bubble agent sampai
/// teks reply stabil; delta inkremental dikumpulkan ke `deltas`
/// (pemanggil stream membangun body SSE sesudahnya). Selesai berbasis
/// stabilitas teks: tombol stop bisa macet, jadi `STABLE_POLLS_FORCE`
/// menyalakan selesai walau masih generating.
async fn poll_chat(
    handle: &CdpContextHandle,
    base: &ChatState,
    deltas: &mut Vec<String>,
    abort: &Option<tokio_util::sync::CancellationToken>,
) -> Result<String, MuseWebError> {
    let base_count = base.agent_count;
    let base_text = base.last_text.clone();
    let started = std::time::Instant::now();
    let mut emitted = String::new();
    let mut last: Option<String> = None;
    let mut stable = 0u64;
    let mut got_first = false;
    loop {
        if abort.as_ref().is_some_and(|t| t.is_cancelled()) {
            return Err(MuseWebError::Plain(ERR_ABORTED.to_string()));
        }
        let elapsed = started.elapsed().as_millis() as u64;
        if elapsed > CHAT_TIMEOUT_MS {
            return Err(MuseWebError::Timeout(MuseWebTimeoutError(
                "assistant reply timed out".to_string(),
            )));
        }
        if !got_first && elapsed > FIRST_TOKEN_TIMEOUT_MS {
            return Err(MuseWebError::Timeout(MuseWebTimeoutError(
                "no first token from assistant".to_string(),
            )));
        }
        sleep_or_abort(POLL_INTERVAL_MS, abort).await?;
        let st = read_chat_state(handle).await?;
        if st.approval {
            deny_approvals(handle).await?;
            continue;
        }
        let text = st.last_text.clone();
        let is_new = st.agent_count > base_count || (!text.is_empty() && text != base_text);
        if !is_new || text.is_empty() {
            if elapsed > STALL_AFTER_MS
                && dom::STALL_HINTS.iter().any(|hint| st.tail.contains(hint))
            {
                return Err(MuseWebError::Timeout(MuseWebTimeoutError(
                    "upstream workspace is stuck connecting".to_string(),
                )));
            }
            continue;
        }
        got_first = true;
        if last.as_deref() != Some(text.as_str()) {
            let delta = if text.starts_with(&emitted) {
                text[emitted.len()..].to_string()
            } else {
                text.clone()
            };
            if !delta.is_empty() {
                emitted = text.clone();
                deltas.push(delta);
            }
            last = Some(text);
            stable = 0;
        } else {
            stable += 1;
            if (!st.generating && stable >= STABLE_POLLS_DONE) || stable >= STABLE_POLLS_FORCE {
                return Ok(emitted);
            }
        }
    }
}

/// `waitForMedia({ page, base, kind, timeoutMs })` asal — tunggu media
/// hasil generate mendarat sebagai attachment inline; fallback berurutan
/// meminta agent melampirkan file di chat, lalu link media di bubble
/// reply terakhir. Timeout lunak saat upstream masih terlihat bekerja
/// (`OVERRUN_FACTOR`, paritas asal).
async fn wait_for_media(
    handle: &CdpContextHandle,
    base: &ChatState,
    kind: &str,
    timeout_ms: u64,
    abort: &Option<tokio_util::sync::CancellationToken>,
) -> Result<ChatAttachment, MuseWebError> {
    let base_atts = base.attachments.len();
    let mut base_count = base.agent_count;
    let grace = if kind == "video" {
        MEDIA_GRACE_VIDEO_MS
    } else {
        MEDIA_GRACE_IMAGE_MS
    };
    let started = std::time::Instant::now();
    let mut text_done_at: Option<std::time::Instant> = None;
    let mut denied = false;
    let mut asked_to_attach = false;
    let mut busy = false;
    loop {
        if abort.as_ref().is_some_and(|t| t.is_cancelled()) {
            return Err(MuseWebError::Plain(ERR_ABORTED.to_string()));
        }
        let elapsed = started.elapsed().as_millis() as u64;
        if elapsed >= timeout_ms
            && !(busy && (elapsed as f64) < timeout_ms as f64 * OVERRUN_FACTOR)
        {
            break;
        }
        sleep_or_abort(MEDIA_POLL_MS, abort).await?;
        let st = read_chat_state(handle).await?;
        if st.approval {
            deny_approvals(handle).await?;
            denied = true;
            text_done_at = None;
            continue;
        }
        let new_atts: Vec<&ChatAttachment> = st.attachments.iter().skip(base_atts).collect();
        if let Some(fresh) = new_atts
            .iter()
            .rev()
            .find(|a| !a.src.is_empty() && a.kind == kind)
        {
            return Ok((*fresh).clone());
        }
        busy = st.generating || new_atts.iter().any(|a| a.tid.contains(kind));
        // Node attachment untuk kind ini sudah di halaman tapi src-nya
        // belum termuat — media masih finalisasi, lanjutkan menunggu.
        if new_atts.iter().any(|a| a.tid.contains(kind)) {
            text_done_at = None;
            continue;
        }
        let text = &st.last_text;
        if st.agent_count > base_count && !text.is_empty() && !st.generating {
            match text_done_at {
                None => text_done_at = Some(std::time::Instant::now()),
                Some(at) if at.elapsed().as_millis() as u64 >= grace => {
                    if !asked_to_attach {
                        let ask = format!(
                            "Please attach the final {kind} file here in the chat{}",
                            if denied {
                                " instead of uploading it."
                            } else {
                                ", as a single attachment."
                            }
                        );
                        send_prompt(handle, &ask, abort).await?;
                        asked_to_attach = true;
                        text_done_at = None;
                        base_count = st.agent_count;
                        continue;
                    }
                    let probe = handle
                        .evaluate(dom::LAST_BUBBLE_MEDIA())
                        .await
                        .unwrap_or(JsonValue::Null);
                    let links: Vec<String> = probe
                        .get("links")
                        .and_then(JsonValue::as_array)
                        .map(|arr| {
                            arr.iter()
                                .filter_map(JsonValue::as_str)
                                .map(str::to_string)
                                .collect()
                        })
                        .unwrap_or_default();
                    if let Some(url) = pick_media_url(&links, kind) {
                        return Ok(ChatAttachment {
                            tid: String::new(),
                            kind: kind.to_string(),
                            src: url,
                            w: 0,
                            h: 0,
                        });
                    }
                    return Err(MuseWebError::Upstream(MuseWebUpstreamError(
                        "muse.ai replied with text only".to_string(),
                    )));
                }
                Some(_) => {}
            }
        } else {
            text_done_at = None;
        }
    }
    if busy {
        tracing::warn!(target: "MUSE-WEB", "media still generating after timeout; giving up");
    }
    Err(MuseWebError::Timeout(MuseWebTimeoutError(format!(
        "{kind} generation timed out"
    ))))
}

/// `downloadMedia(page, att, kind)` asal — fetch URL (termasuk `blob:`)
/// di konteks halaman, kembalikan `(b64, mime)`. Base64 hasil unduhan
/// hanya diteruskan ke pemanggil; tidak pernah di-log.
async fn download_media(
    handle: &CdpContextHandle,
    att: &ChatAttachment,
    kind: &str,
) -> Result<(String, String), MuseWebError> {
    let failed = || {
        MuseWebError::Upstream(MuseWebUpstreamError(format!(
            "failed to download generated {kind}"
        )))
    };
    let res = handle
        .evaluate(dom::fetch_as_base64_script(&att.src))
        .await
        .map_err(|_| failed())?;
    if res.get("ok").and_then(JsonValue::as_bool) != Some(true) {
        return Err(failed());
    }
    let b64 = res
        .get("b64")
        .and_then(JsonValue::as_str)
        .unwrap_or_default()
        .to_string();
    let mime_raw = res
        .get("mime")
        .and_then(JsonValue::as_str)
        .unwrap_or_default()
        .to_string();
    let mime = if mime_raw.is_empty() {
        if kind == "video" {
            "video/mp4".to_string()
        } else {
            "image/png".to_string()
        }
    } else {
        mime_raw
    };
    Ok((b64, mime))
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
    /// (3) alur browser nyata: [`open_thread_page`] -> snapshot base ->
    /// [`attach_images`] -> [`send_prompt`] -> [`poll_chat`]; context pool
    /// dilepas di semua jalur keluar. Error dipetakan lewat cabang yang
    /// sama seperti asal (missing-browser -> 503 actionable; timeout
    /// DOM/selector -> 400; selain itu `status_for_error`).
    /// `abort` = `req.abort.clone()` dari trait `execute_*` (padanan
    /// `signal` asal); di-thread ke poll internal, `None` = lama.
    pub async fn execute(
        &self,
        model: &str,
        body: &JsonValue,
        stream: bool,
        credentials: &JsonValue,
        abort: Option<tokio_util::sync::CancellationToken>,
    ) -> (reqwest::Response, String, Headers, JsonValue) {
        let model_id = if model.is_empty() { DEFAULT_MODEL_ID } else { model };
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

        // (3) Alur browser nyata (paritas execute asal): buka thread baru,
        // snapshot base, tempel lampiran, kirim prompt, poll balasan
        // sampai selesai. Context wajib dilepas di semua jalur keluar
        // (sukses maupun error) supaya tidak ada context yatim di pool.
        let flow_result: Result<reqwest::Response, MuseWebError> = async {
            let page = open_thread_page(credentials, &abort).await?;
            let inner = async {
                let base = read_chat_state(&page.handle).await?;
                attach_images(&page.handle, &flat.images, &abort).await?;
                send_prompt(&page.handle, &flat.text, &abort).await?;
                if stream {
                    // ponytail: delta dikumpulkan selama poll lalu body SSE
                    // dibangun penuh (lihat header modul).
                    let mut deltas: Vec<String> = Vec::new();
                    poll_chat(&page.handle, &base, &mut deltas, &abort).await?;
                    let mut out = String::new();
                    for delta in &deltas {
                        let chunk = format_stream_chunk(delta, model_id, None);
                        out.push_str(&format!(
                            "data: {}\n\n",
                            serde_json::to_string(&chunk).unwrap_or_default()
                        ));
                    }
                    let final_chunk = format_stream_chunk("", model_id, Some("stop"));
                    out.push_str(&format!(
                        "data: {}\n\n",
                        serde_json::to_string(&final_chunk).unwrap_or_default()
                    ));
                    out.push_str(SSE_DONE);
                    let mut builder = axum::http::Response::builder().status(200);
                    for (k, v) in SSE_HEADERS_NO_BUFFER {
                        builder = builder.header(*k, *v);
                    }
                    let http_response = builder.body(out).expect("valid response builder");
                    Ok(reqwest::Response::from(http_response))
                } else {
                    let text = poll_chat(&page.handle, &base, &mut Vec::new(), &abort).await?;
                    let body_text =
                        serde_json::to_string(&format_chat_completion(&text, model_id, "stop"))
                            .unwrap_or_default();
                    let http_response = axum::http::Response::builder()
                        .status(200)
                        .header("Content-Type", "application/json")
                        .body(body_text)
                        .expect("valid response builder");
                    Ok(reqwest::Response::from(http_response))
                }
            }
            .await;
            crate::open_sse_services_browser_pool::release_browser_context(&page.key);
            inner
        }
        .await;

        match flow_result {
            Ok(response) => (response, url, Headers::new(), transformed),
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
                // Paritas cabang TimeoutError Playwright di asal: hanya
                // timeout DOM/selector yang terminal 400; MuseWebTimeoutError
                // alur lewat status_for_error (504) seperti asal.
                if message.contains("waitForSelector") || message.contains("actionability") {
                    return (error_response(400, &message), url, Headers::new(), transformed);
                }
                if stream {
                    // Cabang stream asal: error di-enqueue sebagai frame data
                    // `{ error: { message } }` lalu SSE_DONE. Di port ini body
                    // stream dibangun penuh sesudah polling, jadi frame error
                    // adalah keseluruhan body bila alur gagal.
                    // ponytail (abort streaming): abort di cabang stream tetap
                    // frame error 200 ini — header stream sudah dibuka, status
                    // tak bisa diubah jadi 499; 499 hanya untuk non-streaming
                    // via `status_for_error` di bawah.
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
    /// Media selalu membuka thread baru lewat browser (paritas asal):
    /// prompt kosong dicek PERTAMA -> `MuseWebUpstreamError` "prompt is
    /// required for media generation"; selain itu tiap iterasi membuka
    /// page, menempel lampiran input, mengirim prompt media, menunggu
    /// attachment hasil, lalu mengunduhnya in-page sebagai base64.
    /// Context pool dilepas di semua jalur keluar tiap iterasi.
    ///
    /// Abort klien menghasilkan `Plain("Request aborted")`
    /// (`status_for_error` -> 499 untuk chat non-streaming). Jalur media
    /// kehilangan tipe error di adapter (`format!("{e}")` di
    /// imageProviders muse-web — di luar file ini) dan di videoCore,
    /// jadi status 499-nya dipulihkan oleh exact-match pesan konstan
    /// `"Request aborted"` di imageGenerationCore/videoCore; pesan
    /// error tidak diubah, hanya status yang diteruskan.
    pub async fn generate_media(
        &self,
        args: &GenerateMediaArgs,
        credentials: &JsonValue,
        abort: Option<tokio_util::sync::CancellationToken>,
    ) -> Result<Vec<GeneratedMedia>, MuseWebError> {
        if args.prompt.is_empty() {
            return Err(MuseWebError::Upstream(MuseWebUpstreamError(
                "prompt is required for media generation".to_string(),
            )));
        }
        let media_prompt = build_media_prompt(
            &args.prompt,
            &args.kind,
            args.size.as_deref(),
            args.duration.as_deref(),
            !args.images.is_empty(),
        );
        let timeout_ms = if args.kind == "video" {
            VIDEO_TIMEOUT_MS
        } else {
            IMAGE_TIMEOUT_MS
        };
        let mut results: Vec<GeneratedMedia> = Vec::new();
        for _ in 0..n_at_least_one(args.n) {
            let page = open_thread_page(credentials, &abort).await?;
            let inner = async {
                let base = read_chat_state(&page.handle).await?;
                if !args.images.is_empty() {
                    attach_images(&page.handle, &args.images, &abort).await?;
                }
                send_prompt(&page.handle, &media_prompt, &abort).await?;
                let att =
                    wait_for_media(&page.handle, &base, &args.kind, timeout_ms, &abort).await?;
                let (b64, mime) = download_media(&page.handle, &att, &args.kind).await?;
                Ok(GeneratedMedia {
                    b64,
                    mime,
                    width: if att.w > 0 { Some(att.w) } else { None },
                    height: if att.h > 0 { Some(att.h) } else { None },
                })
            }
            .await;
            crate::open_sse_services_browser_pool::release_browser_context(&page.key);
            results.push(inner?);
        }
        Ok(results)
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
        Ok(self.execute(&req.model, &req.body, true, &req.credentials, Some(req.abort.clone())).await.0)
    }

    async fn execute_json(
        &self,
        req: crate::open_sse_handlers::chat_core::ExecutorRequest,
    ) -> Result<reqwest::Response, String> {
        Ok(self.execute(&req.model, &req.body, false, &req.credentials, Some(req.abort.clone())).await.0)
    }
}

pub fn module_name() -> &'static str {
    "open-sse/executors/muse-web.js"
}
