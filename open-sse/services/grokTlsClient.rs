//! Port dari 9router `open-sse/services/grokTlsClient.js` (89 baris).
//!
//! Grok duduk di belakang Cloudflare Enterprise yang menolak TLS
//! fingerprint native Node walau cookie `sso`+`sso-rw`+`cf_clearance`
//! valid; wreq-js mengirim handshake Chrome-like (profil `chrome_146`).
//! `GROK_TLS_USER_AGENT` harus cocok dengan browser yang menerbitkan
//! `cf_clearance` — pemanggil mengirimnya bersama header Cookie
//! hasil paste pengguna.
//!
//! ponytail (fail-closed, inti slice ini): wreq-js TLS impersonation TIDAK
//! punya padanan Rust di dependency repo ini (reqwest rustls, tanpa
//! fingerprint customization; menambah crate impersonation dilarang spec).
//! [`grok_tls_fetch`] karena itu SELALU mengembalikan
//! [`GrokTlsUnavailableError`] dengan pesan yang sama bentuknya dengan
//! cabang "wreq-js tidak terpasang" di asal (`wreq-js unavailable (...) —
//! install the optional wreq-js dependency to use Grok Web`) — tidak
//! pernah sukses palsu dan tidak pernah fetch biasa reqwest yang diam-diam
//! mengganti fingerprint. Executor memakai error ini persis seperti asal
//! memakai `GrokTlsUnavailableError` (503 `TLS_CLIENT_UNAVAILABLE`).
//! Upgrade path: bila kelak ada client TLS-impersonation Rust yang
//! disetujui, implementasikan [`grok_tls_fetch`] di balik error yang sama
//! dan pertahankan permukaan ekspor file ini.
//!
//! Mapping nama: `GROK_TLS_USER_AGENT`, `GrokTlsUnavailableError`,
//! `isCloudflareChallenge -> is_cloudflare_challenge`,
//! `grokTlsFetch -> grok_tls_fetch`.
//!
//! Keamanan: pesan error tidak pernah memuat URL/header/cookie pemanggil.

#![allow(dead_code)]

use std::fmt;

use super::base::Headers;

/// `GROK_TLS_BROWSER` / `GROK_TLS_OS` asal — profil wreq-js yang tidak
/// tersedia di Rust (lihat catatan ponytail di header modul).
pub const GROK_TLS_BROWSER: &str = "chrome_146";
pub const GROK_TLS_OS: &str = "macos";

/// `GROK_TLS_USER_AGENT` asal. Harus cocok dengan UA browser yang
/// menerbitkan `cf_clearance`.
pub const GROK_TLS_USER_AGENT: &str =
    "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/155.0.0.0 Safari/537.36";

/// `class GrokTlsUnavailableError extends Error` asal: `name` persis
/// `"GrokTlsUnavailableError"`, pesan untuk pemanggil 503.
#[derive(Debug, Clone, PartialEq)]
pub struct GrokTlsUnavailableError(pub String);

impl GrokTlsUnavailableError {
    /// Pesan fail-closed slice ini, bentuk persis cabang asal saat
    /// `loadRuntimeDep("wreq-js")` gagal: `wreq-js unavailable (<reason>) —
    /// install the optional wreq-js dependency to use Grok Web`.
    pub const UNAVAILABLE_MESSAGE: &'static str = "wreq-js unavailable (no Rust TLS-impersonation client in this build) — install the optional wreq-js dependency to use Grok Web";
}

impl fmt::Display for GrokTlsUnavailableError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.0)
    }
}

impl std::error::Error for GrokTlsUnavailableError {}

/// `isCloudflareChallenge(text)` asal: string dan regex
/// `/just a moment|attention required|cf-mitigated/i`. Input non-string di
/// JS mengembalikan false; di Rust pemanggil selalu mengirim string
/// (body tercopy sebagai teks lossy).
pub fn is_cloudflare_challenge(text: &str) -> bool {
    let lower = text.to_ascii_lowercase();
    lower.contains("just a moment")
        || lower.contains("attention required")
        || lower.contains("cf-mitigated")
}

/// Opsi `grokTlsFetch(url, {...})` asal: `{ method, headers, body,
/// timeoutMs, signal }`. `signal` tidak dibawa (konvensi port:
/// pemanggil membatalkan lewat futurenya sendiri).
#[derive(Debug, Clone)]
pub struct GrokTlsFetchOptions {
    pub method: String,
    pub headers: Headers,
    pub body: Option<Vec<u8>>,
    pub timeout_ms: u64,
}

impl Default for GrokTlsFetchOptions {
    fn default() -> Self {
        GrokTlsFetchOptions {
            method: "GET".to_string(),
            headers: Headers::new(),
            body: None,
            timeout_ms: 120_000,
        }
    }
}

impl GrokTlsFetchOptions {
    pub fn get() -> Self {
        Self::default()
    }
    pub fn post(headers: Headers, body: impl Into<Vec<u8>>) -> Self {
        GrokTlsFetchOptions {
            method: "POST".to_string(),
            headers,
            body: Some(body.into()),
            timeout_ms: 120_000,
        }
    }
    pub fn with_method(mut self, method: &str) -> Self {
        self.method = method.to_string();
        self
    }
    pub fn with_timeout_ms(mut self, timeout_ms: u64) -> Self {
        self.timeout_ms = timeout_ms;
        self
    }
}

/// `grokTlsFetch(url, options)` asal.
///
/// ponytail (fail-closed): tanpa wreq-js di Rust, fungsi ini TIDAK
/// melakukan fetch apa pun — ia langsung menolak dengan
/// [`GrokTlsUnavailableError`] (pesan persis cabang asal). Jangan ubah
/// menjadi fetch reqwest biasa: itu mengganti fingerprint secara diam-diam
/// dan melanggar kontrak anti-bot Grok. Parameter tetap diterima (dan
/// sengaja tidak dipakai) agar signature permukaan ekspor sama dengan asal
/// dan titik upgrade hanya terpusat di sini.
pub async fn grok_tls_fetch(
    _url: &str,
    _options: GrokTlsFetchOptions,
) -> Result<reqwest::Response, GrokTlsUnavailableError> {
    Err(GrokTlsUnavailableError(
        GrokTlsUnavailableError::UNAVAILABLE_MESSAGE.to_string(),
    ))
}

pub fn module_name() -> &'static str {
    "open-sse/services/grokTlsClient.js"
}
