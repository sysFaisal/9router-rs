//! ponytail: port dari 9router `open-sse/services/claudeTlsClient.js`
//!
//! Claude Code wire-faithful HTTP client for api.anthropic.com. wreq-js
//! replays the captured native handshake and writes request headers in
//! Claude Code's order and casing.
//!
//! ponytail (fail-closed, inti slice ini): wreq-js TLS impersonation tidak
//! punya padanan Rust di dependency repo ini, dan `load_runtime_dep` di
//! binary Rust selalu gagal. Karena itu [`claude_tls_fetch`] SELALU
//! mengembalikan error dengan pesan persis cabang asal saat wreq-js tidak
//! terpasang — tidak pernah fetch reqwest biasa yang diam-diam mengganti
//! fingerprint. Pemanggil syncron fallback ke jalur TLS native seperti
//! asal. [`is_claude_tls_ready`] tetap false sampai seam dimuat pemanggil.
//! Upgrade path: implementasikan [`ClaudeTlsTransport`] dengan client
//! TLS-impersonation Rust yang disetujui, pertahankan semua konstanta/order
//! di file ini persis.
//!
//! Security: `proxy_key` tidak pernah memuat kredensial proxy; pesan error
//! tidak memuat URL/header pemanggil.

use std::collections::{HashMap, HashSet};
use std::future::Future;
use std::pin::Pin;
use std::sync::{Mutex, OnceLock};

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

/// Non-blocking: true once wreq-js is loaded. Di binary Rust tidak pernah
/// true (runtime JS tidak ada) — pemanggil tetap di jalur native, persis
/// cabang "not ready" asal.
pub fn is_claude_tls_ready() -> bool {
    let guard = tls_state().lock().unwrap();
    !guard.disabled && guard.loaded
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

/// Error fail-closed `claudeTlsFetch` asal cabang wreq-js tidak terpasang.
#[derive(Debug, Clone, PartialEq)]
pub struct ClaudeTlsUnavailableError(pub String);

impl std::fmt::Display for ClaudeTlsUnavailableError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.0)
    }
}

impl std::error::Error for ClaudeTlsUnavailableError {}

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

/// Seam transport wreq-js. Implementor nyata tidak tersedia di binary ini.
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

/// Opsi `claudeTlsFetch(url, options, proxyUrl)` asal.
#[derive(Debug, Clone, Default)]
pub struct ClaudeTlsFetchOptions {
    pub method: Option<String>,
    pub headers: Vec<(String, String)>,
    pub body: Option<Vec<u8>>,
    pub force_fresh_socket: bool,
}

/// fetch-compatible adapter for proxyAwareFetch's `directFetch`. Di binary
/// Rust selalu fail-closed (lihat header modul) kecuali pemanggil memasang
/// seam transport eksplisit lewat [`claude_tls_fetch_with`].
pub async fn claude_tls_fetch(
    _url: &str,
    _options: &ClaudeTlsFetchOptions,
    _proxy_url: &str,
) -> Result<ClaudeTlsResponse, ClaudeTlsUnavailableError> {
    Err(ClaudeTlsUnavailableError(
        WREQ_UNAVAILABLE_MESSAGE.to_string(),
    ))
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
        res.headers
            .push(("x-9r-proxy-via".to_string(), proxy_key(proxy_url)));
    }
    Ok(res)
}

fn register_transport(proxy_url: &str, fresh: bool) {
    let key = format!("{}::{}", if fresh { "fresh" } else { "pooled" }, proxy_url);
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

    #[tokio::test]
    async fn fetch_is_fail_closed() {
        let res = claude_tls_fetch("https://api.anthropic.com/v1/messages", &ClaudeTlsFetchOptions::default(), "").await;
        assert!(res.is_err());
        assert!(!is_claude_tls_ready());
    }
}
