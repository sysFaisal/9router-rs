//! Port MVP dari 9router `open-sse/handlers/chatCore.js` + `executors/default.js`
//! (bagian OpenAI-compatible saja). JS name mapping:
//! handleChatCore -> handle_chat_core, detectFormat -> detect_format,
//! stripContinuityFields -> strip_continuity_fields,
//! DefaultExecutor.buildUrl/buildHeaders -> build_upstream_url/build_upstream_headers.
//!
//! Kontrak executor untuk Agent E (koordinator sambungkan di sini):
//! trait [`ChatExecutor`] adalah batas dispatch MVP. Agent E mengganti
//! pemanggilan `getExecutor(provider)` asal dengan implementasi trait ini
//! dari tree `open-sse/executors/**` tanpa mengubah signature handler:
//! `execute_streaming(ExecutorRequest) -> Response` /
//! `execute_json(ExecutorRequest) -> Response` (reqwest::Response mentah;
//! body streaming diteruskan, tidak di-buffer).

#![allow(dead_code)]

use anyhow::{anyhow, Result};
use axum::{
    body::Body,
    http::{header, HeaderValue, StatusCode},
    response::{IntoResponse, Response},
};
use serde_json::{json, Value as JsonValue};

/// Satu panggilan upstream ke executor (mirror argumen `executor.execute()` JS).
#[derive(Debug, Clone)]
pub struct ExecutorRequest {
    pub provider: String,
    pub model: String,
    pub body: JsonValue,
    pub credentials: JsonValue,
    pub stream: bool,
}

/// Batas dispatch executor. Lihat doc modul.
#[allow(async_fn_in_trait)]
pub trait ChatExecutor: Send + Sync {
    async fn execute_streaming(&self, req: ExecutorRequest) -> Result<reqwest::Response, String>;
    async fn execute_json(&self, req: ExecutorRequest) -> Result<reqwest::Response, String>;
}

/// DefaultExecutor MVP: OpenAI-compatible saja (registry transport + reqwest).
/// ponytail: header hooks/quirks per-provider (claude cloaking, kimi, nous,
/// json_schema fallback) belum diport — tambah saat provider non-standar masuk.
pub struct DefaultOpenAiCompatExecutor;

impl DefaultOpenAiCompatExecutor {
    async fn post(&self, req: &ExecutorRequest) -> Result<reqwest::Response, String> {
        let url = build_upstream_url(&req.provider, &req.credentials)?;
        let headers = build_upstream_headers(&req.provider, &req.credentials, req.stream)?;
        let mut body = req.body.clone();
        if let Some(obj) = body.as_object_mut() {
            obj.insert("model".to_string(), JsonValue::String(req.model.clone()));
            obj.insert("stream".to_string(), JsonValue::Bool(req.stream));
        }
        reqwest::Client::new()
            .post(&url)
            .headers(headers)
            .json(&body)
            .send()
            .await
            .map_err(|e| format!("upstream request failed: {e}"))
    }
}

impl ChatExecutor for DefaultOpenAiCompatExecutor {
    async fn execute_streaming(&self, req: ExecutorRequest) -> Result<reqwest::Response, String> {
        self.post(&req).await
    }
    async fn execute_json(&self, req: ExecutorRequest) -> Result<reqwest::Response, String> {
        self.post(&req).await
    }
}

/// SSRF guard: baseUrl hanya dari registry statis, atau
/// `providerSpecificData.baseUrl` milik provider `openai-compatible-*` yang
/// sudah tersimpan tervalidasi polanya — tidak pernah dari body client.
fn validated_compat_base(provider: &str, credentials: &JsonValue) -> Option<String> {
    if !provider.starts_with("openai-compatible-") {
        return None;
    }
    let raw = credentials
        .get("providerSpecificData")
        .and_then(|d| d.get("baseUrl"))
        .and_then(JsonValue::as_str)?;
    let raw = raw.trim();
    if raw.chars().any(|c| c.is_whitespace() || c.is_control()) {
        return None;
    }
    let host = raw
        .strip_prefix("https://")
        .or_else(|| raw.strip_prefix("http://"))?
        .split('/').next().unwrap_or("");
    if host.is_empty() || host.contains('@') || host.contains('\\') {
        return None;
    }
    // ponytail: http hanya loopback; https untuk host publik apa pun dari
    // node tersimpan (metadata dan user; bukan body client langsung).
    if raw.starts_with("http://") && !host.starts_with("localhost") && !host.starts_with("127.0.0.1") {
        return None;
    }
    Some(raw.trim_end_matches('/').to_string())
}

/// `DefaultExecutor.buildUrl` MVP (format openai): registry `transport.baseUrl`
/// atau base openai-compatible tervalidasi; path `/chat/completions`.
pub fn build_upstream_url(provider: &str, credentials: &JsonValue) -> Result<String, String> {
    if let Some(base) = validated_compat_base(provider, credentials) {
        return Ok(format!("{base}/chat/completions"));
    }
    let def = crate::registry::by_id(provider)
        .ok_or_else(|| format!("unsupported provider for MVP executor: {provider}"))?;
    let mut base = def
        .transport_base_url()
        .ok_or_else(|| format!("provider {provider} has no registry transport.baseUrl"))?
        .to_string();
    if let Some(account_id) = base.contains("{accountId}").then(|| {
        credentials
            .get("providerSpecificData")
            .and_then(|d| d.get("accountId"))
            .and_then(JsonValue::as_str)
            .map(str::to_string)
    }).flatten() {
        base = base.replace("{accountId}", &account_id);
    } else if base.contains("{accountId}") {
        return Err(format!("{provider} requires accountId in providerSpecificData"));
    }
    let base = base.trim_end_matches('/').to_string();
    if base.ends_with("/chat/completions") {
        Ok(base)
    } else {
        Ok(format!("{base}/chat/completions"))
    }
}

/// `DefaultExecutor.buildHeaders` MVP: Content-Type + registry
/// `transport.headers` + Authorization Bearer (apiKey, fallback accessToken).
pub fn build_upstream_headers(
    provider: &str,
    credentials: &JsonValue,
    stream: bool,
) -> Result<axum::http::HeaderMap, String> {
    let mut headers = axum::http::HeaderMap::new();
    headers.insert(header::CONTENT_TYPE, HeaderValue::from_static("application/json"));
    if let Some(def) = crate::registry::by_id(provider) {
        if let Some(obj) = def.jget(&["transport", "headers"]).and_then(|v| v.as_obj()) {
            for (k, v) in obj {
                if let Some(s) = v.as_str() {
                    if let (Ok(name), Ok(val)) = (
                        axum::http::HeaderName::from_bytes(k.as_bytes()),
                        HeaderValue::from_str(s),
                    ) {
                        headers.insert(name, val);
                    }
                }
            }
        }
    }
    let token = credentials
        .get("apiKey")
        .and_then(JsonValue::as_str)
        .filter(|s| !s.is_empty())
        .or_else(|| credentials.get("accessToken").and_then(JsonValue::as_str))
        .unwrap_or("");
    if !token.is_empty() {
        let val = HeaderValue::from_str(&format!("Bearer {token}"))
            .map_err(|e| format!("invalid credential header: {e}"))?;
        headers.insert(header::AUTHORIZATION, val);
    }
    if stream && !headers.contains_key(header::ACCEPT) {
        headers.insert(header::ACCEPT, HeaderValue::from_static("text/event-stream"));
    }
    Ok(headers)
}

/// `detectFormatByEndpoint` (formats.js) + `detectFormat` (provider.js) MVP:
/// endpoint menentukan format; selain openai belum ada translator.
pub fn detect_format(endpoint: &str, body: &JsonValue) -> &'static str {
    if endpoint.contains("/v1/responses") {
        return "openai-responses";
    }
    if endpoint.contains("/v1/messages") {
        return "claude";
    }
    if endpoint.contains("/v1/chat/completions") && body.get("input").is_some_and(JsonValue::is_array) {
        return "openai";
    }
    if body.get("input").is_some() && body.get("messages").is_none() {
        return "openai-responses";
    }
    if body.get("contents").is_some_and(JsonValue::is_array) {
        return "gemini";
    }
    if body.get("system").is_some() || body.get("anthropic_version").is_some() {
        return "claude";
    }
    "openai"
}

/// `stripContinuityFields(body)` port 1:1.
pub fn strip_continuity_fields(body: &mut JsonValue) {
    if let Some(msgs) = body.get_mut("messages").and_then(JsonValue::as_array_mut) {
        for msg in msgs.iter_mut() {
            if let Some(obj) = msg.as_object_mut() {
                obj.remove("encrypted_content");
                obj.remove("reasoning_encrypted_content");
            }
        }
    }
}

fn error_response(status: StatusCode, message: &str) -> Response {
    (status, axum::Json(json!({ "error": message }))).into_response()
}

/// `handleChatCore()` MVP: detectFormat -> executor -> teruskan response.
/// ponytail: SKIP eksplisit (belum diport, jangan setengah jalan) —
/// translator pivot (format selain openai -> Err `unsupported_format`),
/// RTK/headroom/caveman/ponytail/pxpipe token savers, retry + token refresh
/// saat 401/403, bypass naming, modality strip, request logging/usage detail.
/// Tambah satu per satu; streaming path di bawah tidak berubah.
pub async fn handle_chat_core<E: ChatExecutor>(
    executor: &E,
    provider: &str,
    model: &str,
    mut body: JsonValue,
    credentials: JsonValue,
    endpoint: &str,
) -> Result<Response> {
    let source_format = detect_format(endpoint, &body);
    if source_format != "openai" {
        return Ok(error_response(
            StatusCode::BAD_REQUEST,
            &format!("unsupported_format: {source_format} (translator belum diport di MVP)"),
        ));
    }
    strip_continuity_fields(&mut body);
    let stream = body.get("stream").and_then(JsonValue::as_bool).unwrap_or(false);
    let req = ExecutorRequest {
        provider: provider.to_string(),
        model: model.to_string(),
        body,
        credentials,
        stream,
    };
    let resp = if stream {
        executor.execute_streaming(req).await
    } else {
        executor.execute_json(req).await
    }
    .map_err(|e| anyhow!(e))?;

    let status = StatusCode::from_u16(resp.status().as_u16()).unwrap_or(StatusCode::BAD_GATEWAY);
    let content_type = resp
        .headers()
        .get(header::CONTENT_TYPE)
        .cloned()
        .unwrap_or(HeaderValue::from_static("application/json"));
    let builder = Response::builder().status(status).header(header::CONTENT_TYPE, content_type);
    if stream {
        // Streaming wajib tidak di-buffer penuh: bytes_stream -> Body langsung.
        Ok(builder.body(Body::from_stream(resp.bytes_stream())).expect("valid response builder"))
    } else {
        let bytes = resp.bytes().await.map_err(|e| anyhow!("read upstream body: {e}"))?;
        Ok(builder.body(Body::from(bytes)).expect("valid response builder"))
    }
}

pub fn module_name() -> &'static str {
    "open-sse/handlers/chatCore.js"
}
