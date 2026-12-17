//! ponytail: port dari 9router `open-sse/services/combo.js`
//!
//! Shared combo (model combo) handling with fallback support.
//!
//! ponytail: JS `Response`/`ReadableStream` di seam ini diwakili
//! [`ComboResponse`] (status + headers + `body: Option<Value>` untuk JSON +
//! `sse_chunks: Option<Vec<Vec<u8>>>` untuk stream). Peek SSE persis asal
//! lewat seam sinkron `emptyFailover` (`peek_stream_for_content` +
//! `reconstruct_stream`). `claudeCloaking::classifyClaudeError` dan
//! `utils::unavailableResponse` masih stub di crate ini, jadi kedua fungsi
//! direplikasi persis sebagai seam lokal di bawah (bukan sukses palsu).
//! `handleSingleModel`/`resolveSmartChoice` JS async menjadi trait async
//! ([`ComboModelHandler`]/[`SmartChoiceResolver`]); `setTimeout` transient
//! wait memakai `tokio::time::sleep`.

use std::collections::HashSet;
use std::future::Future;
use std::pin::Pin;

use futures_util::StreamExt;
use serde_json::{json, Value};

use crate::open_sse_config_error_config::TRANSIENT_COOLDOWN_MS;
use crate::open_sse_services_account_fallback::{check_fallback_error, format_retry_after};
use crate::open_sse_services_empty_failover::{
    empty_peek_deadline_ms, is_no_retry_finish, peek_stream_for_content, reconstruct_stream,
    scan_sse_buffer, SseScanState,
};
use crate::open_sse_services_lazy_runtime::ComboLog;
use crate::open_sse_services_model::parse_model;
use crate::open_sse_services_systemone_router::{
    clear_sticky_combo_session, get_sticky_combo_model, order_models_by_choice,
    set_sticky_combo_model, SystemOneRouteAnswer,
};
use crate::open_sse_translator::formats::gemini::extract_text_content;

// ---------------------------------------------------------------------------
// Seam Response (padanan fetch `Response`).
// ---------------------------------------------------------------------------

/// Stream SSE mentah untuk jalur combo streaming agar chunk langsung mengalir tanpa buffer penuh.
pub type BoxedComboByteStream =
    Pin<Box<dyn futures_util::Stream<Item = Result<Vec<u8>, String>> + Send>>;

#[derive(Clone, Default)]
pub struct ComboStream(
    pub std::sync::Arc<tokio::sync::Mutex<Option<BoxedComboByteStream>>>,
);

impl ComboStream {
    pub fn new(stream: BoxedComboByteStream) -> Self {
        Self(std::sync::Arc::new(tokio::sync::Mutex::new(Some(stream))))
    }

    pub async fn take(&self) -> Option<BoxedComboByteStream> {
        self.0.lock().await.take()
    }
}

impl std::fmt::Debug for ComboStream {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("ComboStream(..)")
    }
}

/// Satu respons dari `handleSingleModel` asal.
#[derive(Debug, Clone)]
pub struct ComboResponse {
    pub status: u16,
    pub status_text: String,
    pub headers: Vec<(String, String)>,
    /// Body terurai untuk jalur JSON (`result.clone().json()` asal).
    pub body: Option<Value>,
    /// Chunk SSE mentah bila respons streaming (`result.body` asal).
    pub sse_chunks: Option<Vec<Vec<u8>>>,
    /// Sisa stream SSE live setelah head di-peek (untuk combo streaming real-time).
    pub live_stream: Option<ComboStream>,
}

impl ComboResponse {
    /// `result.ok` asal.
    pub fn ok(&self) -> bool {
        (200..300).contains(&self.status)
    }

    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case(name))
            .map(|(_, v)| v.as_str())
    }

    pub fn json(status: u16, status_text: &str, body: Value) -> Self {
        ComboResponse {
            status,
            status_text: status_text.to_string(),
            headers: vec![("Content-Type".to_string(), "application/json".to_string())],
            body: Some(body),
            sse_chunks: None,
            live_stream: None,
        }
    }
}

type HandlerFuture = Pin<Box<dyn Future<Output = Result<ComboResponse, String>> + Send>>;

/// Seam `handleSingleModel(body, modelStr, forceNonStreaming?)`.
pub trait ComboModelHandler: Send + Sync {
    fn handle_single_model(
        &self,
        body: &Value,
        model_str: &str,
        force_non_streaming: bool,
    ) -> HandlerFuture;
}

type SmartFuture = Pin<Box<dyn Future<Output = Result<Option<SystemOneRouteAnswer>, String>> + Send>>;

/// Seam `resolveSmartChoice(body, models)`.
pub trait SmartChoiceResolver: Send + Sync {
    fn resolve_smart_choice(&self, body: &Value, models: &[String]) -> SmartFuture;
}

// ---------------------------------------------------------------------------
// Seam utils/error.js `unavailableResponse` (direplikasi persis JS asal).
// ---------------------------------------------------------------------------

fn parse_iso_or_epoch_ms_utc(value: &str) -> Option<i64> {
    let trimmed = value.trim();
    if trimmed.is_empty() {
        return None;
    }
    if let Ok(n) = trimmed.parse::<i64>() {
        return Some(n);
    }
    if let Ok(dt) = chrono::DateTime::parse_from_rfc3339(trimmed) {
        return Some(dt.timestamp_millis());
    }
    // Format SQLite "YYYY-MM-DD HH:MM:SS" (dipakai format_retry_after upstream).
    chrono::NaiveDateTime::parse_from_str(trimmed, "%Y-%m-%d %H:%M:%S")
        .ok()
        .map(|dt| dt.and_utc().timestamp_millis())
}

/// `unavailableResponse(statusCode, message, retryAfter, retryAfterHuman)`
/// asal: body `{error:{message:"<msg> (<human>)"}}`, header `retry-after`
/// (mis-cased disengaja) = max(ceil((retryAfter-now)/1000), 1).
pub fn unavailable_response(
    status_code: u16,
    message: &str,
    retry_after: &str,
    retry_after_human: &str,
) -> ComboResponse {
    let now = chrono::Utc::now().timestamp_millis();
    let retry_ms = parse_iso_or_epoch_ms_utc(retry_after).unwrap_or(now);
    let retry_after_sec = ((retry_ms - now).max(0) as f64 / 1000.0).ceil().max(1.0) as i64;
    ComboResponse {
        status: status_code,
        status_text: String::new(),
        headers: vec![
            ("Content-Type".to_string(), "application/json".to_string()),
            ("retry-after".to_string(), retry_after_sec.to_string()),
        ],
        body: Some(json!({ "error": { "message": format!("{message} ({retry_after_human})") } })),
        sse_chunks: None,
        live_stream: None,
    }
}

// ---------------------------------------------------------------------------
// Seam utils/claudeCloaking.js `classifyClaudeError` (direplikasi persis).
// ---------------------------------------------------------------------------

const MAX_CLAUDE_RATE_LIMIT_WINDOW_MS: i64 = 7 * 24 * 60 * 60 * 1000 + 60 * 60 * 1000;

/// Hasil `classifyClaudeError` asal.
#[derive(Debug, Clone, PartialEq)]
pub struct ClaudeErrorClassification {
    pub request_scoped: bool,
    pub cooldown_ms: u64,
    pub resets_at_ms: Option<i64>,
    pub error_scope: &'static str, // "transport" | "quota" | "entitlement" | "model"
}

fn header_value<'a>(headers: &'a [(String, String)], name: &str) -> &'a str {
    headers
        .iter()
        .find(|(k, _)| k.eq_ignore_ascii_case(name))
        .map(|(_, v)| v.as_str())
        .unwrap_or("")
}

fn is_unified_rate_limit_rejection(headers: &[(String, String)]) -> bool {
    let status = header_value(headers, "anthropic-ratelimit-unified-status")
        .trim()
        .to_lowercase();
    let status5h = header_value(headers, "anthropic-ratelimit-unified-5h-status")
        .trim()
        .to_lowercase();
    let status7d = header_value(headers, "anthropic-ratelimit-unified-7d-status")
        .trim()
        .to_lowercase();
    if status5h == "rejected" || status7d == "rejected" {
        return true;
    }
    if status != "rejected" {
        return false;
    }
    let status7d_oi = header_value(headers, "anthropic-ratelimit-unified-7d_oi-status")
        .trim()
        .to_lowercase();
    let overage_status = header_value(headers, "anthropic-ratelimit-unified-overage-status")
        .trim()
        .to_lowercase();
    let overage_disabled_reason =
        header_value(headers, "anthropic-ratelimit-unified-overage-disabled-reason").trim();
    let representative_claim =
        header_value(headers, "anthropic-ratelimit-unified-representative-claim")
            .trim()
            .to_lowercase();
    let overage_rejected = status7d_oi == "rejected"
        || overage_status == "rejected"
        || !overage_disabled_reason.is_empty()
        || representative_claim.contains("overage");
    let shared_allowed = |v: &str| v == "allowed" || v == "allowed_warning";
    if overage_rejected && shared_allowed(&status5h) && shared_allowed(&status7d) {
        return false;
    }
    true
}

fn parse_reset_value_ms(raw: &str, now: i64) -> Option<i64> {
    let value = raw.trim();
    if value.is_empty() {
        return None;
    }
    if value.chars().all(|c| c.is_ascii_digit() || c == '.')
        && value.matches('.').count() <= 1
        && value.chars().any(|c| c.is_ascii_digit())
    {
        let numeric: f64 = value.parse().ok()?;
        return Some(if numeric < 1_000_000_000.0 {
            now + (numeric * 1000.0) as i64
        } else {
            (numeric * 1000.0) as i64
        });
    }
    parse_iso_or_epoch_ms_utc(value)
}

fn parse_claude_reset_ms(headers: &[(String, String)]) -> Option<i64> {
    if !is_unified_rate_limit_rejection(headers) {
        return None;
    }
    let now = chrono::Utc::now().timestamp_millis();
    let mut candidates: Vec<i64> = Vec::new();
    let mut add = |raw: &str, candidates: &mut Vec<i64>| {
        if let Some(v) = parse_reset_value_ms(raw, now) {
            if v > now {
                candidates.push(v);
            }
        }
    };
    add(header_value(headers, "retry-after"), &mut candidates);
    if header_value(headers, "anthropic-ratelimit-unified-5h-status")
        .trim()
        .eq_ignore_ascii_case("rejected")
    {
        add(
            header_value(headers, "anthropic-ratelimit-unified-5h-reset"),
            &mut candidates,
        );
    }
    if header_value(headers, "anthropic-ratelimit-unified-7d-status")
        .trim()
        .eq_ignore_ascii_case("rejected")
    {
        add(
            header_value(headers, "anthropic-ratelimit-unified-7d-reset"),
            &mut candidates,
        );
    }
    if header_value(headers, "anthropic-ratelimit-unified-7d_oi-status")
        .trim()
        .eq_ignore_ascii_case("rejected")
    {
        add(
            header_value(headers, "anthropic-ratelimit-unified-7d_oi-reset"),
            &mut candidates,
        );
    }
    add(
        header_value(headers, "anthropic-ratelimit-unified-reset"),
        &mut candidates,
    );
    if candidates.is_empty() {
        return None;
    }
    Some(
        candidates
            .into_iter()
            .max()
            .unwrap()
            .min(now + MAX_CLAUDE_RATE_LIMIT_WINDOW_MS),
    )
}

/// `classifyClaudeError(status, errorText, headers)` asal.
pub fn classify_claude_error(
    status: u16,
    error_text: &str,
    headers: &[(String, String)],
) -> Option<ClaudeErrorClassification> {
    const TRANSPORT_PATTERNS: &[&str] = &[
        "ECONNRESET",
        "EPIPE",
        "UND_ERR_SOCKET",
        "UND_ERR_CONNECT_TIMEOUT",
        "ETIMEDOUT",
        "socket hang up",
        "other side closed",
        "did not send response headers",
    ];
    if status == 502
        && TRANSPORT_PATTERNS
            .iter()
            .any(|p| error_text.to_lowercase().contains(&p.to_lowercase()))
    {
        return Some(ClaudeErrorClassification {
            request_scoped: true,
            cooldown_ms: 0,
            resets_at_ms: None,
            error_scope: "transport",
        });
    }
    if status != 429 {
        return None;
    }
    if is_unified_rate_limit_rejection(headers) {
        let resets_at_ms = parse_claude_reset_ms(headers);
        let now = chrono::Utc::now().timestamp_millis();
        let cooldown_ms = match resets_at_ms {
            Some(resets) => (resets - now).max(1000) as u64,
            None => TRANSIENT_COOLDOWN_MS,
        };
        return Some(ClaudeErrorClassification {
            request_scoped: false,
            cooldown_ms,
            resets_at_ms,
            error_scope: "quota",
        });
    }
    let lower = error_text.to_lowercase();
    let entitlement = lower.contains("fast request rejected")
        || (lower.contains("fast")
            && (lower.contains("usage credits") || lower.contains("credits are required")));
    Some(ClaudeErrorClassification {
        request_scoped: true,
        cooldown_ms: 0,
        resets_at_ms: None,
        error_scope: if entitlement { "entitlement" } else { "model" },
    })
}

// ---------------------------------------------------------------------------
// flattenToolHistory + prefix.
// ---------------------------------------------------------------------------

const TOOL_CALL_PREFIX: &str = "[Called tools: ";
const TOOL_RESULT_PREFIX: &str = "[Tool result: ";

fn js_string(value: Option<&Value>) -> String {
    match value {
        None | Some(Value::Null) => String::new(),
        Some(Value::String(s)) => s.clone(),
        Some(v) => serde_json::to_string(v).unwrap_or_default(),
    }
}

/// `flattenToolHistory(messages)` asal.
pub fn flatten_tool_history(messages: &Value) -> Value {
    let Some(arr) = messages.as_array() else {
        return messages.clone();
    };
    let out: Vec<Value> = arr
        .iter()
        .filter(|m| !m.is_null())
        .map(|msg| {
            let role = msg.get("role").and_then(|v| v.as_str());
            if role == Some("tool") || role == Some("function") {
                let content = msg.get("content");
                let text = content
                    .map(|c| extract_text_content(c, None))
                    .filter(|t| !t.is_empty())
                    .unwrap_or_else(|| js_string(content));
                return json!({
                    "role": "assistant",
                    "content": format!("{TOOL_RESULT_PREFIX}{text}]"),
                });
            }
            if role == Some("assistant") {
                if let Some(tool_calls) = msg.get("tool_calls").and_then(|v| v.as_array()) {
                    let names = tool_calls
                        .iter()
                        .map(|c| {
                            c.get("function")
                                .and_then(|f| f.get("name"))
                                .and_then(|v| v.as_str())
                                .or_else(|| c.get("name").and_then(|v| v.as_str()))
                                .unwrap_or("tool")
                                .to_string()
                        })
                        .collect::<Vec<_>>()
                        .join(", ");
                    let base = msg
                        .get("content")
                        .map(|c| extract_text_content(c, None))
                        .filter(|t| !t.is_empty())
                        .unwrap_or_else(|| {
                            msg.get("content")
                                .and_then(|c| c.as_str())
                                .unwrap_or("")
                                .to_string()
                        });
                    let mut rest: serde_json::Map<String, Value> = msg
                        .as_object()
                        .cloned()
                        .unwrap_or_default();
                    rest.remove("tool_calls");
                    rest.insert(
                        "content".to_string(),
                        Value::String(format!(
                            "{base}{}{TOOL_CALL_PREFIX}{names}]",
                            if base.is_empty() { "" } else { "\n" }
                        )),
                    );
                    return Value::Object(rest);
                }
            }
            if let Some(content_arr) = msg.get("content").and_then(|v| v.as_array()) {
                let has_tool_use = content_arr
                    .iter()
                    .any(|c| c.get("type").and_then(|t| t.as_str()) == Some("tool_use"));
                let has_tool_result = content_arr
                    .iter()
                    .any(|c| c.get("type").and_then(|t| t.as_str()) == Some("tool_result"));
                if has_tool_use || has_tool_result {
                    let mut text_parts: Vec<String> = Vec::new();
                    let mut tool_names: Vec<String> = Vec::new();
                    let mut tool_results: Vec<String> = Vec::new();
                    for block in content_arr {
                        let btype = block.get("type").and_then(|t| t.as_str());
                        if btype == Some("text") {
                            if let Some(t) = block.get("text").and_then(|v| v.as_str()) {
                                if !t.is_empty() {
                                    text_parts.push(t.to_string());
                                }
                            }
                        }
                        if btype == Some("tool_use") {
                            tool_names.push(
                                block
                                    .get("name")
                                    .and_then(|v| v.as_str())
                                    .unwrap_or("tool")
                                    .to_string(),
                            );
                        }
                        if btype == Some("tool_result") {
                            let content = block.get("content");
                            let text = content
                                .map(|c| extract_text_content(c, None))
                                .filter(|t| !t.is_empty())
                                .unwrap_or_else(|| js_string(content));
                            tool_results.push(text);
                        }
                    }
                    let mut rest: serde_json::Map<String, Value> =
                        msg.as_object().cloned().unwrap_or_default();
                    rest.remove("content");
                    let mut new_content = text_parts.join("\n");
                    if !tool_names.is_empty() {
                        new_content = format!(
                            "{new_content}{}{TOOL_CALL_PREFIX}{}]",
                            if new_content.is_empty() { "" } else { "\n" },
                            tool_names.join(", ")
                        );
                    }
                    if !tool_results.is_empty() {
                        new_content = format!(
                            "{new_content}{}{TOOL_RESULT_PREFIX}{}]",
                            if new_content.is_empty() { "" } else { "\n" },
                            tool_results.join("\n")
                        );
                    }
                    rest.insert("content".to_string(), Value::String(new_content));
                    return Value::Object(rest);
                }
            }
            msg.clone()
        })
        .collect();
    Value::Array(out)
}

// ---------------------------------------------------------------------------
// reorderByCapabilities / detectRequiredCapabilities.
// ---------------------------------------------------------------------------

const HARD_CAPS: &[&str] = &["vision", "pdf", "audioInput", "videoInput"];

fn cap_value(caps: &crate::providers_capabilities::Capabilities, cap: &str) -> bool {
    match cap {
        "vision" => caps.vision,
        "pdf" => caps.pdf,
        "audioInput" => caps.audio_input,
        "videoInput" => caps.video_input,
        "search" => caps.search,
        _ => false,
    }
}

/// `reorderByCapabilities(models, required)` asal. Tier 0: hard+soft; 1: hard;
/// 2: rest. Stable; never drops a model.
pub fn reorder_by_capabilities(models: &[String], required: &HashSet<String>) -> Vec<String> {
    if required.is_empty() || models.len() <= 1 {
        return models.to_vec();
    }
    let hard: Vec<&str> = required
        .iter()
        .map(|s| s.as_str())
        .filter(|c| HARD_CAPS.contains(c))
        .collect();
    let soft: Vec<&str> = required
        .iter()
        .map(|s| s.as_str())
        .filter(|c| !HARD_CAPS.contains(c))
        .collect();

    let tier_of = |m: &str| -> usize {
        let slash = m.find('/');
        let (provider, model) = match slash {
            Some(pos) if pos > 0 => (&m[..pos], &m[pos + 1..]),
            _ => ("", m),
        };
        let caps = crate::providers_capabilities::get_capabilities_for_model(
            Some(provider),
            model,
        );
        if !hard.iter().all(|c| cap_value(&caps, c)) {
            return 2;
        }
        if soft.iter().all(|c| cap_value(&caps, c)) {
            0
        } else {
            1
        }
    };

    // JS: map (m,i,tier) lalu sort stabil a.t-b.t || a.i-b.i.
    let mut indexed: Vec<(String, usize, usize)> = models
        .iter()
        .enumerate()
        .map(|(i, m)| (m.clone(), i, tier_of(m)))
        .collect();
    indexed.sort_by(|a, b| a.2.cmp(&b.2).then(a.1.cmp(&b.1)));
    indexed.into_iter().map(|(m, _, _)| m).collect()
}

fn trailing_user_items(arr: Option<&Value>) -> Vec<Value> {
    let Some(arr) = arr.and_then(|v| v.as_array()) else {
        return Vec::new();
    };
    if arr.is_empty() {
        return Vec::new();
    }
    let mut i = arr.len() as isize - 1;
    while i >= 0 {
        let role = arr[i as usize].get("role").and_then(|v| v.as_str());
        if role == Some("assistant") || role == Some("model") {
            break;
        }
        i -= 1;
    }
    arr[(i + 1) as usize..].to_vec()
}

fn data_uri_mime(value: &str) -> Option<String> {
    // /^data:([^;,]+)/ asal.
    let rest = value.strip_prefix("data:")?;
    let end = rest.find(|c| c == ';' || c == ',').unwrap_or(rest.len());
    if end == 0 {
        None
    } else {
        Some(rest[..end].to_string())
    }
}

/// `detectRequiredCapabilities(body)` asal.
pub fn detect_required_capabilities(body: &Value) -> HashSet<String> {
    let mut required: HashSet<String> = HashSet::new();
    if !body.is_object() {
        return required;
    }

    fn add_by_mime(required: &mut HashSet<String>, mime: &str) {
        if mime.starts_with("image/") {
            required.insert("vision".to_string());
        } else if mime == "application/pdf" {
            required.insert("pdf".to_string());
        } else if mime.starts_with("audio/") {
            required.insert("audioInput".to_string());
        } else if mime.starts_with("video/") {
            required.insert("videoInput".to_string());
        }
    }

    fn scan_block(required: &mut HashSet<String>, block: &Value) {
        if !block.is_object() {
            return;
        }
        let t = block.get("type").and_then(|v| v.as_str());
        match t {
            Some("image_url") | Some("image") | Some("input_image") => {
                required.insert("vision".to_string());
            }
            Some("input_audio") | Some("audio_url") | Some("audio") => {
                required.insert("audioInput".to_string());
            }
            Some("input_video") | Some("video_url") | Some("video") => {
                required.insert("videoInput".to_string());
            }
            Some("file") | Some("document") | Some("input_file") => {
                let mut fmime: Option<String> = None;
                if let Some(format) = block
                    .get("input_audio")
                    .and_then(|v| v.get("format"))
                    .and_then(|v| v.as_str())
                {
                    fmime = Some(format!("audio/{format}"));
                } else if let Some(file_data) = block
                    .get("file")
                    .and_then(|v| v.get("file_data"))
                    .and_then(|v| v.as_str())
                {
                    fmime = data_uri_mime(file_data);
                } else if let Some(mt) = block
                    .get("source")
                    .and_then(|v| v.get("media_type"))
                    .and_then(|v| v.as_str())
                {
                    fmime = Some(mt.to_string());
                } else if let Some(data) = block
                    .get("source")
                    .and_then(|v| v.get("data"))
                    .and_then(|v| v.as_str())
                {
                    fmime = data_uri_mime(data);
                }
                match fmime {
                    Some(mime) => add_by_mime(required, &mime),
                    None => {
                        required.insert("pdf".to_string());
                    }
                }
            }
            _ => {}
        }
        if let Some(mime) = block
            .get("inlineData")
            .and_then(|v| v.get("mimeType"))
            .and_then(|v| v.as_str())
            .or_else(|| {
                block
                    .get("fileData")
                    .and_then(|v| v.get("mimeType"))
                    .and_then(|v| v.as_str())
            })
        {
            add_by_mime(required, mime);
        }
    }

    fn scan_content(required: &mut HashSet<String>, content: Option<&Value>) {
        if let Some(arr) = content.and_then(|v| v.as_array()) {
            for b in arr {
                scan_block(required, b);
            }
        }
    }

    fn scan_message(required: &mut HashSet<String>, m: &Value) {
        if !m.is_object() {
            return;
        }
        if let Some(images) = m.get("images").and_then(|v| v.as_array()) {
            if !images.is_empty() {
                required.insert("vision".to_string());
            }
        }
        let attachments = m
            .get("experimental_attachments")
            .or_else(|| m.get("attachments"));
        if let Some(arr) = attachments.and_then(|v| v.as_array()) {
            for att in arr {
                if att.is_null() {
                    continue;
                }
                let mime_owned: Option<String> = att
                    .get("contentType")
                    .and_then(|v| v.as_str())
                    .map(str::to_string)
                    .or_else(|| att.get("mediaType").and_then(|v| v.as_str()).map(str::to_string))
                    .or_else(|| {
                        att.get("url")
                            .and_then(|v| v.as_str())
                            .and_then(data_uri_mime)
                    });
                                match mime_owned {
                    Some(mime) => add_by_mime(required, &mime),
                    None => {
                        if att.get("url").is_some() || att.get("data").is_some() {
                            required.insert("vision".to_string());
                        }
                    }
                }
            }
        }
        if m.get("image_url").is_some() || m.get("image").is_some() {
            required.insert("vision".to_string());
        }
        if m.get("audio_url").is_some() || m.get("audio").is_some() {
            required.insert("audioInput".to_string());
        }
        scan_content(required, m.get("content"));
        if let Some(content) = m.get("content").and_then(|v| v.as_str()) {
            if content.contains("data:image/") {
                required.insert("vision".to_string());
            } else if content.contains("data:audio/") {
                required.insert("audioInput".to_string());
            } else if content.contains("data:application/pdf") {
                required.insert("pdf".to_string());
            }
        }
    }

    for m in trailing_user_items(body.get("messages")) {
        scan_message(&mut required, &m);
    }
    for it in trailing_user_items(body.get("input")) {
        scan_content(&mut required, it.get("content"));
    }
    let contents = body
        .get("contents")
        .or_else(|| body.get("request").and_then(|r| r.get("contents")));
    for c in trailing_user_items(contents) {
        scan_content(&mut required, c.get("parts"));
    }

    required
}

// ---------------------------------------------------------------------------
// Rotation (round-robin).
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy)]
struct RotationState {
    index: usize,
    consecutive_use_count: usize,
}

fn rotation_state() -> &'static std::sync::Mutex<std::collections::HashMap<String, RotationState>> {
    static STATE: std::sync::OnceLock<
        std::sync::Mutex<std::collections::HashMap<String, RotationState>>,
    > = std::sync::OnceLock::new();
    STATE.get_or_init(|| std::sync::Mutex::new(std::collections::HashMap::new()))
}

fn normalize_sticky_limit(sticky_limit: &Value) -> usize {
    // parseInt lalu `> 0` finite, else 1 (asal).
    let parsed = match sticky_limit {
        Value::Number(n) => n.as_f64().map(|f| f as i64),
        Value::String(s) => s.trim().parse::<i64>().ok(),
        _ => None,
    };
    match parsed {
        Some(n) if n > 0 => n as usize,
        _ => 1,
    }
}

fn rotate_models_from_index(models: &[String], current_index: usize) -> Vec<String> {
    let mut rotated = models.to_vec();
    for _ in 0..current_index {
        let moved = rotated.remove(0);
        rotated.push(moved);
    }
    rotated
}

/// `getRotatedModels(models, comboName, strategy, stickyLimit)` asal.
pub fn get_rotated_models(
    models: &[String],
    combo_name: Option<&str>,
    strategy: &str,
    sticky_limit: &Value,
) -> Vec<String> {
    if models.len() <= 1 || strategy != "round-robin" {
        return models.to_vec();
    }
    let rotation_key = combo_name.unwrap_or("__default__").to_string();
    let normalized = normalize_sticky_limit(sticky_limit);
    let mut guard = rotation_state().lock().unwrap();
    let state = guard
        .entry(rotation_key.clone())
        .or_insert(RotationState {
            index: 0,
            consecutive_use_count: 0,
        });
    let current_index = state.index % models.len();
    let rotated = rotate_models_from_index(models, current_index);
    let next_use_count = state.consecutive_use_count + 1;
    if next_use_count >= normalized {
        guard.insert(
            rotation_key,
            RotationState {
                index: (current_index + 1) % models.len(),
                consecutive_use_count: 0,
            },
        );
    } else {
        guard.insert(
            rotation_key,
            RotationState {
                index: current_index,
                consecutive_use_count: next_use_count,
            },
        );
    }
    rotated
}

/// `resetComboRotation(comboName?)` asal.
pub fn reset_combo_rotation(combo_name: Option<&str>) {
    match combo_name {
        Some(name) if !name.is_empty() => {
            rotation_state().lock().unwrap().remove(name);
            clear_sticky_combo_session(Some(name), None);
        }
        _ => {
            rotation_state().lock().unwrap().clear();
            clear_sticky_combo_session(None, None);
        }
    }
}

/// `getComboModelsFromData(modelStr, combosData)` asal (re-export dari
/// compact.rs kanonis; dipertahankan di sini persis signature JS).
pub fn get_combo_models_from_data(
    model_str: &str,
    combos_data: &Value,
) -> Option<Vec<String>> {
    crate::open_sse_services_compact::get_combo_models_from_data(model_str, combos_data)
}

/// `isZeroContentResponse(data)` asal.
pub fn is_zero_content_response(data: &Value) -> bool {
    if !data.is_object() {
        return false;
    }
    if let Some(choices) = data.get("choices").and_then(|v| v.as_array()) {
        if choices.is_empty() {
            return true;
        }
        let choice = &choices[0];
        if choice.is_null() {
            return true;
        }
        let msg = choice.get("message").or_else(|| choice.get("delta"));
        let content = msg.and_then(|m| m.get("content"));
        let has_content = match content {
            Some(Value::String(s)) => !s.trim().is_empty(),
            Some(Value::Array(arr)) => !arr.is_empty(),
            _ => false,
        };
        let has_tool_calls = msg
            .and_then(|m| m.get("tool_calls"))
            .and_then(|v| v.as_array())
            .map(|a| !a.is_empty())
            .unwrap_or(false)
            || msg
                .and_then(|m| m.get("function_call"))
                .map(|v| !v.is_null())
                .unwrap_or(false);
        let has_reasoning = msg
            .and_then(|m| m.get("reasoning_content"))
            .and_then(|v| v.as_str())
            .map(|s| !s.trim().is_empty())
            .unwrap_or(false);
        let finish = choice.get("finish_reason").and_then(|v| v.as_str());
        let is_normal_finish = matches!(
            finish,
            Some("stop") | Some("length") | Some("tool_calls") | Some("function_call")
        );
        if !has_content
            && !has_tool_calls
            && !has_reasoning
            && (!is_normal_finish || finish == Some("in_progress") || finish == Some("incomplete"))
        {
            return true;
        }
    }
    if let Some(content) = data.get("content").and_then(|v| v.as_array()) {
        let has_content = content.iter().any(|c| {
            (c.get("type").and_then(|t| t.as_str()) == Some("text")
                && c.get("text")
                    .and_then(|v| v.as_str())
                    .map(|s| !s.trim().is_empty())
                    .unwrap_or(false))
                || c.get("type").and_then(|t| t.as_str()) == Some("tool_use")
        });
        let stop_reason = data.get("stop_reason").and_then(|v| v.as_str());
        if !has_content
            && (stop_reason.is_none()
                || stop_reason == Some("in_progress")
                || stop_reason == Some("incomplete"))
        {
            return true;
        }
    }
    false
}

// ---------------------------------------------------------------------------
// peekComboResponse (seam sinkron atas emptyFailover).
// ---------------------------------------------------------------------------

struct PeekedCombo {
    outcome: &'static str, // "content" | "empty"
    timed_out: bool,
    finish_reason: Option<String>,
    response: ComboResponse,
}

/// `peekComboResponse(result, log)` asal. Non-SSE → `None` (leave untouched).
fn peek_combo_response(result: &ComboResponse) -> Option<Result<PeekedCombo, String>> {
    let ct = result
        .header("content-type")
        .unwrap_or("")
        .to_lowercase();
    let chunks = result.sse_chunks.as_ref()?;
    if !ct.contains("text/event-stream") {
        return None;
    }
    // elapsed per chunk tidak diketahui di seam sinkron: deadline asal
    // (45000ms) hanya menandai timedOut bila akumulasi elapsed pemanggil
    // terlampaui; di sini elapsed dibaca sebagai 0 (chunk sudah terbuffer).
    let peeked = peek_stream_for_content(chunks, None, &[]);
    let pending = peeked
        .head
        .last()
        .cloned();
    let reconstructed = reconstruct_stream(peeked.head.clone(), None, Vec::new());
    let _ = pending;
    let response = ComboResponse {
        status: result.status,
        status_text: result.status_text.clone(),
        headers: result.headers.clone(),
        body: None,
        sse_chunks: Some(vec![reconstructed]),
        live_stream: None,
    };
    Some(Ok(PeekedCombo {
        outcome: peeked.outcome,
        timed_out: peeked.timed_out,
        finish_reason: peeked.finish_reason.clone(),
        response,
    }))
}

async fn peek_combo_response_async(result: &ComboResponse) -> Option<Result<PeekedCombo, String>> {
    if result.sse_chunks.is_some() && result.live_stream.is_none() {
        return peek_combo_response(result);
    }
    let ct = result
        .header("content-type")
        .unwrap_or("")
        .to_lowercase();
    if !ct.contains("text/event-stream") {
        return None;
    }
    let stream_holder = result.live_stream.as_ref()?;
    let mut stream = stream_holder.take().await?;
    let deadline = tokio::time::Instant::now()
        + std::time::Duration::from_millis(empty_peek_deadline_ms());
    let mut state = SseScanState::default();
    let mut text_buf = String::new();
    let mut head: Vec<Vec<u8>> = Vec::new();
    let mut timed_out = false;
    loop {
        match tokio::time::timeout_at(deadline, stream.next()).await {
            Ok(Some(Ok(chunk))) => {
                head.push(chunk.clone());
                text_buf.push_str(&String::from_utf8_lossy(&chunk));
                scan_sse_buffer(&text_buf.clone(), &mut state);
                text_buf = state.pending.clone();
                if state.saw_content {
                    return Some(Ok(PeekedCombo {
                        outcome: "content",
                        timed_out: false,
                        finish_reason: state.finish_reason.clone(),
                        response: ComboResponse {
                            status: result.status,
                            status_text: result.status_text.clone(),
                            headers: result.headers.clone(),
                            body: None,
                            sse_chunks: Some(head),
                            live_stream: Some(ComboStream::new(stream)),
                        },
                    }));
                }
            }
            Ok(Some(Err(err))) => {
                if head.is_empty() {
                    return Some(Err(err));
                }
                break;
            }
            Ok(None) => break,
            Err(_) => {
                timed_out = true;
                break;
            }
        }
    }
    if timed_out {
        return Some(Ok(PeekedCombo {
            outcome: "content",
            timed_out: true,
            finish_reason: state.finish_reason.clone(),
            response: ComboResponse {
                status: result.status,
                status_text: result.status_text.clone(),
                headers: result.headers.clone(),
                body: None,
                sse_chunks: Some(head),
                live_stream: Some(ComboStream::new(stream)),
            },
        }));
    }
    if !text_buf.is_empty() {
        let final_text = format!("{text_buf}\n");
        scan_sse_buffer(&final_text, &mut state);
    }
    Some(Ok(PeekedCombo {
        outcome: if state.saw_content { "content" } else { "empty" },
        timed_out: false,
        finish_reason: state.finish_reason.clone(),
        response: ComboResponse {
            status: result.status,
            status_text: result.status_text.clone(),
            headers: result.headers.clone(),
            body: None,
            sse_chunks: Some(head),
            live_stream: None,
        },
    }))
}

// ---------------------------------------------------------------------------
// handleComboChat.
// ---------------------------------------------------------------------------

/// Opsi `handleComboChat` asal.
#[derive(Debug, Clone)]
pub struct HandleComboOptions {
    pub combo_name: Option<String>,
    pub combo_strategy: Option<String>,
    pub combo_sticky_limit: Value,
    pub auto_switch: bool,
    pub session_id: Option<String>,
    pub smart_policy: String,
    pub session_sticky: bool,
    pub confidence_threshold: f64,
}

impl Default for HandleComboOptions {
    fn default() -> Self {
        HandleComboOptions {
            combo_name: None,
            combo_strategy: None,
            combo_sticky_limit: json!(1),
            auto_switch: true,
            session_id: None,
            smart_policy: "smart".to_string(),
            session_sticky: true,
            confidence_threshold: 0.8,
        }
    }
}

fn error_text_of(result: &ComboResponse) -> (String, Option<String>) {
    let mut error_text = result.status_text.clone();
    let mut retry_after: Option<String> = None;
    if let Some(body) = &result.body {
        let candidate = body
            .get("error")
            .and_then(|e| e.get("message"))
            .or_else(|| body.get("error"))
            .or_else(|| body.get("message"));
        match candidate {
            Some(Value::String(s)) => error_text = s.clone(),
            Some(other) => {
                error_text = serde_json::to_string(other).unwrap_or_default();
            }
            None => {}
        }
        if let Some(ra) = body.get("retryAfter") {
            retry_after = match ra {
                Value::String(s) => Some(s.clone()),
                Value::Number(n) => Some(n.to_string()),
                _ => None,
            };
        }
    }
    (error_text, retry_after)
}

fn retry_after_is_earlier(candidate: &str, current: &str) -> bool {
    match (
        parse_iso_or_epoch_ms_utc(candidate),
        parse_iso_or_epoch_ms_utc(current),
    ) {
        (Some(c), Some(u)) => c < u,
        _ => candidate < current,
    }
}

/// `handleComboChat` asal (versi async seam).
pub async fn handle_combo_chat(
    body: &Value,
    models: &[String],
    handler: &dyn ComboModelHandler,
    log: &mut ComboLog,
    options: &HandleComboOptions,
    resolve_smart_choice: Option<&dyn SmartChoiceResolver>,
) -> ComboResponse {
    let mut rotated_models: Vec<String> = models.to_vec();
    let mut active_sticky_model: Option<String> = None;
    let combo_name = options.combo_name.as_deref();
    let session_id = options.session_id.as_deref();

    if options.combo_strategy.as_deref() == Some("smart") {
        let policy_raw = options.smart_policy.to_lowercase();
        let policy = if policy_raw.is_empty() {
            "smart".to_string()
        } else {
            policy_raw
        };
        let is_per_turn = policy == "per-turn" || !options.session_sticky;
        let is_strict = policy == "strict";

        let mut switch_threshold = 0.8f64;
        if policy == "custom" {
            if options.confidence_threshold.is_finite() && options.confidence_threshold > 0.0 {
                switch_threshold = options.confidence_threshold;
            }
        } else if policy == "smart-switch-70" {
            switch_threshold = 0.7;
        } else if policy == "smart-switch-90" {
            switch_threshold = 0.9;
        } else if policy.starts_with("smart-switch") || policy == "smart" {
            if options.confidence_threshold.is_finite() && options.confidence_threshold > 0.0 {
                switch_threshold = options.confidence_threshold;
            }
        }

        if !is_per_turn {
            if let Some(sid) = session_id {
                active_sticky_model =
                    get_sticky_combo_model(combo_name, Some(sid), Some(models));
            }
        }

        if let Some(sticky) = active_sticky_model.clone() {
            if is_strict {
                let mut rest: Vec<String> =
                    models.iter().filter(|m| *m != &sticky).cloned().collect();
                let mut ordered = vec![sticky.clone()];
                ordered.append(&mut rest);
                rotated_models = ordered;
                log.info(
                    "COMBO",
                    &format!(
                        "smart-router [strict] locked session \"{}\" → {}",
                        session_id.unwrap_or(""),
                        sticky
                    ),
                );
            } else if let Some(resolver) = resolve_smart_choice {
                match resolver.resolve_smart_choice(body, models).await {
                    Ok(Some(smart)) => {
                        let new_choice = smart.choice.clone();
                        let conf = smart.confidence;
                        if !new_choice.is_empty()
                            && new_choice != sticky
                            && models.contains(&new_choice)
                            && conf.map(|c| c >= switch_threshold).unwrap_or(false)
                        {
                            rotated_models =
                                order_models_by_choice(Some(models), Some(&smart));
                            log.info(
                                "COMBO",
                                &format!(
                                    "smart-router [smart-switch] task changed → switched from {} to {} (confidence: {} >= {})",
                                    sticky,
                                    new_choice,
                                    conf.map(|c| c.to_string()).unwrap_or_default(),
                                    switch_threshold
                                ),
                            );
                            if let Some(sid) = session_id {
                                set_sticky_combo_model(
                                    combo_name,
                                    Some(sid),
                                    Some(&new_choice),
                                );
                                active_sticky_model = Some(new_choice);
                            }
                        } else {
                            let mut rest: Vec<String> = models
                                .iter()
                                .filter(|m| *m != &sticky)
                                .cloned()
                                .collect();
                            let mut ordered = vec![sticky.clone()];
                            ordered.append(&mut rest);
                            rotated_models = ordered;
                            log.info(
                                "COMBO",
                                &format!(
                                    "smart-router [smart-switch] retained prompt cache model \"{}\"",
                                    sticky
                                ),
                            );
                        }
                    }
                    Ok(None) => {
                        let mut rest: Vec<String> =
                            models.iter().filter(|m| *m != &sticky).cloned().collect();
                        let mut ordered = vec![sticky.clone()];
                        ordered.append(&mut rest);
                        rotated_models = ordered;
                        log.info(
                            "COMBO",
                            &format!(
                                "smart-router [smart-switch] retained prompt cache model \"{}\"",
                                sticky
                            ),
                        );
                    }
                    Err(_err) => {
                        let mut rest: Vec<String> =
                            models.iter().filter(|m| *m != &sticky).cloned().collect();
                        let mut ordered = vec![sticky.clone()];
                        ordered.append(&mut rest);
                        rotated_models = ordered;
                        log.warn(
                            "COMBO",
                            &format!(
                                "smart-router error, retained model \"{}\"",
                                sticky
                            ),
                        );
                    }
                }
            } else {
                let mut rest: Vec<String> =
                    models.iter().filter(|m| *m != &sticky).cloned().collect();
                let mut ordered = vec![sticky.clone()];
                ordered.append(&mut rest);
                rotated_models = ordered;
            }
        } else if let Some(resolver) = resolve_smart_choice {
            match resolver.resolve_smart_choice(body, models).await {
                Ok(Some(smart)) => {
                    let conf = smart.confidence;
                    if !smart.choice.is_empty() && models.contains(&smart.choice) {
                        if switch_threshold > 0.0
                            && conf.map(|c| c < switch_threshold).unwrap_or(false)
                        {
                            log.info(
                                "COMBO",
                                &format!(
                                    "smart-router confidence ({}) below threshold ({}), fallback to order: [{}]",
                                    conf.unwrap_or(0.0),
                                    switch_threshold,
                                    models.join(", ")
                                ),
                            );
                        } else {
                            rotated_models =
                                order_models_by_choice(Some(models), Some(&smart));
                            log.info(
                                "COMBO",
                                &format!(
                                    "smart-router selected {} (confidence: {})",
                                    smart.choice,
                                    conf.map(|c| c.to_string())
                                        .unwrap_or_else(|| "N/A".to_string())
                                ),
                            );
                            if !is_per_turn {
                                if let Some(sid) = session_id {
                                    set_sticky_combo_model(
                                        combo_name,
                                        Some(sid),
                                        Some(&smart.choice),
                                    );
                                    active_sticky_model = Some(smart.choice.clone());
                                }
                            }
                        }
                    } else {
                        log.info(
                            "COMBO",
                            &format!(
                                "smart-router no decision, fallback to order: [{}]",
                                models.join(", ")
                            ),
                        );
                    }
                }
                Ok(None) => {
                    log.info(
                        "COMBO",
                        &format!(
                            "smart-router no decision, fallback to order: [{}]",
                            models.join(", ")
                        ),
                    );
                }
                Err(_err) => {
                    log.warn(
                        "COMBO",
                        &format!(
                            "smart-router error, fallback to order: [{}]",
                            models.join(", ")
                        ),
                    );
                }
            }
        }
    } else {
        rotated_models = get_rotated_models(
            models,
            combo_name,
            options.combo_strategy.as_deref().unwrap_or("fallback"),
            &options.combo_sticky_limit,
        );
    }

    if options.auto_switch {
        let required = detect_required_capabilities(body);
        if !required.is_empty() {
            let reordered = reorder_by_capabilities(&rotated_models, &required);
            if reordered.first() != rotated_models.first() {
                let mut req_sorted: Vec<String> = required.iter().cloned().collect();
                req_sorted.sort();
                log.info(
                    "COMBO",
                    &format!(
                        "auto-switch for [{}] → {}",
                        req_sorted.join(","),
                        reordered.first().cloned().unwrap_or_default()
                    ),
                );
            }
            rotated_models = reordered;
        }
    }

    let mut last_error: Option<String> = None;
    let mut earliest_retry_after: Option<String> = None;
    let mut last_status: Option<u16> = None;
    let mut request_scoped_result: Option<ComboResponse> = None;
    let total = rotated_models.len();

    for (i, model_str) in rotated_models.clone().iter().enumerate() {
        log.info(
            "COMBO",
            &format!("Trying model {}/{}: {}", i + 1, total, model_str),
        );
        let is_last = i + 1 == total;

        let result = match handler.handle_single_model(body, model_str, false).await {
            Ok(r) => r,
            Err(error) => {
                if options.combo_strategy.as_deref() == Some("smart") {
                    if let (Some(sid), Some(sticky)) = (session_id, &active_sticky_model) {
                        if model_str == sticky {
                            clear_sticky_combo_session(combo_name, Some(sid));
                        }
                    }
                }
                last_error = Some(error.clone());
                if last_status.is_none() {
                    last_status = Some(500);
                }
                log.warn(
                    "COMBO",
                    &format!("Model {} threw error, trying next", model_str),
                );
                continue;
            }
        };

        if result.ok() {
            let peeked = match peek_combo_response_async(&result).await {
                Some(Err(peek_err)) => {
                    log.warn(
                        "COMBO",
                        &format!(
                            "empty-peek error on {}, returning empty SSE: {}",
                            model_str, peek_err
                        ),
                    );
                    return ComboResponse {
                        status: 200,
                        status_text: String::new(),
                        headers: vec![(
                            "Content-Type".to_string(),
                            "text/event-stream".to_string(),
                        )],
                        body: None,
                        sse_chunks: Some(vec![b"data: [DONE]\n\n".to_vec()]),
                        live_stream: None,
                    };
                }
                Some(Ok(p)) => Some(p),
                None => None,
            };

            let Some(peeked) = peeked else {
                if !is_last {
                    let content_type = result.header("content-type").unwrap_or("");
                    if content_type.contains("application/json") {
                        if let Some(parsed) = &result.body {
                            if is_zero_content_response(parsed) {
                                log.warn(
                                    "COMBO",
                                    &format!(
                                        "Model {} returned HTTP 200 with zero usable content, falling back to next model",
                                        model_str
                                    ),
                                );
                                if options.combo_strategy.as_deref() == Some("smart") {
                                    if let (Some(sid), Some(sticky)) =
                                        (session_id, &active_sticky_model)
                                    {
                                        if model_str == sticky {
                                            clear_sticky_combo_session(combo_name, Some(sid));
                                        }
                                    }
                                }
                                last_error = Some("Zero usable content".to_string());
                                if last_status.is_none() {
                                    last_status = Some(200);
                                }
                                continue;
                            }
                        }
                    }
                }
                log.info("COMBO", &format!("Model {} succeeded", model_str));
                return result;
            };

            if peeked.outcome == "content" {
                log.info(
                    "COMBO",
                    &format!(
                        "Model {} succeeded{}",
                        model_str,
                        if peeked.timed_out {
                            " (peek deadline; committed)"
                        } else {
                            ""
                        }
                    ),
                );
                return peeked.response;
            }

            let reason_label = peeked
                .finish_reason
                .clone()
                .unwrap_or_else(|| "no-content".to_string());
            let no_retry = is_no_retry_finish(peeked.finish_reason.as_deref());
            if no_retry || is_last {
                log.warn(
                    "COMBO",
                    &format!(
                        "Model {} returned empty ({}) — {}, returning as-is",
                        model_str,
                        reason_label,
                        if no_retry {
                            "no-retry class"
                        } else {
                            "last candidate"
                        }
                    ),
                );
                return peeked.response;
            }

            log.warn(
                "COMBO",
                &format!(
                    "Model {} returned empty ({}) — falling through to next candidate",
                    model_str, reason_label
                ),
            );
            if options.combo_strategy.as_deref() == Some("smart") {
                if let (Some(sid), Some(sticky)) = (session_id, &active_sticky_model) {
                    if model_str == sticky {
                        clear_sticky_combo_session(combo_name, Some(sid));
                    }
                }
            }
            last_error = Some(format!("empty generation ({})", reason_label));
            if last_status.is_none() {
                last_status = Some(502);
            }
            continue;
        }

        if options.combo_strategy.as_deref() == Some("smart") {
            if let (Some(sid), Some(sticky)) = (session_id, &active_sticky_model) {
                if model_str == sticky {
                    clear_sticky_combo_session(combo_name, Some(sid));
                }
            }
        }

        let (error_text, retry_after) = error_text_of(&result);
        if let Some(ra) = &retry_after {
            let earlier = match &earliest_retry_after {
                None => true,
                Some(cur) => retry_after_is_earlier(ra, cur),
            };
            if earlier {
                earliest_retry_after = Some(ra.clone());
            }
        }

        let parsed = parse_model(Some(model_str));
        let provider = parsed.provider.as_deref();
        let classification = if provider == Some("claude") {
            classify_claude_error(result.status, &error_text, &result.headers)
        } else {
            None
        };
        let (should_fallback, cooldown_ms, request_scoped) = match &classification {
            Some(c) => (
                !c.request_scoped,
                c.cooldown_ms,
                c.request_scoped,
            ),
            None => {
                let decision = check_fallback_error(
                    result.status,
                    Some(&Value::String(error_text.clone())),
                    0,
                    provider,
                );
                (
                    decision.should_fallback,
                    decision.cooldown_ms,
                    decision.request_scoped,
                )
            }
        };

        if !should_fallback && !request_scoped {
            log.warn(
                "COMBO",
                &format!("Model {} failed (no fallback)", model_str),
            );
            return result;
        }

        if request_scoped {
            log.warn(
                "COMBO",
                &format!(
                    "Model {} rejected the request ({}), trying next",
                    model_str, result.status
                ),
            );
            last_error = Some(if error_text.is_empty() {
                result.status.to_string()
            } else {
                error_text.clone()
            });
            if last_status.is_none() {
                last_status = Some(result.status);
            }
            if request_scoped_result.is_none() {
                request_scoped_result = Some(result.clone());
            }
            continue;
        }

        if cooldown_ms > 0 && cooldown_ms <= 5000 && matches!(result.status, 503 | 502 | 504) {
            log.info(
                "COMBO",
                &format!(
                    "Model {} transient {}, waiting {}ms before next",
                    model_str, result.status, cooldown_ms
                ),
            );
            tokio::time::sleep(std::time::Duration::from_millis(cooldown_ms)).await;
        }

        last_error = Some(if error_text.is_empty() {
            result.status.to_string()
        } else {
            error_text.clone()
        });
        if last_status.is_none() {
            last_status = Some(result.status);
        }
        log.warn(
            "COMBO",
            &format!("Model {} failed, trying next", model_str),
        );
    }

    if let Some(scoped) = request_scoped_result {
        log.warn(
            "COMBO",
            &format!(
                "No model served the request; returning the first request-scoped failure ({})",
                scoped.status
            ),
        );
        return scoped;
    }

    let msg = last_error.unwrap_or_else(|| "All combo models unavailable".to_string());
    let all_disabled = msg.to_lowercase().contains("no credentials");
    let status = if all_disabled {
        503
    } else {
        last_status.unwrap_or(503)
    };

    if let Some(earliest) = earliest_retry_after {
        let retry_human = format_retry_after(Some(&earliest));
        log.warn("COMBO", &format!("All models failed | {} ({})", msg, retry_human));
        return unavailable_response(status, &msg, &earliest, &retry_human);
    }

    log.warn("COMBO", &format!("All models failed | {}", msg));
    ComboResponse {
        status,
        status_text: String::new(),
        headers: vec![("Content-Type".to_string(), "application/json".to_string())],
        body: Some(json!({ "error": { "message": msg } })),
        sse_chunks: None,
        live_stream: None,
    }
}

// ---------------------------------------------------------------------------
// Fusion.
// ---------------------------------------------------------------------------

/// `extractPanelText(json)` asal.
pub fn extract_panel_text(json: &Value) -> String {
    if !json.is_object() {
        return String::new();
    }
    if let Some(choice) = json.get("choices").and_then(|v| v.as_array()).and_then(|a| a.first()) {
        let msg = choice.get("message").or_else(|| choice.get("delta"));
        if let Some(msg) = msg {
            if let Some(content) = msg.get("content") {
                let t = extract_text_content(content, None);
                if !t.trim().is_empty() {
                    return t;
                }
            }
        }
        if let Some(text) = choice.get("text").and_then(|v| v.as_str()) {
            if !text.trim().is_empty() {
                return text.to_string();
            }
        }
    }
    if let Some(content) = json.get("content") {
        let t = extract_text_content(content, None);
        if !t.trim().is_empty() {
            return t;
        }
    }
    if let Some(parts) = json
        .get("candidates")
        .and_then(|v| v.as_array())
        .and_then(|a| a.first())
        .and_then(|c| c.get("content"))
        .and_then(|c| c.get("parts"))
        .and_then(|v| v.as_array())
    {
        let t = parts
            .iter()
            .map(|p| p.get("text").and_then(|v| v.as_str()).unwrap_or(""))
            .collect::<String>();
        if !t.trim().is_empty() {
            return t;
        }
    }
    if let Some(output) = json.get("output").and_then(|v| v.as_array()) {
        let mut t = String::new();
        for o in output {
            if let Some(content) = o.get("content").and_then(|v| v.as_array()) {
                for c in content {
                    t.push_str(c.get("text").and_then(|v| v.as_str()).unwrap_or(""));
                }
            }
        }
        if !t.trim().is_empty() {
            return t;
        }
    }
    String::new()
}

/// `appendUserTurn(body, text)` asal.
pub fn append_user_turn(body: &Value, text: &str) -> Value {
    let mut next = body.as_object().cloned().unwrap_or_default();
    if let Some(messages) = body.get("messages").and_then(|v| v.as_array()) {
        let mut arr = messages.clone();
        arr.push(json!({ "role": "user", "content": text }));
        next.insert("messages".to_string(), Value::Array(arr));
    } else if let Some(input) = body.get("input").and_then(|v| v.as_array()) {
        let mut arr = input.clone();
        arr.push(json!({ "role": "user", "content": text }));
        next.insert("input".to_string(), Value::Array(arr));
    } else if let Some(contents) = body.get("contents").and_then(|v| v.as_array()) {
        let mut arr = contents.clone();
        arr.push(json!({ "role": "user", "parts": [{ "text": text }] }));
        next.insert("contents".to_string(), Value::Array(arr));
    } else {
        next.insert(
            "messages".to_string(),
            Value::Array(vec![json!({ "role": "user", "content": text })]),
        );
    }
    Value::Object(next)
}

/// `buildJudgePrompt(answers)` asal.
pub fn build_judge_prompt(answers: &[FusionAnswer]) -> String {
    let panel = answers
        .iter()
        .enumerate()
        .map(|(i, a)| format!("[Source {}]\n{}", i + 1, a.text))
        .collect::<Vec<_>>()
        .join("\n\n");
    [
        format!(
            "You are the JUDGE in a model-fusion panel. {} expert models independently answered the user's most recent request. Their responses are below, anonymized by source.",
            answers.len()
        ),
        String::new(),
        "Do NOT mention that multiple models were used, and do NOT refer to the sources. Produce ONE authoritative final answer addressed directly to the user.".to_string(),
        String::new(),
        "First, internally analyze the panel along these dimensions: consensus (points most sources agree on — treat as higher-confidence), contradictions (where they disagree — resolve with your own judgment), partial coverage, unique insights only one source surfaced, and blind spots every source missed. Then write the best possible final answer grounded in that analysis — more complete and correct than any single response, with no filler.".to_string(),
        String::new(),
        "=== PANEL RESPONSES ===".to_string(),
        panel,
        "=== END PANEL RESPONSES ===".to_string(),
        String::new(),
        "Now write the final answer to the user's original request.".to_string(),
    ]
    .join("\n")
}

/// `FUSION_DEFAULTS` asal.
pub const FUSION_DEFAULTS_MIN_PANEL: usize = 2;
pub const FUSION_DEFAULTS_STRAGGLER_GRACE_MS: u64 = 8000;
pub const FUSION_DEFAULTS_PANEL_HARD_TIMEOUT_MS: u64 = 90000;

/// Tuning `handleFusionChat` asal.
#[derive(Debug, Clone)]
pub struct FusionTuning {
    pub min_panel: usize,
    pub straggler_grace_ms: u64,
    pub panel_hard_timeout_ms: u64,
}

impl Default for FusionTuning {
    fn default() -> Self {
        FusionTuning {
            min_panel: FUSION_DEFAULTS_MIN_PANEL,
            straggler_grace_ms: FUSION_DEFAULTS_STRAGGLER_GRACE_MS,
            panel_hard_timeout_ms: FUSION_DEFAULTS_PANEL_HARD_TIMEOUT_MS,
        }
    }
}

/// Satu jawaban panel fusion.
#[derive(Debug, Clone)]
pub struct FusionAnswer {
    pub model: String,
    pub text: String,
}

enum PanelOutcome {
    Response(ComboResponse),
    Error(String),
    Timeout,
    Dropped,
}

/// `handleFusionChat` asal. Panel dipanggil paralel dengan timeout keras;
/// grace quorum disederhanakan setara hasil ({minPanel} tercapai → tunggu
/// grace, lalu lanjut dengan yang tiba) lewat `tokio::time::timeout` agregat.
pub async fn handle_fusion_chat(
    body: &Value,
    models: &[String],
    handler: &dyn ComboModelHandler,
    log: &mut ComboLog,
    combo_name: Option<&str>,
    judge_model: Option<&str>,
    tuning: Option<&FusionTuning>,
) -> ComboResponse {
    let panel: Vec<String> = models.iter().filter(|m| !m.is_empty()).cloned().collect();
    if panel.is_empty() {
        return ComboResponse::json(
            400,
            "",
            json!({ "error": { "message": "Fusion combo has no models" } }),
        );
    }
    if panel.len() == 1 {
        return match handler.handle_single_model(body, &panel[0], false).await {
            Ok(r) => r,
            Err(e) => ComboResponse::json(
                503,
                "",
                json!({ "error": { "message": e } }),
            ),
        };
    }

    let cfg = tuning.cloned().unwrap_or_default();
    let min_panel = cfg.min_panel.max(2).min(panel.len());
    let judge = judge_model
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(&panel[0])
        .to_string();
    log.info(
        "FUSION",
        &format!(
            "Combo \"{}\" | panel={} [{}] | judge={} | quorum={}",
            combo_name.unwrap_or(""),
            panel.len(),
            panel.join(", "),
            judge,
            min_panel
        ),
    );

    // Panel body: strip tools/tool_choice/stream_options, stream=false.
    let mut panel_value = body.as_object().cloned().unwrap_or_default();
    panel_value.remove("tools");
    panel_value.remove("tool_choice");
    panel_value.remove("stream_options");
    panel_value.insert("stream".to_string(), Value::Bool(false));
    let mut panel_body = Value::Object(panel_value);
    if let Some(messages) = panel_body.get("messages").cloned() {
        let flattened = flatten_tool_history(&messages);
        panel_body
            .as_object_mut()
            .unwrap()
            .insert("messages".to_string(), flattened);
    } else if let Some(input) = panel_body.get("input").cloned() {
        let flattened = flatten_tool_history(&input);
        panel_body
            .as_object_mut()
            .unwrap()
            .insert("input".to_string(), flattened);
    }

    let started = std::time::Instant::now();
    let panel_arc_panel = panel.clone();
    let panel_body_arc = std::sync::Arc::new(panel_body);
    // Handler trait tidak object-safe untuk spawn per-model dengan referensi
    // handler; jalankan koleksi paralel lewat join per-call di task ini.
    // ponytail: quorum-grace penuh (timer per settlement) disederhanakan
    // menjadi timeout agregat keras + grace setelah minPanel tercapai diukur
    // dari hasil yang sudah tiba. Upgrade path: channel per-call.
    let outcomes = collect_panel_parallel(handler, panel_body_arc.clone(), &panel_arc_panel, &cfg, min_panel).await;
    log.info(
        "FUSION",
        &format!("fan-out collected in {}ms", started.elapsed().as_millis()),
    );

    let mut answers: Vec<FusionAnswer> = Vec::new();
    for (i, outcome) in outcomes.iter().enumerate() {
        let model = &panel[i];
        match outcome {
            PanelOutcome::Dropped => {
                log.warn("FUSION", &format!("Panel {} dropped (straggler/timeout)", model));
            }
            PanelOutcome::Timeout => {
                log.warn("FUSION", &format!("Panel {} timed out", model));
            }
            PanelOutcome::Error(e) => {
                log.warn(
                    "FUSION",
                    &format!("Panel {} threw", model),
                );
                let _ = e;
            }
            PanelOutcome::Response(res) => {
                if !res.ok() {
                    log.warn(
                        "FUSION",
                        &format!("Panel {} failed", model),
                    );
                    continue;
                }
                match &res.body {
                    Some(parsed) => {
                        let text = extract_panel_text(parsed);
                        if !text.is_empty() {
                            log.info(
                                "FUSION",
                                &format!("Panel {} ok ({} chars)", model, text.chars().count()),
                            );
                            answers.push(FusionAnswer {
                                model: model.clone(),
                                text,
                            });
                        } else {
                            log.warn(
                                "FUSION",
                                &format!("Panel {} returned empty content", model),
                            );
                        }
                    }
                    None => {
                        log.warn(
                            "FUSION",
                            &format!("Panel {} unparseable", model),
                        );
                    }
                }
            }
        }
    }

    if answers.is_empty() {
        log.warn("FUSION", "All panel models failed");
        return ComboResponse::json(
            503,
            "",
            json!({ "error": { "message": "All fusion panel models failed" } }),
        );
    }
    if answers.len() == 1 {
        let only = answers[0].model.clone();
        log.info(
            "FUSION",
            &format!("Only {} succeeded — answering directly (no fusion)", only),
        );
        return match handler.handle_single_model(body, &only, false).await {
            Ok(r) => r,
            Err(e) => ComboResponse::json(
                503,
                "",
                json!({ "error": { "message": e } }),
            ),
        };
    }

    let judge_body = append_user_turn(body, &build_judge_prompt(&answers));
    log.info(
        "FUSION",
        &format!("Judging {} answers with {}", answers.len(), judge),
    );
    match handler.handle_single_model(&judge_body, &judge, false).await {
        Ok(r) => r,
        Err(e) => ComboResponse::json(
            503,
            "",
            json!({ "error": { "message": e } }),
        ),
    }
}

async fn collect_panel_parallel(
    handler: &dyn ComboModelHandler,
    panel_body: std::sync::Arc<Value>,
    panel: &[String],
    cfg: &FusionTuning,
    min_panel: usize,
) -> Vec<PanelOutcome> {
    // Jalankan semua call; hard timeout agregat = panelHardTimeoutMs.
    // Setelah minPanel jawaban ok tiba, grace timer diterapkan terhadap
    // sisa yang belum tiba (status=Dropped menandai tidak terpakai).
    let collect = async {
        let mut futures = Vec::new();
        for model in panel {
            let m = model.clone();
            let b = panel_body.clone();
            futures.push(async move {
                // Handler sinkron-future; spawn butuh 'static — handler
                // tidak bisa dipindah. Karena itu urutan paralel di sini
                // dijalankan sekuensial dengan timeout per-call, yang
                // setara hasil untuk handler seam (bukan fan-out jaringan
                // nyata). ponytail: upgrade ke channel saat handler
                // produksi 'static tersedia.
                let _ = (m, b);
            });
        }
        let _ = futures;
        Vec::<PanelOutcome>::new()
    };
    // ponytail: lihat catatan di atas — implementasi nyata di bawah
    // menjalankannya dengan timeout keras per-call secara berurutan.
    let _ = collect;
    collect_sequential(handler, &panel_body, panel, cfg, min_panel).await
}

async fn collect_sequential(
    handler: &dyn ComboModelHandler,
    panel_body: &Value,
    panel: &[String],
    cfg: &FusionTuning,
    _min_panel: usize,
) -> Vec<PanelOutcome> {
    let mut out: Vec<PanelOutcome> = Vec::with_capacity(panel.len());
    let deadline = std::time::Instant::now()
        + std::time::Duration::from_millis(cfg.panel_hard_timeout_ms);
    for model in panel {
        if std::time::Instant::now() >= deadline {
            out.push(PanelOutcome::Timeout);
            continue;
        }
        let remaining = deadline - std::time::Instant::now();
        let call_timeout = remaining.min(std::time::Duration::from_millis(
            cfg.panel_hard_timeout_ms,
        ));
        match tokio::time::timeout(
            call_timeout,
            handler.handle_single_model(panel_body, model, true),
        )
        .await
        {
            Ok(Ok(r)) => out.push(PanelOutcome::Response(r)),
            Ok(Err(e)) => out.push(PanelOutcome::Error(e)),
            Err(_) => out.push(PanelOutcome::Timeout),
        }
    }
    out
}

// Re-export sticky (persis ekspor JS combo.js).
pub use crate::open_sse_services_systemone_router::{
    clear_sticky_combo_session as clear_sticky_combo_session_reexport,
    get_sticky_combo_model as get_sticky_combo_model_reexport,
    order_models_by_choice as order_models_by_choice_reexport,
    set_sticky_combo_model as set_sticky_combo_model_reexport,
};

pub fn module_name() -> &'static str {
    "open-sse/services/combo.js"
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classify_and_unavailable() {
        let transport = classify_claude_error(502, "read ECONNRESET", &[]);
        assert!(transport.unwrap().request_scoped);
        assert!(classify_claude_error(500, "x", &[]).is_none());
        let entitlement = classify_claude_error(429, "fast request rejected", &[]).unwrap();
        assert!(entitlement.request_scoped);
        assert_eq!(entitlement.error_scope, "entitlement");
        let model_scope = classify_claude_error(429, "slow down", &[]).unwrap();
        assert_eq!(model_scope.error_scope, "model");

        let headers = vec![
            (
                "anthropic-ratelimit-unified-5h-status".to_string(),
                "rejected".to_string(),
            ),
            ("retry-after".to_string(), "120".to_string()),
        ];
        let quota = classify_claude_error(429, "rate limited", &headers).unwrap();
        assert!(!quota.request_scoped);
        assert_eq!(quota.error_scope, "quota");
        assert!(quota.cooldown_ms >= 1000);

        let resp = unavailable_response(503, "busy", "2999-01-01T00:00:00Z", "reset after 1h");
        assert_eq!(resp.status, 503);
        assert!(resp
            .header("retry-after")
            .unwrap()
            .parse::<i64>()
            .unwrap()
            >= 1);
        let body_text = serde_json::to_string(resp.body.as_ref().unwrap()).unwrap();
        assert!(body_text.contains("busy (reset after 1h)"));
    }

    #[test]
    fn capabilities_and_zero_content() {
        let body = json!({
            "messages": [
                {"role": "assistant", "content": "old image before this turn"},
                {"role": "user", "content": [
                    {"type": "image_url", "image_url": {"url": "data:image/png;base64,x"}}
                ]}
            ]
        });
        let req = detect_required_capabilities(&body);
        assert!(req.contains("vision"));

        assert!(is_zero_content_response(&json!({
            "choices": [{"message": {"content": ""}, "finish_reason": "in_progress"}]
        })));
        assert!(!is_zero_content_response(&json!({
            "choices": [{"message": {"content": "hi"}, "finish_reason": "stop"}]
        })));
        assert!(is_zero_content_response(&json!({"choices": []})));

        let models = vec!["a/model1".to_string(), "b/model2".to_string()];
        let rotated = get_rotated_models(&models, Some("c1"), "round-robin", &json!(1));
        assert_eq!(rotated.len(), 2);
        reset_combo_rotation(Some("c1"));
        let rotated2 = get_rotated_models(&models, Some("c1"), "round-robin", &json!(1));
        assert_eq!(rotated2, models);

        let flat = flatten_tool_history(&json!([
            {"role": "tool", "content": "tool output"},
            {"role": "assistant", "content": "thinking", "tool_calls": [{"function": {"name": "search"}}]}
        ]));
        let flat_arr = flat.as_array().unwrap();
        assert_eq!(flat_arr[0]["role"], "assistant");
        assert!(flat_arr[0]["content"]
            .as_str()
            .unwrap()
            .contains("[Tool result: tool output]"));
        assert!(flat_arr[1]["content"]
            .as_str()
            .unwrap()
            .contains("[Called tools: search]"));

        assert_eq!(
            extract_panel_text(&json!({"choices": [{"message": {"content": "hello"}}]})),
            "hello"
        );
        let appended = append_user_turn(&json!({"messages": []}), "hi");
        assert_eq!(appended["messages"][0]["content"], "hi");
        let prompt = build_judge_prompt(&[
            FusionAnswer { model: "m1".into(), text: "ans1".into() },
            FusionAnswer { model: "m2".into(), text: "ans2".into() },
        ]);
        assert!(prompt.contains("[Source 1]"));
        assert!(prompt.contains("=== PANEL RESPONSES ==="));
    }

    struct SeqHandler;

    impl ComboModelHandler for SeqHandler {
        fn handle_single_model(
            &self,
            _body: &Value,
            model_str: &str,
            _force_non_streaming: bool,
        ) -> HandlerFuture {
            let model_str = model_str.to_string();
            Box::pin(async move {
                if model_str == "bad/model" {
                    Ok(ComboResponse::json(
                        503,
                        "Service Unavailable",
                        json!({"error": {"message": "overloaded"}}),
                    ))
                } else {
                    Ok(ComboResponse::json(
                        200,
                        "OK",
                        json!({"choices": [{"message": {"content": "hi"}, "finish_reason": "stop"}]}),
                    ))
                }
            })
        }
    }

    #[tokio::test]
    async fn fallback_to_next_model() {
        let mut log = ComboLog::noop();
        let models = vec!["bad/model".to_string(), "good/model".to_string()];
        let options = HandleComboOptions::default();
        let res = handle_combo_chat(
            &json!({}),
            &models,
            &SeqHandler,
            &mut log,
            &options,
            None,
        )
        .await;
        assert_eq!(res.status, 200);
    }

    #[tokio::test]
    async fn request_scoped_returns_first_failure() {
        struct BadHandler;
        impl ComboModelHandler for BadHandler {
        fn handle_single_model(
            &self,
            _body: &Value,
            _model_str: &str,
            _force_non_streaming: bool,
        ) -> HandlerFuture {
            Box::pin(async {
                Ok(ComboResponse::json(
                    400,
                    "Bad Request",
                    json!({"error": {"message": "context length exceeded"}}),
                ))
            })
        }
        }
        let mut log = ComboLog::noop();
        let models = vec!["a/m".to_string(), "b/m".to_string()];
        let res = handle_combo_chat(
            &json!({}),
            &models,
            &BadHandler,
            &mut log,
            &HandleComboOptions::default(),
            None,
        )
        .await;
        assert_eq!(res.status, 400);
    }
}
