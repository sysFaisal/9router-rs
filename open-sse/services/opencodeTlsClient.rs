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
//! Transport: `wreq` (Rust port of wreq-js) with emulation limited to
//! `{ tlsOptions: { cipherList: OPENCODE_CIPHER_LIST } }` — persis asal, tanpa
//! profil emulasi UA/HTTP2 tambahan. Session di-cache per proxy key
//! ([`normalize_proxy_key`], maks 8, evict oldest); proxy dipin di session saat
//! pembuatan. Gaps vs wreq-js:
//! - Evict/reset menutup pool hanya lewat drop `wreq::Client` (tidak ada
//!   `close()` di wreq); koneksi idle yang masih terpinjam dibiarkan selesai
//!   oleh runtime wreq.
//! - Redirect mengikuti default wreq (`Policy::follow`, maks 10), sama seperti
//!   `redirect: "follow"` asal.
//! - Timeout divergence: upstream passes `timeoutMs` to wreq-js; Rust uses a
//!   read (idle) timeout so healthy >120s streams are not cut; the connect
//!   phase is bounded by the caller (base connect timeout).
//! - `signal_aborted` is preserved for API parity but the live executor path
//!   always passes false (no cancellation token plumbed in the port; the
//!   request is not cancellable mid-flight).

#![allow(dead_code)]

use std::borrow::Cow;
use std::fmt;
use std::sync::{Mutex, OnceLock};
use std::time::Duration;

use futures_util::StreamExt;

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
/// log/error; hanya `scheme://host:port` yang dipertahankan. Parse gagal →
/// sentinel `"proxy"` (parity with `claudeTlsClient::proxy_key`), never the
/// raw string, which may carry credentials.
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

/// Minimal `%XX` hex decode; invalid sequences are left as-is.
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

/// Percent-encode every byte outside `[A-Za-z0-9-._~]` as `%XX` (uppercase).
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

/// Representasi proxy yang aman untuk error text: kredensial (raw URL maupun
/// userinfo-nya) ditukar dengan [`normalize_proxy_key`]-nya.
pub(crate) fn sanitize(text: &str, proxy_url: Option<&str>) -> String {
    let mut out = text.to_string();
    let Some(raw) = proxy_url.map(str::trim).filter(|s| !s.is_empty()) else {
        return out;
    };
    let key = normalize_proxy_key(Some(raw));
    if key != raw && !key.is_empty() {
        out = out.replace(raw, &key);
    }
    // Userinfo bisa muncul tanpa scheme (atau terpisah dari raw utuh di pesan
    // error upstream) — tukar bentuk mentahnya apa pun bentuknya.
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
    // Harden: the password can surface alone, percent-encoded/decoded, or
    // inside a base64 blob (e.g. an Authorization header echoed in an error).
    // Split userinfo at the first ':'; do NOT replace the bare username —
    // too broad, it would mangle unrelated text. Variants shorter than 2
    // chars are skipped to avoid mangling text.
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

fn build_session(proxy_url: &str) -> Result<wreq::Client, OpencodeTlsUnavailableError> {
    let trimmed = proxy_url.trim();
    let tls_options = wreq::tls::TlsOptions::builder()
        .cipher_list(Cow::Borrowed(OPENCODE_CIPHER_LIST))
        .preserve_tls13_cipher_list(Some(true))
        .build();
    let mut builder = wreq::Client::builder().tls_options(tls_options);
    if trimmed.is_empty() {
        // Kosong eksplisit = direct; resolusi proxy sudah dilakukan pemanggil,
        // jadi jangan warisi system proxy dari env.
        builder = builder.no_proxy();
    } else {
        let proxy = wreq::Proxy::all(trimmed).map_err(|e| {
            OpencodeTlsUnavailableError::new(format!(
                "wreq session unavailable ({}) — TLS impersonation transport failed to initialize; the request was NOT sent",
                sanitize(&format!("{e}"), Some(trimmed))
            ))
        })?;
        builder = builder.proxy(proxy);
    }
    builder.build().map_err(|e| {
        OpencodeTlsUnavailableError::new(format!(
            "wreq session unavailable ({}) — TLS impersonation transport failed to initialize; the request was NOT sent",
            sanitize(&format!("{e}"), Some(trimmed))
        ))
    })
}

/// Session untuk proxy key ini (asal `loadSession`): cache FIFO maks
/// [`SESSIONS_MAX`], evict oldest lewat drop (wreq tidak punya `close()` —
/// drop `Client` menutup pool-nya). Kunci membuang kredensial (quirk asal),
/// jadi session pertama untuk host:port yang sama menang.
fn load_session(proxy_url: &str) -> Result<wreq::Client, OpencodeTlsUnavailableError> {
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
pub fn reset_opencode_tls_session() {
    // Drop semua Client = pool ditutup wreq (tidak ada close() eksplisit).
    sessions()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .clear();
}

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
/// stream (`wreq::Response::bytes_stream` -> `reqwest::Body::wrap_stream`),
/// never buffered.
///
/// `proxyUrl` routes the whole connection (TCP + impersonated TLS) through the
/// selected proxy. wreq owns the transport, so no undici dispatcher is
/// involved. Omit it for the direct path.
pub async fn opencode_tls_fetch(
    url: &str,
    init: OpencodeTlsFetchOptions,
) -> Result<reqwest::Response, OpencodeTlsUnavailableError> {
    let proxy_trimmed = init
        .proxy_url
        .as_deref()
        .map(str::trim)
        .unwrap_or("")
        .to_string();
    let session = load_session(&proxy_trimmed)?;
    if init.signal_aborted {
        return Err(OpencodeTlsUnavailableError::new("The operation was aborted."));
    }
    let method_raw = init.method.as_deref().unwrap_or("GET");
    let method: wreq::Method = method_raw
        .trim()
        .to_uppercase()
        .parse()
        .map_err(|e| {
            OpencodeTlsUnavailableError::new(sanitize(
                &format!("invalid method {method_raw:?}: {e}"),
                Some(&proxy_trimmed),
            ))
        })?;

    let mut headers = wreq::header::HeaderMap::new();
    let mut skipped_headers: usize = 0;
    if let Some(serde_json::Value::Object(obj)) = &init.headers {
        for (k, v) in obj {
            let Some(s) = v.as_str() else {
                skipped_headers += 1;
                continue;
            };
            if let (Ok(name), Ok(val)) = (
                wreq::header::HeaderName::from_bytes(k.as_bytes()),
                wreq::header::HeaderValue::from_str(s),
            ) {
                headers.append(name, val);
            } else {
                skipped_headers += 1;
            }
        }
    }
    if skipped_headers > 0 {
        tracing::debug!("skipped {skipped_headers} invalid header entries");
    }

    let timeout_ms = init.timeout_ms.unwrap_or(DEFAULT_TIMEOUT_MS);
    let mut builder = session
        .request(method, url)
        .headers(headers)
        .read_timeout(Duration::from_millis(timeout_ms));
    if let Some(body) = &init.body {
        builder = builder.body(body.clone());
    }
    let wreq_resp = builder.send().await.map_err(|e| {
        OpencodeTlsUnavailableError::new(sanitize(
            &format!("{}", e.without_uri()),
            Some(&proxy_trimmed),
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
                    Some(&proxy_for_stream),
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

/// `__test__` asal: cipher list + normalizeProxyKey.
pub struct TestExports;

impl TestExports {
    pub const OPENCODE_CIPHER_LIST: &'static str = OPENCODE_CIPHER_LIST;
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
    }

    #[test]
    fn sanitize_covers_encoded_forms() {
        assert_eq!(normalize_proxy_key(Some("http://user:pass@")), "proxy");
        let proxy = "http://user:p%40ss@127.0.0.1:7890";
        let b64_decoded = base64_encode("user:p@ss");
        let b64_raw = base64_encode("user:p%40ss");
        let text = format!(
            "err {proxy} user:p%40ss p@ss p%40ss {b64_decoded} {b64_raw}"
        );
        let out = sanitize(&text, Some(proxy));
        assert!(!out.contains("p@ss"), "{out}");
        assert!(!out.contains("p%40ss"), "{out}");
        assert!(!out.contains(&b64_decoded), "{out}");
        assert!(!out.contains(&b64_raw), "{out}");
        assert!(!out.contains("user:p"), "{out}");
    }

    #[tokio::test]
    async fn signal_aborted_returns_aborted_without_network() {
        let err = opencode_tls_fetch(
            "http://127.0.0.1:1/",
            OpencodeTlsFetchOptions {
                signal_aborted: true,
                ..Default::default()
            },
        )
        .await
        .unwrap_err();
        assert!(err.message.contains("aborted"), "message: {}", err.message);
    }
}

pub fn module_name() -> &'static str {
    "open-sse/services/opencodeTlsClient.js"
}
