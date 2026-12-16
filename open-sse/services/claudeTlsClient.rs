//! Port dari 9router `open-sse/services/claudeTlsClient.js`
//!
//! Claude Code wire-faithful HTTP client for api.anthropic.com. wreq-js
//! replays the captured native handshake and writes request headers in
//! Claude Code's order and casing.
//!
//! Transport: `wreq` (Rust port of wreq-js) behind the existing
//! [`ClaudeTlsTransport`] seam ([`WreqClaudeTlsTransport`], dipakai default
//! oleh [`claude_tls_fetch`]). TLS options mirror captured ClientHello
//! Claude Code 2.1.337 dari konstanta `CLAUDE_CODE_TLS_OPTIONS_*` di file
//! ini (cipher list + preserve TLS1.3 order, ALPN `HTTP1` saja, curves,
//! sigalgs, extension permutation), dibangun via
//! `wreq::tls::TlsOptions::builder()` persis pola `opencodeTlsClient.rs`,
//! plus `http1_only()` (ALPN HTTP1) dan `pool_idle_timeout` dari
//! [`claude_tls_pool_idle_timeout_ms`]. Session di-cache per proxy key
//! ternormalisasi (`proxy_key`, maks [`TRANSPORTS_MAX`], evict oldest
//! lewat drop `wreq::Client` — wreq tidak punya `close()`); proxy kosong
//! memakai `.no_proxy()` eksplisit (tidak mewarisi system proxy), proxy
//! terisi memakai `Proxy::all` dan kegagalannya error eksplisit tanpa
//! fallback direct diam-diam.
//!
//! Timeout divergence: asal memakai total timeout; Rust memakai
//! `read_timeout` (idle) sebesar pool idle timeout (default 90s) pada
//! request, sama seperti `opencodeTlsClient`, agar stream panjang yang
//! sehat tidak terpotong total — gap idle >90s tetap memutus.
//!
//! Gaps vs wreq-js / Claude Code asli:
//! - Seam [`ClaudeTlsResponse`] lama memuat body ter-buffer (`Vec<u8>`),
//!   jadi transport membaca `resp.bytes()` penuh sebelum kembali — stream
//!   SSE panjang ter-buffer di memori (kontrak seam dipertahankan persis;
//!   jalur streaming `reqwest::Response` hanya di grok/opencode).
//! - `extension_permutation` adalah hint urutan ke BoringSSL; perilaku
//!   GREASE/acak dan ekuivalensi JA3/JA4 byte-exact dengan Claude Code
//!   tidak dijamin.
//! - Kurva `X25519MLKEM768` diteruskan verbatim; bila build BoringSSL
//!   tidak mendukungnya, handshake gagal dengan error (tidak ada fallback
//!   diam-diam ke kurva lain).
//! - Tidak ada retry/fallback cert otomatis di sini; pemanggil membaca
//!   [`is_claude_tls_cert_error`] seperti asal.
//!
//! Security: `proxy_key` tidak pernah memuat kredensial proxy; semua
//! pesan error melewati `sanitize` (raw URL, userinfo, password
//! mentah/ter-encode/base64 ditukar `***`); header `x-9r-proxy-via`
//! hanya memuat normalized key (fallback `"wreq-js-proxy"` bila kosong),
//! tidak pernah kredensial.

use std::borrow::Cow;
use std::collections::{HashMap, HashSet};
use std::future::Future;
use std::pin::Pin;
use std::sync::{Mutex, OnceLock};
use std::time::Duration;

/// `CLAUDE_CODE_TLS_OPTIONS` asal (captured ClientHello Claude Code 2.1.337).
pub const CLAUDE_CODE_TLS_OPTIONS_ALPN: &[&str] = &["HTTP1"];
pub const CLAUDE_CODE_TLS_OPTIONS_CURVES: &str = "X25519MLKEM768:X25519:P-256:P-384";
pub const CLAUDE_CODE_TLS_OPTIONS_CIPHERS: &str = "TLS_AES_128_GCM_SHA256:TLS_AES_256_GCM_SHA384:TLS_CHACHA20_POLY1305_SHA256:ECDHE-ECDSA-AES128-GCM-SHA256:ECDHE-ECDSA-AES256-GCM-SHA384:ECDHE-ECDSA-CHACHA20-POLY1305:ECDHE-ECDSA-AES128-SHA:ECDHE-ECDSA-AES256-SHA:ECDHE-RSA-AES128-GCM-SHA256:ECDHE-RSA-AES256-GCM-SHA384:ECDHE-RSA-CHACHA20-POLY1305:ECDHE-RSA-AES128-SHA:ECDHE-RSA-AES256-SHA:AES128-GCM-SHA256:AES256-GCM-SHA384:AES128-SHA:AES256-SHA";
pub const CLAUDE_CODE_TLS_OPTIONS_SIGALGS: &str = "ecdsa_secp256r1_sha256:rsa_pss_rsae_sha256:rsa_pkcs1_sha256:ecdsa_secp384r1_sha384:rsa_pss_rsae_sha384:rsa_pkcs1_sha384:rsa_pss_rsae_sha512:rsa_pkcs1_sha512:ed25519:ecdsa_secp521r1_sha512:rsa_pkcs1_sha1";
pub const CLAUDE_CODE_TLS_OPTIONS_EXTENSIONS: &[u32] = &[0, 23, 65281, 10, 11, 35, 16, 5, 13, 18, 51, 45, 43];

/// Claude Code 2.1.337 /v1/messages header order and casing (captured on the wire).
pub const CLAUDE_CODE_HEADER_ORDER: &[&str] = &[
    "Accept",
    "Authorization",
    "Content-Type",
    "User-Agent",
    "X-Claude-Code-Session-Id",
    "X-Stainless-Arch",
    "X-Stainless-Lang",
    "X-Stainless-OS",
    "X-Stainless-Package-Version",
    "X-Stainless-Retry-Count",
    "X-Stainless-Runtime",
    "X-Stainless-Runtime-Version",
    "X-Stainless-Timeout",
    "anthropic-beta",
    "anthropic-dangerous-direct-browser-access",
    "anthropic-dispatch-id",
    "anthropic-version",
    "x-app",
    "x-claude-1p-request-class",
    "x-claude-code-prompt-id",
    "x-claude-code-request-class",
    "x-claude-code-sandy-plover",
    "x-client-request-id",
    "Connection",
    "Host",
    "Accept-Encoding",
    "Content-Length",
];

pub const CLAUDE_CODE_ACCEPT_ENCODING: &str = "gzip, deflate, br, zstd";
pub const TRANSPORTS_MAX: usize = 8;
/// `CLAUDE_TLS_POOL_IDLE_TIMEOUT_MS` asal (config/runtimeConfig.js): 90_000,
/// boleh dioverride env. Dibaca segar tiap panggilan agar nilainya sama
/// dengan envMs asal pada waktu load modul.
pub fn claude_tls_pool_idle_timeout_ms() -> u64 {
    std::env::var("CLAUDE_TLS_POOL_IDLE_TIMEOUT_MS")
        .ok()
        .and_then(|v| v.trim().parse::<i64>().ok())
        .filter(|n| *n > 0)
        .map(|n| n as u64)
        .unwrap_or(90 * 1000)
}

fn canonical_name(lower: &str) -> Option<&'static str> {
    CLAUDE_CODE_HEADER_ORDER
        .iter()
        .find(|name| name.eq_ignore_ascii_case(lower))
        .copied()
}

#[derive(Default)]
struct TlsState {
    disabled: bool,
    loaded: bool,
    transports: HashMap<String, ()>,
    transport_order: Vec<String>,
}

fn tls_state() -> &'static Mutex<TlsState> {
    static STATE: OnceLock<Mutex<TlsState>> = OnceLock::new();
    STATE.get_or_init(|| Mutex::new(TlsState::default()))
}

/// True bila transport wreq default dapat dibangun (dan tidak
/// dinonaktifkan lewat [`disable_claude_tls`]). Hasil pembangunan pertama
/// di-cache di state; kegagalan membangun membiarkan `loaded` false
/// sehingga pemanggil tetap di jalur native seperti cabang "not ready"
/// asal.
pub fn is_claude_tls_ready() -> bool {
    {
        let guard = tls_state().lock().unwrap();
        if guard.disabled {
            return false;
        }
        if guard.loaded {
            return true;
        }
    }
    match build_wreq_session("") {
        Ok(_) => {
            tls_state().lock().unwrap().loaded = true;
            true
        }
        Err(_) => false,
    }
}

/// Stop using the Claude Code wire for this process (native TLS takes over).
pub fn disable_claude_tls(_reason: &str) {
    let mut guard = tls_state().lock().unwrap();
    guard.disabled = true;
}

/// `isClaudeTlsCertError(error)` asal: cert error regex menjadi cek substring
/// case-insensitive (tanpa crate regex, pola asal hanya literal + kelas).
pub fn is_claude_tls_cert_error(message: &str) -> bool {
    let lower = message.to_lowercase();
    lower.contains("certificate_verify_failed")
        || lower.contains("self-signed")
        || lower.contains("self signed")
        || lower.contains("unable to get local issuer")
}

fn proxy_key(proxy_url: &str) -> String {
    let raw = proxy_url.trim();
    if raw.is_empty() {
        return String::new();
    }
    match parse_url_parts(raw) {
        Some((scheme, host, port)) => match port {
            Some(port) => format!("{scheme}://{host}:{port}"),
            None => format!("{scheme}://{host}"),
        },
        None => "proxy".to_string(),
    }
}

/// Parse minimal `scheme://[user[:pass]@]host[:port][/...]` untuk `proxyKey`
/// asal (`new URL(...)`; gagal → "proxy"). Kredensial tidak pernah ikut.
fn parse_url_parts(raw: &str) -> Option<(String, String, Option<String>)> {
    let (scheme, rest) = raw.split_once("://")?;
    if scheme.is_empty() || rest.is_empty() {
        return None;
    }
    let authority = rest.split('/').next().unwrap_or(rest);
    let host_port = match authority.rsplit_once('@') {
        Some((_, hp)) => hp,
        None => authority,
    };
    if host_port.is_empty() {
        return None;
    }
    // IPv6 literal [::1]:port — port setelah ']'.
    if let Some(end) = host_port.find(']') {
        let host = &host_port[..=end];
        let port = host_port[end + 1..].strip_prefix(':').map(str::to_string);
        return Some((scheme.to_string(), host.to_string(), port));
    }
    match host_port.rsplit_once(':') {
        Some((host, port)) if port.chars().all(|c| c.is_ascii_digit()) && !port.is_empty() => {
            Some((scheme.to_string(), host.to_string(), Some(port.to_string())))
        }
        _ => Some((scheme.to_string(), host_port.to_string(), None)),
    }
}

fn url_host(url: &str) -> String {
    parse_url_parts(url)
        .map(|(_, host, _)| host)
        .unwrap_or_else(|| url.to_string())
}

// ponytail: sanitizer diduplikasi dari pola `opencodeTlsClient::sanitize`
// (modul itu terdeklarasi lokal di executor dan tidak boleh diedit/diimpor
// silang dari sini). Upgrade path: hoist helper ini + versi opencode ke
// satu modul util bersama bila koordinator menata ulang deklarasi modul.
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

/// Tukar semua bentuk kredensial proxy (raw URL, userinfo, password
/// mentah/percent-encoded/decoded/base64) di teks error dengan `***`
/// atau normalized `proxy_key` — pola
/// `opencodeTlsClient::sanitize`, diduplikasi per catatan ponytail di
/// atas. Username polos tidak ditukar (terlalu luas).
fn sanitize(text: &str, proxy_url: &str) -> String {
    let mut out = text.to_string();
    let raw = proxy_url.trim();
    if raw.is_empty() {
        return out;
    }
    let key = proxy_key(raw);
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

/// Order + canonicalize headers the way Claude Code writes them; unknown
/// headers keep their order after. `body_len`: `Some` bila body dikirim
/// (asal: `body !== undefined && body !== null` → Content-Length byte len).
pub fn order_claude_headers(
    headers: &[(String, String)],
    url: &str,
    body_len: Option<usize>,
) -> Vec<(String, String)> {
    // Map lowercase -> (original name, value); urutan sisipan dipertahankan
    // via Vec order indeks.
    let mut by_name: HashMap<String, (String, String)> = HashMap::new();
    let mut insertion: Vec<String> = Vec::new();
    let mut insert = |name: &str, value: &str, by_name: &mut HashMap<String, (String, String)>, insertion: &mut Vec<String>| {
        let lower = name.to_lowercase();
        if !by_name.contains_key(&lower) {
            insertion.push(lower.clone());
        }
        by_name.insert(lower, (name.to_string(), value.to_string()));
    };
    for (name, value) in headers {
        insert(name, value, &mut by_name, &mut insertion);
    }

    let host = url_host(url);
    if !by_name.contains_key("connection") {
        insert("Connection", "keep-alive", &mut by_name, &mut insertion);
    }
    insert("Host", &host, &mut by_name, &mut insertion);
    if !by_name.contains_key("accept-encoding") {
        insert("Accept-Encoding", CLAUDE_CODE_ACCEPT_ENCODING, &mut by_name, &mut insertion);
    }
    if let Some(len) = body_len {
        insert("Content-Length", &len.to_string(), &mut by_name, &mut insertion);
    }

    let mut ordered: Vec<(String, String)> = Vec::new();
    let mut consumed: HashSet<String> = HashSet::new();
    for name in CLAUDE_CODE_HEADER_ORDER {
        let lower = name.to_lowercase();
        if let Some((_, value)) = by_name.remove(&lower) {
            ordered.push((name.to_string(), value));
            consumed.insert(lower);
        }
    }
    for lower in &insertion {
        if consumed.contains(lower) {
            continue;
        }
        if let Some((name, value)) = by_name.get(lower) {
            let display = canonical_name(lower).unwrap_or(name.as_str()).to_string();
            ordered.push((display, value.clone()));
        }
    }
    ordered
}

/// Error seam `claudeTlsFetch`: kegagalan transport/build. Pesan selalu
/// lolos `sanitize` terhadap proxy URL pemanggil.
#[derive(Debug, Clone, PartialEq)]
pub struct ClaudeTlsUnavailableError(pub String);

impl std::fmt::Display for ClaudeTlsUnavailableError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.0)
    }
}

impl std::error::Error for ClaudeTlsUnavailableError {}

/// Pesan cabang "wreq-js tidak terpasang" asal. Dipertahankan untuk
/// paritas permukaan ekspor; jalur default tidak lagi memakainya
/// (transport wreq nyata tersedia).
pub const WREQ_UNAVAILABLE_MESSAGE: &str = "wreq-js unavailable (no Rust TLS-impersonation client in this build) — install the optional wreq-js dependency to use Claude TLS";

type TransportFuture = Pin<Box<dyn Future<Output = Result<ClaudeTlsResponse, ClaudeTlsUnavailableError>> + Send>>;

/// Respons seam `claudeTlsFetch` (padanan native `Response` dengan body stream).
#[derive(Debug, Clone)]
pub struct ClaudeTlsResponse {
    pub status: u16,
    pub status_text: String,
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
}

/// Seam transport wreq-js. [`WreqClaudeTlsTransport`] adalah implementor
/// produksi (wreq/BoringSSL). `create_transport` membangun/memvalidasi
/// session untuk proxy tersebut dan mengembalikan ack kosong
/// (`status: 0`) — muatan responsnya tidak bermakna, data nyata hanya
/// lewat `fetch`.
pub trait ClaudeTlsTransport: Send + Sync {
    fn create_transport(&self, proxy_url: &str, fresh: bool) -> TransportFuture;
    fn fetch(
        &self,
        url: &str,
        method: &str,
        headers: &[(String, String)],
        body: Option<&[u8]>,
        proxy_url: &str,
        force_fresh_socket: bool,
    ) -> TransportFuture;
}

fn session_unavailable(detail: &str, proxy_url: &str) -> ClaudeTlsUnavailableError {
    ClaudeTlsUnavailableError(format!(
        "wreq session unavailable ({}) — TLS impersonation transport failed to initialize; the request was NOT sent",
        sanitize(detail, proxy_url)
    ))
}

/// Bangun client wreq dengan TLS options captured Claude Code 2.1.337.
/// Proxy kosong = direct eksplisit (`.no_proxy()`); proxy terisi
/// dipin saat pembuatan (`Proxy::all`) dan kegagalannya error strict
/// tanpa fallback direct.
fn build_wreq_session(proxy_url: &str) -> Result<wreq::Client, ClaudeTlsUnavailableError> {
    let trimmed = proxy_url.trim();
    let alpn: Vec<wreq::tls::AlpnProtocol> = CLAUDE_CODE_TLS_OPTIONS_ALPN
        .iter()
        .map(|p| match *p {
            "HTTP2" | "h2" => wreq::tls::AlpnProtocol::HTTP2,
            "HTTP3" | "h3" => wreq::tls::AlpnProtocol::HTTP3,
            _ => wreq::tls::AlpnProtocol::HTTP1,
        })
        .collect();
    let extensions: Vec<wreq::tls::ExtensionType> = CLAUDE_CODE_TLS_OPTIONS_EXTENSIONS
        .iter()
        .map(|v| wreq::tls::ExtensionType::from(*v as u16))
        .collect();
    let tls_options = wreq::tls::TlsOptions::builder()
        .alpn_protocols(alpn)
        .curves_list(Cow::Borrowed(CLAUDE_CODE_TLS_OPTIONS_CURVES))
        .cipher_list(Cow::Borrowed(CLAUDE_CODE_TLS_OPTIONS_CIPHERS))
        .preserve_tls13_cipher_list(Some(true))
        .sigalgs_list(Cow::Borrowed(CLAUDE_CODE_TLS_OPTIONS_SIGALGS))
        .extension_permutation(Cow::Owned(extensions))
        .build();
    let mut builder = wreq::Client::builder()
        .tls_options(tls_options)
        .pool_idle_timeout(Duration::from_millis(claude_tls_pool_idle_timeout_ms()))
        .http1_only();
    if trimmed.is_empty() {
        builder = builder.no_proxy();
    } else {
        let proxy = wreq::Proxy::all(trimmed).map_err(|e| {
            ClaudeTlsUnavailableError(format!(
                "wreq proxy unavailable ({}): invalid proxy configuration — the request was NOT sent and did NOT fall back to direct",
                sanitize(&format!("{e}"), trimmed)
            ))
        })?;
        builder = builder.proxy(proxy);
    }
    builder
        .build()
        .map_err(|e| session_unavailable(&format!("{e}"), trimmed))
}

/// Transport wreq produksi di belakang seam [`ClaudeTlsTransport`].
/// Session pooled di-cache per `proxy_key` ternormalisasi (maks
/// [`TRANSPORTS_MAX`], evict oldest lewat drop); `force_fresh_socket`
/// membangun client baru per panggilan tanpa cache.
pub struct WreqClaudeTlsTransport {
    sessions: Mutex<Vec<(String, wreq::Client)>>,
}

impl WreqClaudeTlsTransport {
    pub fn new() -> Self {
        WreqClaudeTlsTransport {
            sessions: Mutex::new(Vec::new()),
        }
    }

    fn load_session(&self, proxy_url: &str) -> Result<wreq::Client, ClaudeTlsUnavailableError> {
        let key = proxy_key(proxy_url);
        {
            let guard = self.sessions.lock().unwrap_or_else(|e| e.into_inner());
            if let Some((_, client)) = guard.iter().find(|(k, _)| *k == key) {
                return Ok(client.clone());
            }
        }
        let client = build_wreq_session(proxy_url)?;
        let mut guard = self.sessions.lock().unwrap_or_else(|e| e.into_inner());
        if let Some((_, existing)) = guard.iter().find(|(k, _)| *k == key) {
            return Ok(existing.clone());
        }
        if guard.len() >= TRANSPORTS_MAX {
            guard.remove(0); // drop menutup pool session terlama
        }
        guard.push((key, client.clone()));
        Ok(client)
    }
}

impl Default for WreqClaudeTlsTransport {
    fn default() -> Self {
        Self::new()
    }
}

impl ClaudeTlsTransport for WreqClaudeTlsTransport {
    fn create_transport(&self, proxy_url: &str, fresh: bool) -> TransportFuture {
        // Warm/validate saja: session pooled di-cache, fresh dibangun
        // sekali tanpa cache. Ack kosong status 0 (lihat doc trait).
        let ensured = if fresh {
            build_wreq_session(proxy_url)
        } else {
            self.load_session(proxy_url)
        };
        match ensured {
            Ok(_) => Box::pin(std::future::ready(Ok(ClaudeTlsResponse {
                status: 0,
                status_text: String::new(),
                headers: Vec::new(),
                body: Vec::new(),
            }))),
            Err(e) => Box::pin(std::future::ready(Err(e))),
        }
    }

    fn fetch(
        &self,
        url: &str,
        method: &str,
        headers: &[(String, String)],
        body: Option<&[u8]>,
        proxy_url: &str,
        force_fresh_socket: bool,
    ) -> TransportFuture {
        let ensured = if force_fresh_socket {
            build_wreq_session(proxy_url)
        } else {
            self.load_session(proxy_url)
        };
        let client = match ensured {
            Ok(c) => c,
            Err(e) => return Box::pin(std::future::ready(Err(e))),
        };
        let url = url.to_string();
        let method_raw = method.to_string();
        let headers = headers.to_vec();
        let body = body.map(|b| b.to_vec());
        let proxy = proxy_url.trim().to_string();
        Box::pin(async move {
            let upper = method_raw.trim().to_uppercase();
            let method: wreq::Method = upper.parse().map_err(|e| {
                ClaudeTlsUnavailableError(sanitize(
                    &format!("invalid method {method_raw:?}: {e}"),
                    &proxy,
                ))
            })?;

            let mut header_map = wreq::header::HeaderMap::new();
            let mut skipped_headers: usize = 0;
            for (k, v) in &headers {
                if let (Ok(name), Ok(val)) = (
                    wreq::header::HeaderName::from_bytes(k.as_bytes()),
                    wreq::header::HeaderValue::from_str(v),
                ) {
                    header_map.append(name, val);
                } else {
                    skipped_headers += 1;
                }
            }
            if skipped_headers > 0 {
                tracing::debug!("skipped {skipped_headers} invalid header entries");
            }

            let mut builder = client
                .request(method, url.as_str())
                .headers(header_map)
                .read_timeout(Duration::from_millis(claude_tls_pool_idle_timeout_ms()));
            if let Some(b) = &body {
                builder = builder.body(b.clone());
            }
            let resp = builder.send().await.map_err(|e| {
                ClaudeTlsUnavailableError(sanitize(&format!("{}", e.without_uri()), &proxy))
            })?;

            let status = resp.status().as_u16();
            let status_text = resp.status().canonical_reason().unwrap_or("").to_string();
            let resp_headers: Vec<(String, String)> = resp
                .headers()
                .iter()
                .map(|(n, v)| {
                    (
                        n.as_str().to_string(),
                        String::from_utf8_lossy(v.as_bytes()).into_owned(),
                    )
                })
                .collect();
            // Seam ClaudeTlsResponse memuat body Vec<u8> (kontrak lama):
            // dibaca penuh di sini — lihat gap di header modul.
            let bytes = resp.bytes().await.map_err(|e| {
                ClaudeTlsUnavailableError(sanitize(&format!("{}", e.without_uri()), &proxy))
            })?;
            Ok(ClaudeTlsResponse {
                status,
                status_text,
                headers: resp_headers,
                body: bytes.to_vec(),
            })
        })
    }
}

fn default_transport() -> &'static WreqClaudeTlsTransport {
    static TRANSPORT: OnceLock<WreqClaudeTlsTransport> = OnceLock::new();
    TRANSPORT.get_or_init(WreqClaudeTlsTransport::new)
}

/// Opsi `claudeTlsFetch(url, options, proxyUrl)` asal.
#[derive(Debug, Clone, Default)]
pub struct ClaudeTlsFetchOptions {
    pub method: Option<String>,
    pub headers: Vec<(String, String)>,
    pub body: Option<Vec<u8>>,
    pub force_fresh_socket: bool,
}

/// fetch-compatible adapter for proxyAwareFetch's `directFetch`. Memakai
/// [`WreqClaudeTlsTransport`] default; bila TLS dinonaktifkan
/// ([`disable_claude_tls`]) menolak eksplisit agar pemanggil mengambil
/// jalur native seperti cabang asal.
pub async fn claude_tls_fetch(
    url: &str,
    options: &ClaudeTlsFetchOptions,
    proxy_url: &str,
) -> Result<ClaudeTlsResponse, ClaudeTlsUnavailableError> {
    if tls_state().lock().unwrap().disabled {
        return Err(ClaudeTlsUnavailableError(
            "claude TLS disabled for this process — native TLS takes over".to_string(),
        ));
    }
    claude_tls_fetch_with(default_transport(), url, options, proxy_url).await
}

/// Jalur seam: menjalankan transport yang dipasang pemanggil dengan urutan
/// header persis asal (`orderClaudeHeaders`, `x-9r-proxy-via` tanpa kredensial).
pub async fn claude_tls_fetch_with(
    transport: &dyn ClaudeTlsTransport,
    url: &str,
    options: &ClaudeTlsFetchOptions,
    proxy_url: &str,
) -> Result<ClaudeTlsResponse, ClaudeTlsUnavailableError> {
    let method = options.method.as_deref().unwrap_or("POST");
    let ordered = order_claude_headers(&options.headers, url, options.body.as_ref().map(|b| b.len()));
    register_transport(proxy_url, options.force_fresh_socket);
    let mut res = transport
        .fetch(url, method, &ordered, options.body.as_deref(), proxy_url, options.force_fresh_socket)
        .await?;
    if !proxy_url.trim().is_empty() {
        let key = proxy_key(proxy_url);
        let via = if key.is_empty() { "wreq-js-proxy" } else { key.as_str() };
        res.headers.push(("x-9r-proxy-via".to_string(), via.to_string()));
    }
    Ok(res)
}

fn register_transport(proxy_url: &str, fresh: bool) {
    // Kunci ternormalisasi: kredensial proxy tidak pernah disimpan di state.
    let key = format!(
        "{}::{}",
        if fresh { "fresh" } else { "pooled" },
        proxy_key(proxy_url)
    );
    let mut guard = tls_state().lock().unwrap();
    if guard.transports.contains_key(&key) {
        return;
    }
    if guard.transports.len() >= TRANSPORTS_MAX {
        if let Some(oldest) = guard.transport_order.first().cloned() {
            guard.transport_order.remove(0);
            guard.transports.remove(&oldest);
        }
    }
    guard.transports.insert(key.clone(), ());
    guard.transport_order.push(key);
}

/// `__test__` asal: konstanta untuk assertion pemanggil.
pub struct ClaudeTlsTestSurface;

impl ClaudeTlsTestSurface {
    pub const fn header_order() -> &'static [&'static str] {
        CLAUDE_CODE_HEADER_ORDER
    }
}

pub fn module_name() -> &'static str {
    "open-sse/services/claudeTlsClient.js"
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn header_order_and_proxy() {
        let headers = vec![
            ("content-type".to_string(), "application/json".to_string()),
            ("x-custom".to_string(), "1".to_string()),
            ("connection".to_string(), "keep-alive".to_string()),
        ];
        let ordered = order_claude_headers(&headers, "https://api.anthropic.com/v1/messages", Some(42));
        let names: Vec<&str> = ordered.iter().map(|(n, _)| n.as_str()).collect();
        // Urutan persis asal: Content-Type < Connection < Host < Accept-Encoding
        // < Content-Length < unknown (x-custom).
        assert_eq!(
            names,
            vec!["Content-Type", "Connection", "Host", "Accept-Encoding", "Content-Length", "x-custom"]
        );
        assert_eq!(ordered[2].1, "api.anthropic.com");
        assert_eq!(ordered[4].1, "42");

        assert_eq!(proxy_key("http://user:secret@proxy.local:8080"), "http://proxy.local:8080");
        assert_eq!(proxy_key(""), "");
        assert_eq!(proxy_key("::::"), "proxy");
        assert!(is_claude_tls_cert_error("self-signed certificate"));
        assert!(is_claude_tls_cert_error("unable to get local issuer"));
        assert!(!is_claude_tls_cert_error("ECONNRESET"));
        assert_eq!(CLAUDE_CODE_HEADER_ORDER.len(), 27);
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
        assert!(out.contains("http://127.0.0.1:7890"), "{out}");
    }

    #[tokio::test]
    async fn fetch_uses_real_transport_and_fails_closed_on_unreachable() {
        // Transport wreq nyata dapat dibangun (direct, loopback tertutup
        // menolak cepat): error jaringan, BUKAN pesan unavailable lama.
        assert!(is_claude_tls_ready());
        let err = claude_tls_fetch(
            "http://127.0.0.1:1/v1/messages",
            &ClaudeTlsFetchOptions::default(),
            "",
        )
        .await
        .unwrap_err();
        assert!(
            !err.0.contains(WREQ_UNAVAILABLE_MESSAGE),
            "message: {}",
            err.0
        );
    }
}
