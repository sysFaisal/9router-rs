//! ponytail: port dari 9router `open-sse/services/webIdentity.js`
//!
//! Identity + liveness probes for web-cookie providers. A probe answers
//! three things — ok / rejected / unknown — so a flaky network never flips
//! a healthy connection to "error".
//!
//! ponytail: `fetch` global JS + `https.request` (Gemini maxHeaderSize) +
//! `grokTlsFetch` (wreq-js) diport sebagai seam [`WebIdentityFetcher`]
//! async; default menjalankan reqwest sungguhan dengan timeout 15s.
//! Helper cookie/JWT murni persis asal. Util cookie di luar scope
//! (`webCookieAuth`, `grokTlsClient` yang terdaftar) dipakai bila tersedia;
//! bila modulnya belum terdaftar di crate root, helper lokal yang setara
//! persis dipakai (gap wiring dicatat di worker_done).
//!
//! Security: credential (`Cookie`/`Authorization`) tidak pernah masuk
//! pesan error; error hanya berisi status/pesan upstream yang aman.

use base64::{engine::general_purpose::STANDARD as BASE64_STANDARD, Engine};
use serde_json::Value;
use std::collections::HashMap;
use std::future::Future;
use std::pin::Pin;
use std::time::Duration;

pub const UA: &str = "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/149.0.0.0 Safari/537.36";
pub const TIMEOUT_MS: u64 = 15000;

/// Hasil probe asal: `{ ok, status, email?, error? }`.
#[derive(Debug, Clone, PartialEq)]
pub struct WebIdentityResult {
    pub ok: bool,
    pub status: &'static str, // "valid" | "invalid" | "unknown"
    pub email: String,
    pub error: Option<String>,
}

fn ok(email: &str) -> WebIdentityResult {
    WebIdentityResult {
        ok: true,
        status: "valid",
        email: email.to_string(),
        error: None,
    }
}

fn rejected(error: &str) -> WebIdentityResult {
    WebIdentityResult {
        ok: false,
        status: "invalid",
        email: String::new(),
        error: Some(error.to_string()),
    }
}

fn unknown(error: &str) -> WebIdentityResult {
    WebIdentityResult {
        ok: false,
        status: "unknown",
        email: String::new(),
        error: Some(error.to_string()),
    }
}

/// `cookieJar(raw)` asal.
pub fn cookie_jar(raw: &str) -> HashMap<String, String> {
    let mut jar = HashMap::new();
    for part in raw.split(';') {
        let Some(eq) = part.find('=') else { continue };
        if eq == 0 {
            continue;
        }
        jar.insert(
            part[..eq].trim().to_string(),
            part[eq + 1..].trim().to_string(),
        );
    }
    jar
}

/// `decodeJwtPayload(token)` asal (base64url aman, tanpa verifikasi).
pub fn decode_jwt_payload(token: &str) -> Option<Value> {
    let stripped = token.strip_prefix("base64-").unwrap_or(token);
    let part = stripped.split('.').nth(1)?;
    if part.is_empty() {
        return None;
    }
    let mut b64 = part.to_string();
    while b64.len() % 4 != 0 {
        b64.push('=');
    }
    let normalized = b64.replace('-', "+").replace('_', "/");
    let bytes = BASE64_STANDARD.decode(normalized.as_bytes()).ok()?;
    serde_json::from_slice(&bytes).ok()
}

// --- Helper cookie setara asal (webCookieAuth.js / geminiCookies.js) ---
// ponytail: modul util tersebut belum terdaftar di crate root; helper di
// bawah direplikasi 1:1 dari asal agar probe tidak bergantung wiring baru.

fn strip_cookie_input_prefix(raw: &str) -> &str {
    let trimmed = raw.trim();
    let without_bearer = strip_prefix_ci(trimmed, "bearer ");
    strip_prefix_ci(without_bearer.trim(), "cookie:")
        .trim()
}

fn strip_prefix_ci<'a>(value: &'a str, prefix: &str) -> &'a str {
    if value.len() >= prefix.len() && value[..prefix.len()].eq_ignore_ascii_case(prefix) {
        &value[prefix.len()..]
    } else {
        value
    }
}

fn parse_json_cookies_to_header(raw: &str) -> Result<Option<String>, String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || !(trimmed.starts_with('[') || trimmed.starts_with('{')) {
        return Ok(None);
    }
    let Ok(mut parsed) = serde_json::from_str::<Value>(trimmed) else {
        return Ok(None);
    };
    if !parsed.is_array() {
        parsed = parsed
            .get("cookies")
            .cloned()
            .unwrap_or(Value::Null);
    }
    let Some(arr) = parsed.as_array() else {
        return Ok(None);
    };
    if arr.is_empty() {
        return Ok(Some(String::new()));
    }
    let mut parts = Vec::new();
    for (i, entry) in arr.iter().enumerate() {
        if !entry.is_object() {
            return Err(format!("Invalid cookie JSON at index {i}: expected an object"));
        }
        let name = entry.get("name").and_then(|v| v.as_str());
        match name.filter(|s| !s.is_empty()) {
            Some(name) => {}
            None => {
                return Err(format!(
                    "Invalid cookie JSON at index {i}: missing required field 'name'"
                ))
            }
        }
        let value = entry.get("value").and_then(|v| v.as_str());
        match value {
            Some(value) => parts.push(format!("{}={}", name.unwrap(), value)),
            None => {
                return Err(format!(
                    "Invalid cookie JSON at index {i}: missing required field 'value'"
                ))
            }
        }
    }
    Ok(Some(parts.join("; ")))
}

/// `normalizeCookieHeaderInput` asal.
pub fn normalize_cookie_header_input(raw: &str) -> Result<String, String> {
    let stripped = strip_cookie_input_prefix(raw);
    if let Some(json_result) = parse_json_cookies_to_header(stripped)? {
        return Ok(json_result);
    }
    if stripped.starts_with('[') || stripped.starts_with('{') {
        return Err(
            "Invalid cookie JSON: expected an array of cookie objects or an object with a cookies array"
                .to_string(),
        );
    }
    Ok(stripped.to_string())
}

/// `normalizeSessionCookieHeader(raw, defaultCookieName)` asal.
pub fn normalize_session_cookie_header(raw: &str, default_cookie_name: &str) -> String {
    let stripped = strip_cookie_input_prefix(raw);
    if stripped.is_empty() {
        return String::new();
    }
    if let Ok(Some(json_result)) = parse_json_cookies_to_header(stripped) {
        return json_result;
    }
    if stripped.contains('=') {
        return stripped.to_string();
    }
    format!("{default_cookie_name}={stripped}")
}

/// `extractCookieValue(raw, cookieName)` asal.
pub fn extract_cookie_value(raw: &str, cookie_name: &str) -> String {
    let trimmed = strip_cookie_input_prefix(raw);
    if trimmed.is_empty() {
        return String::new();
    }
    if trimmed.contains(';') {
        for part in trimmed.split(';') {
            let part = part.trim();
            if let Some(value) = part.strip_prefix(&format!("{cookie_name}=")) {
                let value = value.split_whitespace().next().unwrap_or(value);
                return value.to_string();
            }
        }
        return String::new();
    }
    if let Some(value) = trimmed.strip_prefix(&format!("{cookie_name}=")) {
        return value.to_string();
    }
    trimmed.to_string()
}

/// `normalizeGeminiValidationCookie(raw)` asal (geminiCookies.js): kembalikan
/// `None` bila tidak ada `__Secure-1PSID` non-kosong.
pub fn normalize_gemini_validation_cookie(raw: &str) -> Option<String> {
    let trimmed = strip_prefix_ci(raw.trim(), "cookie:").trim();
    let cookie = normalize_gemini_cookie_input(trimmed);
    if cookie.is_empty() {
        return None;
    }
    for part in cookie.split(';') {
        let part = part.trim();
        if part.to_lowercase().starts_with("__secure-1psid=") {
            let value = &part[part.find('=').unwrap() + 1..];
            if !value.trim().is_empty() {
                return Some(cookie);
            }
            return None;
        }
    }
    None
}

fn normalize_gemini_cookie_input(raw: &str) -> String {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return String::new();
    }
    let json_pairs = cookie_pairs_from_json(trimmed);
    if !json_pairs.is_empty() {
        return json_pairs.join("; ");
    }
    if trimmed.contains('=') {
        trimmed.to_string()
    } else {
        format!("__Secure-1PSID={trimmed}")
    }
}

fn cookie_pairs_from_json(raw: &str) -> Vec<String> {
    if !raw.starts_with('{') {
        return Vec::new();
    }
    let Ok(parsed) = serde_json::from_str::<Value>(raw) else {
        return Vec::new();
    };
    let cookies = match parsed.get("cookies") {
        Some(Value::Object(_)) => parsed.get("cookies").cloned().unwrap_or(Value::Null),
        _ => parsed.clone(),
    };
    let Some(obj) = cookies.as_object() else {
        return Vec::new();
    };
    obj.iter()
        .filter_map(|(name, value)| {
            let value = value.as_str()?;
            let value = value.trim();
            if value.is_empty() {
                None
            } else {
                Some(format!("{name}={value}"))
            }
        })
        .collect()
}

type FetchFuture = Pin<Box<dyn Future<Output = WebFetchResult> + Send>>;

/// Hasil `request` asal.
#[derive(Debug, Clone)]
pub struct WebFetchResult {
    pub status: u16,
    pub ok: bool,
    pub text: String,
    pub error: Option<String>,
}

impl WebFetchResult {
    pub fn failed(error: String) -> Self {
        WebFetchResult {
            status: 0,
            ok: false,
            text: String::new(),
            error: Some(error),
        }
    }
}

/// Seam HTTP (padanan `fetch`/`https.request`/`grokTlsFetch` asal).
pub trait WebIdentityFetcher: Send + Sync {
    fn request(
        &self,
        url: &str,
        method: &str,
        headers: &[(String, String)],
        body: Option<&str>,
    ) -> FetchFuture;
    /// Gemini HTTPS GET dengan header besar (2MB cap seperti asal). Default
    /// memakai `request` biasa; override boleh mengkhususkan transport.
    fn gemini_https_get(&self, path: &str, headers: &[(String, String)]) -> FetchFuture {
        self.request(
            &format!("https://gemini.google.com{path}"),
            "GET",
            headers,
            None,
        )
    }
    /// Grok TLS fetch (wreq-js di asal). Default fail-closed ke `request`
    /// biasa hanya bila pemanggil tidak memasang seam khusus — pemanggil
    /// grok-web memperlakukan kegagalan persis asal (fallback ke request).
    fn grok_tls_fetch(
        &self,
        url: &str,
        headers: &[(String, String)],
    ) -> Pin<Box<dyn Future<Output = Result<WebFetchResult, String>> + Send>> {
        let url_owned = url.to_string();
        let headers_owned = headers.to_vec();
        let future = self.request(&url_owned, "GET", &headers_owned, None);
        Box::pin(async move { Ok(future.await) })
    }
}

/// Fetcher reqwest sungguhan.
#[derive(Debug, Default)]
pub struct ReqwestWebIdentityFetcher;

impl WebIdentityFetcher for ReqwestWebIdentityFetcher {
    fn request(
        &self,
        url: &str,
        method: &str,
        headers: &[(String, String)],
        body: Option<&str>,
    ) -> FetchFuture {
        let url = url.to_string();
        let method = method.to_string();
        let headers = headers.to_vec();
        let body = body.map(str::to_string);
        Box::pin(async move {
            let client = reqwest::Client::builder()
                .timeout(Duration::from_millis(TIMEOUT_MS))
                .build()
                .unwrap_or_default();
            let mut req = match method.as_str() {
                "POST" => client.post(&url),
                _ => client.get(&url),
            }
            .header("User-Agent", UA);
            for (k, v) in &headers {
                req = req.header(k.as_str(), v.as_str());
            }
            if let Some(body) = &body {
                req = req.body(body.clone());
            }
            match req.send().await {
                Ok(res) => {
                    let status = res.status().as_u16();
                    let ok = res.status().is_success();
                    let text = res.text().await.unwrap_or_default();
                    WebFetchResult {
                        status,
                        ok,
                        text,
                        error: None,
                    }
                }
                Err(err) => WebFetchResult::failed(err.to_string()),
            }
        })
    }
}

/// `hasWebIdentityProbe(providerId)` asal.
pub fn has_web_identity_probe(provider_id: &str) -> bool {
    matches!(
        provider_id,
        "deepseek-web" | "chatgpt-web" | "grok-web" | "gemini-web" | "muse-web" | "uc-web"
    )
}

fn headers(pairs: &[(&str, &str)]) -> Vec<(String, String)> {
    pairs.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect()
}

fn parse_json(text: &str) -> Option<Value> {
    serde_json::from_str(text).ok()
}

/// Probe a web-cookie credential (via seam fetcher).
pub async fn fetch_web_identity<F: WebIdentityFetcher + ?Sized>(
    provider_id: &str,
    credential: &str,
    fetcher: &F,
) -> WebIdentityResult {
    let result = match provider_id {
        "deepseek-web" => probe_deepseek(credential, fetcher).await,
        "chatgpt-web" => probe_chatgpt(credential, fetcher).await,
        "grok-web" => probe_grok(credential, fetcher).await,
        "gemini-web" => probe_gemini(credential, fetcher).await,
        "muse-web" => probe_muse(credential, fetcher).await,
        "uc-web" => probe_uc(credential, fetcher).await,
        _ => return unknown("No identity probe for this provider"),
    };
    result
}

/// Convenience: fetcher reqwest sungguhan.
pub async fn fetch_web_identity_default(provider_id: &str, credential: &str) -> WebIdentityResult {
    fetch_web_identity(provider_id, credential, &ReqwestWebIdentityFetcher).await
}

async fn probe_deepseek<F: WebIdentityFetcher + ?Sized>(
    credential: &str,
    fetcher: &F,
) -> WebIdentityResult {
    let mut token = credential.trim().to_string();
    if let Ok(parsed) = serde_json::from_str::<Value>(&token) {
        if let Some(value) = parsed.get("value").and_then(|v| v.as_str()) {
            token = value.to_string();
        }
    }
    if token.is_empty() {
        return rejected("Missing userToken");
    }
    let auth = format!("Bearer {token}");
    let res = fetcher
        .request(
            "https://chat.deepseek.com/api/v0/users/current",
            "GET",
            &headers(&[
                ("Authorization", &auth),
                ("Accept", "*/*"),
                ("Origin", "https://chat.deepseek.com"),
                ("Referer", "https://chat.deepseek.com/"),
                ("X-Client-Bundle-Id", "com.deepseek.chat"),
                ("X-Client-Platform", "web"),
                ("X-Client-Version", "2.0.0"),
            ]),
            None,
        )
        .await;
    if res.status == 0 {
        return unknown(res.error.as_deref().unwrap_or(""));
    }
    if res.status == 401 || res.status == 403 {
        return rejected("userToken is invalid or expired");
    }
    if !res.ok {
        return unknown(&format!("DeepSeek returned HTTP {}", res.status));
    }
    let Some(json) = parse_json(&res.text) else {
        return unknown("DeepSeek returned invalid JSON");
    };
    if json.get("code").and_then(|v| v.as_f64()) == Some(40003.0) {
        return rejected("userToken is invalid or expired");
    }
    let biz = json.get("data").and_then(|d| d.get("biz_data"));
    match biz.and_then(|b| b.get("token")) {
        None => rejected("DeepSeek rejected the userToken"),
        Some(_) => ok(biz.and_then(|b| b.get("email")).and_then(|v| v.as_str()).unwrap_or("")),
    }
}

async fn probe_chatgpt<F: WebIdentityFetcher + ?Sized>(
    credential: &str,
    fetcher: &F,
) -> WebIdentityResult {
    let cookie = normalize_session_cookie_header(credential, "__Secure-next-auth.session-token");
    if cookie.is_empty() {
        return rejected("Missing session cookie");
    }
    let res = fetcher
        .request(
            "https://chatgpt.com/api/auth/session",
            "GET",
            &headers(&[("Cookie", &cookie), ("Accept", "application/json")]),
            None,
        )
        .await;
    if res.status == 0 {
        return unknown(res.error.as_deref().unwrap_or(""));
    }
    if res.status == 401 || res.status == 403 {
        return rejected("Session cookie is invalid or expired");
    }
    if !res.ok {
        return unknown(&format!("ChatGPT returned HTTP {}", res.status));
    }
    let Some(json) = parse_json(&res.text) else {
        return unknown("ChatGPT returned invalid JSON");
    };
    match json.get("user").and_then(|u| u.get("email")).and_then(|v| v.as_str()) {
        Some(email) => ok(email),
        None => rejected("ChatGPT session is not signed in"),
    }
}

async fn probe_grok<F: WebIdentityFetcher + ?Sized>(
    credential: &str,
    fetcher: &F,
) -> WebIdentityResult {
    let sso = extract_cookie_value(credential, "sso");
    let cookie = if sso.is_empty() {
        String::new()
    } else {
        format!("sso={sso}")
    };
    if cookie.is_empty() {
        return rejected("Missing sso cookie");
    }
    // UA persis `grokTlsClient::GROK_TLS_USER_AGENT` asal (modul itu di luar
    // scope slice ini dan memerlukan `super::base::Headers` di luar wiring
    // services; nilai direplikasi di sini agar probe tidak bergantung
    // registrasi modul grokTlsClient).
    let grok_ua = "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/155.0.0.0 Safari/537.36";
    let hdrs = headers(&[
        ("Cookie", credential),
        ("User-Agent", grok_ua),
        ("Accept", "application/json"),
        ("Origin", "https://grok.com"),
        ("Referer", "https://grok.com/"),
    ]);
    let res = match fetcher
        .grok_tls_fetch("https://grok.com/api/auth/session", &hdrs)
        .await
    {
        Ok(res) => res,
        Err(_) => {
            fetcher
                .request("https://grok.com/api/auth/session", "GET", &hdrs, None)
                .await
        }
    };
    if res.status == 0 {
        return unknown(res.error.as_deref().unwrap_or(""));
    }
    if res.status == 401 || res.status == 403 {
        return rejected("sso cookie is invalid or expired");
    }
    if !res.ok {
        return unknown(&format!("Grok returned HTTP {}", res.status));
    }
    let Some(json) = parse_json(&res.text) else {
        return unknown("Grok returned invalid JSON");
    };
    if json.get("status").and_then(|v| v.as_str()) != Some("authenticated") {
        return rejected("Grok session is not signed in");
    }
    ok(json
        .get("session")
        .and_then(|s| s.get("email"))
        .and_then(|v| v.as_str())
        .unwrap_or(""))
}

async fn probe_gemini<F: WebIdentityFetcher + ?Sized>(
    credential: &str,
    fetcher: &F,
) -> WebIdentityResult {
    let Some(cookie) = normalize_gemini_validation_cookie(credential) else {
        return rejected("Missing __Secure-1PSID cookie");
    };
    let res = fetcher
        .gemini_https_get(
            "/app",
            &headers(&[
                ("Cookie", &cookie),
                ("Accept", "text/html,application/xhtml+xml"),
            ]),
        )
        .await;
    if res.status == 0 {
        return unknown(res.error.as_deref().unwrap_or(""));
    }
    if res.status == 401 || res.status == 403 {
        return rejected("__Secure-1PSID cookie is invalid or expired");
    }
    if !res.ok {
        return unknown(&format!("Gemini returned HTTP {}", res.status));
    }
    // A signed-out landing page also answers 200; only a real session carries SNlM0e.
    if !contains_snlm0e(&res.text) {
        return rejected("Gemini session is not signed in");
    }
    ok("")
}

fn contains_snlm0e(text: &str) -> bool {
    // /"SNlM0e"\s*:\s*"[^"]+"/ asal.
    let mut search_from = 0usize;
    while let Some(pos) = text[search_from..].find("\"SNlM0e\"") {
        let start = search_from + pos + "\"SNlM0e\"".len();
        let rest = text[start..].trim_start();
        if let Some(after_colon) = rest.strip_prefix(':') {
            let after_colon = after_colon.trim_start();
            if let Some(quoted) = after_colon.strip_prefix('"') {
                // `[^"]+`: minimal satu karakter sebelum quote penutup.
                if quoted.starts_with('"') {
                    // string kosong "" -> tidak cocok, lanjut cari berikutnya
                } else if quoted.contains('"') {
                    return true;
                }
            }
        }
        search_from = start;
    }
    false
}

async fn probe_muse<F: WebIdentityFetcher + ?Sized>(
    credential: &str,
    fetcher: &F,
) -> WebIdentityResult {
    let cookie = match normalize_cookie_header_input(credential) {
        Ok(cookie) => cookie,
        Err(err) => return rejected(&err),
    };
    if !cookie_jar(&cookie).contains_key("hatch_sess") {
        return rejected("Missing hatch_sess cookie");
    }
    let res = fetcher
        .request(
            "https://muse.ai/api/session",
            "GET",
            &headers(&[
                ("Cookie", &cookie),
                ("Accept", "application/json"),
                ("Origin", "https://muse.ai"),
                ("Referer", "https://muse.ai/thread/new"),
            ]),
            None,
        )
        .await;
    if res.status == 0 {
        return unknown(res.error.as_deref().unwrap_or(""));
    }
    if res.status == 401 || res.status == 403 {
        return rejected("muse.ai session cookie is invalid or expired");
    }
    if !res.ok {
        return unknown(&format!("muse.ai returned HTTP {}", res.status));
    }
    ok("")
}

async fn probe_uc<F: WebIdentityFetcher + ?Sized>(
    credential: &str,
    fetcher: &F,
) -> WebIdentityResult {
    let jar = cookie_jar(credential);
    let Some(client) = jar.get("__client") else {
        return rejected("Missing __client cookie");
    };
    let clerk_origin = "https://uncensored.com";
    // Legacy __client JWTs carry `sid`; current ones only `{id, rotating_token}`,
    // so fall back to the client's own session list.
    let mut sid = decode_jwt_payload(client)
        .and_then(|payload| payload.get("sid").and_then(|v| v.as_str()).map(str::to_string))
        .unwrap_or_default();

    if sid.is_empty() {
        let cookie_header = format!("__client={client}");
        let list = fetcher
            .request(
                "https://clerk.uncensored.com/v1/client?_clerk_js_version=5.127.1",
                "GET",
                &headers(&[
                    ("Cookie", &cookie_header),
                    ("Accept", "application/json"),
                    ("Origin", clerk_origin),
                    ("Referer", &format!("{clerk_origin}/")),
                ]),
                None,
            )
            .await;
        if list.status == 0 {
            return unknown(list.error.as_deref().unwrap_or(""));
        }
        if list.status == 401 || list.status == 403 {
            return rejected("Clerk session is invalid or expired");
        }
        if !list.ok {
            return unknown(&format!("Clerk returned HTTP {}", list.status));
        }
        let Some(body) = parse_json(&list.text) else {
            return unknown("Clerk returned invalid JSON");
        };
        let payload = body
            .get("response")
            .or_else(|| body.get("client"))
            .unwrap_or(&body);
        let sessions = payload
            .get("sessions")
            .and_then(|v| v.as_array());
        let active = sessions.and_then(|arr| {
            arr.iter()
                .find(|s| s.get("status").and_then(|v| v.as_str()) == Some("active"))
                .or_else(|| arr.first())
        });
        sid = active
            .and_then(|s| s.get("id").and_then(|v| v.as_str()).map(str::to_string))
            .unwrap_or_default();
        if sid.is_empty() {
            return rejected("Not signed in to uncensored.com — use Login via Browser");
        }
    }

    let cookie_header = format!("__client={client}");
    let url = format!(
        "https://clerk.uncensored.com/v1/client/sessions/{}/tokens?_clerk_js_version=5.127.1",
        encode_uri_component(&sid)
    );
    let res = fetcher
        .request(
            &url,
            "POST",
            &headers(&[
                ("Cookie", &cookie_header),
                ("Content-Type", "application/x-www-form-urlencoded"),
                ("Origin", clerk_origin),
            ]),
            Some(""),
        )
        .await;
    if res.status == 0 {
        return unknown(res.error.as_deref().unwrap_or(""));
    }
    if res.status == 401 || res.status == 403 {
        return rejected("Clerk session is invalid or expired");
    }
    if !res.ok {
        return unknown(&format!("Clerk returned HTTP {}", res.status));
    }
    let Some(json) = parse_json(&res.text) else {
        return unknown("Clerk returned invalid JSON");
    };
    let jwt = match json.get("jwt").and_then(|v| v.as_str()) {
        Some(jwt) if !jwt.is_empty() => jwt.to_string(),
        _ => return rejected("Clerk did not mint a session token"),
    };
    let uid = decode_jwt_payload(&jwt)
        .and_then(|payload| payload.get("uid").and_then(|v| v.as_str()).map(str::to_string))
        .unwrap_or_default();
    ok(if uid.contains('@') { &uid } else { "" })
}

fn encode_uri_component(value: &str) -> String {
    let mut out = String::new();
    for byte in value.bytes() {
        let unescaped = byte.is_ascii_alphanumeric()
            || matches!(byte, b'-' | b'_' | b'.' | b'!' | b'~' | b'*' | b'\'' | b'(' | b')');
        if unescaped {
            out.push(byte as char);
        } else {
            out.push_str(&format!("%{byte:02X}"));
        }
    }
    out
}

pub fn module_name() -> &'static str {
    "open-sse/services/webIdentity.js"
}

#[cfg(test)]
mod tests {
    use super::*;

    struct StaticFetcher(Vec<WebFetchResult>);

    impl WebIdentityFetcher for StaticFetcher {
        fn request(
            &self,
            _url: &str,
            _method: &str,
            _headers: &[(String, String)],
            _body: Option<&str>,
        ) -> FetchFuture {
            let result = self.0.first().cloned().unwrap_or_else(|| WebFetchResult {
                status: 500,
                ok: false,
                text: String::new(),
                error: None,
            });
            Box::pin(async move { result })
        }
    }

    #[test]
    fn jar_jwt_and_cookie_helpers() {
        let jar = cookie_jar("a=1; b=two; =bad; c=");
        assert_eq!(jar.get("a").map(|s| s.as_str()), Some("1"));
        assert_eq!(jar.get("b").map(|s| s.as_str()), Some("two"));
        assert_eq!(jar.get("").map(|s| s.as_str()), Some("bad")); // JS: " =bad" -> key "" terinsert (eq>0)

        // JWT payload {"sid":"s1","uid":"u@x.com"} encoded base64url.
        let payload = BASE64_STANDARD.encode(br#"{"sid":"s1"}"#);
        let token = format!("h.{payload}.sig");
        let decoded = decode_jwt_payload(&token).unwrap();
        assert_eq!(decoded.get("sid").and_then(|v| v.as_str()), Some("s1"));
        assert!(decode_jwt_payload("").is_none());
        assert!(decode_jwt_payload("onlyone").is_none());

        assert_eq!(
            normalize_session_cookie_header("bare-token", "__Secure-next-auth.session-token"),
            "__Secure-next-auth.session-token=bare-token"
        );
        assert_eq!(
            normalize_session_cookie_header("a=1; b=2", "x"),
            "a=1; b=2"
        );
        assert_eq!(extract_cookie_value("foo=1; sso=eyJ; bar=2", "sso"), "eyJ");
        assert_eq!(extract_cookie_value("sso=eyJ", "sso"), "eyJ");
        assert!(normalize_gemini_validation_cookie("__Secure-1PSID=abc").is_some());
        assert!(normalize_gemini_validation_cookie("foo=bar").is_none());
        assert!(normalize_gemini_validation_cookie("Cookie: __Secure-1PSID=abc").is_some());
        assert!(contains_snlm0e(r#"{"SNlM0e":"abc"}"#));
        assert!(!contains_snlm0e(r#"{"SNlM0e":""}"#)); // `[^"]+` butuh >=1 char
        assert!(!contains_snlm0e("nothing here"));
        assert!(has_web_identity_probe("grok-web"));
        assert!(!has_web_identity_probe("openai"));
    }

    #[tokio::test]
    async fn probes_reject_without_network() {
        let fetcher = StaticFetcher(vec![]);
        let r = fetch_web_identity("deepseek-web", "", &fetcher).await;
        assert_eq!(r.status, "invalid");
        let r = fetch_web_identity("chatgpt-web", "", &fetcher).await;
        assert_eq!(r.status, "invalid");
        let r = fetch_web_identity("unknown-provider", "x", &fetcher).await;
        assert_eq!(r.status, "unknown");
        let r = fetch_web_identity("uc-web", "foo=bar", &fetcher).await;
        assert_eq!(r.status, "invalid");
    }

    #[tokio::test]
    async fn deepseek_code_40003_is_rejected() {
        let fetcher = StaticFetcher(vec![WebFetchResult {
            status: 200,
            ok: true,
            text: r#"{"code":40003}"#.to_string(),
            error: None,
        }]);
        let r = fetch_web_identity("deepseek-web", "tok12345678901234567890", &fetcher).await;
        assert_eq!(r.status, "invalid");
        assert_eq!(r.error.as_deref(), Some("userToken is invalid or expired"));
    }
}
