//! Port dari 9router `open-sse/executors/muse-web/session.js`.
//!
//! Fakta sesi muse.ai: parsing cookie dan alur renewal `/api/session`.
//! Semua yang diamati dari web client publik bisa berubah tanpa pemberitahuan;
//! konstanta upstream spesifik tinggal di modul ini.
//!
//! Nama mengikuti mapping JS: `parseCookiePairs -> parse_cookie_pairs`,
//! `cookieHeaderOf -> cookie_header_of`, `missingSessionCookies ->
//! missing_session_cookies`, `toMuseCookies -> to_muse_cookies`,
//! `renewSession -> renew_session`, `MuseWebAuthError -> MuseWebAuthError`
//! (struct), dst. Konstanta `SITE`/`NEW_THREAD_URL`/`SESSION_API`/
//! `VM_WAKE_API`/`SESSION_COOKIES`/`MUSE_USER_AGENT` tetap nama asal.
//!
//! ponytail (`renew_session` tanpa timeout params): asal memakai `fetch`
//! global (dipatch proxyFetch di jalur chatCore); di port ini dipakai
//! `reqwest` polos mengikuti pola `base.rs`, tanpa `proxyOptions`/`directFetch`.
//! Parameter `timeoutMs` asal (default 15000) TIDAK pernah dipakai di badan
//! `renewSession` asal (fetch tanpa timeout) — di pertahankan sebagai field
//! yang tak dibaca agar signature pemanggil setara; `wakeVm` default true
//! persis asal. `signal` (AbortSignal) tidak dibawa (konvensi port lain).

#![allow(dead_code)]

use std::fmt;
use std::time::Duration;

use serde_json::Value as JsonValue;

/// `SITE` asal.
pub const SITE: &str = "https://muse.ai";
/// `NEW_THREAD_URL` asal.
pub const NEW_THREAD_URL: &str = "https://muse.ai/thread/new";
/// `SESSION_API` asal.
pub const SESSION_API: &str = "https://muse.ai/api/session";
/// `VM_WAKE_API` asal.
pub const VM_WAKE_API: &str = "https://muse.ai/api/hatch/vm/wake";

/// Cookies yang bersama-sama membentuk sesi login.
pub const SESSION_COOKIES: &[&str] = &["hatch_sess", "hatch_gw", "hatch_vml", "hatch_native_auth_device"];

/// `MUSE_USER_AGENT` asal.
pub const MUSE_USER_AGENT: &str =
    "Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/140.0.0.0 Safari/537.36";

/// `MuseWebAuthError` asal.
#[derive(Debug, Clone, PartialEq)]
pub struct MuseWebAuthError(pub String);

impl fmt::Display for MuseWebAuthError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.0)
    }
}
impl std::error::Error for MuseWebAuthError {}

/// `MuseWebUpstreamError` asal.
#[derive(Debug, Clone, PartialEq)]
pub struct MuseWebUpstreamError(pub String);

impl fmt::Display for MuseWebUpstreamError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.0)
    }
}
impl std::error::Error for MuseWebUpstreamError {}

/// `MuseWebQuotaError` asal.
#[derive(Debug, Clone, PartialEq)]
pub struct MuseWebQuotaError(pub String);

impl fmt::Display for MuseWebQuotaError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.0)
    }
}
impl std::error::Error for MuseWebQuotaError {}

/// `MuseWebTimeoutError` asal.
#[derive(Debug, Clone, PartialEq)]
pub struct MuseWebTimeoutError(pub String);

impl fmt::Display for MuseWebTimeoutError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.0)
    }
}
impl std::error::Error for MuseWebTimeoutError {}

/// Error gabungan alur muse-web (pemetaan ke status HTTP oleh
/// `status_for_error` di executor). Varian `.name` JS dipertahankan via
/// `name()` untuk cek `error.name === "AbortError"`-style di executor asal.
#[derive(Debug, Clone, PartialEq)]
pub enum MuseWebError {
    Auth(MuseWebAuthError),
    Upstream(MuseWebUpstreamError),
    Quota(MuseWebQuotaError),
    Timeout(MuseWebTimeoutError),
    /// Error polos JS (`new Error(...)`) di luar empat kelas di atas.
    Plain(String),
}

impl MuseWebError {
    /// `error.name` asal (`"MuseWebAuthError"`, `"Error"`, ...).
    pub fn name(&self) -> &'static str {
        match self {
            MuseWebError::Auth(_) => "MuseWebAuthError",
            MuseWebError::Upstream(_) => "MuseWebUpstreamError",
            MuseWebError::Quota(_) => "MuseWebQuotaError",
            MuseWebError::Timeout(_) => "MuseWebTimeoutError",
            MuseWebError::Plain(_) => "Error",
        }
    }
}

impl fmt::Display for MuseWebError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            MuseWebError::Auth(e) => write!(f, "{e}"),
            MuseWebError::Upstream(e) => write!(f, "{e}"),
            MuseWebError::Quota(e) => write!(f, "{e}"),
            MuseWebError::Timeout(e) => write!(f, "{e}"),
            MuseWebError::Plain(m) => write!(f, "{m}"),
        }
    }
}
impl std::error::Error for MuseWebError {}

const COOKIE_ATTR_NAMES: &[&str] = &[
    "path",
    "domain",
    "expires",
    "max-age",
    "secure",
    "httponly",
    "samesite",
];

/// Satu pasangan cookie `{ name, value }` (`parseCookiePairs`).
#[derive(Debug, Clone, PartialEq)]
pub struct CookiePair {
    pub name: String,
    pub value: String,
}

/// `parseCookiePairs(raw)` asal — parse header Cookie mentah menjadi pasangan
/// `[{ name, value }]`, melewati atribut cookie (Path, Domain, Expires, ...)
/// yang bukan pasangan. Pasangan tanpa nilai (value kosong setelah trim) dibuang.
pub fn parse_cookie_pairs(raw: &str) -> Vec<CookiePair> {
    raw.split(';')
        .filter_map(|part| {
            let part = part.trim();
            if part.is_empty() {
                return None;
            }
            let eq = part.find('=')?;
            let name = part[..eq].trim();
            let value = part[eq + 1..].trim();
            if name.is_empty() || value.is_empty() {
                return None;
            }
            if COOKIE_ATTR_NAMES.contains(&name.to_lowercase().as_str()) {
                return None;
            }
            Some(CookiePair {
                name: name.to_string(),
                value: value.to_string(),
            })
        })
        .collect()
}

/// `cookieHeaderOf(pairs)` asal.
pub fn cookie_header_of(pairs: &[CookiePair]) -> String {
    pairs
        .iter()
        .filter(|p| !p.value.is_empty())
        .map(|p| format!("{}={}", p.name, p.value))
        .collect::<Vec<_>>()
        .join("; ")
}

/// `missingSessionCookies(pairs)` asal — cookie sesi wajib yang hilang
/// (daftar kosong bila sesi tampak lengkap).
pub fn missing_session_cookies(pairs: &[CookiePair]) -> Vec<&'static str> {
    SESSION_COOKIES
        .iter()
        .copied()
        .filter(|name| !pairs.iter().any(|p| p.name == *name))
        .collect()
}

/// Bentuk cookie Playwright `addCookies()` (`toMuseCookies`).
#[derive(Debug, Clone, PartialEq)]
pub struct MuseCookie {
    pub name: String,
    pub value: String,
    pub domain: String,
    pub path: String,
    pub secure: bool,
    pub http_only: bool,
    pub same_site: String,
    pub expires: i64,
}

/// `toMuseCookies(header)` asal — cookie `__Host-` ditanam host-only di
/// `muse.ai` (Domain bertitik ditolak Chrome untuk seluruh batch); sisanya di
/// `.muse.ai`.
pub fn to_muse_cookies(header: &str) -> Vec<MuseCookie> {
    parse_cookie_pairs(header)
        .into_iter()
        .map(|p| MuseCookie {
            domain: if p.name.starts_with("__Host-") {
                "muse.ai".to_string()
            } else {
                ".muse.ai".to_string()
            },
            name: p.name,
            path: "/".to_string(),
            secure: true,
            http_only: false,
            same_site: "Lax".to_string(),
            expires: -1,
            value: p.value,
        })
        .collect()
}

/// Baca semua baris `Set-Cookie` dari respons (`readSetCookies` asal).
fn read_set_cookies(response: &reqwest::Response) -> Vec<String> {
    response
        .headers()
        .get_all(reqwest::header::SET_COOKIE)
        .iter()
        .filter_map(|v| v.to_str().ok().map(str::to_string))
        .collect()
}

/// `parseSetCookieLine(line)` asal — hanya pasangan pertama.
fn parse_set_cookie_line(line: &str) -> Option<CookiePair> {
    let first = line.split(';').next()?.trim();
    let eq = first.find('=')?;
    if eq == 0 {
        return None;
    }
    let name = first[..eq].trim();
    let value = first[eq + 1..].trim();
    if name.is_empty() {
        return None;
    }
    Some(CookiePair {
        name: name.to_string(),
        value: value.to_string(),
    })
}

/// `parseSetCookieExpires(line)` asal — epoch detik dari atribut `expires=`,
/// 0 bila absen/tidak terparse. Regex asal `/expires\s*=\s*([^;]+)/i`:
/// `\s*` sebelum `=` boleh kosong, nilai diambil sampai `;` pertama lalu
/// di-trim oleh pemanggil tanggal. (Didefinisikan di asal tapi tidak dipakai
/// di badan `renewSession`; diport untuk kelengkapan 1:1.)
#[allow(dead_code)]
fn parse_set_cookie_expires(line: &str) -> i64 {
    let lower = line.to_ascii_lowercase();
    let Some(start) = lower.find("expires") else {
        return 0;
    };
    let mut rest = &line[start + "expires".len()..];
    rest = rest.trim_start();
    let Some(rest) = rest.strip_prefix('=') else {
        return 0;
    };
    let rest = rest.trim_start();
    let token = rest.split(';').next().unwrap_or("").trim();
    parse_http_date_epoch(token).unwrap_or(0)
}

/// Parse tanggal HTTP (`Wed, 21 Oct 2026 07:28:00 GMT`) ke epoch detik tanpa
/// crate tanggal baru (std + yang sudah ada saja): `Date.parse` JS menerima
/// weekday opsional dan zona GMT/UTC.
fn parse_http_date_epoch(s: &str) -> Option<i64> {
    // Bentuk: [Www, ]DD Mon YYYY HH:MM:SS (GMT|UTC)
    let body = s.split_once(',').map(|(_, rest)| rest.trim()).unwrap_or(s);
    let mut it = body.split_whitespace();
    let day: i64 = it.next()?.parse().ok()?;
    let mon_s = it.next()?;
    let month = match mon_s {
        "Jan" => 1,
        "Feb" => 2,
        "Mar" => 3,
        "Apr" => 4,
        "May" => 5,
        "Jun" => 6,
        "Jul" => 7,
        "Aug" => 8,
        "Sep" => 9,
        "Oct" => 10,
        "Nov" => 11,
        "Dec" => 12,
        _ => return None,
    };
    let year: i64 = it.next()?.parse().ok()?;
    let time = it.next()?;
    let mut t = time.split(':');
    let hh: i64 = t.next()?.parse().ok()?;
    let mm: i64 = t.next()?.parse().ok()?;
    let ss: i64 = t.next().and_then(|v| v.parse().ok()).unwrap_or(0);
    let days = days_from_civil(year, month, day);
    Some(days * 86400 + hh * 3600 + mm * 60 + ss)
}

/// Hari sejak 1970-01-01 (algoritma Howard Hinnant `days_from_civil`).
fn days_from_civil(y_in: i64, m: i64, d: i64) -> i64 {
    let y = if m <= 2 { y_in - 1 } else { y_in };
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = y - era * 400;
    let mp = (m + 9) % 12;
    let doy = (153 * mp + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146097 + doe - 719468
}

/// Opsi `renewSession(rawCookieHeader, { wakeVm, timeoutMs, signal })` asal.
#[derive(Debug, Clone)]
pub struct RenewSessionOptions {
    pub wake_vm: bool,
    /// ponytail: dipertahankan untuk kesetaraan signature; asal tidak
    /// memakainya di badan fetch. `None` = default asal 15000.
    pub timeout_ms: Option<u64>,
}

impl Default for RenewSessionOptions {
    fn default() -> Self {
        RenewSessionOptions {
            wake_vm: true,
            timeout_ms: None,
        }
    }
}

/// Hasil `renewSession` asal: `{ cookieHeader, jar, meta }`.
/// `jar` adalah object JS `name -> value` (urutan Object.entries = urutan sisip).
#[derive(Debug, Clone)]
pub struct RenewedSession {
    pub cookie_header: String,
    pub jar: Vec<(String, String)>,
    pub meta: JsonValue,
}

/// `renewSession(rawCookieHeader, options)` asal — hit endpoint sesi yang
/// merotasi cookie pendek via `Set-Cookie`, dan opsional bangunkan workspace
/// cloud akun agar request pertama cepat.
///
/// Jar dibangun dari `parseCookiePairs` (duplikasi nama terakhir menang,
/// posisi object JS tetap posisi pertama — tereplikasi lewat `Vec` + update
/// in-place). Rotasi `Set-Cookie` diterapkan hanya bila value non-kosong.
/// Cookie TIDAK pernah masuk log/error di fungsi ini.
pub async fn renew_session(
    raw_cookie_header: &str,
    options: &RenewSessionOptions,
) -> Result<RenewedSession, MuseWebError> {
    let mut jar_vec: Vec<CookiePair> = Vec::new();
    fn insert_jar(jar: &mut Vec<CookiePair>, name: &str, value: &str) {
        if let Some(p) = jar.iter_mut().find(|p| p.name == name) {
            p.value = value.to_string();
        } else {
            jar.push(CookiePair {
                name: name.to_string(),
                value: value.to_string(),
            });
        }
    }
    for p in parse_cookie_pairs(raw_cookie_header) {
        insert_jar(&mut jar_vec, &p.name, &p.value);
    }

    let cookie_now = cookie_header_of(&jar_vec);
    let client = reqwest::Client::new();
    let response = client
        .get(SESSION_API)
        .header(reqwest::header::USER_AGENT, MUSE_USER_AGENT)
        .header(reqwest::header::ORIGIN, SITE)
        .header(reqwest::header::REFERER, NEW_THREAD_URL)
        .header(reqwest::header::ACCEPT, "application/json")
        .header(reqwest::header::COOKIE, &cookie_now)
        .timeout(Duration::from_millis(15_000))
        .send()
        .await
        .map_err(|e| {
            MuseWebError::Upstream(MuseWebUpstreamError(format!(
                "muse.ai session endpoint unreachable: {e}"
            )))
        })?;

    let status = response.status().as_u16();
    if status == 401 || status == 403 {
        return Err(MuseWebError::Auth(MuseWebAuthError(format!(
            "muse.ai session rejected (HTTP {status}); cookies are no longer valid"
        ))));
    }
    if status >= 400 {
        return Err(MuseWebError::Upstream(MuseWebUpstreamError(format!(
            "muse.ai session endpoint returned HTTP {status}"
        ))));
    }

    for line in read_set_cookies(&response) {
        if let Some(pair) = parse_set_cookie_line(&line) {
            if !pair.value.is_empty() {
                insert_jar(&mut jar_vec, &pair.name, &pair.value);
            }
        }
    }

    let content_type = response
        .headers()
        .get(reqwest::header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("")
        .to_string();
    let body_json: JsonValue = if content_type.starts_with("application/json") {
        response.json().await.unwrap_or(JsonValue::Null)
    } else {
        let _ = response.text().await;
        JsonValue::Null
    };

    let str_field = |key: &str| -> String {
        body_json
            .get(key)
            .and_then(JsonValue::as_str)
            .unwrap_or("")
            .to_string()
    };
    let mut meta = serde_json::Map::new();
    meta.insert(
        "session_status".to_string(),
        JsonValue::String(str_field("status")),
    );
    meta.insert("vm_id".to_string(), JsonValue::String(str_field("vm_id")));
    meta.insert(
        "vm_state".to_string(),
        JsonValue::String(str_field("vm_state")),
    );

    let vm_id = str_field("vm_id");
    let vm_state = str_field("vm_state");
    if options.wake_vm && !vm_id.is_empty() && vm_state != "DISABLED" {
        let wake_cookie = cookie_header_of(&jar_vec);
        let mut wake_body = serde_json::Map::new();
        wake_body.insert("vm_id".to_string(), JsonValue::String(vm_id));
        wake_body.insert("retry_count".to_string(), JsonValue::Number(0.into()));
        wake_body.insert(
            "connect_attempt_id".to_string(),
            JsonValue::String(uuid::Uuid::new_v4().to_string()),
        );
        let wake_body = JsonValue::Object(wake_body);
        let wake_ok = client
            .post(VM_WAKE_API)
            .header(reqwest::header::USER_AGENT, MUSE_USER_AGENT)
            .header(reqwest::header::ORIGIN, SITE)
            .header(reqwest::header::REFERER, NEW_THREAD_URL)
            .header(reqwest::header::CONTENT_TYPE, "application/json")
            .header(reqwest::header::COOKIE, &wake_cookie)
            .json(&wake_body)
            .timeout(Duration::from_millis(15_000))
            .send()
            .await
            .map(|r| r.status().as_u16() == 200)
            .unwrap_or(false);
        meta.insert("vm_wake_ok".to_string(), JsonValue::Bool(wake_ok));
    }

    let renewed_header = cookie_header_of(&jar_vec);
    let session_status = str_field("status");
    if !session_status.is_empty() && session_status != "assigned" {
        meta.insert(
            "warning".to_string(),
            JsonValue::String(format!("session status \"{session_status}\"")),
        );
    }

    Ok(RenewedSession {
        cookie_header: renewed_header,
        jar: jar_vec.into_iter().map(|p| (p.name, p.value)).collect(),
        meta: JsonValue::Object(meta),
    })
}

pub fn module_name() -> &'static str {
    "open-sse/executors/muse-web/session.js"
}
