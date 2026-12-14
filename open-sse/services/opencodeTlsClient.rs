//! Port dari 9router `open-sse/services/opencodeTlsClient.js` (150 baris).
//!
//! TLS-impersonating HTTP client for opencode.ai's free tier.
//!
//! The free gate keys on the TLS ClientHello, not on headers: a request that
//! passes from the OpenCode CLI is refused with 429 FreeUsageLimitError when the
//! same body/headers ride Node's OpenSSL fingerprint, and passes again once the
//! cipher list matches. Measured 2026-10-26 on one process, one egress IP, three
//! transports: node fetch/https/http2 all 429, Bun's BoringSSL fetch 200.
//! JA4's cipher hash identifies the list (Bun: 5b57614c22b0), so the match is on
//! the cipher-list hash and nothing else — reordering the same list still passes.
//!
//! ponytail: jalur TLS impersonation wreq-js TIDAK punya padanan Rust di
//! crate yang tersedia (reqwest/rustls tidak mengekspos cipher-list
//! ClientHello per-request). Permukaan ekspor asal dipertahankan, tetapi
//! setiap panggilan gagal eksplisit sebagai
//! [`OpencodeTlsUnavailableError`] dengan pesan actionable — bukan sukses
//! palsu dan bukan upstream 5xx retryable diam-diam. Executor opencode
//! mengandalkan error ini di titik panggilnya (lihat `super::opencode`).
//! Upgrade path: sambungkan crate TLS-impersonation Rust bila tersedia,
//! lalu ganti badan `opencode_tls_fetch` saja.

#![allow(dead_code)]

use std::fmt;

/// BoringSSL/Chrome-family cipher list the upstream accepts, in the order Bun
/// sends it. Only the list's hash is compared, so this must stay verbatim.
pub const OPENCODE_CIPHER_LIST: &str = "TLS_AES_128_GCM_SHA256:TLS_AES_256_GCM_SHA384:TLS_CHACHA20_POLY1305_SHA256:ECDHE-ECDSA-AES128-GCM-SHA256:ECDHE-RSA-AES128-GCM-SHA256:ECDHE-ECDSA-AES256-GCM-SHA384:ECDHE-RSA-AES256-GCM-SHA384:ECDHE-ECDSA-CHACHA20-POLY1305:ECDHE-RSA-CHACHA20-POLY1305:ECDHE-ECDSA-AES128-SHA:ECDHE-RSA-AES128-SHA:ECDHE-ECDSA-AES256-SHA:ECDHE-RSA-AES256-SHA:AES128-GCM-SHA256:AES256-GCM-SHA384:AES128-SHA:AES256-SHA";

pub const DEFAULT_TIMEOUT_MS: u64 = 120000;

/// `OpencodeTlsUnavailableError` (opencodeTlsClient.js asal).
#[derive(Debug, Clone)]
pub struct OpencodeTlsUnavailableError {
    pub message: String,
}

impl OpencodeTlsUnavailableError {
    pub fn new(message: impl Into<String>) -> Self {
        OpencodeTlsUnavailableError {
            message: message.into(),
        }
    }
}

impl fmt::Display for OpencodeTlsUnavailableError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.message)
    }
}

impl std::error::Error for OpencodeTlsUnavailableError {}

/// `normalizeProxyKey(proxyUrl)` — credentials tidak pernah muncul di
/// log/error; hanya `scheme://host:port` yang dipertahankan.
pub fn normalize_proxy_key(proxy_url: Option<&str>) -> String {
    let raw = proxy_url.map(str::trim).unwrap_or("");
    if raw.is_empty() {
        return String::new();
    }
    match parse_proxy_key(raw) {
        Some(key) => key,
        None => raw.to_string(), // unverifiable — treat the raw string as its own key
    }
}

fn parse_proxy_key(raw: &str) -> Option<String> {
    let (scheme, rest) = raw.split_once("://")?;
    let authority = rest.split(['/', '?', '#']).next().unwrap_or("");
    // Strip userinfo bila ada (`user:pass@host:port`).
    let host_port = match authority.rfind('@') {
        Some(idx) => &authority[idx + 1..],
        None => authority,
    };
    if host_port.is_empty() || scheme.is_empty() {
        return None;
    }
    Some(format!("{scheme}://{host_port}"))
}

/// Drop the cached session(s) so the next call builds a fresh one.
/// ponytail: tidak ada session Rust; no-op fail-closed yang jelas.
pub fn reset_opencode_tls_session() {}

/// Opsi `opencodeTlsFetch(url, init, { signal, timeoutMs, proxyUrl })` asal.
#[derive(Debug, Clone, Default)]
pub struct OpencodeTlsFetchOptions {
    pub method: Option<String>,
    pub headers: Option<serde_json::Value>,
    pub body: Option<String>,
    pub signal_aborted: bool,
    pub timeout_ms: Option<u64>,
    pub proxy_url: Option<String>,
}

/// Fetch through the impersonated-TLS session. Returns a native Response so
/// downstream `.body` / `.text()` / `.json()` consumers keep working unchanged.
///
/// Streaming is preserved: the response body is handed over as the live
/// ReadableStream, never buffered.
///
/// `proxyUrl` routes the whole connection (TCP + impersonated TLS) through the
/// selected proxy. wreq-js owns the transport, so no undici dispatcher is
/// involved. Omit it for the direct path.
///
/// ponytail (koordinator): implementasi fail-closed — TLS impersonation
/// wreq-js tidak punya padanan Rust, jadi fungsi ini selalu mengembalikan
/// [`OpencodeTlsUnavailableError`] actionable. Executor opencode harus
/// mengandalkan error ini secara eksplisit di titik panggil, bukan
/// menganggap sukses.
pub async fn opencode_tls_fetch(
    _url: &str,
    _init: OpencodeTlsFetchOptions,
) -> Result<reqwest::Response, OpencodeTlsUnavailableError> {
    Err(OpencodeTlsUnavailableError::new(
        "wreq-js unavailable (no Rust TLS-impersonation equivalent in this build) — \
         install/connect a TLS-impersonation transport to reach the OpenCode free tier; \
         the request was NOT sent over the native fetch path",
    ))
}

/// `__test__` asal: cipher list + normalizeProxyKey.
pub struct TestExports;

impl TestExports {
    pub const OPENCODE_CIPHER_LIST: &'static str = OPENCODE_CIPHER_LIST;
}

pub fn module_name() -> &'static str {
    "open-sse/services/opencodeTlsClient.js"
}
