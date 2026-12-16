//! Port dari 9router `open-sse/executors/chatgpt-web/imageGenHttp.js` (321 baris).
//!
//! Generasi gambar HTTP murni (picture_v2): sentinel -> prepare ->
//! conversation SSE -> poll -> download. Token abort (padanan
//! `AbortSignal` asal) dipasang di poll (`poll_conversation_images`:
//! cek kepala loop + race initial/interval sleep, error konstan
//! "Request aborted"); token kini diteruskan pemanggil media HTTP
//! (`ImageOptions.abort` di imageGenerationCore -> adapter
//! imageProviders chatgpt-web -> `generate_media` executor ->
//! `generate_chat_gpt_web_image_http` di file ini); `None` hanya
//! pemanggil non-HTTP/test. Timeout per-fetch memakai
//! `tokio::time::timeout`.

#![allow(dead_code)]

use std::time::{SystemTime, UNIX_EPOCH};

use base64::Engine;
use futures_util::StreamExt;
use serde_json::{json, Value as JsonValue};

use super::sentinel::{fetch_sentinel_headers, sentinel_header};

/// `MAX_SSE_BYTES` asal.
pub const MAX_SSE_BYTES: usize = 16 * 1024 * 1024;
/// `MAX_CONVERSATION_BYTES` asal.
pub const MAX_CONVERSATION_BYTES: usize = 32 * 1024 * 1024;
/// `SSE_DEADLINE_MS` asal.
pub const SSE_DEADLINE_MS: u64 = 90_000;
/// `POLL_INITIAL_WAIT_MS` asal.
pub const POLL_INITIAL_WAIT_MS: u64 = 5_000;
/// `POLL_INTERVAL_MS` asal.
pub const POLL_INTERVAL_MS: u64 = 5_000;
/// `POLL_TIMEOUT_MS` asal.
pub const POLL_TIMEOUT_MS: u64 = 240_000;
/// `DOWNLOAD_TIMEOUT_MS` asal.
pub const DOWNLOAD_TIMEOUT_MS: u64 = 90_000;

/// Pesan abort konstan (values-free; tanpa token/URL/prompt).
const ERR_ABORTED: &str = "Request aborted";

const DEFAULT_TIMEZONE: &str = "UTC";
const DEFAULT_TZ_OFFSET_MIN: u64 = 0;

/// `ChatGptWebImageError` asal.
#[derive(Debug, Clone, PartialEq)]
pub struct ChatGptWebImageError {
    pub message: String,
    pub status: Option<u16>,
}

impl ChatGptWebImageError {
    pub fn new(message: impl Into<String>, status: u16) -> Self {
        ChatGptWebImageError {
            message: message.into(),
            status: Some(status),
        }
    }
}

impl std::fmt::Display for ChatGptWebImageError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.message)
    }
}

impl std::error::Error for ChatGptWebImageError {}

fn now_ms() -> u128 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0)
}

fn new_uuid() -> String {
    uuid::Uuid::new_v4().to_string()
}

/// `fetchWithTimeout` asal — `tokio::time::timeout` per panggilan fetch.
async fn fetch_with_timeout(
    url: &str,
    method: &str,
    headers: &[(String, String)],
    body: Option<&str>,
    timeout_ms: u64,
) -> Result<reqwest::Response, String> {
    let client = reqwest::Client::new();
    let mut request = match method {
        "POST" => client.post(url),
        _ => client.get(url),
    };
    for (k, v) in headers {
        request = request.header(k.as_str(), v.as_str());
    }
    if let Some(b) = body {
        request = request.body(b.to_string());
    }
    let send = async { request.send().await.map_err(|e| e.to_string()) };
    match tokio::time::timeout(std::time::Duration::from_millis(timeout_ms), send).await {
        Ok(r) => r,
        Err(_) => Err("request timed out".to_string()),
    }
}

/// `cookieHeader(storageState)` asal.
pub fn cookie_header(storage_state: &JsonValue) -> String {
    let cookies = storage_state
        .get("cookies")
        .and_then(JsonValue::as_array)
        .cloned()
        .unwrap_or_default();
    cookies
        .iter()
        .filter(|c| {
            c.get("name").and_then(JsonValue::as_str).is_some_and(|n| !n.is_empty())
                && c.get("value").and_then(JsonValue::as_str).is_some()
        })
        .map(|c| {
            format!(
                "{}={}",
                c.get("name").and_then(JsonValue::as_str).unwrap_or(""),
                c.get("value").and_then(JsonValue::as_str).unwrap_or("")
            )
        })
        .collect::<Vec<_>>()
        .join("; ")
}

/// `readSse(response, limit, deadlineMs)` asal.
async fn read_sse(
    mut response: reqwest::Response,
    limit: usize,
    deadline_ms: u64,
) -> String {
    let deadline = std::time::Instant::now() + std::time::Duration::from_millis(deadline_ms);
    let mut text = String::new();
    let mut stream = response.bytes_stream();
    let read_all = async {
        while let Some(chunk) = stream.next().await {
            match chunk {
                Ok(bytes) => {
                    text.push_str(&String::from_utf8_lossy(&bytes));
                    if text.len() > limit {
                        break;
                    }
                }
                Err(_) => break,
            }
        }
    };
    let _ = tokio::time::timeout_at(deadline.into(), read_all).await;
    text
}

fn collect_ids(text: &str, file_ids: &mut Vec<String>, sediment_ids: &mut Vec<String>) {
    fn add_unique(list: &mut Vec<String>, value: &str) {
        if !value.is_empty() && !list.iter().any(|v| v == value) {
            list.push(value.to_string());
        }
    }
    // /file-service:\/\/([A-Za-z0-9_-]+)/g lalu /\bfile_00000000[a-f0-9]{24}\b/g
    // lalu /sediment:\/\/([A-Za-z0-9_-]+)/g — literal scan manual.
    scan_prefixed(text, "file-service://", file_ids);
    scan_file_ids(text, file_ids);
    scan_prefixed(text, "sediment://", sediment_ids);
    fn scan_prefixed(text: &str, prefix: &str, out: &mut Vec<String>) {
        let mut from = 0usize;
        while let Some(pos) = text[from..].find(prefix) {
            let start = from + pos + prefix.len();
            let mut end = start;
            for c in text[start..].chars() {
                if c.is_ascii_alphanumeric() || c == '_' || c == '-' {
                    end += c.len_utf8();
                } else {
                    break;
                }
            }
            add_unique(out, &text[start..end]);
            from = end.max(start + 1);
        }
    }
    fn scan_file_ids(text: &str, out: &mut Vec<String>) {
        let word = "file_00000000";
        let mut from = 0usize;
        while let Some(pos) = text[from..].find(word) {
            let start = from + pos;
            let hex_start = start + word.len();
            let hex_end = hex_start + 24;
            if hex_end <= text.len()
                && text[hex_start..hex_end]
                    .chars()
                    .all(|c| c.is_ascii_hexdigit() && !c.is_ascii_uppercase())
                && (hex_end == text.len() || !is_word_char(text.as_bytes()[hex_end]))
                && (start == 0 || !is_word_char(text.as_bytes()[start - 1]))
            {
                add_unique(out, &text[start..hex_end]);
                from = hex_end;
            } else {
                from = start + 1;
            }
        }
    }
    fn is_word_char(b: u8) -> bool {
        b.is_ascii_alphanumeric() || b == b'_'
    }
}

fn auth_headers(
    access_token: &str,
    user_agent: &str,
    cookie: &str,
    sentinel: &[(String, String)],
) -> Vec<(String, String)> {
    let mut headers: Vec<(String, String)> = sentinel.to_vec();
    headers.push(("Authorization".to_string(), format!("Bearer {access_token}")));
    headers.push(("User-Agent".to_string(), user_agent.to_string()));
    if !cookie.is_empty() {
        headers.push(("Cookie".to_string(), cookie.to_string()));
    }
    headers
}

/// Konteks `ctx` asal file ini.
#[derive(Debug, Clone)]
pub struct ImageHttpContext {
    pub base_url: String,
    pub access_token: String,
    pub cookie: String,
    pub user_agent: String,
    pub sentinel: Vec<(String, String)>,
}

/// Hasil `runImageConversation` asal.
#[derive(Debug, Clone, Default)]
pub struct ImageConversationIds {
    pub conversation_id: String,
    pub file_ids: Vec<String>,
    pub sediment_ids: Vec<String>,
}

fn conversation_id_from_sse(sse_text: &str) -> String {
    // /"conversation_id"\s*:\s*"([0-9a-f-]{36})"/
    let marker = "\"conversation_id\"";
    let mut from = 0usize;
    while let Some(pos) = sse_text[from..].find(marker) {
        let mut i = from + pos + marker.len();
        while i < sse_text.len() && is_js_space(sse_text.as_bytes()[i]) {
            i += 1;
        }
        if i < sse_text.len() && sse_text.as_bytes()[i] == b':' {
            i += 1;
            while i < sse_text.len() && is_js_space(sse_text.as_bytes()[i]) {
                i += 1;
            }
            if i < sse_text.len() && sse_text.as_bytes()[i] == b'"' {
                let start = i + 1;
                let end = start + 36;
                if end <= sse_text.len()
                    && sse_text[start..end]
                        .chars()
                        .all(|c| c.is_ascii_hexdigit() || c == '-')
                    && sse_text.as_bytes().get(end) == Some(&b'"')
                {
                    return sse_text[start..end].to_string();
                }
            }
        }
        from = from + pos + marker.len();
    }
    String::new()
}

fn is_js_space(b: u8) -> bool {
    matches!(b, b' ' | b'\t' | b'\n' | 0x0b | 0x0c | b'\r')
}

async fn run_image_conversation(
    ctx: &ImageHttpContext,
    prompt: &str,
    size_hint: Option<&str>,
) -> Result<ImageConversationIds, String> {
    let base = ctx.base_url.trim_end_matches('/');
    let mut headers = auth_headers(&ctx.access_token, &ctx.user_agent, &ctx.cookie, &ctx.sentinel);
    headers.push(("Content-Type".to_string(), "application/json".to_string()));
    headers.push(("Accept".to_string(), "application/json".to_string()));
    let prepare_body = json!({
        "action": "next",
        "fork_from_shared_post": false,
        "parent_message_id": new_uuid(),
        "model": "auto",
        "client_prepare_state": "success",
        "timezone_offset_min": DEFAULT_TZ_OFFSET_MIN,
        "timezone": DEFAULT_TIMEZONE,
        "conversation_mode": {"kind": "primary_assistant"},
        "system_hints": ["picture_v2"],
        "partial_query": {
            "id": new_uuid(),
            "author": {"role": "user"},
            "content": {"content_type": "text", "parts": [prompt]},
        },
        "supports_buffering": true,
        "supported_encodings": ["v1"],
        "client_contextual_info": {"app_name": "chatgpt.com"},
    });
    let prepare = fetch_with_timeout(
        &format!("{base}/backend-api/f/conversation/prepare"),
        "POST",
        &headers,
        Some(&prepare_body.to_string()),
        60_000,
    )
    .await?;
    if !prepare.status().is_success() {
        return Err(ChatGptWebImageError::new(
            format!("ChatGPT prepare failed (HTTP {})", prepare.status().as_u16()),
            prepare.status().as_u16().max(1),
        )
        .message);
    }
    let prepare_json: JsonValue = prepare.json().await.unwrap_or(JsonValue::Null);
    let conduit_token = prepare_json
        .get("conduit_token")
        .and_then(JsonValue::as_str)
        .unwrap_or("")
        .to_string();

    let text = match size_hint {
        Some(s) if !s.is_empty() => format!("{prompt} (aspect ratio {s})"),
        _ => prompt.to_string(),
    };
    let mut conv_headers = auth_headers(&ctx.access_token, &ctx.user_agent, &ctx.cookie, &ctx.sentinel);
    conv_headers.push(("Content-Type".to_string(), "application/json".to_string()));
    conv_headers.push(("Accept".to_string(), "text/event-stream".to_string()));
    conv_headers.push(("X-Conduit-Token".to_string(), conduit_token));
    conv_headers.push(("X-Oai-Turn-Trace-Id".to_string(), new_uuid()));
    let conversation_body = json!({
        "action": "next",
        "messages": [{
            "id": new_uuid(),
            "author": {"role": "user"},
            "create_time": now_ms() / 1000,
            "content": {"content_type": "text", "parts": [text]},
            "metadata": {
                "developer_mode_connector_ids": [],
                "selected_github_repos": [],
                "selected_all_github_repos": false,
                "system_hints": ["picture_v2"],
                "serialization_metadata": {"custom_symbol_offsets": []},
            },
        }],
        "parent_message_id": new_uuid(),
        "model": "auto",
        "client_prepare_state": "sent",
        "timezone_offset_min": DEFAULT_TZ_OFFSET_MIN,
        "timezone": DEFAULT_TIMEZONE,
        "conversation_mode": {"kind": "primary_assistant"},
        "enable_message_followups": true,
        "system_hints": ["picture_v2"],
        "supports_buffering": true,
        "supported_encodings": ["v1"],
        "client_contextual_info": {
            "is_dark_mode": false,
            "time_since_loaded": 1200,
            "page_height": 1072,
            "page_width": 1724,
            "pixel_ratio": 1.2,
            "screen_height": 1440,
            "screen_width": 2560,
            "app_name": "chatgpt.com",
        },
        "paragen_cot_summary_display_override": "allow",
        "force_parallel_switch": "auto",
    });
    let conversation = fetch_with_timeout(
        &format!("{base}/backend-api/f/conversation"),
        "POST",
        &conv_headers,
        Some(&conversation_body.to_string()),
        SSE_DEADLINE_MS + 15_000,
    )
    .await?;
    if !conversation.status().is_success() {
        return Err(ChatGptWebImageError::new(
            format!(
                "ChatGPT conversation failed (HTTP {})",
                conversation.status().as_u16()
            ),
            conversation.status().as_u16().max(1),
        )
        .message);
    }
    let sse_text = read_sse(conversation, MAX_SSE_BYTES, SSE_DEADLINE_MS).await;
    let conversation_id = conversation_id_from_sse(&sse_text);
    let mut file_ids = Vec::new();
    let mut sediment_ids = Vec::new();
    collect_ids(&sse_text, &mut file_ids, &mut sediment_ids);
    Ok(ImageConversationIds {
        conversation_id,
        file_ids,
        sediment_ids,
    })
}

fn content_policy_match(text: &str) -> bool {
    // /(content policy|violat(?:es|ed|ion)|can't create|cannot create|i can't generate|i cannot generate|not able to create|unable to create|safety)/i
    let lower = text.to_lowercase();
    for needle in [
        "content policy",
        "violate",
        "violated",
        "violation",
        "can't create",
        "cannot create",
        "i can't generate",
        "i cannot generate",
        "not able to create",
        "unable to create",
        "safety",
    ] {
        if lower.contains(needle) {
            return true;
        }
    }
    false
}

fn is_error_true(text: &str) -> bool {
    // /"is_error"\s*:\s*true/
    let mut from = 0usize;
    while let Some(pos) = text[from..].find("\"is_error\"") {
        let mut i = from + pos + "\"is_error\"".len();
        while i < text.len() && is_js_space(text.as_bytes()[i]) {
            i += 1;
        }
        if i < text.len() && text.as_bytes()[i] == b':' {
            i += 1;
            while i < text.len() && is_js_space(text.as_bytes()[i]) {
                i += 1;
            }
            if text[i..].starts_with("true") {
                return true;
            }
        }
        from = from + pos + 1;
    }
    false
}

/// Jeda poll yang bisa diinterupsi token abort — pola `base.rs`
/// `sleep_or_abort`. `abort: None` = sleep polos (perilaku lama).
async fn sleep_or_abort(
    wait_ms: u64,
    abort: &Option<tokio_util::sync::CancellationToken>,
) -> Result<(), String> {
    match abort {
        Some(token) => tokio::select! {
            biased;
            _ = token.cancelled() => Err(ERR_ABORTED.to_string()),
            _ = tokio::time::sleep(std::time::Duration::from_millis(wait_ms)) => Ok(()),
        },
        None => {
            tokio::time::sleep(std::time::Duration::from_millis(wait_ms)).await;
            Ok(())
        }
    }
}

async fn poll_conversation_images(
    ctx: &ImageHttpContext,
    conversation_id: &str,
    initial: &ImageConversationIds,
    abort: &Option<tokio_util::sync::CancellationToken>,
) -> Result<ImageConversationIds, String> {
    let started = std::time::Instant::now();
    let mut file_ids = initial.file_ids.clone();
    let mut sediment_ids = initial.sediment_ids.clone();
    let mut headers = auth_headers(&ctx.access_token, &ctx.user_agent, &ctx.cookie, &ctx.sentinel);
    headers.push(("Accept".to_string(), "application/json".to_string()));
    if abort.as_ref().is_some_and(|t| t.is_cancelled()) {
        return Err(ERR_ABORTED.to_string());
    }
    sleep_or_abort(POLL_INITIAL_WAIT_MS, abort).await?;
    while started.elapsed() <= std::time::Duration::from_millis(POLL_TIMEOUT_MS) {
        if abort.as_ref().is_some_and(|t| t.is_cancelled()) {
            return Err(ERR_ABORTED.to_string());
        }
        let url = format!(
            "{}/backend-api/conversation/{}",
            ctx.base_url.trim_end_matches('/'),
            conversation_id
        );
        let res = fetch_with_timeout(&url, "GET", &headers, None, 30_000).await;
        let response = match res {
            Ok(r) if r.status().is_success() => r,
            Ok(r) => {
                tracing::debug!(target: "CGPT-WEB-IMG", "conversation poll status {}, retrying", r.status().as_u16());
                sleep_or_abort(POLL_INTERVAL_MS, abort).await?;
                continue;
            }
            Err(_) => {
                tracing::debug!(target: "CGPT-WEB-IMG", "conversation poll status network, retrying");
                sleep_or_abort(POLL_INTERVAL_MS, abort).await?;
                continue;
            }
        };
        let declared: usize = response
            .headers()
            .get("content-length")
            .and_then(|v| v.to_str().ok())
            .and_then(|s| s.parse::<usize>().ok())
            .unwrap_or(0);
        if declared > MAX_CONVERSATION_BYTES {
            return Err(ChatGptWebImageError::new(
                "ChatGPT conversation document is unexpectedly large",
                502,
            )
            .message);
        }
        let text = response.text().await.unwrap_or_default();
        if text.len() > MAX_CONVERSATION_BYTES {
            return Err(ChatGptWebImageError::new(
                "ChatGPT conversation document is unexpectedly large",
                502,
            )
            .message);
        }
        collect_ids(&text, &mut file_ids, &mut sediment_ids);
        if !file_ids.is_empty() || !sediment_ids.is_empty() {
            return Ok(ImageConversationIds {
                conversation_id: conversation_id.to_string(),
                file_ids: file_ids.into_iter().filter(|id| id != "file_upload").collect(),
                sediment_ids,
            });
        }
        if content_policy_match(&text) && is_error_true(&text) {
            return Err(ChatGptWebImageError::new(
                "ChatGPT refused the image request (content policy)",
                400,
            )
            .message);
        }
        if text.contains("ChatGPTAgentToolRateLimitException")
            || text.contains("Free plan limit for image generation")
        {
            return Err(ChatGptWebImageError::new(
                "ChatGPT account has hit its image generation quota — add another account or wait for the reset",
                429,
            )
            .message);
        }
        sleep_or_abort(POLL_INTERVAL_MS, abort).await?;
    }
    Err(ChatGptWebImageError::new("ChatGPT image generation timed out", 504).message)
}

async fn download_url(
    url: &str,
    headers: &[(String, String)],
) -> Option<(String, String)> {
    let response = fetch_with_timeout(url, "GET", headers, None, DOWNLOAD_TIMEOUT_MS)
        .await
        .ok()?;
    if !response.status().is_success() {
        return None;
    }
    let mime = response
        .headers()
        .get("content-type")
        .and_then(|v| v.to_str().ok())
        .unwrap_or("image/png")
        .split(';')
        .next()
        .unwrap_or("image/png")
        .to_string();
    let bytes = response.bytes().await.ok()?;
    if bytes.is_empty() {
        return None;
    }
    Some((
        base64::engine::general_purpose::STANDARD.encode(&bytes),
        mime,
    ))
}

async fn download_generated_image(
    ctx: &ImageHttpContext,
    conversation_id: &str,
    ids: &ImageConversationIds,
) -> Result<(String, String), String> {
    let mut json_headers = auth_headers(&ctx.access_token, &ctx.user_agent, &ctx.cookie, &ctx.sentinel);
    json_headers.push(("Accept".to_string(), "application/json".to_string()));
    let base = ctx.base_url.trim_end_matches('/');
    for file_id in &ids.file_ids {
        let url = format!("{base}/backend-api/files/{file_id}/download");
        let Ok(res) = fetch_with_timeout(&url, "GET", &json_headers, None, 60_000).await else {
            continue;
        };
        if !res.status().is_success() {
            continue;
        }
        let body: JsonValue = res.json().await.unwrap_or(JsonValue::Null);
        let download = body
            .get("download_url")
            .or_else(|| body.get("url"))
            .and_then(JsonValue::as_str)
            .unwrap_or("")
            .to_string();
        if download.is_empty() {
            continue;
        }
        if let Some(media) = download_url(&download, &json_headers).await {
            return Ok(media);
        }
    }
    for sediment_id in &ids.sediment_ids {
        let url = format!(
            "{base}/backend-api/conversation/{conversation_id}/attachment/{sediment_id}/download"
        );
        let Ok(res) = fetch_with_timeout(&url, "GET", &json_headers, None, 60_000).await else {
            continue;
        };
        if !res.status().is_success() {
            continue;
        }
        let body: JsonValue = res.json().await.unwrap_or(JsonValue::Null);
        let download = body
            .get("download_url")
            .or_else(|| body.get("url"))
            .and_then(JsonValue::as_str)
            .unwrap_or("")
            .to_string();
        if download.is_empty() {
            continue;
        }
        if let Some(media) = download_url(&download, &json_headers).await {
            return Ok(media);
        }
    }
    Err(ChatGptWebImageError::new(
        "ChatGPT image generation produced no downloadable file",
        502,
    )
    .message)
}

/// Argumen `generateChatGptWebImageHttp(options)` asal.
#[derive(Debug, Clone)]
pub struct GenerateImageHttpOptions {
    pub base_url: String,
    pub access_token: String,
    pub cookie: String,
    pub user_agent: String,
    pub prompt: String,
    pub size_hint: Option<String>,
}

/// `generateChatGptWebImageHttp(options)` asal — `{b64, mime}`.
pub async fn generate_chat_gpt_web_image_http(
    options: &GenerateImageHttpOptions,
    abort: Option<tokio_util::sync::CancellationToken>,
) -> Result<(String, String), String> {
    if options.access_token.is_empty() {
        return Err(
            ChatGptWebImageError::new("ChatGPT session has no access token", 401).message,
        );
    }
    let sentinel = fetch_sentinel_headers(
        &options.base_url,
        &options.access_token,
        &options.user_agent,
    )
    .await?;
    let ctx = ImageHttpContext {
        base_url: options.base_url.clone(),
        access_token: options.access_token.clone(),
        cookie: options.cookie.clone(),
        user_agent: options.user_agent.clone(),
        sentinel,
    };
    let initial = run_image_conversation(&ctx, &options.prompt, options.size_hint.as_deref()).await?;
    if initial.conversation_id.is_empty()
        && initial.file_ids.is_empty()
        && initial.sediment_ids.is_empty()
    {
        return Err(ChatGptWebImageError::new(
            "ChatGPT image conversation produced no conversation id",
            502,
        )
        .message);
    }
    let ids = if !initial.file_ids.is_empty() || !initial.sediment_ids.is_empty() {
        initial.clone()
    } else {
        poll_conversation_images(&ctx, &initial.conversation_id, &initial, &abort).await?
    };
    download_generated_image(&ctx, &initial.conversation_id, &ids).await
}

/// Re-export asal: `export { SENTINEL_HEADERS }`.
pub use super::sentinel::SENTINEL_HEADERS as SENTINEL_HEADERS_REEXPORT;

pub fn module_name() -> &'static str {
    "open-sse/executors/chatgpt-web/imageGenHttp.js"
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cookie_header_shape() {
        let state = json!({"cookies": [{"name": "a", "value": "1"}, {"name": "", "value": "x"}, {"name": "b", "value": "2"}]});
        assert_eq!(cookie_header(&state), "a=1; b=2");
    }

    #[test]
    fn collect_ids_dedupes() {
        let mut f = Vec::new();
        let mut s = Vec::new();
        collect_ids(
            "file-service://abc-1 file-service://abc-1 sediment://s1 file_00000000abcdef0123456789abcdef01",
            &mut f,
            &mut s,
        );
        assert!(f.contains(&"abc-1".to_string()), "{f:?}");
        assert!(f.iter().any(|v| v.starts_with("file_00000000")), "{f:?}");
        assert_eq!(s, vec!["s1".to_string()]);
    }

    #[test]
    fn conversation_id_extraction() {
        let text = r#"{"conversation_id" : "01234567-89ab-cdef-0123-456789abcdef"}"#;
        assert_eq!(
            conversation_id_from_sse(text),
            "01234567-89ab-cdef-0123-456789abcdef"
        );
        assert_eq!(conversation_id_from_sse("none"), "");
    }

    #[test]
    fn policy_and_error_flags() {
        assert!(content_policy_match("This violates safety"));
        assert!(!content_policy_match("a nice cat"));
        assert!(is_error_true(r#"{"is_error" : true}"#));
        assert!(!is_error_true(r#"{"is_error":false}"#));
    }
}
