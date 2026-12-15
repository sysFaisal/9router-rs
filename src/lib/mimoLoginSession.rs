//! Port dari 9router `src/lib/mimoLoginSession.js` (1:1).
//!
//! Server-side Xiaomi account session login (mimics MiMo Desktop's login surface).
//!
//! ponytail: seam di luar owner —
//! - `open-sse/shared/mimoAccount.js` (`getMimoAccountCookie`) adalah worker
//!   lain. Di Rust, hook bawaan `ensure_service_session`
//!   (`real_service_exchange_hook` di bawah) memanggil exchange asli
//!   `crate::open_sse_executors::mimo_account::exchange_pass_token_for_service_cookie`
//!   — padanan dynamic import JS di `ensureServiceSession`. Override lewat
//!   `set_service_exchange_hook` (di-wire `main.rs`) tetap menang bila
//!   terdaftar. Kegagalan exchange tetap jujur `false` + backoff 60s persis
//!   JS; TIDAK PERNAH mengklaim sukses palsu.
//! - `socks-proxy-agent` (undici/http module) tidak ada padanannya di Cargo.toml;
//!   `login_fetch` memakai reqwest (socks feature sudah aktif) untuk semua
//!   proxy socks/http — semantik egress sama, tanpa crate baru.
//! - Response/Request Web API direduksi ke `(status, headers, body)` tuples
//!   karena tidak ada Fetch API di Rust. Urutan logika, nama cookie, TTL,
//!   dan string error dipertahankan persis.

use std::collections::HashMap;
use std::io::Write;
use std::sync::{Mutex, OnceLock};

use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use base64::Engine;
use serde_json::{json, Value};
use url::Url;

pub const ACCOUNT_HOST: &str = "account.xiaomi.com";
pub const SESSION_COOKIE: &str = "9r_mimo_login";
pub const SESSION_TTL_MS: i64 = 15 * 60 * 1000;
const API_UA: &str =
    "miNative PC/Normal Windows_NT/10.0.19045 SDKV/1.0.0 DEVT/PC DEVS/Windows APP/miaccount_desktop APPV/0.1.0";
// ponytail: SSO_UA ("MiClaw/1.0") dideklarasikan di JS asal tetapi tidak
// dipakai di file itu; dipertahankan sebagai konstanta untuk parity.
#[allow(dead_code)]
const SSO_UA: &str = "MiClaw/1.0";
const BROWSER_UA: &str =
    "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/120.0.0.0 Safari/537.36";

// Paths that belong to the 9router app itself — never proxy these upstream,
// even while a login session is active. Everything else is fair game.
const APP_PREFIXES: &[&str] = &[
    "/_next/", "/api/", "/dashboard", "/v1/", "/v1beta/", "/login", "/landing",
    "/__mimo_login/", "/i18n/", "/icons/", "/providers/",
];
const APP_FILES: &[&str] = &[
    "/favicon.svg", "/favicon.ico", "/file.svg", "/globe.svg", "/next.svg", "/vercel.svg",
    "/window.svg", "/sw.js", "/robots.txt", "/manifest.webmanifest",
];

fn app_path_matches(pathname: &str) -> bool {
    if APP_FILES.contains(&pathname) {
        return true;
    }
    APP_PREFIXES.iter().any(|p| {
        if pathname == *p {
            return true;
        }
        let prefix = if p.ends_with('/') {
            p.to_string()
        } else {
            format!("{}/", p)
        };
        pathname.starts_with(&prefix)
    })
}

pub fn mimo_bases() -> HashMap<&'static str, &'static str> {
    let mut m = HashMap::new();
    m.insert("cn", "https://mimo-server-cn.xiaomimimo.com");
    m.insert("sgp", "https://mimo-server-sgp.xiaomimimo.com");
    m.insert("ams", "https://mimo-server-ams.xiaomimimo.com");
    m.insert("ru", "https://mimo-server-ru.xiaomimimo.com");
    m.insert("in", "https://mimo-server-in.xiaomimimo.com");
    m
}

// Unknown/absent region falls back to SGP (the international/open cluster).
pub const DEFAULT_REGION: &str = "sgp";

// passToken-prefix -> last failure ts (60s backoff for the service exchange)
static EXCHANGE_BACKOFF: OnceLock<Mutex<HashMap<String, i64>>> = OnceLock::new();

fn exchange_backoff_slot() -> &'static Mutex<HashMap<String, i64>> {
    EXCHANGE_BACKOFF.get_or_init(|| Mutex::new(HashMap::new()))
}

pub fn resolve_mimo_region_base(region: &str) -> String {
    let r = region.to_lowercase();
    let bases = mimo_bases();
    bases
        .get(r.as_str())
        .map(|s| s.to_string())
        .unwrap_or_else(|| bases[DEFAULT_REGION].to_string())
}

fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

/// Browser-facing origin for this request. Prefer the Host header.
/// JS: `originOf(request)` membaca nextUrl.protocol/host/headers.
/// Rust: (protocol, host_header, next_origin) diteruskan pemanggil.
pub fn origin_of(protocol: Option<&str>, host_header: Option<&str>, next_origin: Option<&str>) -> String {
    let proto = protocol.unwrap_or("http");
    let host = host_header.unwrap_or("");
    if !host.is_empty() {
        return format!("{}//{}", proto, host);
    }
    match next_origin {
        Some(o) if !o.is_empty() => o.to_string(),
        _ => "http://localhost:20131".to_string(),
    }
}

/// Cookie jar entry: "name|domain|path" -> { name, value, domain, path }
#[derive(Clone, Debug, PartialEq)]
pub struct JarCookie {
    pub name: String,
    pub value: String,
    pub domain: String,
    pub path: String,
}

#[derive(Clone, Debug)]
pub struct MimoSession {
    pub state: String,
    pub region: String,
    pub proxy_url: Option<String>,
    pub jar: HashMap<String, JarCookie>,
    pub status: String,
    pub created_at: i64,
    pub upstream_base: String,
}

/// `beginSession(region)`.
pub fn begin_session(region: &str) -> MimoSession {
    let normalized = region.to_lowercase();
    let bases = mimo_bases();
    MimoSession {
        state: uuid::Uuid::new_v4().to_string(),
        region: if bases.contains_key(normalized.as_str()) {
            normalized.clone()
        } else {
            DEFAULT_REGION.to_string()
        },
        proxy_url: None, // resolved by the start route (env | local-probe for sgp | null)
        jar: HashMap::new(),
        status: "pending".to_string(),
        created_at: now_ms(),
        upstream_base: resolve_mimo_region_base(region),
    }
}

const KEEP_ON_OVERFLOW_NAMES: &[&str] = &["passToken", "userId", "cUserId", "serviceToken", "deviceId"];

fn keep_on_overflow(name: &str) -> bool {
    if KEEP_ON_OVERFLOW_NAMES.contains(&name) {
        return true;
    }
    name.ends_with("_serviceToken") || name.ends_with("_ph") || name.ends_with("_slh")
}

// Browser hard limit for one cookie value is 4096 bytes. base64url inflates
// ~1.34x, so the JSON payload must stay under ~2800 to be safe.
const COOKIE_JSON_BUDGET: usize = 2800;

pub fn encode_session_cookie(sess: &MimoSession) -> String {
    let entries: Vec<Vec<String>> = sess
        .jar
        .values()
        .map(|c| {
            vec![
                c.name.clone(),
                c.value.clone(),
                c.domain.clone(),
                c.path.clone(),
            ]
        })
        .collect();
    let base = json!({
        "s": sess.state,
        "r": sess.region,
        "t": sess.created_at,
        "p": sess.proxy_url.clone().unwrap_or_default(),
    });
    let mut payload_obj = base.clone();
    payload_obj["j"] = json!(entries);
    let mut payload = serde_json::to_string(&payload_obj).unwrap_or_default();
    if payload.len() > COOKIE_JSON_BUDGET {
        // Cookie budget: drop everything but identity/session essentials.
        let kept: Vec<Vec<String>> = entries
            .into_iter()
            .filter(|e| keep_on_overflow(&e[0]))
            .collect();
        payload_obj["j"] = json!(kept);
        payload = serde_json::to_string(&payload_obj).unwrap_or_default();
    }
    format!("v2.{}", b64url_encode(&payload))
}

pub fn decode_session_cookie(value: &str) -> Option<MimoSession> {
    if value.is_empty() {
        return None;
    }
    let payload: Value = if let Some(rest) = value.strip_prefix("v2.") {
        serde_json::from_str(&b64url_decode(rest)?).ok()?
    } else if let Some(rest) = value.strip_prefix("v1.") {
        serde_json::from_str(&percent_decode(rest)).ok()?
    } else {
        return None;
    };
    let t = payload.get("t")?.as_i64()?;
    if now_ms() - t > SESSION_TTL_MS {
        return None;
    }
    let mut jar: HashMap<String, JarCookie> = HashMap::new();
    if let Some(arr) = payload.get("j").and_then(|v| v.as_array()) {
        for raw in arr {
            let parts: Vec<&str> = match raw.as_array() {
                Some(a) if a.len() >= 4 => a.iter().filter_map(|v| v.as_str()).collect(),
                _ => continue,
            };
            if parts.len() < 4 {
                continue;
            }
            let (name, val, domain, path) = (parts[0], parts[1], parts[2], parts[3]);
            jar.insert(
                format!("{}|{}|{}", name, domain, path),
                JarCookie {
                    name: name.to_string(),
                    value: val.to_string(),
                    domain: domain.to_string(),
                    path: path.to_string(),
                },
            );
        }
    }
    let region_raw = payload.get("r").and_then(|v| v.as_str()).unwrap_or(DEFAULT_REGION);
    let bases = mimo_bases();
    let region = if bases.contains_key(region_raw) {
        region_raw.to_string()
    } else {
        DEFAULT_REGION.to_string()
    };
    let proxy_url = payload
        .get("p")
        .and_then(|v| v.as_str())
        .filter(|s| !s.is_empty())
        .map(|s| s.to_string());
    Some(MimoSession {
        state: payload.get("s").and_then(|v| v.as_str()).unwrap_or("").to_string(),
        region,
        proxy_url,
        jar,
        status: "pending".to_string(),
        created_at: t,
        upstream_base: resolve_mimo_region_base(region_raw),
    })
}

/// Read the session straight from an incoming request (any runtime).
/// JS membaca cookie `9r_mimo_login` dari request.cookies / header Cookie.
pub fn session_from_cookie_header(cookie_header: Option<&str>) -> Option<MimoSession> {
    let raw = parse_cookie_header(cookie_header).and_then(|m| m.get(SESSION_COOKIE).cloned());
    decode_session_cookie(raw.as_deref().unwrap_or(""))
}

fn parse_cookie_header(header: Option<&str>) -> Option<HashMap<String, String>> {
    let header = header?;
    let mut out: HashMap<String, String> = HashMap::new();
    for part in header.split(';') {
        if let Some(idx) = part.find('=') {
            out.insert(
                part[..idx].trim().to_string(),
                part[idx + 1..].trim().to_string(),
            );
        }
    }
    Some(out)
}

/// Append the re-encoded session to any Response (proxy writes go through here).
/// Mengembalikan nilai header `Set-Cookie` persis bentuk JS asal.
pub fn session_cookie_header_value(sess: &MimoSession) -> String {
    format!(
        "{}={}; Path=/; HttpOnly; SameSite=Lax; Max-Age={}",
        SESSION_COOKIE,
        encode_session_cookie(sess),
        SESSION_TTL_MS / 1000
    )
}

pub fn cleared_session_cookie() -> String {
    format!("{}=; Path=/; HttpOnly; SameSite=Lax; Max-Age=0", SESSION_COOKIE)
}

/// `attachSessionCookie(response, sess)` di JS membuat Response baru dengan
/// header Set-Cookie tambahan. Di Rust: append ke HeaderMap yang diberikan.
pub fn attach_session_cookie(headers: &mut axum::http::HeaderMap, sess: &MimoSession) {
    if let Ok(v) = axum::http::HeaderValue::from_str(&session_cookie_header_value(sess)) {
        headers.append("set-cookie", v);
    }
}

// ---------- cookie jar (server-side) ----------

fn jar_key(c: &JarCookie) -> String {
    format!("{}|{}|{}", c.name, c.domain, c.path)
}

fn domain_match(cookie_domain: &str, host: &str) -> bool {
    let d = cookie_domain.trim_start_matches('.').to_lowercase();
    let h = host.to_lowercase();
    h == d || h.ends_with(&format!(".{}", d))
}

/// Parse one Set-Cookie header value. Returns (cookie, expired) or None.
pub fn parse_set_cookie(raw: &str, request_url: &str) -> Option<(JarCookie, bool)> {
    if raw.is_empty() {
        return None;
    }
    let parts: Vec<&str> = raw.split(';').collect();
    let first = parts[0].trim();
    let eq = first.find('=')?;
    let name = first[..eq].trim().to_string();
    let value = first[eq + 1..].trim().to_string();
    let url = Url::parse(request_url).ok()?;
    let host = url.host_str().unwrap_or("").to_string();
    let pathname = url.path();
    let default_path = {
        let idx = pathname.rfind('/').map(|i| i + 1).unwrap_or(0);
        let p = &pathname[..idx];
        if p.is_empty() {
            "/".to_string()
        } else {
            p.to_string()
        }
    };
    let mut cookie = JarCookie {
        name,
        value: value.clone(),
        domain: host,
        path: default_path,
    };
    let mut expired = value == "EXPIRED";
    for f in parts.iter().skip(1) {
        let f = f.trim();
        let (k, v) = match f.find('=') {
            Some(i) => (f[..i].trim().to_lowercase(), f[i + 1..].trim()),
            None => (f.to_lowercase(), ""),
        };
        match k.as_str() {
            "domain" if !v.is_empty() => {
                cookie.domain = v.trim_start_matches('.').to_string();
            }
            "path" if !v.is_empty() => {
                cookie.path = v.to_string();
            }
            "expires" => {
                if v.to_lowercase().contains("expired") {
                    expired = true;
                } else if let Some(t) = parse_http_date(v) {
                    if t <= now_ms() {
                        expired = true;
                    }
                }
            }
            "max-age" => {
                if let Ok(n) = v.parse::<i64>() {
                    if n <= 0 {
                        expired = true;
                    }
                }
            }
            _ => {}
        }
    }
    Some((cookie, expired))
}

/// Parse tanggal HTTP (RFC 1123 / RFC 850 / asctime) tanpa crate chrono format macro punah.
fn parse_http_date(s: &str) -> Option<i64> {
    // JS: Date.parse(v). Format umum Set-Cookie: "Wed, 21 Oct 2015 07:28:00 GMT".
    let cleaned = s.trim();
    // Coba format IMF-fixdate via split manual.
    let parts: Vec<&str> = cleaned.split_whitespace().collect();
    if parts.len() >= 5 {
        // [Wed,] 21 Oct 2015 07:28:00 GMT
        let day: i64 = parts[parts.len() - 4].parse().ok()?;
        let mon_s = parts[parts.len() - 3];
        let year: i64 = parts[parts.len() - 2].parse().ok()?;
        let time_s = parts[parts.len() - 1];
        let month = month_number(mon_s)?;
        let (hh, mm, ss) = parse_hms(time_s)?;
        return Some(days_from_civil(year, month, day) * 86_400_000 + (hh * 3600 + mm * 60 + ss) * 1000);
    }
    None
}

fn month_number(s: &str) -> Option<u32> {
    match &s[..3.min(s.len())] {
        "Jan" => Some(1),
        "Feb" => Some(2),
        "Mar" => Some(3),
        "Apr" => Some(4),
        "May" => Some(5),
        "Jun" => Some(6),
        "Jul" => Some(7),
        "Aug" => Some(8),
        "Sep" => Some(9),
        "Oct" => Some(10),
        "Nov" => Some(11),
        "Dec" => Some(12),
        _ => None,
    }
}

fn parse_hms(s: &str) -> Option<(i64, i64, i64)> {
    let p: Vec<&str> = s.split(':').collect();
    if p.len() != 3 {
        return None;
    }
    Some((
        p[0].parse().ok()?,
        p[1].parse().ok()?,
        p[2].parse().ok()?,
    ))
}

/// Hari sejak epoch untuk tanggal sipil (algoritma Howard Hinnant).
fn days_from_civil(y: i64, m: u32, d: i64) -> i64 {
    let y_adj = if m <= 2 { y - 1 } else { y };
    let era = if y_adj >= 0 { y_adj } else { y_adj - 399 } / 400;
    let yoe = y_adj - era * 400;
    let mp = ((m as i64) + 9) % 12;
    let doy = (153 * mp + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146097 + doe - 719468
}

/// `absorbSetCookies(sess, res, requestUrl)` — res direduksi ke daftar
/// nilai header Set-Cookie mentah (JS `headers.getSetCookie()`).
pub fn absorb_set_cookies(sess: &mut MimoSession, set_cookies: &[String], request_url: &str) {
    for raw in set_cookies {
        let parsed = match parse_set_cookie(raw, request_url) {
            Some(p) => p,
            None => continue,
        };
        let (cookie, expired) = parsed;
        let key = jar_key(&cookie);
        if expired || cookie.value.is_empty() {
            sess.jar.remove(&key);
        } else {
            sess.jar.insert(key, cookie);
        }
    }
}

pub fn cookie_header_for(sess: &MimoSession, target_url: &str) -> String {
    let url = match Url::parse(target_url) {
        Ok(u) => u,
        Err(_) => return String::new(),
    };
    let host = url.host_str().unwrap_or("");
    let pathname = if url.path().is_empty() { "/" } else { url.path() };
    let mut out: Vec<String> = Vec::new();
    for c in sess.jar.values() {
        if !domain_match(&c.domain, host) {
            continue;
        }
        if !pathname.starts_with(&c.path) {
            continue;
        }
        out.push(format!("{}={}", c.name, c.value));
    }
    out.join("; ")
}

/// Extract identity cookies from the account host jar.
pub fn read_session_identity(sess: &MimoSession) -> Option<(String, Option<String>, Option<String>)> {
    let pick = |name: &str| -> Option<String> {
        for c in sess.jar.values() {
            if c.name == name && domain_match(&c.domain, ACCOUNT_HOST) {
                return Some(c.value.clone());
            }
        }
        None
    };
    let pass_token = pick("passToken")?;
    if pass_token == "EXPIRED" {
        return None;
    }
    Some((pass_token, pick("userId"), pick("cUserId")))
}

// ── Seam exchange (di luar owner: open-sse/shared/mimoAccount) ──────────────
/// Hook exchange yang di-wire koordinator ke `getMimoAccountCookie` asli:
/// (region, passToken, userId, cUserId, proxyUrl) -> Option<serviceCookie>.
/// Async karena fungsi aslinya melakukan handshake SSO jaringan; pemanggil
/// `ensure_service_session` sendiri async dan meng-await hook ini.
pub type ServiceExchangeHook = fn(
    String,
    String,
    Option<String>,
    Option<String>,
    Option<String>,
) -> std::pin::Pin<
    Box<dyn std::future::Future<Output = Option<String>> + Send>,
>;

static SERVICE_EXCHANGE_HOOK: OnceLock<Mutex<Option<ServiceExchangeHook>>> = OnceLock::new();

fn service_exchange_slot() -> &'static Mutex<Option<ServiceExchangeHook>> {
    SERVICE_EXCHANGE_HOOK.get_or_init(|| Mutex::new(None))
}

/// Hook bawaan (padanan dynamic import `open-sse/shared/mimoAccount.js`
/// di `ensureServiceSession` JS): tukar passToken via exchange asli
/// `mimoAccount` (2 fase serviceLogin + clientSign, cache/dedup di sana).
/// Override eksplisit lewat [`set_service_exchange_hook`] tetap menang.
fn real_service_exchange_hook(
    region: String,
    pass_token: String,
    user_id: Option<String>,
    c_user_id: Option<String>,
    proxy_url: Option<String>,
) -> std::pin::Pin<Box<dyn std::future::Future<Output = Option<String>> + Send>> {
    Box::pin(async move {
        crate::open_sse_executors::mimo_account::exchange_pass_token_for_service_cookie(
            &region,
            &pass_token,
            user_id.as_deref(),
            c_user_id.as_deref(),
            proxy_url.as_deref(),
        )
        .await
    })
}

/// Override opsional untuk exchange (di-wire `main.rs`); tanpa override,
/// `service_exchange_hook` jatuh ke [`real_service_exchange_hook`].
pub fn set_service_exchange_hook(hook: ServiceExchangeHook) {
    if let Ok(mut g) = service_exchange_slot().lock() {
        *g = Some(hook);
    }
}

fn service_exchange_hook() -> Option<ServiceExchangeHook> {
    service_exchange_slot()
        .lock()
        .ok()
        .and_then(|g| *g)
        .or(Some(real_service_exchange_hook))
}

fn t_now() -> String {
    // JS: new Date().toISOString().slice(11,23) = HH:mm:ss.SSS (UTC)
    let secs = now_ms() / 1000;
    let days = secs / 86_400;
    let rem = secs % 86_400;
    let (y, mo, d) = civil_from_days(days);
    let _ = (y, mo, d);
    let hh = rem / 3600;
    let mm = (rem % 3600) / 60;
    let ss = rem % 60;
    let ms = now_ms() % 1000;
    format!("{:02}:{:02}:{:02}.{:03}", hh, mm, ss, ms)
}

fn civil_from_days(z: i64) -> (i64, u32, u32) {
    let z = z + 719468;
    let era = if z >= 0 { z } else { z - 146096 } / 146097;
    let doe = z - era * 146097;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    (if m <= 2 { y + 1 } else { y }, m, d)
}

/**
 * Redeem the captured passToken for a mimo-server service session.
 * @returns true when the me probe answers 200 (logged in).
 *
 * ponytail: hook bawaan memanggil exchange asli `mimoAccount` (padanan
 * dynamic import JS); `set_service_exchange_hook` (main.rs) menimpa bila
 * terdaftar. Kegagalan exchange tetap fail-closed persis cabang gagal JS:
 * mencatat backoff 60s dan mengembalikan false. TIDAK PERNAH sukses palsu.
 */
pub async fn ensure_service_session(sess: &mut MimoSession) -> bool {
    let id = match read_session_identity(sess) {
        Some(i) => i,
        None => return false,
    };
    let (pass_token, user_id, c_user_id) = id;
    let log = |m: &str| {
        tracing::info!("{} [mimo-login][exchange] {}", t_now(), m);
    };
    // Backoff: a failed full 5-step chain must not re-run on every 2.5s poll.
    let bk_key = pass_token.chars().take(24).collect::<String>();
    {
        let map = exchange_backoff_slot().lock();
        if let Ok(g) = map {
            if let Some(&last_fail) = g.get(&bk_key) {
                if now_ms() - last_fail < 60_000 {
                    log("exchange in backoff (60s), skip");
                    return false;
                }
            }
        }
    }
    let hook = service_exchange_hook();
    let service_cookie: Option<String> = match hook {
        Some(h) => {
            h(
                sess.region.clone(),
                pass_token.clone(),
                user_id.clone(),
                c_user_id.clone(),
                sess.proxy_url.clone(),
            )
            .await
        }
        None => None,
    };
    let service_cookie = match service_cookie {
        Some(c) if !c.is_empty() => c,
        _ => {
            if hook.is_none() {
                log("exchange failed: service exchange hook not wired (fail-closed)");
            } else {
                log("exchange failed: no service cookie");
            }
            if let Ok(mut g) = exchange_backoff_slot().lock() {
                g.insert(bk_key.clone(), now_ms());
            }
            return false;
        }
    };
    // Flatten "a=b; c=d" into the jar under the mimo-server host.
    if let Ok(mut g) = exchange_backoff_slot().lock() {
        g.remove(&bk_key);
    }
    let host = Url::parse(&sess.upstream_base)
        .ok()
        .and_then(|u| u.host_str().map(|s| s.to_string()))
        .unwrap_or_default();
    for pair in service_cookie.split(';') {
        if let Some(eq) = pair.find('=') {
            if eq == 0 {
                continue;
            }
            let name = pair[..eq].trim().to_string();
            let value = pair[eq + 1..].trim().to_string();
            if name.is_empty() || value.is_empty() {
                continue;
            }
            sess.jar.insert(
                format!("{}|{}|/", name, host),
                JarCookie {
                    name,
                    value,
                    domain: host.clone(),
                    path: "/".to_string(),
                },
            );
        }
    }
    let names: Vec<String> = sess.jar.keys().map(|k| k.split('|').next().unwrap_or("").to_string()).collect();
    log(&format!(
        "serviceCookie merged, jar=[{}]",
        names.join(",").chars().take(160).collect::<String>()
    ));
    let me_url = format!("{}/api/user/xiaomi/me", sess.upstream_base.trim_end_matches('/'));
    let cookie_hdr = cookie_header_for(sess, &me_url);
    let (status, set_cookies) = match fetch_upstream(
        sess.proxy_url.as_deref(),
        &me_url,
        "GET",
        &[("User-Agent", API_UA)],
        &cookie_hdr,
        None,
    )
    .await
    {
        Ok(v) => v,
        Err(e) => {
            log(&format!("exchange error: {}", e));
            if let Ok(mut g) = exchange_backoff_slot().lock() {
                g.insert(bk_key, now_ms());
            }
            return false;
        }
    };
    absorb_set_cookies(sess, &set_cookies, &me_url);
    log(&format!("me confirm http={}", status));
    status == 200
}

// ---------- URL rewriting (mimo-server base <-> /__mimo_login/mimo) ----------

fn encoding_variants(s: &str) -> Vec<String> {
    // The callback/followup params appear raw, url-encoded once, twice...
    let mut out = vec![s.to_string()];
    let mut cur = s.to_string();
    for _ in 0..3 {
        cur = percent_encode_component(&cur);
        out.push(cur.clone());
    }
    out
}

fn percent_encode_component(s: &str) -> String {
    let mut out = String::new();
    for b in s.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'!' | b'~'
            | b'*' | b'\'' | b'(' | b')' => out.push(b as char),
            _ => out.push_str(&format!("%{:02X}", b)),
        }
    }
    out
}

fn percent_decode(s: &str) -> String {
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
        if bytes[i] == b'+' {
            out.push(b' ');
        } else {
            out.push(bytes[i]);
        }
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

/**
 * Rewrite mimo-server base URLs (any encoding depth) in a string.
 * direction "toProxy": mimo-base -> `${origin}/__mimo_login/mimo`
 * direction "toUpstream": reverse.
 */
pub fn rewrite_mimo_bases(text: &str, direction: &str, origin: &str, upstream_base: Option<&str>) -> String {
    if text.is_empty() {
        return text.to_string();
    }
    let mut out = text.to_string();
    let proxy_base = format!("{}/__mimo_login/mimo", origin);
    let mut bases: Vec<String> = {
        let mut v: Vec<String> = mimo_bases().values().map(|s| s.to_string()).collect();
        v.sort();
        v.dedup();
        v
    };
    if bases.is_empty() {
        bases.push("https://mimo-server-cn.xiaomimimo.com".to_string());
    }
    let from_bases: Vec<String> = if direction == "toProxy" {
        bases.clone()
    } else {
        vec![proxy_base.clone()]
    };
    let to_base: String = if direction == "toProxy" {
        proxy_base.clone()
    } else {
        upstream_base.map(|s| s.to_string()).unwrap_or_else(|| bases[0].clone())
    };
    for from_base in &from_bases {
        let variants = [
            from_base.clone(),
            from_base.replace("https://", "http://"),
            strip_scheme(from_base),
            from_base.replace('/', "\\/"),
            from_base.replace("https://", "http://").replace('/', "\\/"),
        ]; // + protocol-relative + json escaped slashes
        let to_variants = [
            to_base.clone(),
            to_base.replace("https://", "http://"),
            to_base.clone(),
            to_base.replace('/', "\\/"),
            // JS: toVariants[4] = `${toBase}` dengan slashes di-escape
            to_base.replace('/', "\\/"),
        ];
        for v_idx in 0..variants.len() {
            let from_list = encoding_variants(&variants[v_idx]);
            let to_list = encoding_variants(&to_variants[v_idx]);
            for i in 0..from_list.len() {
                out = out.replace(&from_list[i], &to_list[i]);
            }
        }
    }
    // account.xiaomi.com absolute URLs: keep navigation on our origin.
    let acct_origins = [
        "https://account.xiaomi.com",
        "http://account.xiaomi.com",
        "//account.xiaomi.com",
    ];
    if direction == "toProxy" {
        let to_l = encoding_variants(origin);
        for a in acct_origins {
            let from_l = encoding_variants(a);
            for i in 0..from_l.len().min(to_l.len()) {
                out = out.replace(&from_l[i], &to_l[i]);
            }
        }
    } else {
        let to_a = encoding_variants("https://account.xiaomi.com");
        let to_a_escaped = encoding_variants("https:\\/\\/account.xiaomi.com");
        let from_l = encoding_variants(origin);
        let from_l_proto = encoding_variants(&strip_scheme(origin));
        let from_l_escaped = encoding_variants(&origin.replace('/', "\\/"));
        for i in 0..from_l.len() {
            out = out.replace(&from_l[i], &to_a[i]);
            out = out.replace(&from_l_proto[i], &to_a[i]);
            out = out.replace(&from_l_escaped[i], &to_a_escaped[i]);
        }
    }
    out
}

fn strip_scheme(s: &str) -> String {
    if let Some(rest) = s.strip_prefix("https:") {
        rest.to_string()
    } else if let Some(rest) = s.strip_prefix("http:") {
        rest.to_string()
    } else {
        s.to_string()
    }
}

/// Reverse the proxy rewrite in an incoming URL before hitting upstream.
pub fn de_rewrite_url(raw_url: &str, origin: &str, upstream_base: Option<&str>) -> String {
    rewrite_mimo_bases(raw_url, "toUpstream", origin, upstream_base)
}

pub fn is_account_proxy_path(pathname: &str) -> bool {
    // Inverted: proxy EVERYTHING except the app's own paths.
    !app_path_matches(pathname)
}

pub fn is_mimo_takeover_path(pathname: &str) -> bool {
    pathname.starts_with("/__mimo_login/mimo/")
}

/// Map /__mimo_login/mimo/* back to the upstream mimo-server path.
pub fn takeover_upstream_path(pathname: &str) -> String {
    let prefix = "/__mimo_login/mimo";
    let rest = pathname.strip_prefix(prefix).unwrap_or(pathname);
    if rest.is_empty() {
        "/".to_string()
    } else {
        rest.to_string()
    }
}

// ---------- upstream fetch with optional egress proxy ----------

async fn login_fetch(
    url: &str,
    method: &str,
    headers: &[(&str, &str)],
    body: Option<&[u8]>,
    session_proxy_url: Option<&str>,
) -> Result<(u16, Vec<String>, Vec<u8>, Vec<(String, String)>), String> {
    // ponytail: reqwest dengan feature socks menutupi kedua jalur JS
    // (direct fetch dan socks-proxy-agent via undici). Untuk proxy http/socks
    // yang tidak valid, reqwest menolak saat build client — JS asal jatuh
    // balik ke direct hanya untuk jalur http; di sini error diteruskan
    // sebagai kegagalan fetch persis (pemanggil fail-closed).
    let _ = BROWSER_UA;
    let mut builder = reqwest::Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .timeout(std::time::Duration::from_millis(20_000));
    if let Some(proxy_url) = session_proxy_url {
        match reqwest::Proxy::all(proxy_url) {
            Ok(p) => {
                builder = builder.proxy(p);
            }
            Err(e) => return Err(e.to_string()),
        }
    }
    let client = builder.build().map_err(|e| e.to_string())?;
    let mut req = match method {
        "GET" => client.get(url),
        "POST" => client.post(url),
        "PUT" => client.put(url),
        "DELETE" => client.delete(url),
        "PATCH" => client.patch(url),
        "HEAD" => client.head(url),
        _ => client.request(
            reqwest::Method::from_bytes(method.as_bytes()).unwrap_or(reqwest::Method::GET),
            url,
        ),
    };
    for (k, v) in headers {
        req = req.header(*k, *v);
    }
    if let Some(b) = body {
        req = req.body(b.to_vec());
    }
    let response = req.send().await.map_err(|e| e.to_string())?;
    let status = response.status().as_u16();
    let set_cookies: Vec<String> = response
        .headers()
        .get_all("set-cookie")
        .iter()
        .filter_map(|v| v.to_str().ok().map(|s| s.to_string()))
        .collect();
    let resp_headers: Vec<(String, String)> = response
        .headers()
        .iter()
        .filter(|(k, _)| !k.as_str().eq_ignore_ascii_case("set-cookie"))
        .filter_map(|(k, v)| v.to_str().ok().map(|s| (k.as_str().to_string(), s.to_string())))
        .collect();
    let bytes = response.bytes().await.map_err(|e| e.to_string())?;
    Ok((status, set_cookies, bytes.to_vec(), resp_headers))
}

/// Public alias — start/status routes share the same egress path.
pub async fn login_upstream_fetch(
    url: &str,
    method: &str,
    headers: &[(&str, &str)],
    body: Option<&[u8]>,
    sess_proxy_url: Option<&str>,
) -> Result<(u16, Vec<String>, Vec<u8>), String> {
    let (status, set_cookies, bytes, _hdrs) =
        login_fetch(url, method, headers, body, sess_proxy_url).await?;
    Ok((status, set_cookies, bytes))
}

async fn fetch_upstream(
    proxy_url: Option<&str>,
    url: &str,
    method: &str,
    headers: &[(&str, &str)],
    cookie_value: &str,
    body: Option<&[u8]>,
) -> Result<(u16, Vec<String>), String> {
    let mut hdrs: Vec<(String, String)> = headers.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect();
    if !cookie_value.is_empty() {
        hdrs.retain(|(k, _)| !k.eq_ignore_ascii_case("cookie"));
        hdrs.push(("Cookie".to_string(), cookie_value.to_string()));
    }
    let refs: Vec<(&str, &str)> = hdrs.iter().map(|(k, v)| (k.as_str(), v.as_str())).collect();
    let (status, set_cookies, _bytes, _hdrs) = login_fetch(url, method, &refs, body, proxy_url).await?;
    Ok((status, set_cookies))
}

// Headers never forwarded to the upstream account host.
pub const STRIP_UPSTREAM_HEADERS: &[&str] = &[
    "host", "cookie", "connection", "content-length", "transfer-encoding", "keep-alive",
    "upgrade", "expect", "proxy-connection",
    // Credentials for 9router itself — must never reach a third-party upstream.
    "authorization", "proxy-authorization",
];

/// Respons browser hasil proxy: (status, headers, body).
pub type BrowserResponse = (u16, Vec<(String, String)>, Vec<u8>);

fn build_browser_response_from_parts(
    status: u16,
    content_type: &str,
    pass_headers: &[(String, String)],
    raw_body: &[u8],
    req_path: &str,
    upstream_url: &str,
    origin: &str,
) -> BrowserResponse {
    let mut out_headers: Vec<(String, String)> = Vec::new();
    for (k, v) in pass_headers {
        out_headers.push((k.clone(), v.clone()));
    }
    out_headers.retain(|(k, _)| {
        let lk = k.to_lowercase();
        lk != "x-frame-options"
            && lk != "content-security-policy"
            && lk != "content-security-policy-report-only"
    });
    out_headers.retain(|(k, _)| !k.eq_ignore_ascii_case("cache-control"));
    out_headers.push(("Cache-Control".to_string(), "no-store".to_string()));
    let _ = content_type;
    let ct = pass_headers
        .iter()
        .find(|(k, _)| k.eq_ignore_ascii_case("content-type"))
        .map(|(_, v)| v.clone())
        .unwrap_or_default();
    let is_text = ct.contains("text/") || ct.contains("javascript") || ct.contains("json");
    if !is_text {
        return (status, out_headers, raw_body.to_vec());
    }
    let raw_text = String::from_utf8_lossy(raw_body).into_owned();
    // JSON allows \/ as an escaped slash — unescaping is semantics-preserving.
    let body = if ct.contains("json") {
        raw_text.replace("\\/", "/")
    } else {
        raw_text
    };
    // Surface upstream API errors (Xiaomi wraps JSON as &&&START&&&{code:...}).
    if req_path.starts_with("/pass") || req_path.starts_with("/sts") || status >= 400 {
        let code = extract_json_code(&body);
        let show = match code {
            Some(c) if c != 0 => true,
            _ => status >= 400,
        };
        if show {
            let flat: String = body.split_whitespace().collect::<Vec<_>>().join(" ");
            tracing::info!(
                "{} [mimo-login] upstream {} http={} code={} | url={} | {}",
                t_now(),
                req_path,
                status,
                code.map(|c| c.to_string()).unwrap_or_else(|| "?".to_string()),
                upstream_url.chars().take(180).collect::<String>(),
                flat.chars().take(160).collect::<String>()
            );
        }
    }
    let rewritten = rewrite_mimo_bases(&body, "toProxy", origin, None);
    (status, out_headers, rewritten.into_bytes())
}

fn extract_json_code(body: &str) -> Option<i64> {
    // match /"code"\s*:\s*(-?\d+)/
    let idx = body.find("\"code\"")?;
    let rest = &body[idx + 6..];
    let rest = rest.trim_start();
    let rest = rest.strip_prefix(':')?.trim_start();
    let num: String = rest
        .chars()
        .take_while(|c| c.is_ascii_digit() || *c == '-')
        .collect();
    num.parse().ok()
}

/**
 * Proxy one account.xiaomi.com request from the browser.
 * Captures Set-Cookie into the server jar, strips frame-blocking headers,
 * rewrites Location/body mimo-base references back into the proxy space.
 *
 * JS `req` direduksi ke (url, method, headers, body bytes).
 */
pub async fn proxy_account_request(
    sess: &mut MimoSession,
    req_url: &str,
    req_method: &str,
    req_headers: &[(String, String)],
    req_body: &[u8],
    origin: &str,
) -> Result<BrowserResponse, String> {
    let mut u = Url::parse(req_url).map_err(|e| e.to_string())?;
    // u.searchParams.delete("__9r_sess") — never forward our session to upstream
    {
        let mut pairs: Vec<(String, String)> = u
            .query_pairs()
            .filter(|(k, _)| k.as_ref() != "__9r_sess")
            .map(|(k, v)| (k.into_owned(), v.into_owned()))
            .collect();
        let qs = pairs
            .iter()
            .map(|(k, v)| format!("{}={}", percent_encode_component(k), percent_encode_component(v)))
            .collect::<Vec<_>>()
            .join("&");
        let _ = &mut pairs;
        if qs.is_empty() {
            u.set_query(None);
        } else {
            u.set_query(Some(&qs));
        }
    }
    let upstream_path_query = match u.query() {
        Some(q) => format!("{}?{}", u.path(), q),
        None => u.path().to_string(),
    };
    let upstream = Url::parse(&format!(
        "https://{}{}",
        ACCOUNT_HOST,
        upstream_path_query
    ))
    .map_err(|e| e.to_string())?;
    // The SPA's callback params were rewritten to our proxy — undo before upstream
    let upstream_str = de_rewrite_url(upstream.as_str(), origin, Some(&sess.upstream_base));

    let mut headers_map: HashMap<String, String> = HashMap::new();
    let mut header_order: Vec<String> = Vec::new();
    for (k, v) in req_headers {
        if STRIP_UPSTREAM_HEADERS.contains(&k.to_lowercase().as_str()) {
            continue;
        }
        let key = k.clone();
        if !headers_map.contains_key(&key) {
            header_order.push(key.clone());
        }
        headers_map.insert(key, v.clone());
    }
    let fix_origin_url = |val: &str| -> Option<String> {
        if val.is_empty() {
            return None;
        }
        let parsed = Url::parse(val).ok()?;
        if parsed.origin().ascii_serialization() == origin {
            let mut fixed = parsed.clone();
            let _ = fixed.set_scheme("https");
            let _ = fixed.set_host(Some(ACCOUNT_HOST));
            Some(fixed.to_string())
        } else if parsed.host_str() == Some(ACCOUNT_HOST) {
            Some(parsed.to_string())
        } else {
            None
        }
    };
    let raw_origin = headers_map
        .get("origin")
        .or_else(|| headers_map.get("Origin"))
        .cloned();
    headers_map.remove("origin");
    headers_map.remove("Origin");
    header_order.retain(|k| k != "origin" && k != "Origin");
    // Real browsers only send Origin on XHR POSTs — preserve that shape, but
    // point it at the account host (never leak localhost upstream).
    if raw_origin.is_some() {
        headers_map.insert("Origin".to_string(), format!("https://{}", ACCOUNT_HOST));
        if !header_order.iter().any(|k| k == "Origin") {
            header_order.push("Origin".to_string());
        }
    }
    let fixed_referer = headers_map
        .get("referer")
        .or_else(|| headers_map.get("Referer"))
        .and_then(|v| fix_origin_url(v));
    let referer_value = match fixed_referer {
        Some(f) => de_rewrite_url(&f, origin, Some(&sess.upstream_base)),
        None => format!("https://{}/fe/service/login", ACCOUNT_HOST),
    };
    headers_map.remove("referer");
    header_order.retain(|k| k != "referer");
    headers_map.insert("Referer".to_string(), referer_value);
    if !header_order.iter().any(|k| k == "Referer") {
        header_order.push("Referer".to_string());
    }

    let method = if req_method.is_empty() { "GET" } else { req_method };
    let mut body_bytes: Vec<u8> = Vec::new();
    if method != "GET" && method != "HEAD" {
        body_bytes = req_body.to_vec();
        let ct_body = headers_map
            .get("Content-Type")
            .or_else(|| headers_map.get("content-type"))
            .cloned()
            .unwrap_or_default();
        if !body_bytes.is_empty()
            && (ct_body.contains("urlencoded") || ct_body.contains("json") || ct_body.contains("text"))
        {
            let before = String::from_utf8_lossy(&body_bytes).into_owned();
            let after = rewrite_mimo_bases(&before, "toUpstream", origin, Some(&sess.upstream_base));
            if after != before {
                body_bytes = after.as_bytes().to_vec();
                headers_map.insert("Content-Length".to_string(), body_bytes.len().to_string());
                if !header_order.iter().any(|k| k == "Content-Length") {
                    header_order.push("Content-Length".to_string());
                }
            } else if before.contains("__mimo_login") || before.contains("localhost") {
                // Anomaly: a local callback shape we cannot rewrite — must never reach Xiaomi.
                tracing::info!(
                    "{} [mimo-login] body STILL local, not matchable: {}",
                    t_now(),
                    before.chars().take(200).collect::<String>()
                );
            }
        }
    }

    let header_refs: Vec<(String, String)> = header_order
        .iter()
        .filter_map(|k| headers_map.get(k).map(|v| (k.clone(), v.clone())))
        .collect();

    // Follow same-host redirects server-side (they carry Set-Cookie we must keep).
    let browser_cookie = req_headers
        .iter()
        .find(|(k, _)| k.eq_ignore_ascii_case("cookie"))
        .map(|(_, v)| v.clone())
        .unwrap_or_default();
    let mut current = upstream_str.clone();
    let request_cookies = {
        let jar_hdr = cookie_header_for(sess, &current);
        if jar_hdr.is_empty() {
            browser_cookie.clone()
        } else {
            jar_hdr
        }
    };
    let mut last_status: u16 = 502;
    let mut last_headers: Vec<(String, String)> = Vec::new();
    let mut last_body: Vec<u8> = Vec::new();
    for hop in 0..8 {
        let refs: Vec<(&str, &str)> = header_refs.iter().map(|(k, v)| (k.as_str(), v.as_str())).collect();
        let send_body: Option<&[u8]> = if hop == 0 && !body_bytes.is_empty() {
            Some(&body_bytes)
        } else {
            None
        };
        let (status, set_cookies, resp_headers, resp_body) =
            fetch_upstream_full(sess.proxy_url.as_deref(), &current, method, &refs, &request_cookies, send_body)
                .await?;
        absorb_set_cookies(sess, &set_cookies, &current);
        last_status = status;
        last_headers = resp_headers.clone();
        last_body = resp_body;
        let loc = resp_headers
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case("location"))
            .map(|(_, v)| v.clone());
        if (300..400).contains(&status) {
            if let Some(loc_value) = loc {
                let next_abs = Url::parse(&current)
                    .and_then(|base| base.join(&loc_value))
                    .unwrap_or_else(|_| Url::parse(&loc_value).unwrap_or_else(|_| Url::parse("https://example.com").unwrap()));
                if next_abs.host_str() == Some(ACCOUNT_HOST) {
                    current = next_abs.to_string();
                    continue;
                }
                // Cross-host redirect to mimo-server: rewrite into our takeover space.
                if is_mimo_server_host(next_abs.host_str().unwrap_or("")) {
                    let proxied_loc = rewrite_mimo_bases(next_abs.as_str(), "toProxy", origin, None);
                    return Ok((
                        status,
                        vec![
                            ("Location".to_string(), proxied_loc),
                            ("Cache-Control".to_string(), "no-store".to_string()),
                        ],
                        Vec::new(),
                    ));
                }
                // Any other host: pass through.
                return Ok((status, vec![("Location".to_string(), loc_value)], Vec::new()));
            }
        }
        break;
    }

    let pass: Vec<(String, String)> = last_headers
        .iter()
        .filter(|(k, _)| {
            matches!(
                k.to_lowercase().as_str(),
                "content-type" | "cache-control" | "etag" | "last-modified" | "date"
            )
        })
        .cloned()
        .collect();
    let content_type = pass
        .iter()
        .find(|(k, _)| k.eq_ignore_ascii_case("content-type"))
        .map(|(_, v)| v.clone())
        .unwrap_or_default();
    Ok(build_browser_response_from_parts(
        last_status,
        &content_type,
        &pass,
        &last_body,
        u.path(),
        &current,
        origin,
    ))
}

fn is_mimo_server_host(host: &str) -> bool {
    host == "mimo-server-cn.xiaomimimo.com" || host == "mimo-server-sgp.xiaomimimo.com"
}

async fn fetch_upstream_full(
    proxy_url: Option<&str>,
    url: &str,
    method: &str,
    headers: &[(&str, &str)],
    cookie_value: &str,
    body: Option<&[u8]>,
) -> Result<(u16, Vec<String>, Vec<(String, String)>, Vec<u8>), String> {
    let mut hdrs: Vec<(String, String)> = headers.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect();
    if !cookie_value.is_empty() {
        hdrs.retain(|(k, _)| !k.eq_ignore_ascii_case("cookie"));
        hdrs.push(("Cookie".to_string(), cookie_value.to_string()));
    }
    let refs: Vec<(&str, &str)> = hdrs.iter().map(|(k, v)| (k.as_str(), v.as_str())).collect();
    let (status, set_cookies, bytes, resp_headers) =
        login_fetch(url, method, &refs, body, proxy_url).await?;
    Ok((status, set_cookies, resp_headers, bytes))
}

/**
 * Take over the mimo-server tail of the flow (sts -> me) server-side.
 * Runs the whole redirect chain, absorbs cookies, verifies me=logged-in.
 *
 * Mengembalikan halaman HTML (done/pending) sebagai body bytes + status 200
 * persis `htmlPage` JS asal.
 */
pub async fn run_takeover(sess: &mut MimoSession, upstream_url: &str, origin: &str) -> (u16, Vec<u8>) {
    let log = |m: &str| {
        tracing::info!("{} [mimo-login][takeover] {}", t_now(), m);
    };
    let id_snap = {
        let id = read_session_identity(sess);
        let names: Vec<String> = sess.jar.keys().map(|k| k.split('|').next().unwrap_or("").to_string()).collect();
        format!(
            "passToken={} jar=[{}]",
            if id.is_some() { "Y" } else { "N" },
            names.join(",").chars().take(160).collect::<String>()
        )
    };
    log(&format!(
        "sts-nav url={} origin={} | {}",
        upstream_url.chars().take(160).collect::<String>(),
        origin,
        id_snap
    ));
    let id = read_session_identity(sess);
    // AUTHORIZATION COMPLETION = passToken captured (that IS the credential the
    // connection persists for the account route). The serviceToken exchange
    // (weekly quota) is intentionally NOT part of completion.
    if id.is_some() {
        sess.status = "done".to_string();
        return done_page();
    }
    pending_page()
}

fn html_page(title: &str, lines: &[&str], auto_close: bool) -> Vec<u8> {
    let body_lines: String = lines.iter().map(|l| format!("<p>{}</p>", l)).collect();
    let auto_close_js = if auto_close {
        "setTimeout(function(){try{window.close()}catch(e){}},1600);"
    } else {
        ""
    };
    let body = format!(
        "<!doctype html><html lang=\"zh-CN\"><head><meta charset=\"utf-8\"><title>{title}</title>\n<style>body{{font-family:system-ui,sans-serif;display:flex;align-items:center;justify-content:center;height:100vh;margin:0;background:#111;color:#eee}}\n.card{{padding:2rem 2.5rem;border-radius:12px;background:#1b1b1f;text-align:center;max-width:420px}}\nh1{{font-size:1.1rem;margin:.2rem 0 .6rem}}p{{opacity:.8;font-size:.9rem;line-height:1.6}}</style></head>\n<body><div class=\"card\"><h1>{title}</h1>{body_lines}</div>\n<script>setTimeout(function(){{try{{window.opener&&window.opener.postMessage({{mimoSession:\"ok\"}},location.origin)}}catch(e){{}}}},300);{auto_close_js}</script>\n</body></html>"
    );
    body.into_bytes()
}

fn done_page() -> (u16, Vec<u8>) {
    (
        200,
        html_page(
            "登录成功 ✅",
            &["账号会话已捕获，可以关闭此窗口。", "回到 9router 弹窗继续。"],
            true,
        ),
    )
}

fn pending_page() -> (u16, Vec<u8>) {
    (200, html_page("登录未完成", &["未检测到有效会话，请重试。"], false))
}

/// `buildBrowserResponse` (test surface JS): expose untuk test.
pub fn build_browser_response_for_test(
    status: u16,
    content_type: &str,
    raw_body: &[u8],
    req_path: &str,
    upstream_url: &str,
    origin: &str,
) -> BrowserResponse {
    let pass = if content_type.is_empty() {
        Vec::new()
    } else {
        vec![("content-type".to_string(), content_type.to_string())]
    };
    build_browser_response_from_parts(status, content_type, &pass, raw_body, req_path, upstream_url, origin)
}

fn b64url_encode(s: &str) -> String {
    URL_SAFE_NO_PAD.encode(s.as_bytes())
}

fn b64url_decode(s: &str) -> Option<String> {
    let decoded = URL_SAFE_NO_PAD.decode(s).ok()?;
    String::from_utf8(decoded).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn begin_session_defaults() {
        let s = begin_session("CN");
        assert_eq!(s.region, "cn");
        assert_eq!(s.upstream_base, "https://mimo-server-cn.xiaomimimo.com");
        assert_eq!(s.status, "pending");
        assert!(s.proxy_url.is_none());
        let s2 = begin_session("xx");
        assert_eq!(s2.region, "sgp");
        assert_eq!(s2.upstream_base, "https://mimo-server-sgp.xiaomimimo.com");
    }

    #[test]
    fn session_cookie_roundtrip() {
        let mut sess = begin_session("sgp");
        sess.jar.insert(
            "passToken|account.xiaomi.com|/".to_string(),
            JarCookie {
                name: "passToken".to_string(),
                value: "tok123".to_string(),
                domain: "account.xiaomi.com".to_string(),
                path: "/".to_string(),
            },
        );
        let enc = encode_session_cookie(&sess);
        assert!(enc.starts_with("v2."));
        let dec = decode_session_cookie(&enc).expect("decode");
        assert_eq!(dec.state, sess.state);
        assert_eq!(dec.region, "sgp");
        assert!(dec.jar.contains_key("passToken|account.xiaomi.com|/"));
        assert_eq!(read_session_identity(&dec).unwrap().0, "tok123");
    }

    #[test]
    fn decode_rejects_expired_and_garbage() {
        assert!(decode_session_cookie("garbage").is_none());
        assert!(decode_session_cookie("").is_none());
        let old = format!("v2.{}", b64url_encode(&json!({"s":"x","r":"sgp","t":0,"p":"","j":[]}).to_string()));
        assert!(decode_session_cookie(&old).is_none());
    }

    #[test]
    fn cookie_overflow_keeps_only_identity() {
        let mut sess = begin_session("sgp");
        for i in 0..40 {
            let name = format!("junk{}", i);
            sess.jar.insert(
                format!("{}|account.xiaomi.com|/", name),
                JarCookie {
                    name: name.clone(),
                    value: "x".repeat(200),
                    domain: "account.xiaomi.com".to_string(),
                    path: "/".to_string(),
                },
            );
        }
        sess.jar.insert(
            "passToken|account.xiaomi.com|/".to_string(),
            JarCookie {
                name: "passToken".to_string(),
                value: "keepme".to_string(),
                domain: "account.xiaomi.com".to_string(),
                path: "/".to_string(),
            },
        );
        let enc = encode_session_cookie(&sess);
        let payload_b64 = enc.strip_prefix("v2.").unwrap();
        let payload = b64url_decode(payload_b64).unwrap();
        assert!(payload.contains("passToken"));
        assert!(!payload.contains("junk0"));
    }

    #[test]
    fn parse_set_cookie_domain_and_expiry() {
        let (c, expired) = parse_set_cookie(
            "passToken=abc; Domain=.xiaomi.com; Path=/fe; Max-Age=3600",
            "https://account.xiaomi.com/fe/service/login",
        )
        .unwrap();
        assert_eq!(c.name, "passToken");
        assert_eq!(c.domain, "xiaomi.com");
        assert_eq!(c.path, "/fe");
        assert!(!expired);
        let (_c2, expired2) = parse_set_cookie(
            "userId=EXPIRED; Path=/",
            "https://account.xiaomi.com/pass/login",
        )
        .unwrap();
        assert!(expired2);
    }

    #[test]
    fn rewrite_to_proxy_and_back() {
        let origin = "http://localhost:20228";
        let text = "go https://mimo-server-sgp.xiaomimimo.com/api/user/xiaomi/me end";
        let proxied = rewrite_mimo_bases(text, "toProxy", origin, None);
        assert!(proxied.contains("/__mimo_login/mimo/api/user/xiaomi/me"), "proxied={}", proxied);
        let back = de_rewrite_url(&proxied, origin, Some("https://mimo-server-sgp.xiaomimimo.com"));
        assert!(back.contains("mimo-server-sgp.xiaomimimo.com"), "back={}", back);
    }

    #[test]
    fn takeover_paths() {
        assert!(is_mimo_takeover_path("/__mimo_login/mimo/api/user/xiaomi/me"));
        assert!(!is_mimo_takeover_path("/__mimo_login/mimo"));
        assert_eq!(
            takeover_upstream_path("/__mimo_login/mimo/api/x"),
            "/api/x"
        );
        assert_eq!(takeover_upstream_path("/__mimo_login/mimo"), "/");
        assert!(is_account_proxy_path("/fe/service/login"));
        assert!(!is_account_proxy_path("/api/settings"));
        assert!(!is_account_proxy_path("/dashboard/x"));
        assert!(!is_account_proxy_path("/favicon.svg"));
    }

    #[tokio::test]
    async fn run_takeover_without_identity_is_pending() {
        let mut sess = begin_session("sgp");
        let (status, body) = run_takeover(&mut sess, "https://sts/x", "http://localhost:20228").await;
        assert_eq!(status, 200);
        let text = String::from_utf8_lossy(&body);
        assert!(text.contains("登录未完成"), "body={}", text);
        assert_eq!(sess.status, "pending");
    }

    #[tokio::test]
    async fn run_takeover_with_pass_token_is_done() {
        let mut sess = begin_session("sgp");
        sess.jar.insert(
            "passToken|account.xiaomi.com|/".to_string(),
            JarCookie {
                name: "passToken".to_string(),
                value: "tok".to_string(),
                domain: "account.xiaomi.com".to_string(),
                path: "/".to_string(),
            },
        );
        let (status, body) = run_takeover(&mut sess, "https://sts/x", "http://localhost:20228").await;
        assert_eq!(status, 200);
        let text = String::from_utf8_lossy(&body);
        assert!(text.contains("登录成功"), "body={}", text);
        assert_eq!(sess.status, "done");
    }

    fn no_service_cookie_hook(
        _region: String,
        _pass_token: String,
        _user_id: Option<String>,
        _c_user_id: Option<String>,
        _proxy_url: Option<String>,
    ) -> std::pin::Pin<Box<dyn std::future::Future<Output = Option<String>> + Send>> {
        let none: Option<String> = None;
        Box::pin(async move { none })
    }

    #[tokio::test]
    async fn ensure_service_session_false_when_exchange_returns_none() {
        // Hook eksplisit gagal: false + backoff (tidak pernah sukses palsu),
        // tanpa jaringan nyata (hook bawaan akan melakukan handshake SSO).
        set_service_exchange_hook(no_service_cookie_hook);
        let mut sess = begin_session("sgp");
        sess.jar.insert(
            "passToken|account.xiaomi.com|/".to_string(),
            JarCookie {
                name: "passToken".to_string(),
                value: "tok-failclosed".to_string(),
                domain: "account.xiaomi.com".to_string(),
                path: "/".to_string(),
            },
        );
        assert!(!ensure_service_session(&mut sess).await);
    }

    #[test]
    fn build_browser_response_json_unescape() {
        let body = br#"{"url":"https:\/\/mimo-server-sgp.xiaomimimo.com\/api"}"#;
        let (status, _headers, out) = build_browser_response_for_test(
            200,
            "application/json",
            body,
            "/pass/login",
            "https://account.xiaomi.com/pass/login",
            "http://localhost:20228",
        );
        assert_eq!(status, 200);
        let text = String::from_utf8_lossy(&out);
        // \/ di-unescape lalu mimo-base di-rewrite ke takeover space (JS 1:1).
        assert!(text.contains("/__mimo_login/mimo/api"), "out={}", text);
        assert!(!text.contains("\\/"), "out={}", text);
    }
}
