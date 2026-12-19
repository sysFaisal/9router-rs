//! Port dari 9router `open-sse/executors/gemini-web.js` (794 baris).
//!
//! `GeminiWebExecutor` — Gemini Web Session Provider. Routes via Google
//! Gemini web interface memakai browser cookies + Playwright automation.
//! Auth: cookie-based (`__Secure-1PSID` + `__Secure-1PSIDTS`).
//!
//! Browser nyata lewat `browserLease` + `browserPool` CDP: urutan asal
//! dipertahankan — validasi tools/cookies/prompt (400/401 persis asal)
//! -> bug `hasTools` 500 -> `acquire_gemini_browser` -> seed cookie ->
//! goto `/app` -> composer -> mode/thinking selection terverifikasi ->
//! ketik prompt + kirim -> poll DOM reply -> respons. Binary absen
//! terpetakan ke 503 actionable persis cabang `isMissingBrowserExecutable`
//! asal. `release_gemini_browser` selalu dipanggil sesudah turn
//! (jalur sukses maupun error); tidak ada sukses palsu — balasan tanpa
//! teks berakhir sebagai error jujur.
//!
//! ponytail (bug `hasTools` baris 596 asal): cabang `if (hasTools)` di
//! asal mereferensikan variabel tak terdefinisi (`hasTools` tidak pernah
//! dideklarasikan di `execute` — ReferenceError bila tercapai) setelah
//! prompt terkirim; tools non-kosong sudah ditolak 400 di awal `execute`,
//! tetapi `tools: []` lolos dan tetap mencapai referensi itu. Di port ini
//! cabang tersebut direplikasi eksplisit sebagai error 500
//! `hasTools is not defined` (pesan ReferenceError asal) sebelum akuisisi
//! browser (paritas status/pesan; titik jujurnya di port CDP ini).
//!
//! ponytail (stream): streaming asal bersifat pseudo-streaming. Di sini
//! delta reply dikumpulkan selama polling lalu body SSE disusun sekali
//! di akhir (konten sama, timing tidak live). Quota watcher jaringan
//! asal (respons batchexecute) tidak punya padanan pada seam evaluate
//! CDP — session tertolak tetap terlaporkan sebagai composer timeout.
//! Gap lain: `modeSelection`/`domCapture`/`imageGen` submodul tetap
//! stub tanpa-kaca-halaman (file lain, di luar slice ini); padanan
//! sadar-halaman di file ini memakai konstanta/descriptor mereka
//! (`READ_REPLY_STATE`, `READ_IMAGE_STATE`, descriptor mode).
//! ponytail (context): asal memakai context baru per request; lease
//! me-reuse satu context pool, cookie di-seed ulang tiap turn.
//! ponytail (abort): token klien (`req.abort`, clone di trait
//! `execute_streaming`/`execute_json`) kini menginterupsi sleep poll
//! helper sadar-halaman file ini (`wait_for_composer`,
//! `fill_composer_and_send`, `select_mode_on_page`,
//! `wait_for_reply_on_page`, `wait_for_image_on_page`) dengan error
//! konstan values-free `Request aborted`; urutan poll DOM per loop
//! tidak berubah (cek state dulu, lalu tunggu). Akuisisi
//! `BrowserLeaseGuard` sengaja tidak di-race — abort hanya berlaku
//! sesudah lease didapat, di titik poll turn. Jalur `generate_media`
//! kini menerima token nyata dari pemanggil media HTTP
//! (`ImageOptions.abort` di imageGenerationCore, diteruskan adapter
//! `handlers/imageProviders/gemini-web.rs`); `None` hanya pemanggil
//! non-HTTP/test.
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

use std::time::{Duration, Instant};

use serde_json::{json, Map, Value as JsonValue};

use super::base::{BaseExecutor, Headers};
use super::browser_executable_check::is_missing_browser_executable;
use super::chatgpt_web_tools::{build_tool_mode_response, ToolModeMeta};
use super::open_sse_utils_sse_constants::{SSE_DONE, SSE_HEADERS_NO_BUFFER};
use crate::open_sse_services_browser_pool::{parse_cookie_string, CdpContextHandle};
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

use capabilities::{requests_thinking_budget, GEMINI_WEB_UNSUPPORTED_CONTROL_CODE};

/// `GEMINI_URL` asal (internal).
const GEMINI_URL: &str = "https://gemini.google.com/app";
/// URL app asal (dipakai `page.goto`).
pub const GEMINI_APP_URL: &str = GEMINI_URL;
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
    message.insert(
        "role".to_string(),
        JsonValue::String("assistant".to_string()),
    );
    message.insert(
        "content".to_string(),
        JsonValue::String(content.to_string()),
    );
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
    root.insert(
        "choices".to_string(),
        JsonValue::Array(vec![JsonValue::Object(choice)]),
    );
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
        delta.insert(
            "content".to_string(),
            JsonValue::String(content.to_string()),
        );
    }
    let mut choice = Map::new();
    choice.insert("index".to_string(), JsonValue::Number(0.into()));
    choice.insert("delta".to_string(), JsonValue::Object(delta));
    choice.insert(
        "finish_reason".to_string(),
        finish_reason
            .map(|f| JsonValue::String(f.to_string()))
            .unwrap_or(JsonValue::Null),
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
    root.insert(
        "choices".to_string(),
        JsonValue::Array(vec![JsonValue::Object(choice)]),
    );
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
    message
        .get("role")
        .and_then(JsonValue::as_str)
        .unwrap_or("")
}

/// `buildGeminiPrompt(messages)` asal.
pub fn build_gemini_prompt(messages: &[JsonValue]) -> String {
    let text_messages: Vec<&JsonValue> = messages
        .iter()
        .filter(|m| {
            content_string(m)
                .map(|c| !c.trim().is_empty())
                .unwrap_or(false)
        })
        .collect();
    let last_user_idx = text_messages.iter().rposition(|m| role_str(m) == "user");
    let last_user_content = last_user_idx
        .and_then(|i| content_string(text_messages[i]))
        .unwrap_or("")
        .to_string();
    let last_idx = last_user_idx.map(|i| i as i64).unwrap_or(-1);
    let prior_turns: Vec<&&JsonValue> = text_messages
        .iter()
        .enumerate()
        .filter(|(i, m)| {
            (*i as i64) < last_idx && (role_str(m) == "user" || role_str(m) == "assistant")
        })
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
            let label = if role_str(m) == "assistant" {
                "Assistant"
            } else {
                "User"
            };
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
                prior.push(format!(
                    "Assistant requested tool{id_suffix}: {name}({args})"
                ));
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
    rebuild_response(
        status,
        &[("Content-Type", "application/json")],
        body.to_string(),
    )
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
        Some(v) => v.as_array().map(|a| a.is_empty()).unwrap_or(false),
    }
}

/// Skrip isi composer (padanan `keyboard.insertText` asal): fokus,
/// select-all, `execCommand('insertText')` agar event `input` menyala
/// atomik (newline di prompt tidak men-submit duluan), fallback
/// textContent + InputEvent. Argumen prompt di-embed JSON oleh pool —
/// prompt tidak pernah di-log.
const FILL_COMPOSER_FN: &str = r#"((text) => {
  const el = document.querySelector(".ql-editor, [contenteditable='true']");
  if (!el) return false;
  el.focus();
  try { document.execCommand('selectAll', false, null); } catch (e) {}
  let ok = false;
  try { ok = document.execCommand('insertText', false, text); } catch (e) {}
  if (!ok) {
    el.textContent = text;
    el.dispatchEvent(new InputEvent('input', { bubbles: true, data: text }));
  }
  return ((el.innerText || el.textContent || '').length > 0);
})"#;

/// Skrip kirim (padanan `keyboard.press("Enter")` asal): klik tombol
/// Send yang aktif bila ada. ponytail: tanpa tombol Send yang cocok
/// kami gagal jujur — keydown sintetis tidak dipercaya editor.
const SEND_COMPOSER_FN: &str = r#"((_) => {
  const btns = [...document.querySelectorAll('button[aria-label*="Send" i], [data-test-id*="send-button" i]')];
  const btn = btns.find((b) => !b.disabled);
  if (btn) { btn.click(); return true; }
  return false;
})"#;

const TOGGLE_CLICK_FN: &str = r#"((arg) => {
  const el = document.querySelector(arg.toggle);
  if (!el) return false;
  el.click();
  return true;
})"#;

const INDICATOR_TEXT_FN: &str = r#"((arg) => {
  const el = document.querySelector(arg.indicator);
  if (!el) return null;
  return el.textContent || el.innerText || "";
})"#;

/// `fetchImageAsBase64` asal verbatim (data:/canvas/fetch).
/// Kegagalan -> `{ok:false}` tanpa detail (nilai tidak bocor ke error).
const FETCH_IMAGE_FN: &str = r#"async (url) => {
  if (url.startsWith("data:")) {
    const r = await fetch(url);
    const blob = await r.blob();
    return { ok: true, mime: blob.type || "image/png", b64: url.slice(url.indexOf(",") + 1) };
  }
  try {
    const img = await new Promise((resolve, reject) => {
      const el = new Image();
      el.onload = () => resolve(el);
      el.onerror = () => reject(new Error("img load failed"));
      el.src = url;
    });
    const canvas = document.createElement("canvas");
    canvas.width = img.naturalWidth;
    canvas.height = img.naturalHeight;
    canvas.getContext("2d").drawImage(img, 0, 0);
    const dataUrl = canvas.toDataURL("image/png");
    return { ok: true, mime: "image/png", b64: dataUrl.slice(dataUrl.indexOf(",") + 1) };
  } catch (e) {}
  try {
    const response = await fetch(url);
    if (!response.ok) return { ok: false };
    const blob = await response.blob();
    const buf = new Uint8Array(await blob.arrayBuffer());
    let s = "";
    for (let i = 0; i < buf.length; i += 0x8000) {
      s += String.fromCharCode(...buf.subarray(i, i + 0x8000));
    }
    return { ok: true, mime: blob.type || "image/png", b64: btoa(s) };
  } catch (e) { return { ok: false }; }
}"#;

fn generic_eval_failed() -> String {
    "Gemini composer interaction failed".to_string()
}

/// Seed cookie sesi ke context (nilai tidak pernah di-log).
async fn seed_gemini_cookies(handle: &CdpContextHandle, cookie: &str) -> Result<(), String> {
    let seeds = parse_cookie_string(cookie, ".google.com");
    handle
        .add_cookies(&seeds)
        .await
        .map_err(|_| "failed to seed Gemini cookies".to_string())
}

/// Petakan error navigasi pool (string generik) ke bentuk klasifikasi
/// cabang catch asal: timeout -> frasa `waitForSelector`.
fn map_goto_error(err: String) -> String {
    if err.contains("timed out") {
        "waitForSelector: Gemini page navigation timed out".to_string()
    } else {
        "Gemini page navigation failed".to_string()
    }
}

/// Error abort konstan values-free (SECURITY: tanpa URL page/token).
const REQUEST_ABORTED: &str = "Request aborted";

fn is_aborted(abort: &Option<tokio_util::sync::CancellationToken>) -> bool {
    abort.as_ref().is_some_and(|t| t.is_cancelled())
}

/// Jeda poll yang bisa diinterupsi token abort (pola `sleep_or_abort`
/// base.rs): token menang race atas sleep bila terpasang; `None` =
/// sleep polos persis perilaku lama.
async fn sleep_or_abort(
    wait: Duration,
    abort: &Option<tokio_util::sync::CancellationToken>,
) -> Result<(), String> {
    match abort {
        Some(token) => tokio::select! {
            biased;
            _ = token.cancelled() => Err(REQUEST_ABORTED.to_string()),
            _ = tokio::time::sleep(wait) => Ok(()),
        },
        None => {
            tokio::time::sleep(wait).await;
            Ok(())
        }
    }
}

/// Kesiapan composer (a): poll `.ql-editor` sampai 10s seperti
/// `waitForGeminiComposer` asal.
async fn wait_for_composer(
    handle: &CdpContextHandle,
    abort: Option<tokio_util::sync::CancellationToken>,
) -> Result<(), String> {
    let deadline = Instant::now() + Duration::from_millis(10_000);
    loop {
        if is_aborted(&abort) {
            return Err(REQUEST_ABORTED.to_string());
        }
        let ready = handle
            .evaluate(
                "!!document.querySelector(\".ql-editor, [contenteditable='true']\")".to_string(),
            )
            .await
            .map(|v| v == JsonValue::Bool(true))
            .unwrap_or(false);
        if ready {
            return Ok(());
        }
        if Instant::now() >= deadline {
            return Err("waitForSelector: Gemini composer did not appear within 10s".to_string());
        }
        sleep_or_abort(Duration::from_millis(400), &abort).await?;
    }
}

/// Isi prompt (b) lalu klik send (c), jeda 300ms seperti asal.
async fn fill_composer_and_send(
    handle: &CdpContextHandle,
    abort: Option<tokio_util::sync::CancellationToken>,
    text: &str,
) -> Result<(), String> {
    let filled = handle
        .evaluate_with_arg(
            FILL_COMPOSER_FN.to_string(),
            JsonValue::String(text.to_string()),
        )
        .await
        .map_err(|_| generic_eval_failed())?;
    if filled != JsonValue::Bool(true) {
        return Err(generic_eval_failed());
    }
    sleep_or_abort(Duration::from_millis(300), &abort).await?;
    let sent = handle
        .evaluate_with_arg(SEND_COMPOSER_FN.to_string(), JsonValue::Null)
        .await
        .map_err(|_| generic_eval_failed())?;
    if sent != JsonValue::Bool(true) {
        return Err("Gemini send control not found".to_string());
    }
    Ok(())
}

/// Seleksi mode sadar-halaman (padanan `selectGeminiUiMode` asal):
/// klik toggle lalu baca-balik indikator; hanya indikator cocok-pola
/// yang terkonfirmasi. Kegagalan evaluasi tidak pernah menjadi pass.
/// `Err("Request aborted")` hanya untuk cancel klien di loop poll;
/// kegagalan seleksi lain tetap `Ok(confirmed: false, reason)`.
async fn select_mode_on_page(
    handle: &CdpContextHandle,
    abort: Option<tokio_util::sync::CancellationToken>,
    descriptor: modeSelection::GeminiWebModelMode,
    timeout_ms: u64,
) -> Result<modeSelection::ModeSelectionResult, String> {
    let fail = |reason: &'static str| modeSelection::ModeSelectionResult {
        confirmed: false,
        reason: Some(reason),
        descriptor: Some(descriptor),
    };
    if descriptor.is_default {
        return Ok(modeSelection::ModeSelectionResult {
            confirmed: true,
            reason: None,
            descriptor: Some(descriptor),
        });
    }
    let (Some(toggle), Some(indicator), Some(pattern)) = (
        descriptor.toggle_selector,
        descriptor.active_indicator_selector,
        descriptor.indicator_pattern,
    ) else {
        return Ok(fail("control_not_found"));
    };
    let clicked = handle
        .evaluate_with_arg(TOGGLE_CLICK_FN.to_string(), json!({ "toggle": toggle }))
        .await
        .map(|v| v == JsonValue::Bool(true))
        .unwrap_or(false);
    if !clicked {
        return Ok(fail("control_not_found"));
    }
    let deadline = Instant::now() + Duration::from_millis(timeout_ms);
    let mut saw_indicator = false;
    loop {
        if is_aborted(&abort) {
            return Err(REQUEST_ABORTED.to_string());
        }
        let text = handle
            .evaluate_with_arg(
                INDICATOR_TEXT_FN.to_string(),
                json!({ "indicator": indicator }),
            )
            .await
            .ok()
            .and_then(|v| v.as_str().map(str::to_string));
        if let Some(text) = text {
            saw_indicator = true;
            if pattern.tests(&text) {
                return Ok(modeSelection::ModeSelectionResult {
                    confirmed: true,
                    reason: None,
                    descriptor: Some(descriptor),
                });
            }
        }
        if Instant::now() >= deadline {
            return Ok(fail(if saw_indicator {
                "indicator_mismatch"
            } else {
                "indicator_not_found"
            }));
        }
        sleep_or_abort(Duration::from_millis(250), &abort).await?;
    }
}

/// `readReplyState(page)` asal lewat handle nyata; kegagalan evaluasi
/// = state kosong (cabang catch asal: "tidak ada perubahan").
async fn read_reply_state_on_page(handle: &CdpContextHandle) -> domCapture::ReplyState {
    let value = handle
        .evaluate(domCapture::READ_REPLY_STATE.to_string())
        .await;
    let Ok(value) = value else {
        return domCapture::ReplyState::default();
    };
    domCapture::ReplyState {
        count: value.get("count").and_then(JsonValue::as_u64).unwrap_or(0) as usize,
        last_text: value
            .get("lastText")
            .and_then(JsonValue::as_str)
            .unwrap_or("")
            .to_string(),
        generating: value
            .get("generating")
            .and_then(JsonValue::as_bool)
            .unwrap_or(false),
    }
}

/// `waitForGeminiReply` asal memakai state machine murni `ReplyPoll`
/// submodul domCapture; delta dikumpulkan untuk jalur stream.
async fn wait_for_reply_on_page(
    handle: &CdpContextHandle,
    abort: Option<tokio_util::sync::CancellationToken>,
    base_count: usize,
    base_text: &str,
    deltas: &mut Vec<String>,
) -> Result<String, String> {
    let started = Instant::now();
    let mut poll = domCapture::ReplyPoll::new();
    loop {
        if is_aborted(&abort) {
            return Err(REQUEST_ABORTED.to_string());
        }
        sleep_or_abort(Duration::from_millis(domCapture::POLL_INTERVAL_MS), &abort).await?;
        let elapsed = started.elapsed().as_millis() as u64;
        if elapsed > domCapture::REPLY_TIMEOUT_MS {
            return Err("Gemini reply timed out".to_string());
        }
        if !poll.got_first && elapsed > domCapture::FIRST_TOKEN_TIMEOUT_MS {
            return Err("no first token from Gemini".to_string());
        }
        let state = read_reply_state_on_page(handle).await;
        match poll.step(&state, base_count, base_text) {
            domCapture::ReplyPollStep::Done(text) => {
                return if text.is_empty() {
                    Err("Gemini reply timed out".to_string())
                } else {
                    Ok(text)
                };
            }
            domCapture::ReplyPollStep::Delta(delta) => deltas.push(delta),
            domCapture::ReplyPollStep::Waiting => {}
        }
    }
}

/// `readImageState(page)` asal lewat handle nyata.
async fn read_image_state_on_page(handle: &CdpContextHandle) -> imageGen::ImageState {
    let value = handle
        .evaluate(imageGen::READ_IMAGE_STATE.to_string())
        .await;
    let Ok(value) = value else {
        return imageGen::ImageState::default();
    };
    let images = value
        .get("images")
        .and_then(JsonValue::as_array)
        .map(|items| {
            items
                .iter()
                .filter_map(|item| {
                    let src = item.get("src")?.as_str()?.to_string();
                    Some(imageGen::ImageStateItem {
                        src,
                        w: item.get("w").and_then(JsonValue::as_u64).unwrap_or(0),
                        h: item.get("h").and_then(JsonValue::as_u64).unwrap_or(0),
                    })
                })
                .collect()
        })
        .unwrap_or_default();
    imageGen::ImageState {
        count: value.get("count").and_then(JsonValue::as_u64).unwrap_or(0) as usize,
        generating: value
            .get("generating")
            .and_then(JsonValue::as_bool)
            .unwrap_or(false),
        images,
    }
}

/// `waitForGeminiImage` asal: poll state, unduh b64 in-page saat siap.
async fn wait_for_image_on_page(
    handle: &CdpContextHandle,
    abort: Option<tokio_util::sync::CancellationToken>,
) -> Result<imageGen::GeneratedImage, String> {
    let started = Instant::now();
    let mut saw_activity = false;
    loop {
        if is_aborted(&abort) {
            return Err(REQUEST_ABORTED.to_string());
        }
        let elapsed = started.elapsed().as_millis() as u64;
        if elapsed > imageGen::IMAGE_TIMEOUT_MS {
            return Err("Gemini image generation timed out".to_string());
        }
        sleep_or_abort(Duration::from_millis(imageGen::POLL_INTERVAL_MS), &abort).await?;
        let state = read_image_state_on_page(handle).await;
        if state.count > 0 || state.generating {
            saw_activity = true;
        }
        if !saw_activity && started.elapsed().as_millis() as u64 > imageGen::FIRST_TOKEN_TIMEOUT_MS
        {
            return Err("no first sign of activity from Gemini".to_string());
        }
        let ready = imageGen::ready_images(&state);
        if !ready.is_empty() && !state.generating {
            let image = ready.last().expect("ready checked non-empty");
            let fetched = handle
                .evaluate_with_arg(
                    FETCH_IMAGE_FN.to_string(),
                    JsonValue::String(image.src.clone()),
                )
                .await
                .map_err(|_| "failed to download generated image".to_string())?;
            if fetched.get("ok").and_then(JsonValue::as_bool) != Some(true) {
                return Err("failed to download generated image".to_string());
            }
            let b64 = fetched
                .get("b64")
                .and_then(JsonValue::as_str)
                .unwrap_or("")
                .to_string();
            if b64.is_empty() {
                return Err("failed to download generated image".to_string());
            }
            return Ok(imageGen::GeneratedImage {
                b64,
                mime: fetched
                    .get("mime")
                    .and_then(JsonValue::as_str)
                    .unwrap_or("image/png")
                    .to_string(),
                width: image.w,
                height: image.h,
            });
        }
    }
}

/// Satu generasi gambar (iterasi `generateMedia` asal).
async fn generate_one_image(
    handle: &CdpContextHandle,
    abort: Option<tokio_util::sync::CancellationToken>,
    cookie: &str,
    image_prompt: &str,
) -> Result<GeneratedMedia, String> {
    seed_gemini_cookies(handle, cookie).await?;
    handle
        .goto(GEMINI_APP_URL, 30_000)
        .await
        .map_err(map_goto_error)?;
    wait_for_composer(handle, abort.clone()).await?;
    fill_composer_and_send(handle, abort.clone(), image_prompt).await?;
    let image = wait_for_image_on_page(handle, abort).await?;
    Ok(GeneratedMedia {
        b64: image.b64,
        mime: image.mime,
        width: Some(image.width),
        height: Some(image.height),
    })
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
    /// `abort` adalah token per-request klien (`req.abort` clone dari
    /// trait); ia hanya menginterupsi sleep poll sesudah lease didapat,
    /// akuisisi lease tidak di-race terhadapnya.
    ///
    /// Urutan validasi awal persis asal (tools 400 -> reasoning flag ->
    /// cookie 401 -> prompt 400 -> bug `hasTools` 500), lalu lease nyata
    /// (`acquire_gemini_browser`) dan turn browser di
    /// `execute_with_browser`; `release_gemini_browser` dipanggil pada
    /// semua jalur sesudah akuisisi berhasil.
    ///
    /// ponytail (bug `hasTools` asal baris 596): di asal, `tools: []`
    /// (lolos validasi awal) mencapai `if (hasTools)` yang mereferensikan
    /// variabel tak terdefinisi — ReferenceError, tertangkap catch dan
    /// dipetakan (bukan missing-browser, bukan Timeout) ke
    /// `errorResponse(500, rawMessage)`. Di port ini `tools: []`
    /// direplikasi eksplisit dengan pesan yang sama (`hasTools is not
    /// defined`) -> 500 persis cabang catch asal, sebelum akuisisi
    /// browser (karena ReferenceError asal terjadi sesudah prompt
    /// terkirim; titik jujurnya di port CDP ini adalah penolakan awal
    /// dengan pesan/status yang sama).
    pub async fn execute(
        &self,
        model: &str,
        body: &JsonValue,
        stream: bool,
        credentials: &JsonValue,
        abort: Option<tokio_util::sync::CancellationToken>,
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
            return out(error_response_str(
                400,
                "Gemini Web does not support OpenAI function tools",
            ));
        }
        if !empty_tools(body, "functions") {
            return out(error_response_str(
                400,
                "Gemini Web does not support legacy function tools",
            ));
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
                && content_string(m)
                    .map(|c| !c.trim().is_empty())
                    .unwrap_or(false)
        });
        if prompt.is_empty() || !has_user_message {
            return out(error_response_str(400, "No user message found"));
        }

        // Bug asal `hasTools` (lihat header modul): `tools: []` mencapai
        // referensi tak terdefinisi -> ReferenceError -> catch -> 500.
        let tools_field_present =
            matches!(body.get("tools"), Some(JsonValue::Array(a)) if a.is_empty());
        if tools_field_present {
            return out(error_response_str(500, "hasTools is not defined"));
        }

        let model_was_requested = !model.is_empty();
        let model_id = if model_was_requested {
            model
        } else {
            DEFAULT_MODEL_ID
        };

        // Slot nyata dari lease (validasi binary di dalamnya):
        // missing-binary -> 503 actionable cabang catch asal. Guard
        // men-serialkan turn (satu page bersama di lease) dan melepas
        // lease saat drop — termasuk bila future dibatalkan.
        let (guard, handle) = match browserLease::BrowserLeaseGuard::acquire().await {
            Ok(pair) => pair,
            Err(message) => {
                return self.browser_error_out(&url, &transformed, &message, stream);
            }
        };
        let result = self
            .execute_with_browser(
                &handle,
                &url,
                &transformed,
                model_id,
                model_was_requested,
                &cookie,
                &prompt,
                wants_extended_thinking,
                stream,
                abort,
            )
            .await;
        drop(guard);
        result
    }

    /// Mapping cabang catch asal untuk error jalur browser.
    fn browser_error_out(
        &self,
        url: &str,
        transformed: &JsonValue,
        message: &str,
        stream: bool,
    ) -> ExecuteResultOut {
        let response = if message == REQUEST_ABORTED {
            // Abort klien (pesan konstan values-free): non-streaming -> 499.
            // ponytail (streaming): cabang stream tetap frame error 200 —
            // status stream sudah terkirim/tak bisa diubah sesudah header
            // stream dibuka, jadi abort hanya tampil sebagai error frame.
            if stream {
                self.stream_error_frame(message)
            } else {
                error_response_str(499, message)
            }
        } else if is_missing_browser_executable(Some(message)) {
            error_response_str(503, BROWSER_UNAVAILABLE_MESSAGE)
        } else if message.contains("waitForSelector")
            || message.contains("Timeout")
            || message.contains("actionability")
            || message.contains("interception")
        {
            if stream {
                self.stream_error_frame(message)
            } else {
                error_response_str(400, message)
            }
        } else if stream {
            self.stream_error_frame(message)
        } else {
            error_response_str(500, message)
        };
        ExecuteResultOut {
            response,
            url: url.to_string(),
            headers: Headers::new(),
            transformed_body: transformed.clone(),
        }
    }

    /// Turn browser sesudah akuisisi: seed cookie -> goto -> composer ->
    /// mode/thinking terverifikasi -> ketik+kirim -> poll reply.
    /// Pemanggil wajib `release_gemini_browser` sesudah ini.
    #[allow(clippy::too_many_arguments)]
    async fn execute_with_browser(
        &self,
        handle: &CdpContextHandle,
        url: &str,
        transformed: &JsonValue,
        model_id: &str,
        model_was_requested: bool,
        cookie: &str,
        prompt: &str,
        wants_extended_thinking: bool,
        stream: bool,
        abort: Option<tokio_util::sync::CancellationToken>,
    ) -> ExecuteResultOut {
        let out = |response: reqwest::Response| ExecuteResultOut {
            response,
            url: url.to_string(),
            headers: Headers::new(),
            transformed_body: transformed.clone(),
        };
        let fail = |message: &str| self.browser_error_out(url, transformed, message, stream);

        if let Err(message) = seed_gemini_cookies(handle, cookie).await {
            return fail(&message);
        }
        if let Err(err) = handle.goto(GEMINI_APP_URL, 30_000).await {
            return fail(&map_goto_error(err));
        }
        if let Err(message) = wait_for_composer(handle, abort.clone()).await {
            return fail(&message);
        }

        // Mode UI terverifikasi sebelum mengetik (asal: hanya bila
        // `model` diminta); tak terkonfirmasi -> 400 paritas.
        if model_was_requested {
            let selection = match modeSelection::resolve_gemini_model_mode(model_id) {
                None => Ok(modeSelection::ModeSelectionResult {
                    confirmed: false,
                    reason: Some("unknown_model"),
                    descriptor: None,
                }),
                Some(descriptor) => {
                    select_mode_on_page(handle, abort.clone(), descriptor, 5000).await
                }
            };
            let selection = match selection {
                Ok(selection) => selection,
                Err(message) => return fail(&message),
            };
            if !selection.confirmed {
                return out(error_response(
                    400,
                    json!({
                        "message": modeSelection::describe_mode_selection_failure(
                            model_id,
                            selection.reason
                        ),
                        "type": "invalid_request_error",
                        "code": GEMINI_WEB_UNSUPPORTED_CONTROL_CODE,
                    }),
                ));
            }
        }

        if wants_extended_thinking {
            let selection = match select_mode_on_page(
                handle,
                abort.clone(),
                modeSelection::GEMINI_WEB_EXTENDED_THINKING_MODE,
                5000,
            )
            .await
            {
                Ok(selection) => selection,
                Err(message) => return fail(&message),
            };
            if !selection.confirmed {
                return out(error_response(
                    400,
                    json!({
                        "message": modeSelection::describe_mode_selection_failure(
                            "Extended Thinking",
                            selection.reason
                        ),
                        "type": "invalid_request_error",
                        "code": GEMINI_WEB_UNSUPPORTED_CONTROL_CODE,
                    }),
                ));
            }
        }

        if let Err(message) = fill_composer_and_send(handle, abort.clone(), prompt).await {
            return fail(&message);
        }

        // Base reply dibaca sesudah kirim, persis urutan asal.
        let base = read_reply_state_on_page(handle).await;
        let mut deltas: Vec<String> = Vec::new();
        let reply =
            match wait_for_reply_on_page(handle, abort, base.count, &base.last_text, &mut deltas).await {
                Ok(text) => text,
                Err(message) => return fail(&message),
            };

        if stream {
            let mut body = String::new();
            let emit = |body: &mut String, chunk: JsonValue| {
                body.push_str(&format!(
                    "data: {}\n\n",
                    serde_json::to_string(&chunk).unwrap_or_default()
                ));
            };
            if deltas.is_empty() {
                emit(&mut body, format_stream_chunk(&reply, model_id, None));
            } else {
                for delta in &deltas {
                    emit(&mut body, format_stream_chunk(delta, model_id, None));
                }
            }
            emit(&mut body, format_stream_chunk("", model_id, Some("stop")));
            body.push_str(SSE_DONE);
            let mut builder = axum::http::Response::builder().status(200);
            for (k, v) in SSE_HEADERS_NO_BUFFER {
                builder = builder.header(*k, *v);
            }
            let http_response = builder.body(body).expect("valid response builder");
            return out(reqwest::Response::from(http_response));
        }

        out(rebuild_response(
            200,
            &[("Content-Type", "application/json")],
            format_chat_completion(&reply, model_id, "stop").to_string(),
        ))
    }

    fn stream_error_frame(&self, message: &str) -> reqwest::Response {
        // Cabang stream asal (error di-enqueue sebagai frame data
        // `{ error: { message } }` lalu SSE_DONE). Di port ini error
        // jalur browser terjadi sebelum body stream sukses disusun,
        // jadi frame ini adalah keseluruhan body stream.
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
    /// Urutan asal dipertahankan — prompt kosong -> error; cookie kosong
    /// -> error; lalu per gambar: acquire lease nyata -> seed cookie ->
    /// goto -> composer -> ketik prompt gambar + kirim -> poll DOM
    /// gambar -> unduh base64 in-page. Release selalu sesudah acquire
    /// berhasil (termasuk jalur error); error akuisisi diteruskan apa
    /// adanya agar klasifikasi missing-binary pemanggil tetap bekerja.
    pub async fn generate_media(
        &self,
        args: &GenerateMediaArgs,
        credentials: &JsonValue,
        abort: Option<tokio_util::sync::CancellationToken>,
    ) -> Result<Vec<GeneratedMedia>, String> {
        if args.prompt.is_empty() {
            return Err("prompt is required for image generation".to_string());
        }
        let cookie = resolve_gemini_web_cookie(credentials);
        if cookie.is_empty() {
            return Err("Missing Gemini cookies".to_string());
        }
        let image_prompt = imageGen::build_image_prompt(&args.prompt, args.size.as_deref());
        let mut results = Vec::new();
        for _ in 0..args.n.max(1) {
            let (guard, handle) = browserLease::BrowserLeaseGuard::acquire().await?;
            let one = generate_one_image(&handle, abort.clone(), &cookie, &image_prompt).await;
            drop(guard);
            results.push(one?);
        }
        Ok(results)
    }
}

impl crate::open_sse_handlers::chat_core::ChatExecutor for GeminiWebExecutor {
    async fn execute_streaming(
        &self,
        req: crate::open_sse_handlers::chat_core::ExecutorRequest,
    ) -> Result<reqwest::Response, String> {
        Ok(self
            .execute(&req.model, &req.body, true, &req.credentials, Some(req.abort.clone()))
            .await
            .response)
    }

    async fn execute_json(
        &self,
        req: crate::open_sse_handlers::chat_core::ExecutorRequest,
    ) -> Result<reqwest::Response, String> {
        Ok(self
            .execute(&req.model, &req.body, false, &req.credentials, Some(req.abort.clone()))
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
        assert!(
            p.contains("Previous conversation:\nUser: u1\n\nAssistant: a1"),
            "{p}"
        );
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
        assert!(
            p.contains("Assistant requested tool [c1]: f({\"x\":1})"),
            "{p}"
        );
        assert!(p.contains("Tool result [c1]: done"), "{p}");
        assert!(p.ends_with("Current user message:\nask"), "{p}");
    }

    #[test]
    fn cookies_parse_and_resolve() {
        let pairs = parse_cookies("__Secure-1PSID=abc; Path=/; __Secure-1PSIDTS=xyz; Secure");
        assert_eq!(pairs.len(), 2);
        assert_eq!(pairs[0].name, "__Secure-1PSID");
        let c = resolve_gemini_web_cookie(
            &json!({"apiKey": "__Secure-1PSID=abc; __Secure-1PSIDTS=xyz"}),
        );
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
            .execute("m", &json!({"tools": [{"type": "function"}], "messages": [{"role": "user", "content": "hi"}]}), false, &json!({"apiKey": "a=b"}), None)
            .await;
        assert_eq!(out.response.status().as_u16(), 400);
        // cookie hilang -> 401
        let out = exec
            .execute(
                "m",
                &json!({"messages": [{"role": "user", "content": "hi"}]}),
                false,
                &json!({}),
                None,
            )
            .await;
        assert_eq!(out.response.status().as_u16(), 401);
        // tanpa user message -> 400
        let out = exec
            .execute(
                "m",
                &json!({"messages": [{"role": "system", "content": "s"}]}),
                false,
                &json!({"apiKey": "a=b"}),
                None,
            )
            .await;
        assert_eq!(out.response.status().as_u16(), 400);
    }

    #[tokio::test]
    async fn sleep_or_abort_honors_token() {
        let token = tokio_util::sync::CancellationToken::new();
        token.cancel();
        assert!(is_aborted(&Some(token.clone())));
        assert!(!is_aborted(&None));
        let err = sleep_or_abort(std::time::Duration::from_secs(60), &Some(token))
            .await
            .unwrap_err();
        assert_eq!(err, "Request aborted");
        assert!(sleep_or_abort(std::time::Duration::from_millis(1), &None)
            .await
            .is_ok());
    }

    #[test]
    fn browser_error_out_abort_non_streaming_is_499_streaming_is_200_frame() {
        let exec = GeminiWebExecutor::new();
        let out = exec.browser_error_out(GEMINI_APP_URL, &json!({}), REQUEST_ABORTED, false);
        assert_eq!(out.response.status().as_u16(), 499);
        let out = exec.browser_error_out(GEMINI_APP_URL, &json!({}), REQUEST_ABORTED, true);
        assert_eq!(out.response.status().as_u16(), 200);
    }

    // Env proses-global: test yang memaksa missing-binary diserialisasi
    // terhadap satu sama lain lewat guard ini.
    static MISSING_BINARY_GUARD: std::sync::Mutex<()> = std::sync::Mutex::new(());

    fn force_missing_binary() -> Option<std::ffi::OsString> {
        let previous = std::env::var_os("NINEROUTER_BROWSER_BIN");
        std::env::set_var(
            "NINEROUTER_BROWSER_BIN",
            "/nonexistent-9router-rs/no-chrome-here",
        );
        previous
    }

    fn restore_binary_env(previous: Option<std::ffi::OsString>) {
        match previous {
            Some(v) => std::env::set_var("NINEROUTER_BROWSER_BIN", v),
            None => std::env::remove_var("NINEROUTER_BROWSER_BIN"),
        }
    }

    #[tokio::test]
    async fn execute_missing_binary_actionable_503() {
        let _guard = MISSING_BINARY_GUARD
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let previous = force_missing_binary();
        let exec = GeminiWebExecutor::new();
        let out = exec
            .execute(
                "gemini-3.1-pro",
                &json!({"messages": [{"role": "user", "content": "hi"}]}),
                false,
                &json!({"apiKey": "__Secure-1PSID=abc"}),
                None,
            )
            .await;
        restore_binary_env(previous);
        assert_eq!(out.response.status().as_u16(), 503);
        let text = out.response.text().await.unwrap();
        assert!(
            text.contains("Gemini Web needs a Chrome/Chromium binary"),
            "{text}"
        );
        // tools: [] -> bug hasTools asal -> 500 (sebelum akuisisi browser)
        let out = exec
            .execute(
                "gemini-3.1-pro",
                &json!({"tools": [], "messages": [{"role": "user", "content": "hi"}]}),
                false,
                &json!({"apiKey": "__Secure-1PSID=abc"}),
                None,
            )
            .await;
        assert_eq!(out.response.status().as_u16(), 500);
        let text = out.response.text().await.unwrap();
        assert!(text.contains("hasTools is not defined"), "{text}");
    }

    #[tokio::test]
    async fn generate_media_validation() {
        let exec = GeminiWebExecutor::new();
        let err = exec
            .generate_media(&GenerateMediaArgs::default(), &json!({}), None)
            .await
            .unwrap_err();
        assert!(err.contains("prompt is required"), "{err}");
        let err = exec
            .generate_media(
                &GenerateMediaArgs {
                    prompt: "cat".into(),
                    n: 1,
                    size: None,
                },
                &json!({}),
                None,
            )
            .await
            .unwrap_err();
        assert!(err.contains("Missing Gemini cookies"), "{err}");
        // Binary absen dipaksa lewat env agar tidak bergantung pada
        // Chrome terpasang di host test (dan tidak meluncurkan browser).
        let _guard = MISSING_BINARY_GUARD
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let previous = force_missing_binary();
        let result = exec
            .generate_media(
                &GenerateMediaArgs {
                    prompt: "cat".into(),
                    n: 1,
                    size: None,
                },
                &json!({"apiKey": "a=b"}),
                None,
            )
            .await;
        restore_binary_env(previous);
        let err = result.unwrap_err();
        assert!(is_missing_browser_executable(Some(&err)), "{err}");
    }
}
