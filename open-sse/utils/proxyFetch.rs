//! Port dari 9router `open-sse/utils/proxyFetch.js` (604 baris).
//!
//! Padanan undici dispatcher di Rust/reqwest: satu `reqwest::Client` per
//! kunci (proxy-url, insecure, fresh) di-cache statis (origin: Map dispatcher
//! dengan eviction oldest saat mencapai `proxyDispatchersMaxSize` = 20 dari
//! `config/runtimeConfig.js`). `danger_accept_invalid_certs` hanya dipasang
//! pada jalur fallback TLS-cert persis asal (bukan default).
//!
//! Semantik yang dipertahankan 1:1:
//! - Resolusi proxy: `proxyOptions` (connection proxy) menang atas env;
//!   env `HTTPS_PROXY`/`https_proxy`/`ALL_PROXY`/`all_proxy` untuk https,
//!   `HTTP_PROXY`/`http_proxy`/`ALL_PROXY`/`all_proxy` untuk http; `NO_PROXY`
//!   membawa bypass (pattern `*`, `.domain`, `domain`, `*.domain`).
//! - `strictProxy`: gagal keras alih-alih fallback ke direct; bila proxy
//!   dimaksudkan (`proxyPoolId`/`enabled`/`connectionProxyEnabled`/url) tapi
//!   tidak ada yang ter-resolve -> error, tidak bocor ke direct (#4333 origin).
//! - Proxy gagal (non-strict) -> fallback direct sekali.
//! - TLS cert verification failure (non-`STRICT_SSL`) -> retry client insecure.
//! - Stale keep-alive socket -> replay sekali di client fresh (tanpa reuse),
//!   kecuali `FETCH_FRESH_RETRY=off/0/false/no`.
//! - Vercel relay (`vercelRelayUrl`): forward dengan header `x-relay-target`
//!   (`scheme://host`) dan `x-relay-path`.
//!
//! ponytail (perbedaan yang dipaksa bahasa/deps, upgrade path di komentar):
//! - Tidak ada MITM DNS-bypass socket mentah (`resolveRealIP`/`createBypassRequest`
//!   origin) dan tidak ada TLS fingerprint JA3 (`got-scraping` origin memang
//!   disabled). reqwest menyelesaikan DNS sendiri; bypass `MITM_BYPASS_HOSTS`
//!   dilewati — tambah hanya bila ada bukti MITM DNS lokal.
//! - `ClaudeCliVersion` header refresh (origin `ensureClaudeCliVersion`)
//!   dilewati: header diteruskan apa adanya.
//! - `directFetch`/adapter wreq-js (`proxyCapable`) tidak ada padanannya di
//!   tree Rust; semua request lewat client reqwest di sini.
//! - Error JS berbentuk `{name, code, cause}`; reqwest error adalah string.
//!   [`is_stale_socket_error`] / `is_tls_cert_error` bekerja atas substring
//!   pesan dengan himpunan kode persis asal (`STALE_SOCKET_ERROR_CODES`,
//!   `NON_STALE_SOCKET_ERROR_CODES`, `STALE_SOCKET_ERROR_SUBSTRINGS`,
//!   `TLS_CERT_ERRORS`).

#![allow(dead_code)]

use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};
use std::time::Duration;

use serde_json::Value as JsonValue;

use crate::open_sse_executors::base::Headers;

// --- config/runtimeConfig.js (nilai yang dipakai proxyFetch.js asal) ---

/// `MEMORY_CONFIG.proxyDispatchersMaxSize`.
pub const PROXY_DISPATCHERS_MAX_SIZE: usize = 20;
/// `DEFAULT_KEEPALIVE_TIMEOUT_MS` (60s keeps upstream LLM TLS sessions warm across turns).
pub const DEFAULT_KEEPALIVE_TIMEOUT_MS: u64 = 60_000;
/// `FRESH_RETRY_KEEPALIVE_TIMEOUT_MS`.
pub const FRESH_RETRY_KEEPALIVE_TIMEOUT_MS: u64 = 1;

/// `STALE_SOCKET_ERROR_CODES` (runtimeConfig.js).
pub const STALE_SOCKET_ERROR_CODES: &[&str] = &[
    "UND_ERR_SOCKET",
    "ECONNRESET",
    "EPIPE",
    "UND_ERR_HEADERS_TIMEOUT",
];
/// `NON_STALE_SOCKET_ERROR_CODES` (runtimeConfig.js).
pub const NON_STALE_SOCKET_ERROR_CODES: &[&str] = &[
    "ENOTFOUND",
    "EAI_AGAIN",
    "ECONNREFUSED",
    "EHOSTUNREACH",
    "ENETUNREACH",
    "UND_ERR_CONNECT_TIMEOUT",
    "UND_ERR_INVALID_ARG",
];
/// `STALE_SOCKET_ERROR_SUBSTRINGS` (runtimeConfig.js, lowercase).
pub const STALE_SOCKET_ERROR_SUBSTRINGS: &[&str] = &["other side closed", "socket hang up"];
/// `TLS_CERT_ERRORS` (proxyFetch.js).
pub const TLS_CERT_ERRORS: &[&str] = &[
    "SELF_SIGNED_CERT_IN_CHAIN",
    "DEPTH_ZERO_SELF_SIGNED_CERT",
    "UNABLE_TO_VERIFY_LEAF_SIGNATURE",
    "UNABLE_TO_GET_ISSUER_CERT",
    "UNABLE_TO_GET_ISSUER_CERT_LOCALLY",
    "CERT_HAS_EXPIRED",
    "ERR_TLS_CERT_ALTNAME_INVALID",
];

// --- options ---

/// `options` fetch asal (`{method, headers, body, signal, forceFreshSocket, strictTls, redirect}`).
/// `signal`/abort tidak dibawa: pemanggil membatalkan lewat futurenya sendiri.
#[derive(Debug, Clone, Default)]
pub struct ProxyAwareFetchOptions {
    pub method: Option<String>,
    pub headers: Headers,
    pub body: Option<Vec<u8>>,
    pub force_fresh_socket: bool,
    pub strict_tls: bool,
    /// Padanan JS `redirect: "error"`: client dibangun dengan redirect
    /// `Policy::none` untuk request ini, dan respons 3xx dengan `Location`
    /// ditolak dengan [`REDIRECT_ERROR_MESSAGE`] (tanpa URL) alih-alih
    /// diikuti — body bertanda tidak pernah di-replay ke origin lain.
    /// `false` (default) = perilaku lama persis (reqwest mengikuti redirect).
    pub redirect_error: bool,
}

impl ProxyAwareFetchOptions {
    pub fn new(headers: Headers, body: Option<Vec<u8>>) -> Self {
        ProxyAwareFetchOptions {
            method: Some("POST".to_string()),
            headers,
            body,
            ..Default::default()
        }
    }

    /// Builder tipis: setel `redirect_error` (padanan `redirect: "error"`).
    pub fn with_redirect_error(mut self, redirect_error: bool) -> Self {
        self.redirect_error = redirect_error;
        self
    }
}

/// Error konstan untuk redirect yang ditolak (`redirect_error`): values-free
/// gaya pesan `[ProxyFetch]` lain di file ini — tanpa URL, host, atau status.
pub const REDIRECT_ERROR_MESSAGE: &str = "[ProxyFetch] Upstream redirect refused (redirect=error)";

/// Klasifikasi murni redirect-yang-ditolak: status 3xx DAN header `Location`
/// ada. Tanpa `Location`, respons 3xx bukan redirect yang bisa diikuti.
pub fn is_redirect_with_location(status: u16, has_location: bool) -> bool {
    (300..=399).contains(&status) && has_location
}

/// `proxyOptions` asal (field camelCase dibaca lewat [`ProxyOptions::from_json`]).
#[derive(Debug, Clone, Default)]
pub struct ProxyOptions {
    pub enabled: bool,
    pub connection_proxy_enabled: bool,
    pub url: Option<String>,
    pub connection_proxy_url: Option<String>,
    pub no_proxy: Option<String>,
    pub connection_no_proxy: Option<String>,
    pub vercel_relay_url: Option<String>,
    pub strict_proxy: bool,
    pub force_fresh_socket: bool,
    pub proxy_pool_id: Option<String>,
}

fn json_str<'a>(v: &'a JsonValue, key: &str) -> Option<&'a str> {
    v.get(key).and_then(JsonValue::as_str).filter(|s| !s.trim().is_empty())
}

fn json_bool(v: &JsonValue, key: &str) -> bool {
    v.get(key).and_then(JsonValue::as_bool).unwrap_or(false)
}

impl ProxyOptions {
    /// Baca object `proxyOptions` JS (`null`/bukan object -> semua default).
    pub fn from_json(v: Option<&JsonValue>) -> ProxyOptions {
        let Some(v) = v else { return ProxyOptions::default() };
        ProxyOptions {
            enabled: json_bool(v, "enabled"),
            connection_proxy_enabled: json_bool(v, "connectionProxyEnabled"),
            url: json_str(v, "url").map(str::to_string),
            connection_proxy_url: json_str(v, "connectionProxyUrl").map(str::to_string),
            no_proxy: json_str(v, "noProxy").map(str::to_string),
            connection_no_proxy: json_str(v, "connectionNoProxy").map(str::to_string),
            vercel_relay_url: json_str(v, "vercelRelayUrl").map(str::to_string),
            strict_proxy: json_bool(v, "strictProxy"),
            force_fresh_socket: json_bool(v, "forceFreshSocket"),
            proxy_pool_id: json_str(v, "proxyPoolId").map(str::to_string),
        }
    }

    /// `proxyOptions?.enabled === true || connectionProxyEnabled === true`.
    pub fn is_enabled(&self) -> bool {
        self.enabled || self.connection_proxy_enabled
    }

    /// Raw proxy url, `url ?? connectionProxyUrl` (proxyFetch.js).
    pub fn raw_url(&self) -> Option<&str> {
        self.url.as_deref().or(self.connection_proxy_url.as_deref())
    }

    /// Raw no-proxy, `noProxy ?? connectionNoProxy`.
    pub fn raw_no_proxy(&self) -> Option<&str> {
        self.no_proxy.as_deref().or(self.connection_no_proxy.as_deref())
    }

    /// `proxyIntended` (proxyFetch.js): strict bermakna hanya bila proxy memang dimaksudkan.
    pub fn is_proxy_intended(&self) -> bool {
        self.proxy_pool_id.is_some()
            || self.enabled
            || self.connection_proxy_enabled
            || self.raw_url().is_some()
    }
}

// --- URL helpers (tanpa crate url; hanya butuh scheme/host/hostname) ---

/// `normalizeString` asal: null/undefined -> "", selain itu trim.
fn normalize_string(value: Option<&str>) -> String {
    value.map(str::trim).unwrap_or("").to_string()
}

/// Pecah `scheme://[userinfo@]host[:port][/path...]`; None bila tidak absolut.
fn split_url(url: &str) -> Option<(String, String)> {
    let (scheme, rest) = url.split_once("://")?;
    let host_port = rest.split('/').next().unwrap_or("");
    Some((scheme.to_string(), host_port.to_string()))
}

/// `new URL(targetUrl).hostname` asal (lowercase), None bila unparseable.
fn url_hostname(url: &str) -> Option<String> {
    let (_, host_port) = split_url(url)?;
    let host_port = host_port.rsplit('@').next().unwrap_or("");
    let host = if let Some(rest) = host_port.strip_prefix('[') {
        rest.split(']').next().unwrap_or("")
    } else {
        host_port.split(':').next().unwrap_or("")
    };
    if host.is_empty() {
        None
    } else {
        Some(host.to_lowercase())
    }
}

/// `new URL(targetUrl).protocol` asal (mis. `"https:"`), None bila unparseable.
fn url_protocol(url: &str) -> Option<String> {
    split_url(url).map(|(scheme, _)| format!("{scheme}:"))
}

/// `safeProxyHost` asal: `scheme://host:port` saja — tidak pernah kredensial.
pub fn safe_proxy_host(proxy_url: &str) -> String {
    match split_url(proxy_url) {
        Some((scheme, host_port)) => {
            let host_port = host_port.rsplit('@').next().unwrap_or("");
            format!("{scheme}://{host_port}")
        }
        None => "unparseable-proxy-url".to_string(),
    }
}

/// `safeTargetHost` asal: `url.host` (host[:port]) saja.
pub fn safe_target_host(url: &str) -> String {
    match split_url(url) {
        Some((_, host_port)) => {
            let host_port = host_port.rsplit('@').next().unwrap_or("");
            if host_port.is_empty() {
                "unparseable-url".to_string()
            } else {
                host_port.to_string()
            }
        }
        None => "unparseable-url".to_string(),
    }
}

/// `shouldBypassByNoProxy` asal.
pub fn should_bypass_by_no_proxy(target_url: &str, no_proxy_value: Option<&str>) -> bool {
    let no_proxy = normalize_string(no_proxy_value);
    if no_proxy.is_empty() {
        return false;
    }
    let Some(hostname) = url_hostname(target_url) else {
        return false;
    };
    no_proxy
        .split(',')
        .map(|p| p.trim().to_lowercase())
        .filter(|p| !p.is_empty())
        .any(|pattern| {
            if pattern == "*" {
                return true;
            }
            if let Some(domain) = pattern.strip_prefix('.') {
                return hostname.ends_with(&pattern) || hostname == domain;
            }
            hostname == pattern || hostname.ends_with(&format!(".{pattern}"))
        })
}

// --- resolusi proxy ---

/// `getEnvProxyUrl` asal: NO_PROXY bypass, lalu env per protocol.
pub fn get_env_proxy_url(target_url: &str) -> Option<String> {
    let no_proxy = ["NO_PROXY", "no_proxy"]
        .iter()
        .find_map(|k| std::env::var(k).ok())
        .unwrap_or_default();
    if should_bypass_by_no_proxy(target_url, Some(&no_proxy)) {
        return None;
    }
    let protocol = url_protocol(target_url)?;
    let keys: &[&str] = if protocol == "https:" {
        &["HTTPS_PROXY", "https_proxy", "ALL_PROXY", "all_proxy"]
    } else {
        &["HTTP_PROXY", "http_proxy", "ALL_PROXY", "all_proxy"]
    };
    keys.iter()
        .find_map(|k| std::env::var(k).ok())
        .filter(|v| !v.trim().is_empty())
}

/// `normalizeProxyUrl` asal: biar "127.0.0.1:7890" jadi "http://127.0.0.1:7890".
pub fn normalize_proxy_url(proxy_url: Option<&str>) -> Option<String> {
    let normalized = normalize_string(proxy_url);
    if normalized.is_empty() {
        return None;
    }
    if normalized.contains("://") {
        Some(normalized)
    } else {
        Some(format!("http://{normalized}"))
    }
}

/// `resolveConnectionProxyUrl` asal: hanya proxyOptions; env tidak dibaca di sini.
pub fn resolve_connection_proxy_url(
    target_url: &str,
    proxy_options: Option<&ProxyOptions>,
) -> Option<String> {
    let opts = proxy_options?;
    if !opts.is_enabled() {
        return None;
    }
    let proxy_url_raw = normalize_string(opts.raw_url());
    if proxy_url_raw.is_empty() {
        return None;
    }
    let no_proxy = normalize_string(opts.raw_no_proxy());
    if !no_proxy.is_empty() && should_bypass_by_no_proxy(target_url, Some(&no_proxy)) {
        return None;
    }
    normalize_proxy_url(Some(&proxy_url_raw))
}

/// Resolusi penuh `proxyAwareFetch` asal: connection proxy menang, lalu env.
pub fn resolve_proxy_url(target_url: &str, proxy_options: Option<&ProxyOptions>) -> Option<String> {
    resolve_connection_proxy_url(target_url, proxy_options)
        .or_else(|| normalize_proxy_url(get_env_proxy_url(target_url).as_deref()))
}

// --- stale socket / TLS cert ---

/// `STRICT_SSL` env asal (`"true"`/`"1"`).
fn strict_ssl_env() -> bool {
    matches!(std::env::var("STRICT_SSL").as_deref(), Ok("true") | Ok("1"))
}

/// `isTlsCertError` asal atas string error: himpunan kode `TLS_CERT_ERRORS`
/// atau marker verifikasi cert umum dari rustls/reqwest.
pub fn is_tls_cert_error(error: &str) -> bool {
    let upper = error.to_uppercase();
    if TLS_CERT_ERRORS.iter().any(|code| upper.contains(code)) {
        return true;
    }
    let lower = error.to_lowercase();
    lower.contains("self-signed certificate")
        || lower.contains("certificate has expired")
        || lower.contains("unable to verify the first certificate")
        || lower.contains("certificate verify failed")
}

/// `isStaleSocketError` asal atas string error: AbortError/TLS bukan stale;
/// `NON_STALE_SOCKET_ERROR_CODES` bukan stale; `STALE_SOCKET_ERROR_CODES`
/// atau substring `STALE_SOCKET_ERROR_SUBSTRINGS` adalah stale.
pub fn is_stale_socket_error(error: &str) -> bool {
    let lower = error.to_lowercase();
    if lower.contains("aborterror") || is_tls_cert_error(error) {
        return false;
    }
    let upper = error.to_uppercase();
    if NON_STALE_SOCKET_ERROR_CODES.iter().any(|code| upper.contains(code)) {
        return false;
    }
    if STALE_SOCKET_ERROR_CODES.iter().any(|code| upper.contains(code)) {
        return true;
    }
    STALE_SOCKET_ERROR_SUBSTRINGS.iter().any(|sub| lower.contains(sub))
}

/// `isFreshSocketReplayEnabled` (runtimeConfig.js): env `FETCH_FRESH_RETRY`.
pub fn is_fresh_socket_replay_enabled() -> bool {
    let raw = std::env::var("FETCH_FRESH_RETRY").unwrap_or_default();
    !matches!(raw.trim().to_lowercase().as_str(), "off" | "0" | "false" | "no")
}

/// `resolveKeepAliveTimeouts` (runtimeConfig.js): env `FETCH_KEEPALIVE_TIMEOUT_MS`.
pub fn resolve_keep_alive_timeout_ms() -> u64 {
    std::env::var("FETCH_KEEPALIVE_TIMEOUT_MS")
        .ok()
        .and_then(|v| v.trim().parse::<u64>().ok())
        .filter(|n| *n > 0)
        .unwrap_or(DEFAULT_KEEPALIVE_TIMEOUT_MS)
}

// --- client cache (padanan dispatcher undici) ---

static CLIENT_CACHE: OnceLock<Mutex<HashMap<String, reqwest::Client>>> = OnceLock::new();

fn client_cache() -> &'static Mutex<HashMap<String, reqwest::Client>> {
    CLIENT_CACHE.get_or_init(|| Mutex::new(HashMap::new()))
}

/// `resetDirectDispatchersForTests` asal: kosongkan cache dispatcher/client.
pub fn reset_direct_dispatchers_for_tests() {
    if let Ok(mut guard) = client_cache().lock() {
        guard.clear();
    }
}

/// Client untuk (proxy, insecure, fresh) — dibuat sekali, di-cache per kunci
/// (origin: `proxyDispatchers`/`directDispatchers` dengan cap 20, evict oldest
/// = entri pertama; HashMap tidak menjamin urutan sisip, eviction mengambil
/// kunci arbitrer saat penuh — efek praktisnya sama: cache terbatas).
pub fn get_or_create_client(
    proxy_url: Option<&str>,
    insecure: bool,
    fresh: bool,
) -> Result<reqwest::Client, String> {
    get_or_create_client_inner(proxy_url, insecure, fresh, false)
}

/// Varian internal dengan `redirect_error`: client `Policy::none` adalah
/// entri cache terpisah (kunci menyertakan flag) agar client biasa tidak
/// pernah ikut kehilangan perilaku mengikuti redirect.
fn get_or_create_client_inner(
    proxy_url: Option<&str>,
    insecure: bool,
    fresh: bool,
    redirect_error: bool,
) -> Result<reqwest::Client, String> {
    let keep_alive_ms = if fresh {
        FRESH_RETRY_KEEPALIVE_TIMEOUT_MS
    } else {
        resolve_keep_alive_timeout_ms()
    };
    let key = format!(
        "{}::{}::{}::{}::{}",
        proxy_url.unwrap_or("direct"),
        if insecure { "insecure" } else { "secure" },
        if fresh { "fresh" } else { "pooled" },
        if redirect_error { "noredirect" } else { "redirect" },
        keep_alive_ms
    );
    if let Ok(guard) = client_cache().lock() {
        if let Some(client) = guard.get(&key) {
            return Ok(client.clone());
        }
    }
    let mut builder = reqwest::Client::builder()
        .pool_idle_timeout(Duration::from_millis(keep_alive_ms));
    if redirect_error {
        builder = builder.redirect(reqwest::redirect::Policy::none());
    }
    match proxy_url {
        Some(url) => {
            let proxy = reqwest::Proxy::all(url)
                .map_err(|e| format!("invalid proxy url {}: {e}", safe_proxy_host(url)))?;
            builder = builder.proxy(proxy);
        }
        // Tanpa proxy env -> direct eksplisit (default aman asal).
        None => builder = builder.no_proxy(),
    }
    if insecure {
        builder = builder.danger_accept_invalid_certs(true);
    }
    let client = builder
        .build()
        .map_err(|e| format!("failed to build http client: {e}"))?;
    if let Ok(mut guard) = client_cache().lock() {
        if guard.len() >= PROXY_DISPATCHERS_MAX_SIZE {
            if let Some(oldest) = guard.keys().next().cloned() {
                guard.remove(&oldest);
            }
        }
        guard.insert(key, client.clone());
    }
    Ok(client)
}

// --- fetch ---

async fn send_with_client(
    client: &reqwest::Client,
    url: &str,
    options: &ProxyAwareFetchOptions,
) -> Result<reqwest::Response, String> {
    let method = options.method.as_deref().unwrap_or("GET");
    let mut request = match method.to_uppercase().as_str() {
        "POST" => client.post(url),
        "PUT" => client.put(url),
        "PATCH" => client.patch(url),
        "DELETE" => client.delete(url),
        "HEAD" => client.head(url),
        _ => client.get(url),
    };
    if let Ok(map) = options.headers.to_header_map() {
        request = request.headers(map);
    }
    if let Some(body) = &options.body {
        request = request.body(body.clone());
    }
    let response = request
        .send()
        .await
        .map_err(|e| format!("upstream request failed: {e}"))?;
    // redirect:"error": 3xx+Location tidak pernah diteruskan ke pemanggil
    // (apalagi diikuti) — error konstan tanpa URL/status.
    if options.redirect_error
        && is_redirect_with_location(
            response.status().as_u16(),
            response.headers().contains_key(reqwest::header::LOCATION),
        )
    {
        return Err(REDIRECT_ERROR_MESSAGE.to_string());
    }
    Ok(response)
}

/// Jalur TLS-fallback + stale-replay asal (`fetchWithTlsFallback`):
/// TLS cert error (non-strict) -> client insecure; stale socket -> client fresh.
async fn fetch_with_tls_fallback(
    url: &str,
    options: &ProxyAwareFetchOptions,
    proxy_url: Option<&str>,
    force_fresh_socket: bool,
    strict_tls: bool,
) -> Result<reqwest::Response, String> {
    let client = get_or_create_client_inner(
        proxy_url,
        false,
        force_fresh_socket,
        options.redirect_error,
    )?;
    match send_with_client(&client, url, options).await {
        Ok(response) => Ok(response),
        Err(err) => {
            if !strict_tls && !strict_ssl_env() && is_tls_cert_error(&err) {
                // ponytail: fallback insecure in-memory untuk MITM corporate/antivirus (asal persis).
                tracing::warn!(target: "PROXY", "TLS cert verification failed, retrying with insecure TLS: {}", safe_target_host(url));
                let insecure_client = get_or_create_client_inner(
                    proxy_url,
                    true,
                    force_fresh_socket,
                    options.redirect_error,
                )?;
                return send_with_client(&insecure_client, url, options).await;
            }
            if !force_fresh_socket && is_fresh_socket_replay_enabled() && is_stale_socket_error(&err) {
                tracing::debug!(target: "FETCH", "stale keep-alive socket, retrying on fresh socket: {}", safe_target_host(url));
                return Box::pin(fetch_with_tls_fallback(url, options, proxy_url, true, strict_tls)).await;
            }
            Err(err)
        }
    }
}

/// Vercel relay asal: forward ke relay url dengan header relay target/path.
async fn fetch_via_vercel_relay(
    target_url: &str,
    relay_url: &str,
    options: &ProxyAwareFetchOptions,
) -> Result<reqwest::Response, String> {
    let (scheme, host_port) = split_url(target_url).unwrap_or_default();
    let path = target_url
        .split_once("://")
        .map(|(_, rest)| match rest.find('/') {
            Some(idx) => &rest[idx..],
            None => "/",
        })
        .unwrap_or("/");
    let mut headers = options.headers.clone();
    headers.set("x-relay-target", &format!("{scheme}://{host_port}"));
    headers.set("x-relay-path", path);
    let relay_options = ProxyAwareFetchOptions {
        headers,
        ..options.clone()
    };
    let client = get_or_create_client_inner(None, false, false, options.redirect_error)?;
    send_with_client(&client, relay_url, &relay_options).await
}

/// `proxyAwareFetch(url, options, proxyOptions)` asal — port kontrak inti.
/// ponytail: MITM DNS bypass + Claude CLI version refresh + adapter
/// `directFetch` dilewati (lihat header modul).
pub async fn proxy_aware_fetch(
    url: &str,
    options: &ProxyAwareFetchOptions,
    proxy_options: Option<&ProxyOptions>,
) -> Result<reqwest::Response, String> {
    // Vercel relay menang atas semua jalur proxy.
    if let Some(relay) = proxy_options
        .and_then(|o| o.vercel_relay_url.as_deref())
        .filter(|s| !s.trim().is_empty())
    {
        return fetch_via_vercel_relay(url, relay, options).await;
    }

    let proxy_url = resolve_proxy_url(url, proxy_options);
    let strict_proxy = proxy_options.map(|o| o.strict_proxy).unwrap_or(false);
    let force_fresh_socket = proxy_options.map(|o| o.force_fresh_socket).unwrap_or(false)
        || options.force_fresh_socket;
    let strict_tls = options.strict_tls;

    if let Some(proxy) = &proxy_url {
        tracing::debug!(target: "PROXY", "proxy routing {} via {}", safe_target_host(url), safe_proxy_host(proxy));
        match fetch_with_tls_fallback(url, options, Some(proxy), force_fresh_socket, strict_tls).await {
            Ok(response) => return Ok(response),
            Err(proxy_error) => {
                // Redirect ditolak: jangan wrap strict, jangan fallback
                // direct — request (body bertanda) tidak di-replay.
                if proxy_error == REDIRECT_ERROR_MESSAGE {
                    return Err(proxy_error);
                }
                if strict_proxy {
                    return Err(format!(
                        "[ProxyFetch] Proxy required but failed (strictProxy=true): {proxy_error}"
                    ));
                }
                tracing::warn!(target: "PROXY", "Proxy failed, falling back to direct: {proxy_error}");
                return fetch_with_tls_fallback(url, options, None, force_fresh_socket, strict_tls).await;
            }
        }
    }

    // Strict mode means "never leave over the direct IP" (#4333 origin):
    // proxy dimaksudkan tapi tidak ada yang ter-resolve -> tolak.
    let proxy_intended = proxy_options.map(|o| o.is_proxy_intended()).unwrap_or(false);
    if strict_proxy && proxy_intended {
        return Err("[ProxyFetch] Proxy required but none resolved (strictProxy=true)".to_string());
    }

    fetch_with_tls_fallback(url, options, None, force_fresh_socket, strict_tls).await
}

/// `patchedFetch` asal (= `proxyAwareFetch(url, options, null)`).
pub async fn patched_fetch(
    url: &str,
    options: &ProxyAwareFetchOptions,
) -> Result<reqwest::Response, String> {
    proxy_aware_fetch(url, options, None).await
}

pub fn module_name() -> &'static str {
    "open-sse/utils/proxyFetch.js"
}

#[cfg(test)]
mod redirect_error_tests {
    use super::*;

    #[test]
    fn redirect_error_classification_is_3xx_with_location_only() {
        assert!(is_redirect_with_location(301, true));
        assert!(is_redirect_with_location(302, true));
        assert!(is_redirect_with_location(303, true));
        assert!(is_redirect_with_location(307, true));
        assert!(is_redirect_with_location(308, true));
        assert!(!is_redirect_with_location(301, false));
        assert!(!is_redirect_with_location(200, true));
        assert!(!is_redirect_with_location(404, true));
        assert!(!is_redirect_with_location(500, true));
    }

    #[test]
    fn redirect_error_defaults_off_and_new_builder_set_it() {
        assert!(!ProxyAwareFetchOptions::default().redirect_error);
        assert!(!ProxyAwareFetchOptions::new(Headers::new(), None).redirect_error);
        let opts = ProxyAwareFetchOptions::new(Headers::new(), None).with_redirect_error(true);
        assert!(opts.redirect_error);
        // Pesan konstan values-free: tanpa URL/host apa pun.
        assert!(!REDIRECT_ERROR_MESSAGE.contains("://"));
        assert!(!REDIRECT_ERROR_MESSAGE.contains("amazonaws"));
    }
}
