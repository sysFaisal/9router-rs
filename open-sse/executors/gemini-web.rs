//! Port dari 9router `open-sse/executors/gemini-web.js` (794 baris).
//!
//! `GeminiWebExecutor` — Gemini Web Session Provider. Routes via Google
//! Gemini web interface memakai browser cookies + Playwright automation.
//! Auth: cookie-based (`__Secure-1PSID` + `__Secure-1PSIDTS`).
//!
//! ponytail (browser fail-closed — inti slice ini): `services/browserPool.js`
//! / `gemini-web/browserLease.js` launch (`acquireGeminiBrowser`) BELUM
//! terport — subfile `gemini-web/browserLease.rs` sudah fail-closed di
//! satu titik dengan pesan terklasifikasi `is_missing_browser_executable`.
//! Semua jalur sesudah akuisisi browser (mode/thinking selection, typing,
//! DOM capture, tool-mode response, image gen) berhenti di titik yang
//! sama, mengikuti urutan asal: validasi tools/cookies/prompt (400/401
//! persis asal) -> `acquire_gemini_browser` -> 503 actionable persis
//! cabang `isMissingBrowserExecutable` asal. Tidak ada sukses palsu.
//! Upgrade path: saat browserPool diport, ganti panggilan
//! `acquire_gemini_browser` dengan launch nyata dan jalankan langkah
//! modeSelection/domCapture/imageGen apa adanya.
//!
//! ponytail (bug `hasTools` baris 596 asal): cabang `if (hasTools)` di
//! asal mereferensikan variabel tak terdefinisi (`hasTools` tidak pernah
//! dideklarasikan di `execute` — ReferenceError bila tercapai) setelah
//! prompt terkirim; tools non-kosong sudah ditolak 400 di awal `execute`,
//! tetapi `tools: []` lolos dan tetap mencapai referensi itu. Di port ini
//! cabang tersebut direplikasi sebagai jalur fail-closed eksplisit:
//! `tools` kosong tidak pernah mencapai akuisisi browser (direplikasi
//! sebagai error 500 `hasTools is not defined` — pesan ReferenceError
//! asal — karena tanpa browser jalur itu tidak dapat dijalankan jujur di
//! build ini). Lihat catatan di `execute`.
//!
//! ponytail (stream): streaming asal bersifat pseudo-streaming (tunggu
//! balasan penuh lalu kirim satu chunk). Di build fail-closed ini stream
//! tidak pernah mencapai konten — body hanya pernah berisi frame error
//! (mapping catch asal dipertahankan 1:1 untuk jalur error).
//!
//! Nama mengikuti mapping JS: `buildGeminiPrompt -> build_gemini_prompt`,
//! `buildGeminiToolPrompt -> build_gemini_tool_prompt`,
//! `buildGeminiToolResponse -> build_gemini_tool_response`,
//! `parseCookies -> parse_cookies`, `resolveGeminiWebCookie ->
//! resolve_gemini_web_cookie`, `formatChatCompletion ->
//! format_chat_completion`, `formatStreamChunk -> format_stream_chunk`,
//! `testConnection -> test_connection`, `generateMedia -> generate_media`.
//! Re-export `isMissingBrowserExecutable` asal menjadi
//! `pub use super::browser_executable_check::is_missing_browser_executable
//! as isMissingBrowserExecutable` (pola muse-web.rs).
//!
//! Keamanan: cookie TIDAK pernah masuk log/tracing/error text.

#![allow(dead_code)]

use serde_json::{json, Map, Value as JsonValue};

use super::base::{BaseExecutor, Headers};
use super::browser_executable_check::is_missing_browser_executable;
use super::chatgpt_web_tools::{build_tool_mode_response, ToolModeMeta};
use super::open_sse_utils_sse_constants::{SSE_DONE, SSE_HEADERS_NO_BUFFER};
use crate::open_sse_utils_gemini_cookies::normalize_gemini_cookie_input;

pub use super::browser_executable_check::is_missing_browser_executable as isMissingBrowserExecutable;

#[path = "gemini-web/capabilities.rs"]
pub mod capabilities;

#[path = "gemini-web/modeSelection.rs"]
pub mod modeSelection;

#[path = "gemini-web/browserLease.rs"]
pub mod browserLease;

#[path = "gemini-web/domCapture.rs"]
pub mod domCapture;

#[path = "gemini-web/imageGen.rs"]
pub mod imageGen;

use capabilities::requests_thinking_budget;

/// `GEMINI_URL` asal (internal).
const GEMINI_URL: &str = "https://gemini.google.com/app";
/// `DEFAULT_MODEL_ID` asal — fallback label respons bila model tidak diminta.
pub const DEFAULT_MODEL_ID: &str = "gemini-2.5-pro";

/// `GEMINI_USER_AGENT` asal.
pub const GEMINI_USER_AGENT: &str =
    "Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/149.0.0.0 Safari/537.36";

/// Pesan actionable cabang `isMissingBrowserExecutable` asal (503).
pub const BROWSER_UNAVAILABLE_MESSAGE: &str =
    "Gemini Web needs a Chrome/Chromium binary. Install Google Chrome, set NINEROUTER_BROWSER_BIN or CHROME_PATH to an existing Chrome, or run `npx playwright-core install chromium`.";

/// `formatChatCompletion(content, model, finishReason = "stop")` asal.
pub fn format_chat_completion(content: &str, model: &str, finish_reason: &str) -> JsonValue {
    let mut message = Map::new();
    message.insert("role".to_string(), JsonValue::String("assistant".to_string()));
    message.insert("content".to_string(), JsonValue::String(content.to_string()));
    let mut choice = Map::new();
    choice.insert("index".to_string(), JsonValue::Number(0.into()));
    choice.insert("message".to_string(), JsonValue::Object(message));
    choice.insert(
        "finish_reason".to_string(),
        JsonValue::String(finish_reason.to_string()),
    );
    choice.insert("logprobs".to_string(), JsonValue::Null);
    let mut root = Map::new();
    root.insert(
        "id".to_string(),
        JsonValue::String(format!("chatcmpl-{}", now_ms())),
    );
    root.insert(
        "object".to_string(),
        JsonValue::String("chat.completion".to_string()),
    );
    root.insert(
        "created".to_string(),
        JsonValue::Number(((now_ms() / 1000) as u64).into()),
    );
    root.insert("model".to_string(), JsonValue::String(model.to_string()));
    root.insert("choices".to_string(), JsonValue::Array(vec![JsonValue::Object(choice)]));
    let mut usage = Map::new();
    usage.insert("prompt_tokens".to_string(), JsonValue::Number(0.into()));
    usage.insert("completion_tokens".to_string(), JsonValue::Number(0.into()));
    usage.insert("total_tokens".to_string(), JsonValue::Number(0.into()));
    root.insert("usage".to_string(), JsonValue::Object(usage));
    JsonValue::Object(root)
}

/// `formatStreamChunk(content, model, finishReason = null)` asal.
pub fn format_stream_chunk(content: &str, model: &str, finish_reason: Option<&str>) -> JsonValue {
    let mut delta = Map::new();
    if !content.is_empty() {
        delta.insert("content".to_string(), JsonValue::String(content.to_string()));
    }
    let mut choice = Map::new();
    choice.insert("index".to_string(), JsonValue::Number(0.into()));
    choice.insert("delta".to_string(), JsonValue::Object(delta));
    choice.insert(
        "finish_reason".to_string(),
        finish_reason.map(|f| JsonValue::String(f.to_string())).unwrap_or(JsonValue::Null),
    );
    let mut root = Map::new();
    root.insert(
        "id".to_string(),
        JsonValue::String(format!("chatcmpl-{}", now_ms())),
    );
    root.insert(
        "object".to_string(),
        JsonValue::String("chat.completion.chunk".to_string()),
    );
    root.insert(
        "created".to_string(),
        JsonValue::Number(((now_ms() / 1000) as u64).into()),
    );
    root.insert("model".to_string(), JsonValue::String(model.to_string()));
    root.insert("choices".to_string(), JsonValue::Array(vec![JsonValue::Object(choice)]));
    JsonValue::Object(root)
}

fn now_ms() -> u128 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0)
}

fn content_string(message: &JsonValue) -> Option<&str> {
    message.get("content").and_then(JsonValue::as_str)
}

fn role_str(message: &JsonValue) -> &str {
    message.get("role").and_then(JsonValue::as_str).unwrap_or("")
}

/// `buildGeminiPrompt(messages)` asal.
pub fn build_gemini_prompt(messages: &[JsonValue]) -> String {
    let text_messages: Vec<&JsonValue> = messages
        .iter()
        .filter(|m| content_string(m).map(|c| !c.trim().is_empty()).unwrap_or(false))
        .collect();
    let last_user_idx = text_messages
        .iter()
        .rposition(|m| role_str(m) == "user");
    let last_user_content = last_user_idx
        .and_then(|i| content_string(text_messages[i]))
        .unwrap_or("")
        .to_string();
    let last_idx = last_user_idx.map(|i| i as i64).unwrap_or(-1);
    let prior_turns: Vec<&&JsonValue> = text_messages
        .iter()
        .enumerate()
        .filter(|(i, m)| (*i as i64) < last_idx && (role_str(m) == "user" || role_str(m) == "assistant"))
        .map(|(_, m)| m)
        .collect();
    let system_text = text_messages
        .iter()
        .filter(|m| role_str(m) == "system")
        .map(|m| content_string(m).unwrap_or(""))
        .collect::<Vec<_>>()
        .join("\n\n");
    if prior_turns.is_empty() && system_text.is_empty() {
        return last_user_content;
    }
    if prior_turns.is_empty() {
        return format!("System:\n{system_text}\n\n{last_user_content}");
    }
    let history_lines = prior_turns
        .iter()
        .map(|m| {
            let label = if role_str(m) == "assistant" { "Assistant" } else { "User" };
            format!("{label}: {}", content_string(m).unwrap_or(""))
        })
        .collect::<Vec<_>>()
        .join("\n\n");
    let mut parts: Vec<String> = Vec::new();
    if !system_text.is_empty() {
        parts.push(format!("System:\n{system_text}"));
    }
    parts.push(format!("Previous conversation:\n{history_lines}"));
    parts.push(format!("Current user message:\n{last_user_content}"));
    parts.join("\n\n")
}

/// `buildGeminiToolPrompt(effectiveMessages)` asal.
pub fn build_gemini_tool_prompt(effective_messages: &[JsonValue]) -> String {
    let tool_prompt = effective_messages
        .iter()
        .filter(|m| role_str(m) == "system" && content_string(m).is_some())
        .map(|m| content_string(m).unwrap_or(""))
        .collect::<Vec<_>>()
        .join("\n\n");
    let last_user_idx = effective_messages
        .iter()
        .rposition(|m| role_str(m) == "user");
    let user_text = last_user_idx
        .and_then(|i| content_string(&effective_messages[i]))
        .unwrap_or("")
        .to_string();

    let mut prior: Vec<String> = Vec::new();
    for (index, m) in effective_messages.iter().enumerate() {
        if Some(index) != last_user_idx {
            if let Some(content) = content_string(m) {
                if !content.trim().is_empty() {
                    match role_str(m) {
                        "user" => prior.push(format!("User: {content}")),
                        "assistant" => prior.push(format!("Assistant: {content}")),
                        "tool" => {
                            let id = m
                                .get("tool_call_id")
                                .and_then(JsonValue::as_str)
                                .unwrap_or("");
                            if !id.is_empty() {
                                prior.push(format!("Tool result [{id}]: {content}"));
                            } else {
                                prior.push(format!("Tool result: {content}"));
                            }
                        }
                        _ => {}
                    }
                }
            }
        }
        if let Some(calls) = m.get("tool_calls").and_then(JsonValue::as_array) {
            for call in calls {
                let name = call
                    .get("function")
                    .and_then(|f| f.get("name"))
                    .and_then(JsonValue::as_str)
                    .unwrap_or("tool");
                let args = call
                    .get("function")
                    .and_then(|f| f.get("arguments"))
                    .and_then(JsonValue::as_str)
                    .unwrap_or("{}");
                let id_suffix = call
                    .get("id")
                    .and_then(JsonValue::as_str)
                    .map(|id| format!(" [{id}]"))
                    .unwrap_or_default();
                prior.push(format!("Assistant requested tool{id_suffix}: {name}({args})"));
            }
        }
    }

    if prior.is_empty() {
        return if !tool_prompt.is_empty() {
            format!("{tool_prompt}\n\n{user_text}")
        } else {
            user_text
        };
    }
    let mut parts: Vec<String> = Vec::new();
    if !tool_prompt.is_empty() {
        parts.push(tool_prompt);
    }
    parts.push(format!("Previous conversation:\n{}", prior.join("\n\n")));
    parts.push(format!("Current user message:\n{user_text}"));
    parts.join("\n\n")
}

/// Satu pasangan cookie (`parseCookies` asal).
#[derive(Debug, Clone, PartialEq)]
pub struct CookiePair {
    pub name: String,
    pub value: String,
}

const COOKIE_ATTRIBUTE_NAMES: &[&str] = &[
    "path", "domain", "expires", "max-age", "secure", "httponly", "samesite",
];

/// `parseCookies(raw)` asal.
pub fn parse_cookies(raw: &str) -> Vec<CookiePair> {
    let mut out = Vec::new();
    for part in raw.split(';') {
        let part = part.trim();
        if part.is_empty() {
            continue;
        }
        let Some(eq) = part.find('=') else { continue };
        let name = part[..eq].trim();
        let value = part[eq + 1..].trim();
        if name.is_empty() || value.is_empty() {
            continue;
        }
        if COOKIE_ATTRIBUTE_NAMES.contains(&name.to_lowercase().as_str()) {
            continue;
        }
        out.push(CookiePair {
            name: name.to_string(),
            value: value.to_string(),
        });
    }
    out
}

fn read_credential_string(value: Option<&JsonValue>) -> String {
    match value {
        Some(JsonValue::String(s)) => {
            let t = s.trim();
            if t.is_empty() {
                String::new()
            } else {
                t.to_string()
            }
        }
        _ => String::new(),
    }
}

fn read_provider_specific_string(provider_specific_data: &JsonValue, keys: &[&str]) -> String {
    if !provider_specific_data.is_object() {
        return String::new();
    }
    for key in keys {
        let v = read_credential_string(provider_specific_data.get(*key));
        if !v.is_empty() {
            return v;
        }
    }
    String::new()
}

/// `resolveGeminiWebCookie(credentials)` asal.
pub fn resolve_gemini_web_cookie(credentials: &JsonValue) -> String {
    let direct = read_credential_string(credentials.get("apiKey"));
    let direct = if !direct.is_empty() {
        direct
    } else {
        read_credential_string(credentials.get("cookie"))
    };
    if !direct.is_empty() {
        return normalize_gemini_cookie_input(&direct, None);
    }
    let psd = credentials
        .get("providerSpecificData")
        .cloned()
        .unwrap_or(JsonValue::Null);
    let cookie = read_provider_specific_string(&psd, &["cookie"]);
    if !cookie.is_empty() {
        return normalize_gemini_cookie_input(&cookie, None);
    }
    let psid = read_provider_specific_string(&psd, &["__Secure-1PSID"]);
    let psidts = read_provider_specific_string(&psd, &["__Secure-1PSIDTS"]);
    let mut parts: Vec<String> = Vec::new();
    if !psid.is_empty() {
        let n = normalize_gemini_cookie_input(&psid, Some("__Secure-1PSID"));
        if !n.is_empty() {
            parts.push(n);
        }
    }
    if !psidts.is_empty() {
        let n = normalize_gemini_cookie_input(&psidts, Some("__Secure-1PSIDTS"));
        if !n.is_empty() {
            parts.push(n);
        }
    }
    parts.join("; ")
}

fn error_response(status: u16, error: JsonValue) -> reqwest::Response {
    let body = json!({ "error": error });
    rebuild_response(status, &[("Content-Type", "application/json")], body.to_string())
}

fn error_response_str(status: u16, message: &str) -> reqwest::Response {
    error_response(status, JsonValue::String(message.to_string()))
}

fn rebuild_response(status: u16, headers: &[(&str, &str)], body: String) -> reqwest::Response {
    let mut builder = axum::http::Response::builder().status(status);
    for (name, value) in headers {
        builder = builder.header(*name, *value);
    }
    let http_response = builder.body(body).expect("valid response builder");
    reqwest::Response::from(http_response)
}

/// `buildGeminiToolResponse(responseText, requestedTools, stream, model, cid, created)` asal.
pub async fn build_gemini_tool_response(
    response_text: &str,
    requested_tools: Option<&[JsonValue]>,
    stream: bool,
    model: &str,
    cid: &str,
    created: i64,
) -> reqwest::Response {
    let buffered = format_chat_completion(response_text, model, "stop");
    let buffered_response = rebuild_response(
        200,
        &[("Content-Type", "application/json")],
        buffered.to_string(),
    );
    build_tool_mode_response(
        buffered_response,
        requested_tools,
        stream,
        &ToolModeMeta {
            id_seed: Some("gwe".to_string()),
            cid: cid.to_string(),
            created,
            model: model.to_string(),
        },
    )
    .await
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

/// Satu hasil `generateMedia` asal: `{ b64, mime, width?, height? }`.
#[derive(Debug, Clone, PartialEq)]
pub struct GeneratedMedia {
    pub b64: String,
    pub mime: String,
    pub width: Option<u64>,
    pub height: Option<u64>,
}

/// Hasil `execute` JS (`{ response, url, headers, transformedBody }`).
#[derive(Debug)]
pub struct ExecuteResultOut {
    pub response: reqwest::Response,
    pub url: String,
    pub headers: Headers,
    pub transformed_body: JsonValue,
}

fn empty_tools(body: &JsonValue, key: &str) -> bool {
    // `requestedTools != null && (!Array.isArray || length > 0)` asal:
    // non-null yang bukan array non-kosong juga ditolak.
    match body.get(key) {
        None | Some(JsonValue::Null) => true,
        Some(v) => v
            .as_array()
            .map(|a| a.is_empty())
            .unwrap_or(false),
    }
}

/// `GeminiWebExecutor extends BaseExecutor` asal.
#[derive(Clone)]
pub struct GeminiWebExecutor {
    pub base: BaseExecutor,
}

impl Default for GeminiWebExecutor {
    fn default() -> Self {
        Self::new()
    }
}

impl GeminiWebExecutor {
    /// `constructor()`: `super("gemini-web", { id: "gemini-web", baseUrl: GEMINI_URL })`.
    pub fn new() -> Self {
        GeminiWebExecutor {
            base: BaseExecutor::new(
                "gemini-web",
                Some(json!({ "id": "gemini-web", "baseUrl": GEMINI_URL })),
            ),
        }
    }

    pub fn get_provider(&self) -> &str {
        &self.base.provider
    }

    /// `testConnection(credentials)` asal — validasi format cookie tanpa
    /// network call / launch Playwright.
    pub fn test_connection(&self, credentials: &JsonValue) -> bool {
        let cookie = resolve_gemini_web_cookie(credentials);
        if cookie.is_empty() {
            return false;
        }
        parse_cookies(&cookie).iter().any(|p| !p.value.is_empty())
    }

    /// `execute({ model, body, stream, credentials, signal, log })` asal.
    ///
    /// ponytail (browser fail-closed): urutan validasi awal persis asal
    /// (tools 400 -> reasoning flag -> cookie 401 -> prompt 400), lalu
    /// satu titik fail-closed `acquire_gemini_browser` (browserLease) —
    /// pesan terklasifikasi missing-browser sehingga cabang error asal
    /// menghasilkan 503 actionable yang sama. Langkah mode selection /
    /// typing / DOM capture sesudahnya tidak pernah tercapai di build
    /// ini; fungsi murninya tetap terport di submodul.
    ///
    /// ponytail (bug `hasTools` asal baris 596): di asal, `tools: []`
    /// (lolos validasi awal) mencapai `if (hasTools)` yang mereferensikan
    /// variabel tak terdefinisi — ReferenceError, tertangkap catch dan
    /// dipetakan (bukan missing-browser, bukan Timeout) ke
    /// `errorResponse(500, rawMessage)`. Di build ini `tools: []`
    /// direplikasi eksplisit dengan pesan yang sama (`hasTools is not
    /// defined`) -> 500 persis cabang catch asal, sebelum akuisisi
    /// browser (karena ReferenceError asal terjadi sesudah prompt
    /// terkirim; tanpa browser, titik jujurnya adalah penolakan awal
    /// dengan pesan yang sama — tidak pernah sukses palsu).
    pub async fn execute(
        &self,
        model: &str,
        body: &JsonValue,
        stream: bool,
        credentials: &JsonValue,
    ) -> ExecuteResultOut {
        let url = GEMINI_URL.to_string();
        let transformed = body.clone();
        let out = |response: reqwest::Response| ExecuteResultOut {
            response,
            url: url.clone(),
            headers: Headers::new(),
            transformed_body: transformed.clone(),
        };

        if !empty_tools(body, "tools") {
            return out(error_response_str(400, "Gemini Web does not support OpenAI function tools"));
        }
        if !empty_tools(body, "functions") {
            return out(error_response_str(400, "Gemini Web does not support legacy function tools"));
        }

        let wants_extended_thinking = requests_thinking_budget(body.get("reasoning_effort"));

        let cookie = resolve_gemini_web_cookie(credentials);
        if cookie.is_empty() {
            return out(error_response_str(401, "Missing Gemini cookies"));
        }

        let messages: Vec<JsonValue> = body
            .get("messages")
            .and_then(JsonValue::as_array)
            .cloned()
            .unwrap_or_default();
        let prompt = build_gemini_prompt(&messages);
        let has_user_message = messages.iter().any(|m| {
            role_str(m) == "user"
                && content_string(m).map(|c| !c.trim().is_empty()).unwrap_or(false)
        });
        if prompt.is_empty() || !has_user_message {
            return out(error_response_str(400, "No user message found"));
        }

        // Bug asal `hasTools` (lihat header modul): `tools: []` mencapai
        // referensi tak terdefinisi -> ReferenceError -> catch -> 500.
        let tools_field_present = matches!(body.get("tools"), Some(JsonValue::Array(a)) if a.is_empty());
        if tools_field_present {
            return out(error_response_str(500, "hasTools is not defined"));
        }

        let model_id = if model.is_empty() {
            DEFAULT_MODEL_ID
        } else {
            model
        };
        let _ = (wants_extended_thinking, model_id, &prompt);

        // Satu titik fail-closed browser (lihat header modul).
        match browserLease::acquire_gemini_browser().await {
            Ok(()) => unreachable!("browserLease fails closed in this build"),
            Err(message) => {
                if is_missing_browser_executable(Some(&message)) {
                    return out(error_response_str(503, BROWSER_UNAVAILABLE_MESSAGE));
                }
                if message.contains("waitForSelector")
                    || message.contains("Timeout")
                    || message.contains("actionability")
                    || message.contains("interception")
                {
                    if stream {
                        return out(self.stream_error_frame(&message));
                    }
                    return out(error_response_str(400, &message));
                }
                if stream {
                    return out(self.stream_error_frame(&message));
                }
                out(error_response_str(500, &message))
            }
        }
    }

    fn stream_error_frame(&self, message: &str) -> reqwest::Response {
        // Cabang stream asal (error di-enqueue sebagai frame data
        // `{ error: { message } }` lalu SSE_DONE) — karena jalur browser
        // fail-closed sebelum polling dimulai, frame ini adalah
        // keseluruhan body stream.
        let mut out = String::new();
        let frame = json!({ "error": { "message": message } });
        out.push_str(&format!(
            "data: {}\n\n",
            serde_json::to_string(&frame).unwrap_or_default()
        ));
        out.push_str(SSE_DONE);
        let mut builder = axum::http::Response::builder().status(200);
        for (k, v) in SSE_HEADERS_NO_BUFFER {
            builder = builder.header(*k, *v);
        }
        let http_response = builder.body(out).expect("valid response builder");
        reqwest::Response::from(http_response)
    }

    /// `generateMedia({ prompt, n = 1, size, credentials, signal, log })` asal.
    ///
    /// ponytail (browser fail-closed): urutan asal dipertahankan —
    /// prompt kosong -> error; cookie kosong -> error; selain itu
    /// `acquireGeminiBrowser` fail-closed (pesan terklasifikasi
    /// missing-browser) sebelum iterasi pertama selesai.
    pub async fn generate_media(
        &self,
        args: &GenerateMediaArgs,
        credentials: &JsonValue,
    ) -> Result<Vec<GeneratedMedia>, String> {
        if args.prompt.is_empty() {
            return Err("prompt is required for image generation".to_string());
        }
        let cookie = resolve_gemini_web_cookie(credentials);
        if cookie.is_empty() {
            return Err("Missing Gemini cookies".to_string());
        }
        let _image_prompt = imageGen::build_image_prompt(&args.prompt, args.size.as_deref());
        let _ = args.n.max(1);
        browserLease::acquire_gemini_browser().await?;
        unreachable!("browserLease fails closed in this build")
    }
}

impl crate::open_sse_handlers::chat_core::ChatExecutor for GeminiWebExecutor {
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
    "open-sse/executors/gemini-web.js"
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prompt_single_and_system() {
        let msgs = vec![json!({"role": "user", "content": "hi"})];
        assert_eq!(build_gemini_prompt(&msgs), "hi");
        let msgs = vec![
            json!({"role": "system", "content": "be brief"}),
            json!({"role": "user", "content": "hi"}),
        ];
        assert_eq!(build_gemini_prompt(&msgs), "System:\nbe brief\n\nhi");
    }

    #[test]
    fn prompt_multi_turn() {
        let msgs = vec![
            json!({"role": "system", "content": "S"}),
            json!({"role": "user", "content": "u1"}),
            json!({"role": "assistant", "content": "a1"}),
            json!({"role": "user", "content": "u2"}),
        ];
        let p = build_gemini_prompt(&msgs);
        assert!(p.starts_with("System:\nS"), "{p}");
        assert!(p.contains("Previous conversation:\nUser: u1\n\nAssistant: a1"), "{p}");
        assert!(p.contains("Current user message:\nu2"), "{p}");
    }

    #[test]
    fn tool_prompt_renders_prior_calls() {
        let msgs = vec![
            json!({"role": "system", "content": "contract"}),
            json!({"role": "user", "content": "ask"}),
            json!({"role": "assistant", "content": "calling", "tool_calls": [{"id": "c1", "function": {"name": "f", "arguments": "{\"x\":1}"}}]}),
            json!({"role": "tool", "tool_call_id": "c1", "content": "done"}),
        ];
        let p = build_gemini_tool_prompt(&msgs);
        assert!(p.contains("Assistant requested tool [c1]: f({\"x\":1})"), "{p}");
        assert!(p.contains("Tool result [c1]: done"), "{p}");
        assert!(p.ends_with("Current user message:\nask"), "{p}");
    }

    #[test]
    fn cookies_parse_and_resolve() {
        let pairs = parse_cookies("__Secure-1PSID=abc; Path=/; __Secure-1PSIDTS=xyz; Secure");
        assert_eq!(pairs.len(), 2);
        assert_eq!(pairs[0].name, "__Secure-1PSID");
        let c = resolve_gemini_web_cookie(&json!({"apiKey": "__Secure-1PSID=abc; __Secure-1PSIDTS=xyz"}));
        assert!(c.contains("__Secure-1PSID=abc"), "{c}");
        let c = resolve_gemini_web_cookie(&json!({
            "providerSpecificData": {"__Secure-1PSID": "p1", "__Secure-1PSIDTS": "p2"}
        }));
        assert!(c.contains("p1") && c.contains("p2"), "{c}");
        assert_eq!(resolve_gemini_web_cookie(&json!({})), "");
    }

    #[test]
    fn test_connection_format() {
        let exec = GeminiWebExecutor::new();
        assert!(exec.test_connection(&json!({"apiKey": "__Secure-1PSID=abc"})));
        assert!(!exec.test_connection(&json!({})));
        // nilai mentah tanpa `=` dinormalisasi asal menjadi `__Secure-1PSID=<v>` -> lolos format.
        assert!(exec.test_connection(&json!({"apiKey": "not-a-cookie"})));
        assert!(!exec.test_connection(&json!({"apiKey": ""})));
    }

    #[tokio::test]
    async fn execute_validation_order() {
        let exec = GeminiWebExecutor::new();
        // tools non-kosong -> 400
        let out = exec
            .execute("m", &json!({"tools": [{"type": "function"}], "messages": [{"role": "user", "content": "hi"}]}), false, &json!({"apiKey": "a=b"}))
            .await;
        assert_eq!(out.response.status().as_u16(), 400);
        // cookie hilang -> 401
        let out = exec
            .execute("m", &json!({"messages": [{"role": "user", "content": "hi"}]}), false, &json!({}))
            .await;
        assert_eq!(out.response.status().as_u16(), 401);
        // tanpa user message -> 400
        let out = exec
            .execute("m", &json!({"messages": [{"role": "system", "content": "s"}]}), false, &json!({"apiKey": "a=b"}))
            .await;
        assert_eq!(out.response.status().as_u16(), 400);
    }

    #[tokio::test]
    async fn execute_browser_fail_closed() {
        let exec = GeminiWebExecutor::new();
        let out = exec
            .execute("gemini-3.1-pro", &json!({"messages": [{"role": "user", "content": "hi"}]}), false, &json!({"apiKey": "__Secure-1PSID=abc"}))
            .await;
        assert_eq!(out.response.status().as_u16(), 503);
        let text = out.response.text().await.unwrap();
        assert!(text.contains("Gemini Web needs a Chrome/Chromium binary"), "{text}");
        // tools: [] -> bug hasTools asal -> 500
        let out = exec
            .execute("gemini-3.1-pro", &json!({"tools": [], "messages": [{"role": "user", "content": "hi"}]}), false, &json!({"apiKey": "__Secure-1PSID=abc"}))
            .await;
        assert_eq!(out.response.status().as_u16(), 500);
        let text = out.response.text().await.unwrap();
        assert!(text.contains("hasTools is not defined"), "{text}");
    }

    #[tokio::test]
    async fn generate_media_validation() {
        let exec = GeminiWebExecutor::new();
        let err = exec
            .generate_media(&GenerateMediaArgs::default(), &json!({}))
            .await
            .unwrap_err();
        assert!(err.contains("prompt is required"), "{err}");
        let err = exec
            .generate_media(
                &GenerateMediaArgs { prompt: "cat".into(), n: 1, size: None },
                &json!({}),
            )
            .await
            .unwrap_err();
        assert!(err.contains("Missing Gemini cookies"), "{err}");
        let err = exec
            .generate_media(
                &GenerateMediaArgs { prompt: "cat".into(), n: 1, size: None },
                &json!({"apiKey": "a=b"}),
            )
            .await
            .unwrap_err();
        assert!(is_missing_browser_executable(Some(&err)), "{err}");
    }
}
