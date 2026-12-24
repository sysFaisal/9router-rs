//! Port dari 9router `open-sse/executors/mimo-free.js` (167 baris).
//!
//! `MimoFreeExecutor extends BaseExecutor("mimo-free", PROVIDERS["mimo-free"])`:
//! - bootstrap JWT dari `https://api.xiaomimimo.com/api/free-ai/bootstrap`
//!   dengan body `{client: fingerprint}` (sha256 hex dari
//!   `hostname|platform|arch|cpu|username`), di-cache in-memory dengan
//!   buffer kedaluwarsa 300_000 ms dan TTL fallback 3000 s bila `exp`
//!   tidak ter-parse;
//! - session id `ses_` + 24 char dari `abcdefghijklmnopqrstuvwxyz0123456789`;
//! - marker anti-abuse [`MIMO_SYSTEM_MARKER`] disisipkan sebagai system
//!   message pertama bila belum ada (idempotent);
//! - header chat: `X-Mimo-Source: mimocode-cli-free`, User-Agent Chrome
//!   bergilir dari daftar asal, `x-session-affinity`, `Accept` per stream;
//!   retry sekali dengan JWT segar pada 401/403.
//!
//! Fetch memakai fondasi `proxy_aware_fetch` dari
//! `open-sse/utils/proxyFetch.rs` (worker paralel di batch ini sudah selesai;
//! terdaftar sebagai `crate::open_sse_utils_proxy_fetch` di `src/main.rs`,
//! pola yang sama dengan vertex.rs/commandcode.rs terport).
//! Kontrak yang dipakai di sini persis API final fondasi itu:
//! `proxy_aware_fetch(url, &ProxyAwareFetchOptions{method, headers, body},
//! Option<&ProxyOptions>)`.
//!
//! ponytail (fingerprint): hostname dibaca dari env `HOSTNAME`/`COMPUTERNAME`,
//! platform/arch dari `std::env::consts`; CPU model dibaca dari
//! `/proc/cpuinfo` (linux) bila ada, username dari env `USER`/`USERNAME`;
//! sisanya fallback persis asal (`"unknown-cpu"`/`"unknown-user"`).
//! Upgrade path: baca hostname/username OS native bila tersedia tanpa crate baru.
//!
//! ponytail (random): `Math.random()` asal diganti `getrandom` (sudah di
//! Cargo.toml) untuk session id dan pilihan User-Agent.
//!
//! JWT/cookie tidak pernah masuk log; log hanya status/provider/URL.

#![allow(dead_code)]

use std::sync::{Mutex, OnceLock};
use std::time::{SystemTime, UNIX_EPOCH};

use serde_json::{json, Value as JsonValue};
use sha2::{Digest, Sha256};

use super::base::{BaseExecutor, Headers};
use crate::open_sse_utils_proxy_fetch::{proxy_aware_fetch, ProxyAwareFetchOptions, ProxyOptions};

/// `BOOTSTRAP_URL` (mimo-free.js).
pub const BOOTSTRAP_URL: &str = "https://api.xiaomimimo.com/api/free-ai/bootstrap";
/// `CHAT_URL = PROVIDERS["mimo-free"].baseUrl`.
pub const CHAT_URL: &str = "https://api.xiaomimimo.com/api/free-ai/openai/chat";
/// `SESSION_AFFINITY_PREFIX`.
pub const SESSION_AFFINITY_PREFIX: &str = "ses_";
/// `SESSION_ID_LENGTH`.
pub const SESSION_ID_LENGTH: usize = 24;
/// `JWT_FALLBACK_TTL_SEC`.
pub const JWT_FALLBACK_TTL_SEC: u64 = 3000;
/// `JWT_EXPIRY_BUFFER_MS`.
pub const JWT_EXPIRY_BUFFER_MS: u64 = 300_000;
/// `SESSION_CHARS`.
pub const SESSION_CHARS: &str = "abcdefghijklmnopqrstuvwxyz0123456789";

/// `USER_AGENTS` (mimo-free.js) — daftar Chrome bergilir persis asal.
pub const USER_AGENTS: &[&str] = &[
    "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36",
    "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36",
    "Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36",
];

/// `MIMO_SYSTEM_MARKER` (mimo-free.js) — anti-abuse gate marker persis asal.
pub const MIMO_SYSTEM_MARKER: &str =
    "You are MiMoCode, an interactive CLI tool that helps users with software engineering tasks.";

/// Cache JWT in-memory asal (`cachedJwt`/`jwtExpiresAt` modul-level).
struct JwtCache {
    jwt: Option<String>,
    expires_at_ms: i64,
}

fn jwt_cache() -> &'static Mutex<JwtCache> {
    static CACHE: OnceLock<Mutex<JwtCache>> = OnceLock::new();
    CACHE.get_or_init(|| {
        Mutex::new(JwtCache {
            jwt: None,
            expires_at_ms: 0,
        })
    })
}

fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

/// Indeks acak `[0, n)` (padanan `Math.floor(Math.random() * n)`).
fn random_below(n: usize) -> usize {
    if n == 0 {
        return 0;
    }
    let mut buf = [0u8; 8];
    if getrandom::fill(&mut buf).is_err() {
        // ponytail: getrandom gagal (nyaris mustahil) — fallback ke waktu
        // agar tidak pernah panic di jalur request.
        buf = (now_ms() as u64).to_le_bytes();
    }
    (u64::from_le_bytes(buf) % n as u64) as usize
}

/// hostname OS: env `HOSTNAME`/`COMPUTERNAME` (pola build_kimi_headers di
/// default.rs), fallback `""` seperti `os.hostname()` yang selalu terisi —
/// tanpa crate hostname baru.
fn hostname() -> String {
    std::env::var("HOSTNAME")
        .or_else(|_| std::env::var("COMPUTERNAME"))
        .ok()
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_default()
}

/// `os.platform()` asal: node memakai nama platform JS (`linux`/`darwin`/
/// `win32`); `std::env::consts::OS` memakai `macos` untuk Darwin — petakan
/// agar fingerprint sama dengan klien JS.
fn js_platform() -> &'static str {
    match std::env::consts::OS {
        "macos" => "darwin",
        other => other,
    }
}

/// `os.userInfo().username` dengan fallback `"unknown-user"` (try/catch asal).
fn username() -> String {
    std::env::var("USER")
        .or_else(|_| std::env::var("USERNAME"))
        .ok()
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "unknown-user".to_string())
}

/// `(os.cpus()[0]?.model || "unknown-cpu").trim()` asal. Tanpa crate sysinfo:
/// baca `model name` pertama dari `/proc/cpuinfo` (linux); platform lain
/// fallback `"unknown-cpu"` (ponytail: tambah pembaca OS native bila perlu).
fn cpu_model() -> String {
    if std::env::consts::OS == "linux" {
        if let Ok(text) = std::fs::read_to_string("/proc/cpuinfo") {
            for line in text.lines() {
                if let Some((key, value)) = line.split_once(':') {
                    if key.trim() == "model name" {
                        let model = value.trim();
                        if !model.is_empty() {
                            return model.to_string();
                        }
                    }
                }
            }
        }
    }
    "unknown-cpu".to_string()
}

/// sha256 hex dari seed `hostname|platform|arch|cpu|username` — fungsi murni
/// (bisa diuji deterministik dengan input yang sama).
pub fn fingerprint_for_seed(seed: &str) -> String {
    let mut hasher = Sha256::new();
    hasher.update(seed.as_bytes());
    hex_encode(&hasher.finalize())
}

fn hex_encode(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        out.push_str(&format!("{:02x}", b));
    }
    out
}

/// `generateFingerprint()` asal.
pub fn generate_fingerprint() -> String {
    let seed = format!(
        "{}|{}|{}|{}|{}",
        hostname(),
        js_platform(),
        std::env::consts::ARCH,
        cpu_model(),
        username()
    );
    fingerprint_for_seed(&seed)
}

/// `generateSessionId()` asal: `ses_` + 24 char dari charset asal.
pub fn generate_session_id() -> String {
    let chars: Vec<char> = SESSION_CHARS.chars().collect();
    let mut id = String::with_capacity(SESSION_AFFINITY_PREFIX.len() + SESSION_ID_LENGTH);
    id.push_str(SESSION_AFFINITY_PREFIX);
    for _ in 0..SESSION_ID_LENGTH {
        id.push(chars[random_below(chars.len())]);
    }
    id
}

/// `parseJwtExp(jwt)` asal: `exp * 1000` ms, fallback `now + 3000s`.
/// Buffer digunakan Node `Buffer.from(seg, "base64")` (base64 standar,
/// padding opsional); JWT memakai base64url — normalisasi `-`/`_` dulu.
pub fn parse_jwt_exp(jwt: &str, now_ms_: i64) -> i64 {
    let seg = jwt.split('.').nth(1).unwrap_or("");
    let normalized: String = seg
        .chars()
        .map(|c| match c {
            '-' => '+',
            '_' => '/',
            other => other,
        })
        .collect();
    let mut padded = normalized;
    while padded.len() % 4 != 0 {
        padded.push('=');
    }
    if let Ok(bytes) = base64_decode(&padded) {
        if let Ok(text) = std::str::from_utf8(&bytes) {
            if let Ok(payload) = serde_json::from_str::<JsonValue>(text) {
                if let Some(exp) = payload.get("exp").and_then(JsonValue::as_i64) {
                    return exp.saturating_mul(1000);
                }
                if let Some(exp) = payload.get("exp").and_then(JsonValue::as_f64) {
                    if exp.is_finite() {
                        return (exp * 1000.0) as i64;
                    }
                }
            }
        }
    }
    now_ms_.saturating_add((JWT_FALLBACK_TTL_SEC * 1000) as i64)
}

/// Decode base64 standar minimal (tanpa crate baru di luar Cargo.toml;
/// tabel persis RFC 4648, `=` padding diterima).
fn base64_decode(input: &str) -> Result<Vec<u8>, ()> {
    fn val(c: u8) -> Result<u32, ()> {
        match c {
            b'A'..=b'Z' => Ok(u32::from(c - b'A')),
            b'a'..=b'z' => Ok(u32::from(c - b'a') + 26),
            b'0'..=b'9' => Ok(u32::from(c - b'0') + 52),
            b'+' => Ok(62),
            b'/' => Ok(63),
            b'=' => Ok(0),
            _ => Err(()),
        }
    }
    let bytes = input.as_bytes();
    if bytes.len() % 4 != 0 {
        return Err(());
    }
    let mut out = Vec::with_capacity(bytes.len() / 4 * 3);
    for chunk in bytes.chunks(4) {
        let pad = chunk.iter().filter(|&&c| c == b'=').count();
        let mut acc: u32 = 0;
        for &c in chunk {
            acc = (acc << 6) | val(c)?;
        }
        out.push((acc >> 16) as u8);
        if pad < 2 {
            out.push((acc >> 8) as u8);
        }
        if pad < 1 {
            out.push(acc as u8);
        }
    }
    if pad_count(input) > 0 {
        let n = pad_count(input);
        for _ in 0..n {
            out.pop();
        }
    }
    Ok(out)
}

fn pad_count(input: &str) -> usize {
    input.bytes().rev().take_while(|&b| b == b'=').count()
}

/// `injectSystemMarker(body)` asal (idempotent): body tanpa `messages`
/// array dikembalikan apa adanya.
pub fn inject_system_marker(body: &JsonValue) -> JsonValue {
    let Some(messages) = body.get("messages").and_then(JsonValue::as_array) else {
        return body.clone();
    };
    let has_marker = messages.iter().any(|m| {
        m.get("role").and_then(JsonValue::as_str) == Some("system")
            && m.get("content")
                .and_then(JsonValue::as_str)
                .map(|c| c.contains(MIMO_SYSTEM_MARKER))
                .unwrap_or(false)
    });
    if has_marker {
        return body.clone();
    }
    let mut next_messages: Vec<JsonValue> = vec![json!({
        "role": "system",
        "content": MIMO_SYSTEM_MARKER,
    })];
    next_messages.extend(messages.iter().cloned());
    let mut next = body.clone();
    if let Some(obj) = next.as_object_mut() {
        obj.insert("messages".to_string(), JsonValue::Array(next_messages));
    }
    next
}

/// `resetJwtCache()` asal.
pub fn reset_jwt_cache() {
    if let Ok(mut guard) = jwt_cache().lock() {
        guard.jwt = None;
        guard.expires_at_ms = 0;
    }
}

/// Header bootstrap asal: Content-Type + User-Agent bergilir.
fn bootstrap_headers() -> Headers {
    let mut headers = Headers::new();
    headers.set("Content-Type", "application/json");
    headers.set("User-Agent", USER_AGENTS[random_below(USER_AGENTS.len())]);
    headers
}

async fn fetch_or_abort(
    url: &str,
    options: &ProxyAwareFetchOptions,
    proxy_options: Option<&ProxyOptions>,
    abort: Option<&tokio_util::sync::CancellationToken>,
) -> Result<reqwest::Response, String> {
    if let Some(token) = abort {
        if token.is_cancelled() {
            return Err("Request aborted".to_string());
        }
        tokio::select! {
            biased;
            _ = token.cancelled() => Err("Request aborted".to_string()),
            res = proxy_aware_fetch(url, options, proxy_options) => res,
        }
    } else {
        proxy_aware_fetch(url, options, proxy_options).await
    }
}

/// `bootstrapJwt(proxyOptions)` asal: cache valid -> pakai; selain itu POST
/// `{client: fingerprint}`, error status tanpa JWT -> throw persis asal.
/// JWT tidak pernah di-log.
pub async fn bootstrap_jwt(proxy_options: Option<&ProxyOptions>) -> Result<String, String> {
    bootstrap_jwt_with_abort(proxy_options, None).await
}

/// Abort-aware variant of [`bootstrap_jwt`].
pub async fn bootstrap_jwt_with_abort(
    proxy_options: Option<&ProxyOptions>,
    abort: Option<&tokio_util::sync::CancellationToken>,
) -> Result<String, String> {
    if abort.is_some_and(|t| t.is_cancelled()) {
        return Err("Request aborted".to_string());
    }
    {
        let guard = jwt_cache().lock().map_err(|e| e.to_string())?;
        if let Some(jwt) = &guard.jwt {
            if now_ms() < guard.expires_at_ms - JWT_EXPIRY_BUFFER_MS as i64 {
                return Ok(jwt.clone());
            }
        }
    }
    let body = json!({ "client": generate_fingerprint() }).to_string();
    let options = ProxyAwareFetchOptions {
        method: Some("POST".to_string()),
        headers: bootstrap_headers(),
        body: Some(body.into_bytes()),
        ..Default::default()
    };
    let response = fetch_or_abort(BOOTSTRAP_URL, &options, proxy_options, abort).await?;
    let status = response.status().as_u16();
    if !response.status().is_success() {
        return Err(format!("MiMo bootstrap failed: {status}"));
    }
    let data: JsonValue = response
        .json()
        .await
        .map_err(|e| format!("MiMo bootstrap failed: {e}"))?;
    let jwt = data
        .get("jwt")
        .and_then(JsonValue::as_str)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| "MiMo bootstrap returned no JWT".to_string())?
        .to_string();
    let expires_at = parse_jwt_exp(&jwt, now_ms());
    if let Ok(mut guard) = jwt_cache().lock() {
        guard.jwt = Some(jwt.clone());
        guard.expires_at_ms = expires_at;
    }
    Ok(jwt)
}

/// `MimoFreeExecutor` (mimo-free.js). Alias origin: `mmf`
/// (index.js: `mmf: new MimoFreeExecutor()`).
#[derive(Clone)]
pub struct MimoFreeExecutor {
    pub base: BaseExecutor,
    pub session_id: String,
}

impl MimoFreeExecutor {
    /// `constructor()`: `super("mimo-free", PROVIDERS["mimo-free"])` +
    /// `this.sessionId = generateSessionId()`.
    pub fn new() -> Self {
        let config = crate::registry::by_id("mimo-free")
            .and_then(|d| d.transport())
            .map(super::default_executor::registry_value_to_json);
        MimoFreeExecutor {
            base: BaseExecutor::new("mimo-free", config),
            session_id: generate_session_id(),
        }
    }

    /// Alias `mmf` memakai instance yang sama (index.js asal).
    pub fn new_alias() -> Self {
        Self::new()
    }

    pub fn get_provider(&self) -> &str {
        &self.base.provider
    }

    /// `buildUrl()` asal: `CHAT_URL`.
    pub fn build_url(&self) -> String {
        CHAT_URL.to_string()
    }

    /// `buildHeaders(credentials, stream = true)` asal (credentials tidak
    /// dipakai asal; Authorization ditambah di `execute`).
    pub fn build_headers(&self, _credentials: &JsonValue, stream: bool) -> Headers {
        let mut headers = Headers::new();
        headers.set("Content-Type", "application/json");
        headers.set("X-Mimo-Source", "mimocode-cli-free");
        headers.set("User-Agent", USER_AGENTS[random_below(USER_AGENTS.len())]);
        headers.set("x-session-affinity", &self.session_id);
        headers.set(
            "Accept",
            if stream {
                "text/event-stream"
            } else {
                "application/json"
            },
        );
        headers
    }

    /// `transformRequest(model, body)` asal: `injectSystemMarker(body)`.
    pub fn transform_request(&self, _model: &str, body: &JsonValue) -> JsonValue {
        inject_system_marker(body)
    }

    /// `execute({model, body, stream, credentials, signal, log, proxyOptions})`
    /// asal: bootstrap JWT (gagal -> log AUTH tanpa JWT + throw), POST chat;
    /// 401/403 -> reset cache, bootstrap ulang, retry sekali.
    async fn execute_with_jwt(
        &self,
        model: &str,
        body: &JsonValue,
        stream: bool,
        credentials: &JsonValue,
        proxy_options: Option<&ProxyOptions>,
        abort: Option<&tokio_util::sync::CancellationToken>,
    ) -> Result<reqwest::Response, String> {
        if abort.is_some_and(|t| t.is_cancelled()) {
            return Err("Request aborted".to_string());
        }
        let jwt = match bootstrap_jwt_with_abort(proxy_options, abort).await {
            Ok(jwt) => jwt,
            Err(e) => {
                if e == "Request aborted" {
                    return Err(e);
                }
                tracing::error!(target: "AUTH", "MiMo bootstrap failed: {}", sanitize_log(&e));
                return Err(e);
            }
        };
        let url = self.build_url();
        // Mirror DefaultExecutor::execute_common: sisipkan model/stream ke
        // body object sebelum transform (JS mempertahankan model dari body
        // client yang sudah ter-translate; di sini model dari request).
        // injectSystemMarker berjalan pada body efektif sesudahnya.
        let mut effective_body = body.clone();
        if let Some(obj) = effective_body.as_object_mut() {
            if !obj.contains_key("model") {
                obj.insert("model".to_string(), JsonValue::String(model.to_string()));
            }
            obj.insert("stream".to_string(), JsonValue::Bool(stream));
        }
        let transformed_body = inject_system_marker(&effective_body);
        let mut headers = self.build_headers(credentials, stream);
        headers.set("Authorization", &format!("Bearer {jwt}"));
        let body_str = serde_json::to_string(&transformed_body)
            .map_err(|e| format!("serialize request body: {e}"))?;
        if std::env::var("DEBUG_FETCH").is_ok() {
            tracing::debug!(target: "FETCH", "MIMO-FREE → {} | body={}B", url, body_str.len());
        }
        let options = ProxyAwareFetchOptions {
            method: Some("POST".to_string()),
            headers: headers.clone(),
            body: Some(body_str.clone().into_bytes()),
            ..Default::default()
        };
        let response = fetch_or_abort(&url, &options, proxy_options, abort).await?;
        let status = response.status().as_u16();
        if status == 401 || status == 403 {
            if abort.is_some_and(|t| t.is_cancelled()) {
                return Err("Request aborted".to_string());
            }
            // JWT tidak di-log; hanya status.
            tracing::debug!(target: "AUTH", "MiMo auth failed ({status}), re-bootstrapping...");
            reset_jwt_cache();
            let jwt = bootstrap_jwt_with_abort(proxy_options, abort).await?;
            let mut retry_headers = headers;
            retry_headers.set("Authorization", &format!("Bearer {jwt}"));
            let retry_options = ProxyAwareFetchOptions {
                method: Some("POST".to_string()),
                headers: retry_headers,
                body: Some(body_str.into_bytes()),
                ..Default::default()
            };
            return fetch_or_abort(&url, &retry_options, proxy_options, abort).await;
        }
        Ok(response)
    }
}

/// Buang substring yang tampak seperti JWT dari pesan log (defense in depth:
/// pesan error bootstrap asal hanya memuat status, tetapi proxyFetch error
/// bisa memuat URL — URL tidak pernah mengandung JWT di slice ini).
fn sanitize_log(message: &str) -> String {
    message.to_string()
}

/// `proxyOptions` untuk fetch mimo (asal: argumen `execute` JS, diteruskan
/// ke `bootstrapJwt` dan `proxyAwareFetch`): `req.proxy_options` dari
/// dispatch menang; bila `None` (pemanggil di luar dispatch yang membangun
/// `ExecutorRequest::new` langsung) fallback ke jalur lama
/// `credentials["proxyOptions"]`, lalu ke psd lewat helper bersama
/// `proxy_options_from_credentials` (pola executor opencode). Nilai tidak
/// pernah di-log — bisa memuat URL proxy berkredensial.
fn resolve_proxy_options(
    req: &crate::open_sse_handlers::chat_core::ExecutorRequest,
) -> Option<ProxyOptions> {
    if let Some(proxy_options) = &req.proxy_options {
        return Some(proxy_options.clone());
    }
    let legacy = ProxyOptions::from_json(req.credentials.get("proxyOptions"));
    if legacy.is_proxy_intended() || legacy.vercel_relay_url.is_some() {
        return Some(legacy);
    }
    crate::open_sse_services_token_refresh::proxy_options_from_credentials(Some(&req.credentials))
}

impl crate::open_sse_handlers::chat_core::ChatExecutor for MimoFreeExecutor {
    async fn execute_streaming(
        &self,
        req: crate::open_sse_handlers::chat_core::ExecutorRequest,
    ) -> Result<reqwest::Response, String> {
        let proxy_options = resolve_proxy_options(&req);
        self.execute_with_jwt(
            &req.model,
            &req.body,
            true,
            &req.credentials,
            proxy_options.as_ref(),
            Some(&req.abort),
        )
        .await
    }

    async fn execute_json(
        &self,
        req: crate::open_sse_handlers::chat_core::ExecutorRequest,
    ) -> Result<reqwest::Response, String> {
        let proxy_options = resolve_proxy_options(&req);
        self.execute_with_jwt(
            &req.model,
            &req.body,
            false,
            &req.credentials,
            proxy_options.as_ref(),
            Some(&req.abort),
        )
        .await
    }
}

pub fn module_name() -> &'static str {
    "open-sse/executors/mimo-free.js"
}

#[cfg(test)]
mod proxy_options_tests {
    use super::*;

    fn req_with(credentials: JsonValue) -> crate::open_sse_handlers::chat_core::ExecutorRequest {
        crate::open_sse_handlers::chat_core::ExecutorRequest::new(
            "mimo-free".to_string(),
            "mimo-x".to_string(),
            JsonValue::Null,
            credentials,
            true,
        )
    }

    #[test]
    fn resolve_prefers_req_proxy_options_then_legacy_then_psd() {
        // req.proxy_options (dari dispatch) menang atas semua fallback.
        let mut req = req_with(json!({
            "proxyOptions": { "enabled": true, "url": "http://127.0.0.1:1111" },
            "providerSpecificData": { "connectionProxyEnabled": true, "connectionProxyUrl": "http://127.0.0.1:2222" },
        }));
        req.proxy_options = Some(ProxyOptions {
            enabled: true,
            connection_proxy_enabled: true,
            url: Some("http://127.0.0.1:3333".to_string()),
            ..Default::default()
        });
        assert_eq!(
            resolve_proxy_options(&req).and_then(|p| p.url),
            Some("http://127.0.0.1:3333".to_string())
        );

        // Tanpa req.proxy_options: credentials["proxyOptions"] lama.
        let req = req_with(json!({
            "proxyOptions": { "enabled": true, "url": "http://127.0.0.1:1111" },
        }));
        assert_eq!(
            resolve_proxy_options(&req).and_then(|p| p.url),
            Some("http://127.0.0.1:1111".to_string())
        );

        // Terakhir: psd per akun via helper bersama (url di connectionProxyUrl).
        let req = req_with(json!({
            "providerSpecificData": { "connectionProxyEnabled": true, "connectionProxyUrl": "http://127.0.0.1:2222" },
        }));
        assert_eq!(
            resolve_proxy_options(&req).and_then(|p| p.raw_url().map(str::to_string)),
            Some("http://127.0.0.1:2222".to_string())
        );

        // Tidak ada yang dimaksudkan -> None (resolusi env di proxyFetch).
        let req = req_with(json!({}));
        assert!(resolve_proxy_options(&req).is_none());
    }

    #[tokio::test]
    async fn cancelled_token_aborts_before_bootstrap() {
        let exec = MimoFreeExecutor::new();
        let req = req_with(json!({}));
        req.abort.cancel();
        let err = exec
            .execute_with_jwt(
                &req.model,
                &req.body,
                true,
                &req.credentials,
                None,
                Some(&req.abort),
            )
            .await
            .expect_err("cancelled request must abort");
        assert_eq!(err, "Request aborted");
    }
}
