//! Port dari 9router `open-sse/services/grokTlsClient.js` (89 baris).
//!
//! Grok duduk di belakang Cloudflare Enterprise yang menolak TLS
//! fingerprint native Node walau cookie `sso`+`sso-rw`+`cf_clearance`
//! valid; wreq-js mengirim handshake Chrome-like (profil `chrome_146`).
//! `GROK_TLS_USER_AGENT` harus cocok dengan browser yang menerbitkan
//! `cf_clearance` — pemanggil mengirimnya bersama header Cookie
//! hasil paste pengguna.
//!
//! Transport: `wreq` (Rust port of wreq-js) dengan pola yang sama seperti
//! `opencodeTlsClient.rs` — session di-cache per normalized proxy key
//! (maks 8, evict oldest lewat drop `wreq::Client`); proxy kosong memakai
//! `.no_proxy()` eksplisit, proxy terisi dipin saat pembuatan
//! (`Proxy::all`) dan kegagalannya error strict tanpa fallback direct.
//! Semua error melewati `without_uri()` lalu `sanitize`; header
//! `x-9r-proxy-via` hanya memuat normalized key (fallback
//! `"wreq-js-proxy"` bila kosong). Body dikonversi streaming ke
//! `reqwest::Response` (`wreq::Response::bytes_stream` ->
//! `reqwest::Body::wrap_stream`, bangun `http::Response` dari
//! status/headers) persis `opencode_tls_fetch` — asal me-buffer
//! `arrayBuffer()`, byte downstream (`.text()`/`.bytes()`) identik.
//!
//! Timeout divergence: upstream meneruskan `timeoutMs` sebagai total
//! timeout ke wreq-js; Rust memakai `read_timeout` (idle) sebesar nilai
//! yang sama agar stream sehat >120s tidak terpotong; fase connect
//! dibatasi default wreq. `timeoutMs == 0` diperlakukan default 120s.
//!
//! Gaps vs wreq-js:
//! - Profil `chrome_146`/`macos` (`GROK_TLS_BROWSER`/`GROK_TLS_OS`)
//!   tidak punya padanan di wreq core 0.16 (profil browser ada di crate
//!   `wreq-util` yang bukan dependency repo ini): TLS options yang
//!   eksplisit hanya ALPN `[HTTP2, HTTP1]`, cipher/curve/sigalgs memakai
//!   default BoringSSL — JA3/JA4 byte-exact `chrome_146` TIDAK diklaim.
//!   Upgrade path: bila `wreq-util` disetujui koordinator, pakai
//!   `Profiles::Chrome146` lewat `ClientBuilder::emulation` di
//!   `build_session`. Konstanta browser/os dipertahankan untuk paritas.
//! - Evict/reset menutup pool hanya lewat drop `wreq::Client` (tidak ada
//!   `close()` di wreq); koneksi idle yang masih terpinjam dibiarkan
//!   selesai oleh runtime wreq (sama seperti opencode).
//! - Redirect mengikuti default wreq (follow maks 10), sama seperti
//!   `redirect: "follow"` asal.
//!
//! Mapping nama: `GROK_TLS_BROWSER` / `GROK_TLS_OS` /
//! `GROK_TLS_USER_AGENT`, `GrokTlsUnavailableError`,
//! `isCloudflareChallenge -> is_cloudflare_challenge`,
//! `grokTlsFetch -> grok_tls_fetch`.
//!
//! Keamanan: pesan error tidak pernah memuat URL/header/cookie pemanggil
//! maupun kredensial proxy; kredensial hanya hidup di dalam session
//! wreq yang dibangun dari proxy URL pemanggil.

#![allow(dead_code)]

use std::fmt;
use std::sync::{Mutex, OnceLock};
use std::time::Duration;

use futures_util::StreamExt;

use super::base::Headers;

/// Profil wreq-js asal (`browser: "chrome_146"`). Lihat gap di header
/// modul: profil ini tidak tersedia di wreq core 0.16.
pub const GROK_TLS_BROWSER: &str = "chrome_146";
pub const GROK_TLS_OS: &str = "macos";

/// `GROK_TLS_USER_AGENT` asal. Harus cocok dengan UA browser yang
/// menerbitkan `cf_clearance`.
pub const GROK_TLS_USER_AGENT: &str =
    "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/155.0.0.0 Safari/537.36";

/// `class GrokTlsUnavailableError extends Error` asal: `name` persis
/// `"GrokTlsUnavailableError"`, pesan untuk pemanggil 503. Tipe ini
/// tetap dipakai untuk semua kegagalan transport di port Rust
/// (pemanggil membedakan via tipe yang sama persis seperti asal
/// membedakan `instanceof GrokTlsUnavailableError`).
#[derive(Debug, Clone, PartialEq)]
pub struct GrokTlsUnavailableError(pub String);

impl GrokTlsUnavailableError {
    /// Pesan cabang asal saat `loadRuntimeDep("wreq-js")` gagal.
    /// Dipertahankan untuk paritas permukaan ekspor; jalur wreq nyata
    /// tidak lagi memakainya (kegagalan kini membawa detail tersanitasi).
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

/// `normalizeProxyKey(proxyUrl)` — kredensial tidak pernah muncul di
/// log/error; hanya `scheme://host:port` yang dipertahankan. Parse gagal →
/// sentinel `"proxy"` (paritas `opencodeTlsClient`/`claudeTlsClient`),
/// tidak pernah string mentah yang bisa memuat kredensial.
pub fn normalize_proxy_key(proxy_url: Option<&str>) -> String {
    let raw = proxy_url.map(str::trim).unwrap_or("");
    if raw.is_empty() {
        return String::new();
    }
    match parse_proxy_key(raw) {
        Some(key) => key,
        None => "proxy".to_string(),
    }
}

fn parse_proxy_key(raw: &str) -> Option<String> {
    let (scheme, rest) = raw.split_once("://")?;
    let authority = rest.split(['/', '?', '#']).next().unwrap_or("");
    let host_port = match authority.rfind('@') {
        Some(idx) => &authority[idx + 1..],
        None => authority,
    };
    if host_port.is_empty() || scheme.is_empty() {
        return None;
    }
    Some(format!("{scheme}://{host_port}"))
}

// ponytail: sanitizer diduplikasi dari pola `opencodeTlsClient::sanitize`
// (modul itu terdeklarasi lokal di executor opencode dan tidak boleh
// diedit/diimpor silang dari sini). Upgrade path: hoist helper ini +
// versi opencode/claude ke satu modul util bersama.
fn percent_decode(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out: Vec<u8> = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%'
            && i + 2 < bytes.len()
            && (bytes[i + 1] as char).is_ascii_hexdigit()
            && (bytes[i + 2] as char).is_ascii_hexdigit()
        {
            let hex = std::str::from_utf8(&bytes[i + 1..i + 3]).unwrap_or("");
            if let Ok(byte) = u8::from_str_radix(hex, 16) {
                out.push(byte);
                i += 3;
                continue;
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn percent_encode(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for &byte in input.as_bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'.' | b'_' | b'~') {
            out.push(byte as char);
        } else {
            out.push_str(&format!("%{byte:02X}"));
        }
    }
    out
}

fn base64_encode(input: &str) -> String {
    use base64::{engine::general_purpose::STANDARD, Engine as _};
    STANDARD.encode(input.as_bytes())
}

fn base64url_encode(input: &str) -> String {
    use base64::{engine::general_purpose::URL_SAFE, Engine as _};
    URL_SAFE.encode(input.as_bytes())
}

/// Representasi proxy yang aman untuk error text: kredensial (raw URL
/// maupun userinfo, password mentah/encoded/decoded/base64) ditukar
/// dengan normalized key / `***` — pola
/// `opencodeTlsClient::sanitize`, diduplikasi per ponytail di atas.
fn sanitize(text: &str, proxy_url: &str) -> String {
    let mut out = text.to_string();
    let raw = proxy_url.trim();
    if raw.is_empty() {
        return out;
    }
    let key = normalize_proxy_key(Some(raw));
    if key != raw && !key.is_empty() {
        out = out.replace(raw, &key);
    }
    let authority = raw
        .split_once("://")
        .map(|(_, rest)| rest)
        .unwrap_or(raw)
        .split(['/', '?', '#'])
        .next()
        .unwrap_or("");
    let mut userinfo: Option<&str> = None;
    if let Some(idx) = authority.rfind('@') {
        let ui = &authority[..idx];
        if !ui.is_empty() {
            userinfo = Some(ui);
            out = out.replace(ui, "***");
        }
    }
    if let Some(ui) = userinfo {
        if let Some((_user, password_raw)) = ui.split_once(':') {
            let password_decoded = percent_decode(password_raw);
            let decoded_userinfo = match ui.split_once(':') {
                Some((user, _)) if !password_decoded.is_empty() => {
                    format!("{user}:{password_decoded}")
                }
                _ => ui.to_string(),
            };
            let mut variants: Vec<String> = vec![
                password_raw.to_string(),
                password_decoded.clone(),
                percent_encode(&password_decoded),
                percent_encode(&percent_encode(&password_decoded)),
                base64_encode(ui),
                base64_encode(&decoded_userinfo),
                base64_encode(password_raw),
                base64_encode(&password_decoded),
                base64url_encode(ui),
                base64url_encode(&decoded_userinfo),
                base64url_encode(password_raw),
                base64url_encode(&password_decoded),
            ];
            variants.sort_by(|a, b| b.len().cmp(&a.len()));
            variants.dedup();
            for variant in variants {
                if variant.chars().count() >= 2 {
                    out = out.replace(&variant, "***");
                }
            }
        }
    }
    out
}

const SESSIONS_MAX: usize = 8;

static SESSIONS: OnceLock<Mutex<Vec<(String, wreq::Client)>>> = OnceLock::new();

fn sessions() -> &'static Mutex<Vec<(String, wreq::Client)>> {
    SESSIONS.get_or_init(|| Mutex::new(Vec::new()))
}

/// Bangun session wreq untuk satu proxy. TLS options eksplisit hanya
/// ALPN Chrome-like `[HTTP2, HTTP1]` (default wreq); cipher/curve/
/// sigalgs mengikuti default BoringSSL — lihat gap `chrome_146` di
/// header modul. Proxy kosong = `.no_proxy()` eksplisit; proxy terisi
/// `Proxy::all` dan kegagalannya error strict tanpa fallback direct.
fn build_session(proxy_url: &str) -> Result<wreq::Client, GrokTlsUnavailableError> {
    let trimmed = proxy_url.trim();
    let tls_options = wreq::tls::TlsOptions::builder()
        .alpn_protocols([
            wreq::tls::AlpnProtocol::HTTP2,
            wreq::tls::AlpnProtocol::HTTP1,
        ])
        .build();
    let mut builder = wreq::Client::builder().tls_options(tls_options);
    if trimmed.is_empty() {
        builder = builder.no_proxy();
    } else {
        let proxy = wreq::Proxy::all(trimmed).map_err(|e| {
            GrokTlsUnavailableError(format!(
                "wreq proxy unavailable ({}): invalid proxy configuration — the request was NOT sent and did NOT fall back to direct",
                sanitize(&format!("{e}"), trimmed)
            ))
        })?;
        builder = builder.proxy(proxy);
    }
    builder.build().map_err(|e| {
        GrokTlsUnavailableError(format!(
            "wreq session unavailable ({}) — TLS impersonation transport failed to initialize; the request was NOT sent",
            sanitize(&format!("{e}"), trimmed)
        ))
    })
}

/// Session untuk proxy key ini: cache FIFO maks [`SESSIONS_MAX`], evict
/// oldest lewat drop (wreq tidak punya `close()`). Kunci membuang
/// kredensial, jadi session pertama untuk host:port yang sama menang
/// (quirk asal `opencodeTlsClient`).
fn load_session(proxy_url: &str) -> Result<wreq::Client, GrokTlsUnavailableError> {
    let trimmed = proxy_url.trim();
    let key = normalize_proxy_key(Some(trimmed));
    {
        let guard = sessions().lock().unwrap_or_else(|e| e.into_inner());
        if let Some((_, client)) = guard.iter().find(|(k, _)| *k == key) {
            return Ok(client.clone());
        }
    }
    let client = build_session(trimmed)?;
    let mut guard = sessions().lock().unwrap_or_else(|e| e.into_inner());
    if let Some((_, existing)) = guard.iter().find(|(k, _)| *k == key) {
        return Ok(existing.clone());
    }
    if guard.len() >= SESSIONS_MAX {
        guard.remove(0); // drop menutup pool session terlama
    }
    guard.push((key, client.clone()));
    Ok(client)
}

/// Drop the cached session(s) so the next call builds a fresh one.
pub fn reset_grok_tls_session() {
    sessions()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .clear();
}

/// Opsi `grokTlsFetch(url, {...})` asal: `{ method, headers, body,
/// timeoutMs, signal }`. `signal` tidak dibawa (konvensi port:
/// pemanggil membatalkan lewat futurenya sendiri). `proxy_url` adalah
/// tambahan port (asal selalu direct): `None`/kosong = direct
/// eksplisit, terisi = seluruh koneksi lewat proxy tersebut.
#[derive(Debug, Clone)]
pub struct GrokTlsFetchOptions {
    pub method: String,
    pub headers: Headers,
    pub body: Option<Vec<u8>>,
    pub timeout_ms: u64,
    pub proxy_url: Option<String>,
}

impl Default for GrokTlsFetchOptions {
    fn default() -> Self {
        GrokTlsFetchOptions {
            method: "GET".to_string(),
            headers: Headers::new(),
            body: None,
            timeout_ms: 120_000,
            proxy_url: None,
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
            proxy_url: None,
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
    pub fn with_proxy_url(mut self, proxy_url: impl Into<String>) -> Self {
        self.proxy_url = Some(proxy_url.into());
        self
    }
}

/// `grokTlsFetch(url, options)` asal. Fetch nyata lewat session wreq
/// (cache per proxy); error transport/build/proxy menjadi
/// [`GrokTlsUnavailableError`] tersanitasi (tanpa URI, tanpa kredensial
/// proxy, tanpa header/cookie pemanggil). Signature dipertahankan
/// persis agar pemanggil executor tidak berubah.
pub async fn grok_tls_fetch(
    url: &str,
    options: GrokTlsFetchOptions,
) -> Result<reqwest::Response, GrokTlsUnavailableError> {
    let proxy_trimmed = options
        .proxy_url
        .as_deref()
        .map(str::trim)
        .unwrap_or("")
        .to_string();
    let session = load_session(&proxy_trimmed)?;

    let method_raw = options.method.clone();
    let upper = method_raw.trim().to_uppercase();
    let method: wreq::Method = upper.parse().map_err(|e| {
        GrokTlsUnavailableError(sanitize(
            &format!("invalid method {method_raw:?}: {e}"),
            &proxy_trimmed,
        ))
    })?;

    let mut headers = wreq::header::HeaderMap::new();
    let mut skipped_headers: usize = 0;
    for (k, v) in &options.headers.0 {
        if let (Ok(name), Ok(val)) = (
            wreq::header::HeaderName::from_bytes(k.as_bytes()),
            wreq::header::HeaderValue::from_str(v),
        ) {
            headers.append(name, val);
        } else {
            skipped_headers += 1;
        }
    }
    if skipped_headers > 0 {
        tracing::debug!("skipped {skipped_headers} invalid header entries");
    }

    // Read (idle) timeout, bukan total: divergensi terdokumentasi di
    // header modul (pola opencodeTlsClient).
    let timeout_ms = if options.timeout_ms == 0 {
        120_000
    } else {
        options.timeout_ms
    };
    let mut builder = session
        .request(method, url)
        .headers(headers)
        .read_timeout(Duration::from_millis(timeout_ms));
    if let Some(body) = &options.body {
        builder = builder.body(body.clone());
    }
    let wreq_resp = builder.send().await.map_err(|e| {
        GrokTlsUnavailableError(sanitize(
            &format!("{}", e.without_uri()),
            &proxy_trimmed,
        ))
    })?;

    let status = wreq_resp.status();
    let mut resp_headers = wreq_resp.headers().clone();
    if !proxy_trimmed.is_empty() {
        let key = normalize_proxy_key(Some(&proxy_trimmed));
        let via = if key.is_empty() { "wreq-js-proxy" } else { key.as_str() };
        if let Ok(v) = wreq::header::HeaderValue::from_str(via) {
            resp_headers.insert("x-9r-proxy-via", v);
        }
    }
    let proxy_for_stream = proxy_trimmed.clone();
    let stream = wreq_resp.bytes_stream().map(move |item| {
        item.map_err(|e| {
            std::io::Error::new(
                std::io::ErrorKind::InvalidData,
                sanitize(
                    &format!("{}", e.without_uri()),
                    &proxy_for_stream,
                ),
            )
        })
    });
    let body = reqwest::Body::wrap_stream(stream);
    let mut http_resp = http::Response::new(body);
    *http_resp.status_mut() = status;
    *http_resp.headers_mut() = resp_headers;
    Ok(reqwest::Response::from(http_resp))
}

pub fn module_name() -> &'static str {
    "open-sse/services/grokTlsClient.js"
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalize_proxy_key_strips_credentials() {
        assert_eq!(
            normalize_proxy_key(Some("http://user:pass@127.0.0.1:7890")),
            "http://127.0.0.1:7890"
        );
        assert!(!normalize_proxy_key(Some("http://user:pass@127.0.0.1:7890")).contains("pass"));
        assert_eq!(normalize_proxy_key(None), "");
        assert_eq!(normalize_proxy_key(Some("  ")), "");
        assert_eq!(normalize_proxy_key(Some("http://user:pass@")), "proxy");
    }

    #[test]
    fn sanitize_covers_encoded_forms() {
        let proxy = "http://user:p%40ss@127.0.0.1:7890";
        let b64_decoded = base64_encode("user:p@ss");
        let b64_raw = base64_encode("user:p%40ss");
        let text = format!(
            "err {proxy} user:p%40ss p@ss p%40ss {b64_decoded} {b64_raw}"
        );
        let out = sanitize(&text, proxy);
        assert!(!out.contains("p@ss"), "{out}");
        assert!(!out.contains("p%40ss"), "{out}");
        assert!(!out.contains(&b64_decoded), "{out}");
        assert!(!out.contains(&b64_raw), "{out}");
        assert!(!out.contains("user:p"), "{out}");
    }

    #[tokio::test]
    async fn fetch_unreachable_loopback_errors_without_uri() {
        let err = grok_tls_fetch("http://127.0.0.1:1/", GrokTlsFetchOptions::get())
            .await
            .unwrap_err();
        assert!(
            !err.0.contains("http://127.0.0.1:1/"),
            "message must not carry the request URI: {}",
            err.0
        );
    }
}
