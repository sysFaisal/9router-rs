//! Port dari 9router `open-sse/executors/chatgpt-web.js` (244 baris).
//!
//! `ChatGptWebExecutor` — chatgpt.com session provider (clean-room).
//! HTTP-first: sesi access token dari `/api/auth/session`, chat turn
//! plaintext HTTP (`chatHttp`), image picture_v2 HTTP (`imageGenHttp`).
//! Jalur browser (cleanRoom adapter / in-page image gen) adalah fallback
//! Turnstile yang fail-closed di build ini (Playwright belum terport) —
//! tidak pernah sukses palsu.
//!
//! ponytail (browser fail-closed): `execute_chat_gpt_web_clean_room`
//! (adapter.rs) berhenti di `create_default_session` fail-closed setelah
//! validasi/preparasi persis asal; `generate_chat_gpt_web_image`
//! (imageGen.rs) fail-closed di `ensure_first_party_bridge`. Executor ini
//! memanggilnya apa adanya; error browser hilang diklasifikasi
//! `is_missing_browser_executable` -> 503 actionable persis asal. Jalur
//! HTTP (chat/image) berfungsi penuh tanpa browser — persis niat asal
//! (browser hanya menang saat Turnstile ditegakkan).
//!
//! ponytail (signal/log): `AbortSignal` tidak dibawa (konvensi port);
//! `log` JS diganti `tracing` target `"CGPT-WEB"`/`"CGPT-WEB-IMG"`
//! persis asal di submodul.
//!
//! Nama mengikuti mapping JS: `fetchAccessToken -> fetch_access_token`,
//! `statusForAdapterError -> status_for_adapter_error`,
//! `testConnection -> test_connection`, `#executeHttp -> execute_http`,
//! `#generateOneImage -> generate_one_image`, `generateMedia ->
//! generate_media`. Re-export `isMissingBrowserExecutable` asal menjadi
//! `pub use super::browser_executable_check::is_missing_browser_executable
//! as isMissingBrowserExecutable` (pola muse-web.rs).
//!
//! Keamanan: access token / cookie TIDAK pernah masuk log.

#![allow(dead_code)]

use serde_json::{json, Value as JsonValue};

use super::base::{BaseExecutor, Headers};
use super::browser_executable_check::is_missing_browser_executable;
use super::chatgpt_web_tools::{build_tool_mode_response, ToolModeMeta};

pub use super::browser_executable_check::is_missing_browser_executable as isMissingBrowserExecutable;

#[path = "chatgpt-web/sentinel.rs"]
pub mod sentinel;

#[path = "chatgpt-web/imageSniff.rs"]
pub mod imageSniff;

#[path = "chatgpt-web/deltaV1.rs"]
pub mod deltaV1;

#[path = "chatgpt-web/firstParty.rs"]
pub mod firstParty;

#[path = "chatgpt-web/browserSession.rs"]
pub mod browserSession;

#[path = "chatgpt-web/attachments.rs"]
pub mod attachments;

#[path = "chatgpt-web/chatHttp.rs"]
pub mod chatHttp;

#[path = "chatgpt-web/imageGenHttp.rs"]
pub mod imageGenHttp;

#[path = "chatgpt-web/imageGen.rs"]
pub mod imageGen;

#[path = "chatgpt-web/adapter.rs"]
pub mod adapter;

use adapter::{build_chat_gpt_web_open_ai_response, execute_chat_gpt_web_clean_room, read_storage_state};
use chatHttp::{run_chat_gpt_web_http_turn, HttpTurnOptions};
use imageGen::generate_chat_gpt_web_image;
use imageGenHttp::{cookie_header, generate_chat_gpt_web_image_http, GenerateImageHttpOptions};

/// `CHATGPT_WEB_URL` asal.
pub const CHATGPT_WEB_URL: &str = "https://chatgpt.com";
/// `DEFAULT_USER_AGENT` asal.
pub const DEFAULT_USER_AGENT: &str =
    "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/149.0.0.0 Safari/537.36";

/// Pesan actionable cabang `isMissingBrowserExecutable` asal (503).
pub const BROWSER_UNAVAILABLE_MESSAGE: &str =
    "ChatGPT Web requires a Chrome/Chromium browser (headed). Install Google Chrome on the host (or set CHATGPT_WEB_CHROME_PATH), and run `npx playwright-core install chromium`.";

/// `fetchAccessToken({ storageState, userAgent, signal })` asal — `signal` dibuang.
async fn fetch_access_token(storage_state: &JsonValue, user_agent: &str) -> Result<String, (String, u16)> {
    let cookie = cookie_header(storage_state);
    let client = reqwest::Client::new();
    let mut request = client
        .get(format!("{CHATGPT_WEB_URL}/api/auth/session"))
        .header("User-Agent", user_agent)
        .header("Accept", "application/json");
    if !cookie.is_empty() {
        request = request.header("Cookie", cookie);
    }
    let response = request
        .send()
        .await
        .map_err(|e| (e.to_string(), 502))?;
    if !response.status().is_success() {
        let status = response.status().as_u16();
        return Err((
            format!("ChatGPT session unavailable (HTTP {status})"),
            if status == 403 { 401 } else if status == 0 { 502 } else { status },
        ));
    }
    let body: JsonValue = response.json().await.unwrap_or(JsonValue::Null);
    match body.get("accessToken").and_then(JsonValue::as_str) {
        Some(token) if !token.is_empty() => Ok(token.to_string()),
        _ => Err(("ChatGPT session is not signed in".to_string(), 401)),
    }
}

/// `statusForAdapterError(message)` asal — regex direplikasi manual
/// (tanpa crate regex):
/// - `/storage state|credentials|connection ID/i` -> 401
/// - 429/quota/rate-limit/image-upload-limit -> 429
/// - `/request|messages|prompt|model|tools|text content|reasoning effort/i` -> 400
/// - lain -> 502
pub fn status_for_adapter_error(message: &str) -> u16 {
    let lower = message.to_lowercase();
    if lower.contains("storage state") || lower.contains("credentials") || lower.contains("connection id") {
        return 401;
    }
    if is_quota_error(&lower) {
        return 429;
    }
    if ["request", "messages", "prompt", "model", "tools", "text content", "reasoning effort"]
        .iter()
        .any(|needle| lower.contains(needle))
    {
        return 400;
    }
    502
}

fn is_quota_error(lower: &str) -> bool {
    // `\bHTTP[_\s-]*429\b` / `\bstatus\s+429\b` — cari "429" dengan konteks.
    if contains_429_context(lower) {
        return true;
    }
    // `\brate[-_\s]?limit(?:ed)?\b`
    if lower.contains("rate-limit")
        || lower.contains("rate_limit")
        || lower.contains("rate limit")
        || lower.contains("rate-limited")
        || lower.contains("ratelimit")
        || lower.contains("rate limited")
    {
        return true;
    }
    // `\bquota\s+(?:exhausted|reached|exceeded)\b`
    for suffix in ["quota exhausted", "quota reached", "quota exceeded"] {
        if lower.contains(suffix) {
            return true;
        }
    }
    // `\b(?:image(?:\s+upload)?|upload|usage)\s+limit\s+(?:reached|exceeded)\b`
    // `\breached\s+(?:your\s+)?(?:image(?:\s+upload)?|upload|usage)\s+limit\b`
    for subject in ["image upload", "image", "upload", "usage"] {
        for suffix in [" limit reached", " limit exceeded"] {
            if lower.contains(&format!("{subject}{suffix}")) {
                return true;
            }
        }
        if lower.contains(&format!("reached your {subject} limit"))
            || lower.contains(&format!("reached {subject} limit"))
        {
            return true;
        }
    }
    false
}

fn contains_429_context(lower: &str) -> bool {
    // Tokenisasi sederhana: "429" sebagai kata (bukan bagian angka lain).
    let bytes = lower.as_bytes();
    let mut from = 0usize;
    while let Some(pos) = lower[from..].find("429") {
        let idx = from + pos;
        let before_ok = idx == 0 || {
            let b = bytes[idx - 1];
            !(b.is_ascii_alphanumeric() || b == b'_')
        };
        let after = idx + 3;
        let after_ok = after >= bytes.len() || {
            let b = bytes[after];
            !(b.is_ascii_alphanumeric() || b == b'_')
        };
        if before_ok && after_ok {
            // konteks: "http" sebelum (dengan _/spasi/- di antaranya),
            // "status" sebelum, atau token mandiri "429".
            let head = lower[..idx].trim_end_matches(['_', ' ', '-']);
            if head.ends_with("http") || head.ends_with("status") {
                return true;
            }
            // `\bstatus\s+429\b` / `HTTP 429` — head kosong (pesan diawali angka).
            if head.is_empty() {
                return true;
            }
        }
        from = idx + 3;
    }
    false
}

fn error_response(status: u16, message: &str) -> reqwest::Response {
    rebuild_response(
        status,
        &[("Content-Type", "application/json")],
        json!({ "error": { "message": message } }).to_string(),
    )
}

fn rebuild_response(status: u16, headers: &[(&str, &str)], body: String) -> reqwest::Response {
    let mut builder = axum::http::Response::builder().status(status);
    for (name, value) in headers {
        builder = builder.header(*name, *value);
    }
    let http_response = builder.body(body).expect("valid response builder");
    reqwest::Response::from(http_response)
}

fn provider_user_agent(credentials: &JsonValue) -> String {
    credentials
        .get("providerSpecificData")
        .and_then(|d| d.get("customUserAgent"))
        .and_then(JsonValue::as_str)
        .map(|s| s.trim())
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .unwrap_or_else(|| DEFAULT_USER_AGENT.to_string())
}

/// Hasil `execute` JS (`{ response, url, headers, transformedBody }`).
#[derive(Debug)]
pub struct ExecuteResultOut {
    pub response: reqwest::Response,
    pub url: String,
    pub headers: Headers,
    pub transformed_body: JsonValue,
}

fn result_out(response: reqwest::Response, transformed_body: &JsonValue) -> ExecuteResultOut {
    ExecuteResultOut {
        response,
        url: CHATGPT_WEB_URL.to_string(),
        headers: Headers::new(),
        transformed_body: transformed_body.clone(),
    }
}

/// Argumen `generateMedia({...})` asal.
#[derive(Debug, Clone)]
pub struct GenerateMediaArgs {
    pub prompt: String,
    pub n: u32,
    pub size: Option<String>,
}

impl Default for GenerateMediaArgs {
    fn default() -> Self {
        GenerateMediaArgs {
            prompt: String::new(),
            n: 1,
            size: None,
        }
    }
}

/// Satu hasil `generateMedia` asal HTTP: `{ b64, mime }`.
#[derive(Debug, Clone, PartialEq)]
pub struct GeneratedMedia {
    pub b64: String,
    pub mime: String,
}

/// `ChatGptWebExecutor extends BaseExecutor` asal.
#[derive(Clone)]
pub struct ChatGptWebExecutor {
    pub base: BaseExecutor,
}

impl Default for ChatGptWebExecutor {
    fn default() -> Self {
        Self::new()
    }
}

impl ChatGptWebExecutor {
    /// `constructor()`: `super("chatgpt-web", { id: "chatgpt-web", baseUrl: CHATGPT_WEB_URL })`.
    pub fn new() -> Self {
        ChatGptWebExecutor {
            base: BaseExecutor::new(
                "chatgpt-web",
                Some(json!({ "id": "chatgpt-web", "baseUrl": CHATGPT_WEB_URL })),
            ),
        }
    }

    pub fn get_provider(&self) -> &str {
        &self.base.provider
    }

    /// `testConnection(credentials)` asal — JSON storage-state valid atau
    /// token sesi mentah berpola JWT/cookie.
    pub fn test_connection(&self, credentials: &JsonValue) -> bool {
        let raw = credentials
            .get("providerSpecificData")
            .and_then(|d| d.get("storageState"))
            .or_else(|| credentials.get("apiKey"));
        let Some(JsonValue::String(raw)) = raw else {
            return false;
        };
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            return false;
        }
        if trimmed.starts_with('{') {
            return serde_json::from_str::<JsonValue>(trimmed).is_ok();
        }
        // `/__Secure-next-auth\.session-token|^[\w-]+\.[\w-]+\.[\w-]+$/`
        if trimmed.contains("__Secure-next-auth.session-token") {
            return true;
        }
        jwt_shaped(trimmed)
    }

    /// `execute(input)` asal — HTTP-first, lalu browser cleanRoom.
    pub async fn execute(
        &self,
        model: &str,
        body: &JsonValue,
        stream: bool,
        credentials: &JsonValue,
    ) -> ExecuteResultOut {
        match self.execute_http(model, body, stream, credentials).await {
            Ok(Some(response)) => return result_out(response, body),
            Ok(None) => {}
            Err((message, _status)) => {
                // #executeHttp melempar error non-Turnstile -> catch outer
                // memetakan lewat statusForAdapterError / missing-browser.
                if is_missing_browser_executable(Some(&message)) {
                    return result_out(error_response(503, BROWSER_UNAVAILABLE_MESSAGE), body);
                }
                return result_out(error_response(status_for_adapter_error(&message), &message), body);
            }
        }
        match execute_chat_gpt_web_clean_room(&adapter::CleanRoomInput {
            model: model.to_string(),
            body: body.clone(),
            stream,
            credentials: credentials.clone(),
        })
        .await
        {
            Ok(response) => result_out(response, body),
            Err(message) => {
                if is_missing_browser_executable(Some(&message)) {
                    return result_out(error_response(503, BROWSER_UNAVAILABLE_MESSAGE), body);
                }
                result_out(error_response(status_for_adapter_error(&message), &message), body)
            }
        }
    }

    /// `#executeHttp(input)` asal. `Ok(None)` = jalur browser harus
    /// mengambil alih (gagal readStorageState / Turnstile).
    async fn execute_http(
        &self,
        model: &str,
        body: &JsonValue,
        stream: bool,
        credentials: &JsonValue,
    ) -> Result<Option<reqwest::Response>, (String, u16)> {
        let storage_state = match read_storage_state(credentials) {
            Ok(s) => s,
            Err(_) => return Ok(None),
        };
        let user_agent = provider_user_agent(credentials);
        let turn = match self
            .http_turn(&storage_state, &user_agent, body)
            .await
        {
            Ok(t) => t,
            Err(message) => {
                if message.contains("TURNSTILE_REQUIRED") || message.to_lowercase().contains("turnstile") {
                    return Ok(None);
                }
                let status = status_for_adapter_error(&message);
                return Err((message, status));
            }
        };

        if !turn.has_tools {
            return Ok(Some(build_chat_gpt_web_open_ai_response(
                model,
                &turn.text,
                stream,
                None,
                None,
            )));
        }
        let buffered = build_chat_gpt_web_open_ai_response(model, &turn.text, false, None, None);
        let requested: Vec<JsonValue> = turn
            .requested_tools
            .as_array()
            .cloned()
            .unwrap_or_default();
        let response = build_tool_mode_response(
            buffered,
            Some(&requested),
            stream,
            &ToolModeMeta {
                id_seed: Some("call".to_string()),
                cid: format!("chatcmpl-{}", uuid::Uuid::new_v4()),
                created: now_sec(),
                model: model.to_string(),
            },
        )
        .await;
        Ok(Some(response))
    }

    async fn http_turn(
        &self,
        storage_state: &JsonValue,
        user_agent: &str,
        body: &JsonValue,
    ) -> Result<chatHttp::HttpTurnResult, String> {
        let access_token = fetch_access_token(storage_state, user_agent)
            .await
            .map_err(|(message, _status)| message)?;
        run_chat_gpt_web_http_turn(&HttpTurnOptions {
            base_url: CHATGPT_WEB_URL.to_string(),
            access_token,
            cookie: cookie_header(storage_state),
            user_agent: user_agent.to_string(),
            body: body.clone(),
        })
        .await
    }

    /// `generateMedia({ prompt, n = 1, size, credentials, signal, log })` asal.
    pub async fn generate_media(
        &self,
        args: &GenerateMediaArgs,
        credentials: &JsonValue,
    ) -> Result<Vec<GeneratedMedia>, String> {
        if args.prompt.is_empty() {
            return Err("prompt is required for image generation".to_string());
        }
        let storage_state = read_storage_state(credentials)?;
        let user_agent = provider_user_agent(credentials);
        let mut results = Vec::new();
        for _ in 0..args.n.max(1) {
            results.push(
                self.generate_one_image(args, credentials, &storage_state, &user_agent)
                    .await?,
            );
        }
        Ok(results)
    }

    /// `#generateOneImage({...})` asal — HTTP picture_v2 pertama; browser
    /// (in-page) hanya untuk Turnstile (fail-closed di build ini).
    async fn generate_one_image(
        &self,
        args: &GenerateMediaArgs,
        credentials: &JsonValue,
        storage_state: &JsonValue,
        user_agent: &str,
    ) -> Result<GeneratedMedia, String> {
        match self.generate_one_image_http(args, storage_state, user_agent).await {
            Ok(media) => return Ok(media),
            Err(message) => {
                if !message.contains("TURNSTILE_REQUIRED") && !message.to_lowercase().contains("turnstile") {
                    return Err(message);
                }
                tracing::warn!(target: "CGPT-WEB", "Sentinel demanded Turnstile — falling back to the browser path");
            }
        }

        let connection_id = credentials
            .get("connectionId")
            .and_then(JsonValue::as_str)
            .map(|s| s.trim())
            .filter(|s| !s.is_empty());
        let Some(_connection_id) = connection_id else {
            return Err("ChatGPT Web image generation requires a connection ID".to_string());
        };
        // ponytail: createDefaultSession (browserPool) belum terport —
        // titik fail-closed sama dengan cleanRoom; tidak ada sukses palsu.
        let _ = adapter::create_default_session(&adapter::DefaultSessionInput {
            connection_id: _connection_id.to_string(),
            storage_state: storage_state.clone(),
            selection: adapter::Selection::Picker {
                model_label: "GPT-5.6 Sol".to_string(),
                effort_index: 0,
            },
            user_agent: Some(user_agent.to_string()),
            locale: credentials
                .get("providerSpecificData")
                .and_then(|d| d.get("locale"))
                .and_then(JsonValue::as_str)
                .map(str::to_string),
            timezone: credentials
                .get("providerSpecificData")
                .and_then(|d| d.get("timezone"))
                .and_then(JsonValue::as_str)
                .map(str::to_string),
            chrome_executable_path: adapter::resolve_chat_gpt_web_chrome_executable(
                credentials
                    .get("providerSpecificData")
                    .and_then(|d| d.get("chromeExecutablePath"))
                    .and_then(JsonValue::as_str),
            ),
        })
        .await?;
        // `generateChatGptWebImage(page, {...})` — page tidak ada di build ini.
        let (b64, mime) = generate_chat_gpt_web_image(&imageGen::GenerateImageOptions {
            prompt: args.prompt.clone(),
            size_hint: args.size.clone(),
        })
        .await?;
        Ok(GeneratedMedia { b64, mime })
    }

    async fn generate_one_image_http(
        &self,
        args: &GenerateMediaArgs,
        storage_state: &JsonValue,
        user_agent: &str,
    ) -> Result<GeneratedMedia, String> {
        let access_token = fetch_access_token(storage_state, user_agent)
            .await
            .map_err(|(message, _status)| message)?;
        let (b64, mime) = generate_chat_gpt_web_image_http(&GenerateImageHttpOptions {
            base_url: CHATGPT_WEB_URL.to_string(),
            access_token,
            cookie: cookie_header(storage_state),
            user_agent: user_agent.to_string(),
            prompt: args.prompt.clone(),
            size_hint: args.size.clone(),
        })
        .await?;
        Ok(GeneratedMedia { b64, mime })
    }
}

fn jwt_shaped(value: &str) -> bool {
    // `/^[\w-]+\.[\w-]+\.[\w-]+$/`
    let parts: Vec<&str> = value.split('.').collect();
    parts.len() == 3
        && parts.iter().all(|p| {
            !p.is_empty()
                && p.chars()
                    .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
        })
}

fn now_sec() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

impl crate::open_sse_handlers::chat_core::ChatExecutor for ChatGptWebExecutor {
    async fn execute_streaming(
        &self,
        req: crate::open_sse_handlers::chat_core::ExecutorRequest,
    ) -> Result<reqwest::Response, String> {
        Ok(self
            .execute(&req.model, &req.body, true, &req.credentials)
            .await
            .response)
    }

    async fn execute_json(
        &self,
        req: crate::open_sse_handlers::chat_core::ExecutorRequest,
    ) -> Result<reqwest::Response, String> {
        Ok(self
            .execute(&req.model, &req.body, false, &req.credentials)
            .await
            .response)
    }
}

pub fn module_name() -> &'static str {
    "open-sse/executors/chatgpt-web.js"
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn status_mapping() {
        assert_eq!(status_for_adapter_error("storage state is invalid"), 401);
        assert_eq!(status_for_adapter_error("missing credentials"), 401);
        assert_eq!(status_for_adapter_error("connection ID required"), 401);
        assert_eq!(status_for_adapter_error("ChatGPT prepare failed (HTTP 429)"), 429);
        assert_eq!(status_for_adapter_error("quota exhausted for this account"), 429);
        assert_eq!(status_for_adapter_error("rate limited"), 429);
        assert_eq!(status_for_adapter_error("image upload limit reached"), 429);
        assert_eq!(status_for_adapter_error("reached your usage limit"), 429);
        assert_eq!(status_for_adapter_error("requires messages"), 400);
        assert_eq!(status_for_adapter_error("unsupported model"), 400);
        assert_eq!(status_for_adapter_error("reasoning effort banana"), 400);
        assert_eq!(status_for_adapter_error("something unexpected"), 502);
        assert_eq!(status_for_adapter_error("401"), 502);
    }

    #[test]
    fn test_connection_shapes() {
        let exec = ChatGptWebExecutor::new();
        assert!(exec.test_connection(&json!({"apiKey": "aaa.bbb.ccc"})));
        assert!(exec.test_connection(&json!({"apiKey": "__Secure-next-auth.session-token=x"})));
        assert!(exec.test_connection(&json!({"providerSpecificData": {"storageState": "{\"cookies\":[],\"origins\":[]}"}})));
        assert!(!exec.test_connection(&json!({"apiKey": "plain-token"})));
        assert!(!exec.test_connection(&json!({})));
        assert!(!exec.test_connection(&json!({"apiKey": "   "})));
    }

    #[test]
    fn jwt_shape_rules() {
        assert!(jwt_shaped("a_b.c-d.e"));
        assert!(!jwt_shaped("a.b"));
        assert!(!jwt_shaped("a..c"));
        assert!(!jwt_shaped("a.b.c.d"));
    }
}
