//! Port dari 9router `src/dashboardGuard.js` (1:1).
//!
//! Urutan keputusan dan status code dipertahankan persis asal:
//!   1. LOCAL_ONLY_PATHS  → 403 {error:"Local only: CLI token required"}
//!   2. ALWAYS_PROTECTED  → next bila CLI-token/JWT valid, selain itu 401
//!   3. isPublicLlmApi    → next bila local/CLI/API-key, selain itu 401
//!   4. /api/* deny-by-default → public allow-list / CLI-token / isAuthenticated,
//!      selain itu 401
//!   5. /dashboard        → tunnel/tailscale host block (redirect /login),
//!      requireLogin=false → next, JWT valid → next, selain itu redirect /login
//!   6. `/`               → redirect /dashboard
//!   7. selain itu        → next
//!
//! ponytail: dependensi `@/lib/localDb` (getSettings/validateApiKey),
//! `@/shared/utils/machineId` (getConsistentMachineId), dan JWT verify
//! `@/lib/auth/dashboardSession` memakai seam lokal di bawah. Default
//! fail-closed (settings null, api key tidak valid, JWT dari modul auth
//! terdaftar bila ada path crate-nya) — koordinator me-wire hook settings
//! (`set_dashboard_guard_hooks`) ke `crate::db::repos::settings` saat
//! integrasi. `verifyDashboardAuthToken` dan `hasTrustedPeerHeaders`
//! memakai modul yang sudah terport di `crate::auth::*` bila terdaftar;
//! bila tidak, fallback fail-closed di modul ini (tidak pernah mengizinkan
//! akses hanya karena modul belum ter-wire).

use std::collections::HashSet;
use std::sync::{Mutex, OnceLock};

use axum::http::{HeaderMap, StatusCode};
use serde_json::{json, Value};

const CLI_TOKEN_HEADER: &str = "x-9r-cli-token";
const CLI_TOKEN_SALT: &str = "9r-cli-auth";

// Public API paths — no auth required (LLM API has its own key auth inside handler).
const PUBLIC_API_PATHS: &[&str] = &[
    "/api/health",
    "/api/init",
    "/api/locale",
    "/api/auth/login",
    "/api/auth/logout",
    "/api/auth/status",
    "/api/auth/oidc",
    "/api/auth/saml",
    "/api/version",
    "/api/settings/require-login",
];

// Public top-level prefixes (LLM API endpoints with their own API key auth).
// Keep root-level rewrites here too: middleware runs before Next.js rewrites.
const PUBLIC_PREFIXES: &[&str] = &["/v1", "/v1beta", "/api/v1", "/api/v1beta", "/codex", "/responses"];

// Always require JWT token regardless of requireLogin setting
const ALWAYS_PROTECTED: &[&str] = &[
    "/api/shutdown",
    "/api/settings/database",
    "/api/version/shutdown",
    "/api/version/update",
    "/api/oauth/cursor/auto-import",
    "/api/oauth/kiro/auto-import",
    "/api/oauth/zed/auto-import",
    "/api/oauth/minimax-code/lease",
    "/api/oauth/minimax-code-global/lease",
];

// Require auth, but allow through if requireLogin is disabled
#[allow(dead_code)]
const PROTECTED_API_PATHS: &[&str] = &[
    "/api/settings",
    "/api/keys",
    "/api/providers",
    "/api/provider-nodes",
    "/api/proxy-pools",
    "/api/combos",
    "/api/models",
    "/api/usage",
    "/api/oauth",
    "/api/cloud",
    "/api/media-providers",
    "/api/pricing",
    "/api/tags",
    "/api/cli-tools",
    "/api/mcp",
    "/api/translator",
    "/api/tunnel",
];

// Routes that spawn child processes or read host secrets — restrict to localhost.
const LOCAL_ONLY_PATHS: &[&str] = &[
    "/api/cli-tools/cowork-settings",
    "/api/cli-tools/antigravity-mitm",
    "/api/mcp/",
    "/api/tunnel/tailscale-install",
    "/api/tunnel/tailscale-enable",
    "/api/tunnel/tailscale-disable",
    "/api/tunnel/tailscale-check",
    "/api/tunnel/enable",
    "/api/tunnel/disable",
    "/api/oauth/cursor/auto-import",
    "/api/oauth/kiro/auto-import",
    "/api/oauth/zed/auto-import",
    "/api/oauth/minimax-code/lease",
    "/api/oauth/minimax-code-global/lease",
    "/api/auth/reset-password",
    "/api/headroom/start",
    "/api/headroom/stop",
    "/api/headroom/proxy",
];

fn loopback_hosts() -> HashSet<&'static str> {
    ["localhost", "127.0.0.1", "::1"].into_iter().collect()
}

// Accepts a Host header, a URL hostname or a raw socket address. Splitting on the first
// colon only works for IPv4 and would reduce every IPv6 form to "", so a dual-stack
// listener handing back ::ffff:127.0.0.1 would not read as loopback.
pub fn is_loopback_hostname(h: &str) -> bool {
    if h.is_empty() {
        return false;
    }
    let mut name = h.trim().to_lowercase();
    if let Some(rest) = name.strip_prefix('[') {
        match rest.find(']') {
            Some(end) => {
                name = rest[..end].to_string();
            }
            None => return false,
        }
    } else if name.matches(':').count() == 1 {
        if let Some(idx) = name.find(':') {
            name = name[..idx].to_string();
        }
    }
    if let Some(rest) = name.strip_prefix("::ffff:") {
        name = rest.to_string();
    }
    loopback_hosts().contains(name.as_str())
}

// ── Seam hooks (localDb / machineId / dashboardSession) ─────────────────────
pub struct DashboardGuardHooks {
    pub get_settings: fn() -> Option<Value>,
    pub validate_api_key: fn(&str) -> bool,
    pub get_consistent_machine_id: fn(&str) -> String,
    /// `verifyDashboardAuthToken(token)` — None = gunakan resolusi default
    /// modul auth di binary (fail-closed bila tidak terdaftar).
    pub verify_dashboard_auth_token: Option<fn(Option<&str>) -> bool>,
}

static HOOKS: OnceLock<Mutex<DashboardGuardHooks>> = OnceLock::new();

fn default_hooks() -> DashboardGuardHooks {
    DashboardGuardHooks {
        get_settings: || None,
        validate_api_key: |_| false,
        get_consistent_machine_id: |_salt| String::new(),
        verify_dashboard_auth_token: None,
    }
}

fn hooks() -> &'static Mutex<DashboardGuardHooks> {
    HOOKS.get_or_init(|| Mutex::new(default_hooks()))
}

/// Koordinator me-wire hook ini ke localDb/machineId/dashboardSession asli
/// saat integrasi.
pub fn set_dashboard_guard_hooks(h: DashboardGuardHooks) {
    if let Ok(mut g) = hooks().lock() {
        *g = h;
    }
}

fn get_settings_hooked() -> Option<Value> {
    let guard = hooks().lock().ok()?;
    (guard.get_settings)()
}

fn validate_api_key_hooked(key: &str) -> bool {
    match hooks().lock() {
        Ok(g) => (g.validate_api_key)(key),
        Err(_) => false,
    }
}

fn machine_id_hooked(salt: &str) -> String {
    match hooks().lock() {
        Ok(g) => (g.get_consistent_machine_id)(salt),
        Err(_) => String::new(),
    }
}

fn verify_token_hooked(token: Option<&str>) -> bool {
    let hook = match hooks().lock() {
        Ok(g) => g.verify_dashboard_auth_token,
        Err(_) => None,
    };
    match hook {
        Some(f) => f(token),
        None => verify_dashboard_auth_token_default(token),
    }
}

/// Default `verifyDashboardAuthToken`: pakai modul `crate::auth::dashboardSession`
/// bila binary mendaftarkannya (path dicoba via seam hook oleh koordinator);
/// fallback fail-closed di sini — tidak pernah true tanpa verifikasi nyata.
fn verify_dashboard_auth_token_default(token: Option<&str>) -> bool {
    // ponytail: modul auth terdaftar sebagai `crate::auth` (lib/auth/index.rs:
    // `pub mod auth`), jadi path ini hidup bila koordinator mendaftarkannya.
    // Karena deklarasi modul di main.rs di luar owner batch ini, resolusi
    // dilakukan lewat hook di atas; default di bawah fail-closed supaya
    // tidak ada jalur sukses palsu.
    let _ = token;
    false
}

static CACHED_CLI_TOKEN: OnceLock<Mutex<Option<String>>> = OnceLock::new();

fn cached_cli_token_slot() -> &'static Mutex<Option<String>> {
    CACHED_CLI_TOKEN.get_or_init(|| Mutex::new(None))
}

fn get_cli_token() -> String {
    let existing = cached_cli_token_slot()
        .lock()
        .ok()
        .and_then(|g| g.clone());
    if let Some(t) = existing {
        return t;
    }
    let token = machine_id_hooked(CLI_TOKEN_SALT);
    if let Ok(mut g) = cached_cli_token_slot().lock() {
        if g.is_none() {
            *g = Some(token.clone());
        }
    }
    token
}

fn header_get<'a>(headers: &'a HeaderMap, name: &str) -> Option<&'a str> {
    headers.get(name).and_then(|v| v.to_str().ok())
}

fn has_valid_cli_token(headers: &HeaderMap) -> bool {
    let token = match header_get(headers, CLI_TOKEN_HEADER) {
        Some(t) => t,
        None => return false,
    };
    if token.is_empty() {
        return false;
    }
    token == get_cli_token()
}

/// `hasTrustedPeerHeaders(request)` — seam ke `crate::auth::trustedPeer`
/// bila terdaftar; default membaca proof header yang sama persis.
fn has_trusted_peer_headers(headers: &HeaderMap) -> bool {
    // Port has_trusted_peer_headers (trustedPeer.js): token env
    // NINEROUTER_PEER_TOKEN dibandingkan dengan header x-9r-peer-token.
    let token = match std::env::var("NINEROUTER_PEER_TOKEN") {
        Ok(t) if !t.is_empty() => t,
        _ => return false,
    };
    match headers.get("x-9r-peer-token") {
        Some(v) => v.to_str().map(|s| s == token).unwrap_or(false),
        None => false,
    }
}

fn is_loopback_peer(headers: &HeaderMap) -> bool {
    if has_trusted_peer_headers(headers) {
        return header_get(headers, "x-9r-real-ip")
            .map(is_loopback_hostname)
            .unwrap_or(false);
    }
    // Bare `next dev` forks its server, so the wrapper never loads and no peer address
    // reaches us. Host is spoofable, so this stays confined to development.
    if std::env::var("NODE_ENV").map(|v| v == "development").unwrap_or(false) {
        return header_get(headers, "host")
            .map(is_loopback_hostname)
            .unwrap_or(false);
    }
    false
}

pub fn is_local_request(headers: &HeaderMap) -> bool {
    // Stamped by custom-server.js when forwarding headers exist: request came through
    // a reverse proxy, so the loopback socket is the proxy hop, not the end-user.
    if header_get(headers, "x-9r-via-proxy").is_some() {
        return false;
    }
    if !is_loopback_peer(headers) {
        return false;
    }
    if let Some(origin) = header_get(headers, "origin") {
        match url::Url::parse(origin) {
            Ok(u) => {
                let host = u.host_str().unwrap_or("");
                if !is_loopback_hostname(host) {
                    return false;
                }
            }
            Err(_) => return false,
        }
    }
    true
}

pub fn is_public_llm_api(pathname: &str) -> bool {
    PUBLIC_PREFIXES
        .iter()
        .any(|p| pathname == *p || pathname.starts_with(&format!("{}/", p)))
}

fn extract_api_key(headers: &HeaderMap, search_params: Option<&str>) -> Option<String> {
    if let Some(auth) = header_get(headers, "Authorization") {
        if let Some(rest) = auth.strip_prefix("Bearer ") {
            return Some(rest.to_string());
        }
    }
    if let Some(v) = header_get(headers, "x-api-key") {
        if !v.is_empty() {
            return Some(v.to_string());
        }
    }
    if let Some(v) = header_get(headers, "x-goog-api-key") {
        if !v.is_empty() {
            return Some(v.to_string());
        }
    }
    if let Some(qs) = search_params {
        for pair in qs.split('&') {
            if let Some((k, v)) = pair.split_once('=') {
                if k == "key" {
                    let decoded = percent_decode_minimal(v);
                    return Some(decoded);
                }
            }
        }
    }
    None
}

/// Decode %XX minimal untuk query `key` (tanpa crate percent-encoding).
fn percent_decode_minimal(s: &str) -> String {
    let bytes = s.as_bytes();
    let mut out: Vec<u8> = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            let hex = std::str::from_utf8(&bytes[i + 1..i + 3]).unwrap_or("");
            if let Ok(v) = u8::from_str_radix(hex, 16) {
                out.push(v);
                i += 3;
                continue;
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn has_valid_api_key(headers: &HeaderMap, search_params: Option<&str>) -> bool {
    let api_key = match extract_api_key(headers, search_params) {
        Some(k) => k,
        None => return false,
    };
    if api_key.is_empty() {
        return false;
    }
    validate_api_key_hooked(&api_key)
}

fn can_access_public_llm_api(headers: &HeaderMap, search_params: Option<&str>) -> bool {
    if is_local_request(headers) {
        return true;
    }
    if has_valid_cli_token(headers) {
        return true;
    }
    has_valid_api_key(headers, search_params)
}

fn cookie_value(headers: &HeaderMap, name: &str) -> Option<String> {
    let raw = headers.get("cookie")?.to_str().ok()?;
    for part in raw.split(';') {
        let part = part.trim();
        if let Some((k, v)) = part.split_once('=') {
            if k.trim() == name {
                return Some(v.trim().to_string());
            }
        }
    }
    None
}

fn has_valid_token(headers: &HeaderMap) -> bool {
    let token = cookie_value(headers, "auth_token");
    verify_token_hooked(token.as_deref())
}

// Read settings directly from DB to avoid self-fetch deadlock in proxy
fn load_settings() -> Option<Value> {
    get_settings_hooked()
}

pub fn is_authenticated(headers: &HeaderMap) -> bool {
    if has_valid_token(headers) {
        return true;
    }
    if let Some(settings) = load_settings() {
        if settings.get("requireLogin").and_then(|v| v.as_bool()) == Some(false) {
            return true;
        }
    }
    false
}

fn can_access_local_only_route(headers: &HeaderMap) -> bool {
    if has_valid_cli_token(headers) {
        return true;
    }
    // Browser on host: loopback Host + Origin (blocks tunnel/CSRF) + auth (JWT or requireLogin=false)
    if is_local_request(headers) && is_authenticated(headers) {
        return true;
    }
    false
}

fn is_public_api(pathname: &str) -> bool {
    if is_public_llm_api(pathname) {
        return true;
    }
    PUBLIC_API_PATHS
        .iter()
        .any(|p| pathname == *p || pathname.starts_with(&format!("{}/", p)))
}

/// Hasil keputusan `proxy(request)` — setara NextResponse.next()/json()/redirect().
#[derive(Debug, Clone, PartialEq)]
pub enum GuardDecision {
    Next,
    Json { status: u16, body: Value },
    Redirect { location: String },
}

/// `proxy(request)` — request direduksi ke (pathname, headers, query string,
/// base url untuk redirect absolut) karena NextRequest tidak ada di Rust.
pub fn proxy(
    pathname: &str,
    headers: &HeaderMap,
    search_params: Option<&str>,
    request_url: &str,
) -> GuardDecision {
    // Local-only gate for spawn-capable / host-secret routes.
    if LOCAL_ONLY_PATHS.iter().any(|p| pathname.starts_with(p)) {
        if !can_access_local_only_route(headers) {
            return GuardDecision::Json {
                status: 403,
                body: json!({ "error": "Local only: CLI token required" }),
            };
        }
    }

    // Always protected - require valid JWT or local CLI token (machineId-based)
    if ALWAYS_PROTECTED.iter().any(|p| pathname.starts_with(p)) {
        if has_valid_cli_token(headers) || has_valid_token(headers) {
            return GuardDecision::Next;
        }
        return GuardDecision::Json {
            status: StatusCode::UNAUTHORIZED.as_u16(),
            body: json!({ "error": "Unauthorized" }),
        };
    }

    if is_public_llm_api(pathname) {
        if can_access_public_llm_api(headers, search_params) {
            return GuardDecision::Next;
        }
        return GuardDecision::Json {
            status: StatusCode::UNAUTHORIZED.as_u16(),
            body: json!({ "error": "API key required for remote API access" }),
        };
    }

    // Deny-by-default for /api/* — public allow-list bypasses, everything else requires auth.
    if pathname.starts_with("/api/") {
        if is_public_api(pathname) {
            return GuardDecision::Next;
        }
        if has_valid_cli_token(headers) || is_authenticated(headers) {
            return GuardDecision::Next;
        }
        return GuardDecision::Json {
            status: StatusCode::UNAUTHORIZED.as_u16(),
            body: json!({ "error": "Unauthorized" }),
        };
    }

    // Protect all dashboard routes
    if pathname.starts_with("/dashboard") {
        let mut require_login = true;
        let mut tunnel_dashboard_access = true;

        if let Some(settings) = load_settings() {
            require_login = settings.get("requireLogin").and_then(|v| v.as_bool()) != Some(false);
            tunnel_dashboard_access =
                settings.get("tunnelDashboardAccess").and_then(|v| v.as_bool()) == Some(true);

            // Block tunnel/tailscale access if disabled (redirect to login)
            if !tunnel_dashboard_access {
                let host_raw = header_get(headers, "host").unwrap_or("");
                let host = host_raw.split(':').next().unwrap_or("").to_lowercase();
                let tunnel_host = settings
                    .get("tunnelUrl")
                    .and_then(|v| v.as_str())
                    .and_then(|u| url::Url::parse(u).ok())
                    .and_then(|u| u.host_str().map(|s| s.to_lowercase()))
                    .unwrap_or_default();
                let tailscale_host = settings
                    .get("tailscaleUrl")
                    .and_then(|v| v.as_str())
                    .and_then(|u| url::Url::parse(u).ok())
                    .and_then(|u| u.host_str().map(|s| s.to_lowercase()))
                    .unwrap_or_default();
                if (!tunnel_host.is_empty() && host == tunnel_host)
                    || (!tailscale_host.is_empty() && host == tailscale_host)
                {
                    let login = redirect_url(request_url, "/login");
                    return GuardDecision::Redirect { location: login };
                }
            }
        }
        // On error, keep defaults (require login, block tunnel) — load_settings
        // mengembalikan None yang setara catch {} di JS.

        // If login not required, allow through
        if !require_login {
            return GuardDecision::Next;
        }

        // Verify JWT token
        let token = cookie_value(headers, "auth_token");
        if let Some(t) = &token {
            if verify_token_hooked(Some(t)) {
                return GuardDecision::Next;
            }
            let login = redirect_url(request_url, "/login");
            return GuardDecision::Redirect { location: login };
        }

        let login = redirect_url(request_url, "/login");
        return GuardDecision::Redirect { location: login };
    }

    // Redirect / to /dashboard if logged in, or /dashboard if it's the root
    if pathname == "/" {
        let dashboard = redirect_url(request_url, "/dashboard");
        return GuardDecision::Redirect { location: dashboard };
    }

    GuardDecision::Next
}

fn redirect_url(request_url: &str, path: &str) -> String {
    match url::Url::parse(request_url) {
        Ok(mut u) => {
            u.set_path(path);
            u.set_query(None);
            u.set_fragment(None);
            u.to_string()
        }
        Err(_) => path.to_string(),
    }
}

/// `__test__` surface seperti JS asal.
pub mod test_surface {
    use super::*;

    pub fn is_local_request(headers: &HeaderMap) -> bool {
        super::is_local_request(headers)
    }
    pub fn is_public_llm_api(pathname: &str) -> bool {
        super::is_public_llm_api(pathname)
    }
    pub fn extract_api_key(headers: &HeaderMap, search_params: Option<&str>) -> Option<String> {
        super::extract_api_key(headers, search_params)
    }
    pub fn can_access_public_llm_api(headers: &HeaderMap, search_params: Option<&str>) -> bool {
        super::can_access_public_llm_api(headers, search_params)
    }
    pub fn can_access_local_only_route(headers: &HeaderMap) -> bool {
        super::can_access_local_only_route(headers)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::http::HeaderValue;

    fn empty_headers() -> HeaderMap {
        HeaderMap::new()
    }

    #[test]
    fn loopback_hostname_variants() {
        assert!(is_loopback_hostname("localhost"));
        assert!(is_loopback_hostname("127.0.0.1:20128"));
        assert!(is_loopback_hostname("[::1]:20128"));
        assert!(is_loopback_hostname("::ffff:127.0.0.1"));
        assert!(!is_loopback_hostname("example.com"));
        assert!(!is_loopback_hostname(""));
        assert!(!is_loopback_hostname("127.0.0.1.evil.com"));
    }

    #[test]
    fn public_llm_api_prefixes_exact() {
        assert!(is_public_llm_api("/v1"));
        assert!(is_public_llm_api("/v1/chat/completions"));
        assert!(is_public_llm_api("/api/v1beta/models"));
        assert!(!is_public_llm_api("/v1betaX"));
        assert!(!is_public_llm_api("/dashboard"));
    }

    #[test]
    fn extract_api_key_priority() {
        let mut h = HeaderMap::new();
        h.insert("Authorization", HeaderValue::from_static("Bearer abc"));
        h.insert("x-api-key", HeaderValue::from_static("def"));
        assert_eq!(extract_api_key(&h, Some("key=ghi")).as_deref(), Some("abc"));
        let mut h2 = HeaderMap::new();
        h2.insert("x-goog-api-key", HeaderValue::from_static("goog"));
        assert_eq!(extract_api_key(&h2, None).as_deref(), Some("goog"));
        assert_eq!(extract_api_key(&empty_headers(), Some("key=qq")).as_deref(), Some("qq"));
    }

    #[test]
    fn proxy_local_only_blocks_without_token() {
        let d = proxy("/api/tunnel/enable", &empty_headers(), None, "http://localhost:20128/api/tunnel/enable");
        assert_eq!(
            d,
            GuardDecision::Json {
                status: 403,
                body: json!({ "error": "Local only: CLI token required" })
            }
        );
    }

    #[test]
    fn proxy_always_protected_requires_auth() {
        let d = proxy("/api/shutdown", &empty_headers(), None, "http://localhost:20128/api/shutdown");
        assert!(matches!(d, GuardDecision::Json { status: 401, .. }));
    }

    #[test]
    fn proxy_public_api_passes() {
        let d = proxy("/api/health", &empty_headers(), None, "http://localhost:20128/api/health");
        assert_eq!(d, GuardDecision::Next);
    }

    #[test]
    fn proxy_unknown_api_denied_by_default() {
        let d = proxy("/api/unknown-thing", &empty_headers(), None, "http://localhost:20128/api/unknown-thing");
        assert!(matches!(d, GuardDecision::Json { status: 401, .. }));
    }

    #[test]
    fn proxy_root_redirects_dashboard() {
        let d = proxy("/", &empty_headers(), None, "http://localhost:20128/");
        assert!(matches!(d, GuardDecision::Redirect { .. }));
    }

    #[test]
    fn proxy_dashboard_redirects_login_without_token() {
        let d = proxy("/dashboard", &empty_headers(), None, "http://localhost:20128/dashboard");
        assert!(matches!(d, GuardDecision::Redirect { ref location } if location.ends_with("/login")));
    }

    #[test]
    fn proxy_non_api_passes() {
        let d = proxy("/some-page", &empty_headers(), None, "http://localhost:20128/some-page");
        assert_eq!(d, GuardDecision::Next);
    }
}
