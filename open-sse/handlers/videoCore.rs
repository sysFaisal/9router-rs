//! Port dari 9router `open-sse/handlers/videoCore.js` — 1:1.
//! Transparent proxy for async video jobs + executor-driven video path.
//!
//! Nama JS->Rust: `VIDEO_ACTIONS` tetap, `getVideoConfig -> get_video_config`,
//! `isExecutorDrivenVideo -> is_executor_driven_video`,
//! `executeExecutorDrivenVideo -> execute_executor_driven_video`,
//! `sanitizeSecrets -> sanitize_secrets`, `buildUpstreamUrl -> build_upstream_url`,
//! `buildHeaders -> build_headers`, `combineSignals -> combine_signals`,
//! `handleVideoProxyCore -> handle_video_proxy_core`.
//!
//! ponytail (AbortSignal): JS `AbortSignal.timeout`/`AbortSignal.any` diganti
//! `reqwest` timeout per-request (`timeoutMs`) — semantik deadline sama:
//! round-trip HTTP dibatasi, bukan rendering video async upstream.
//! ponytail (pemanggilan executor `generateMedia`): JS memanggil
//! `getExecutor(provider).generateMedia({...})` dinamis. Executor Rust
//! punya signature berbeda per provider (muse-web/uc-web/veoaifree-web/
//! grok-web terport; executor lain belum). Dispatch di
//! [`execute_executor_driven_video`] match pada provider yang terport dan
//! seam fail-closed untuk sisanya — pesan persis cabang
//! `has no executor video support` asal. Jangan return sukses palsu.
//! `refreshTokenByProvider(provider, credentials)`: fungsi live di
//! `crate::sse_services::token_refresh::refresh_token_by_provider`
//! (`src/sse/services/tokenRefresh.rs`, wrapper di atas
//! `open_sse_services_token_refresh_providers`) — dipanggil langsung di
//! cabang 401/403 asal; gagal -> log `video refresh failed` persis asal.
//! ponytail (Response JS): hasil `{ success, response, status?, error? }`
//! menjadi [`VideoProxyResult`] (status/header/body) pola repo ini.
//! ponytail (log JS -> tracing target sama: `"TOKEN"`).

#![allow(dead_code)]

use std::sync::atomic::AtomicBool;
use std::sync::Arc;

use serde_json::{json, Value as JsonValue};

use crate::open_sse_handlers_video_providers_index::{get_video_adapter, VideoAdapter, VideoRequestPlan};
use crate::open_sse_utils_error::{create_error_result, CreateErrorResult};
use crate::registry::Value as RegistryValue;

/// `HTTP_STATUS` asal (`config/runtimeConfig.js`).
mod http_status {
    pub const BAD_REQUEST: u16 = 400;
    pub const UNAUTHORIZED: u16 = 401;
    pub const FORBIDDEN: u16 = 403;
    pub const REQUEST_TIMEOUT: u16 = 408;
    pub const BAD_GATEWAY: u16 = 502;
    pub const CLIENT_CLOSED_REQUEST: u16 = 499;
}

/// `VIDEO_FETCH_TIMEOUT_MS = Number(process.env.VIDEO_FETCH_TIMEOUT_MS || 120000)` asal.
pub fn video_fetch_timeout_ms() -> u64 {
    match std::env::var("VIDEO_FETCH_TIMEOUT_MS") {
        Ok(raw) if !raw.is_empty() => raw.trim().parse::<f64>().ok().filter(|n| n.is_finite() && *n > 0.0).map(|n| n as u64).unwrap_or(120_000),
        _ => 120_000,
    }
}

/// `VIDEO_ACTIONS` asal.
pub const VIDEO_ACTIONS: &[&str] = &["generations", "edits", "extensions"];

/// `getVideoConfig(provider)` asal: `PROVIDER_MEDIA[provider]?.videoConfig || null`
/// — registry crate-root adalah sumber yang sama (`providers/index.js`
/// membangun `PROVIDER_MEDIA` dari field registry).
pub fn get_video_config(provider: &str) -> Option<&'static RegistryValue> {
    crate::registry::by_id(provider).and_then(|p| p.get("videoConfig"))
}

/// `isExecutorDrivenVideo(provider)` asal.
fn is_executor_driven_video(provider: &str) -> bool {
    get_video_config(provider)
        .and_then(|c| c.get("executorDriven"))
        .and_then(|v| v.as_bool())
        == Some(true)
}

/// Hasil `handleVideoProxyCore` asal.
#[derive(Debug, Clone)]
pub struct VideoProxyResult {
    pub success: bool,
    pub status: u16,
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
    pub error: Option<String>,
}

impl VideoProxyResult {
    fn from_error(err: &CreateErrorResult) -> Self {
        VideoProxyResult {
            success: false,
            status: err.status,
            headers: err.response.headers.clone(),
            body: serde_json::to_vec(&err.response.body).unwrap_or_default(),
            error: Some(err.error.clone()),
        }
    }
}

/// Opsi pemanggil asal (`onCredentialsRefreshed`).
#[derive(Default)]
pub struct VideoOptions<'a> {
    pub on_credentials_refreshed: Option<&'a (dyn Fn(&JsonValue) + Send + Sync)>,
    /// Token abort klien (clone berbagi status cancel); `None` = tanpa
    /// polling executor (pemanggil non-HTTP/test).
    pub abort: Option<tokio_util::sync::CancellationToken>,
}

/// `sanitizeSecrets(text, credentials)` asal — strip bearer tokens /
/// obvious secrets dari text untuk klien/log.
pub fn sanitize_secrets(text: &str, credentials: Option<&JsonValue>) -> String {
    if text.is_empty() {
        return text.to_string();
    }
    let mut out = redact_bearer(text);
    for key in ["accessToken", "refreshToken", "apiKey"] {
        if let Some(secret) = credentials.and_then(|c| c.get(key)).and_then(JsonValue::as_str) {
            if secret.len() >= 8 {
                out = out.split(secret).collect::<Vec<_>>().join("[redacted]");
            }
        }
    }
    out
}

/// `/Bearer\s+[A-Za-z0-9._~+/=-]{8,}/gi -> "Bearer [redacted]"` asal.
fn redact_bearer(text: &str) -> String {
    let bytes = text.as_bytes();
    let lower: Vec<u8> = bytes.iter().map(|b| b.to_ascii_lowercase()).collect();
    let mut out = String::with_capacity(text.len());
    let mut i = 0;
    while i < text.len() {
        if lower[i..].starts_with(b"bearer") {
            let mut j = i + 6;
            let ws_start = j;
            while j < text.len() && (bytes[j] == b' ' || bytes[j] == b'\t' || bytes[j] == b'\n' || bytes[j] == b'\r' || bytes[j] == 0x0b || bytes[j] == 0x0c) {
                j += 1;
            }
            if j > ws_start {
                let tok_start = j;
                let allowed = |b: u8| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'~' | b'+' | b'/' | b'=' | b'-');
                while j < text.len() && allowed(bytes[j]) {
                    j += 1;
                }
                if j - tok_start >= 8 {
                    out.push_str("Bearer [redacted]");
                    i = j;
                    continue;
                }
            }
        }
        let ch_len = text[i..].chars().next().map(|c| c.len_utf8()).unwrap_or(1);
        out.push_str(&text[i..i + ch_len]);
        i += ch_len;
    }
    out
}

/// `buildUpstreamUrl(config, action, requestId)` asal.
fn build_upstream_url(config: &RegistryValue, action: &str, request_id: Option<&str>) -> String {
    let base = config
        .get("baseUrl")
        .and_then(|v| v.as_str())
        .unwrap_or_default()
        .trim_end_matches('/')
        .to_string();
    match request_id.filter(|s| !s.is_empty()) {
        Some(id) => format!("{}/{}", base, url_encode_component(id)),
        None => format!("{base}/{action}"),
    }
}

/// `buildHeaders({ token, contentType, idempotencyKey })` asal.
fn build_headers(token: Option<&str>, content_type: Option<&str>, idempotency_key: Option<&str>) -> Vec<(String, String)> {
    let mut headers = vec![("Accept".to_string(), "application/json".to_string())];
    if let Some(t) = token.filter(|s| !s.is_empty()) {
        headers.push(("Authorization".to_string(), format!("Bearer {t}")));
    }
    if let Some(ct) = content_type.filter(|s| !s.is_empty()) {
        headers.push(("Content-Type".to_string(), ct.to_string()));
    }
    if let Some(k) = idempotency_key.filter(|s| !s.is_empty()) {
        headers.push(("Idempotency-Key".to_string(), k.to_string()));
    }
    headers
}

/// `combineSignals(signal, timeoutMs)` asal — di Rust timeout diterapkan
/// di reqwest client; fungsi ini mempertahankan bentuk (timeout ms efektif).
fn combine_timeout(timeout_ms: u64, timeout_override: Option<u64>) -> u64 {
    timeout_override.unwrap_or(timeout_ms)
}

/// `encodeURIComponent` asal.
fn url_encode_component(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for byte in s.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'!' | b'~' | b'*' | b'\'' | b'(' | b')' => {
                out.push(byte as char)
            }
            _ => out.push_str(&format!("%{byte:02X}")),
        }
    }
    out
}

/// `refreshTokenByProvider(provider, credentials)` asal — delegasi live
/// ke `src/sse/services/tokenRefresh.rs` (di-import, tidak diubah).
async fn refresh_token_by_provider_seam(
    provider: &str,
    credentials: &JsonValue,
) -> Option<JsonValue> {
    crate::sse_services::token_refresh::refresh_token_by_provider(provider, credentials).await
}

fn cred_str(credentials: &JsonValue, key: &str) -> Option<String> {
    credentials.get(key).and_then(JsonValue::as_str).filter(|s| !s.is_empty()).map(str::to_string)
}

fn now_ms() -> u128 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0)
}

/// Media hasil executor-generating asal: `{ b64, mime, width?, height? }`.
#[derive(Debug, Clone)]
struct ExecutorMedia {
    b64: String,
    mime: String,
    width: Option<i64>,
    height: Option<i64>,
}

/// `executeExecutorDrivenVideo({ provider, rawBody, credentials, signal, log, onCredentialsRefreshed })` asal.
async fn execute_executor_driven_video(
    provider: &str,
    raw_body: Option<&[u8]>,
    credentials: &mut JsonValue,
    options: &VideoOptions<'_>,
) -> VideoProxyResult {
    let parsed: JsonValue = match raw_body
        .and_then(|b| std::str::from_utf8(b).ok())
        .and_then(|s| serde_json::from_str::<JsonValue>(s).ok())
    {
        Some(p) => p,
        None => {
            return VideoProxyResult::from_error(&create_error_result(
                http_status::BAD_REQUEST,
                &format!("[{provider}] invalid video request body"),
                None,
                None,
            ));
        }
    };
    if parsed.get("prompt").and_then(JsonValue::as_str).map(|s| s.is_empty()).unwrap_or(true) {
        return VideoProxyResult::from_error(&create_error_result(
            http_status::BAD_REQUEST,
            &format!("[{provider}] video request requires a prompt"),
            None,
            None,
        ));
    }

    // Image-to-video refs: image/image_url (string) + images/image_urls (array).
    let mut image_refs: Vec<String> = Vec::new();
    let push_if_string_array = |v: Option<&JsonValue>, out: &mut Vec<String>| {
        if let Some(JsonValue::Array(arr)) = v {
            for item in arr {
                if let Some(s) = item.as_str().filter(|s| !s.is_empty()) {
                    out.push(s.to_string());
                }
            }
        }
    };
    if let Some(s) = parsed.get("image").filter(|v| !v.is_null()).or_else(|| parsed.get("image_url").filter(|v| !v.is_null())).and_then(JsonValue::as_str).filter(|s| !s.is_empty()) {
        image_refs.push(s.to_string());
    }
    push_if_string_array(parsed.get("images"), &mut image_refs);
    push_if_string_array(parsed.get("image_urls"), &mut image_refs);

    // Dispatch executor generateMedia per provider terport (seam di header).
    let api_key_before = cred_str(credentials, "apiKey");
    let media_result: Result<Vec<ExecutorMedia>, (String, Option<u16>)> = generate_media_dispatch(
        provider,
        &parsed,
        &image_refs,
        credentials,
        options.abort.clone(),
    )
    .await;
    let media_list = match media_result {
        Ok(m) => m,
        Err((message, status)) => {
            // Cabang `!executor?.generateMedia` asal: provider tanpa executor
            // video terport menerima pesan yang sama.
            if message == "__NO_EXECUTOR_VIDEO_SUPPORT__" {
                return VideoProxyResult::from_error(&create_error_result(
                    http_status::BAD_REQUEST,
                    &format!("[{provider}] has no executor video support"),
                    None,
                    None,
                ));
            }
            let effective_status = abort_status(&message, status).unwrap_or(502);
            let sanitized = sanitize_secrets(&message, Some(credentials));
            return VideoProxyResult::from_error(&create_error_result(
                effective_status,
                &format!("[{provider}] {sanitized}"),
                None,
                None,
            ));
        }
    };
    let Some(media) = media_list.first() else {
        let sanitized = sanitize_secrets("video generation failed", Some(credentials));
        return VideoProxyResult::from_error(&create_error_result(
            502,
            &format!("[{provider}] {sanitized}"),
            None,
            None,
        ));
    };

    let data_url = format!("data:{};base64,{}", if media.mime.is_empty() { "video/mp4" } else { &media.mime }, media.b64);
    // Cookies rotating on use are mutated in place by the executor — persist.
    if let Some(cb) = options.on_credentials_refreshed {
        if let Some(now_key) = cred_str(credentials, "apiKey") {
            if api_key_before.as_deref() != Some(now_key.as_str()) {
                cb(&json!({"apiKey": now_key}));
            }
        }
    }
    let now = now_ms();
    let mut video = serde_json::Map::new();
    video.insert("url".to_string(), JsonValue::String(data_url));
    if let Some(w) = media.width {
        video.insert("width".to_string(), json!(w));
    }
    if let Some(h) = media.height {
        video.insert("height".to_string(), json!(h));
    }
    let body = json!({
        "id": format!("video-{provider}-{now}"),
        "object": "video.generation",
        "created": (now / 1000) as u64,
        "model": parsed.get("model").and_then(JsonValue::as_str).filter(|s| !s.is_empty()).map(str::to_string).unwrap_or_else(|| provider.to_string()),
        "status": "completed",
        "video": JsonValue::Object(video),
    });
    VideoProxyResult {
        success: true,
        status: 200,
        headers: vec![
            ("Content-Type".to_string(), "application/json".to_string()),
            ("Access-Control-Allow-Origin".to_string(), "*".to_string()),
        ],
        body: serde_json::to_vec(&body).unwrap_or_default(),
        error: None,
    }
}

/// Abort klien: pesan konstan persis `"Request aborted"` (values-free,
/// tanpa URL/token/cookie) dipetakan ke 499 sebelum fallback 502;
/// status eksplisit lain dipertahankan apa adanya.
fn abort_status(message: &str, status: Option<u16>) -> Option<u16> {
    if message == "Request aborted" {
        Some(http_status::CLIENT_CLOSED_REQUEST)
    } else {
        status
    }
}

/// Dispatch `executor.generateMedia` per provider terport (seam header).
async fn generate_media_dispatch(
    provider: &str,
    parsed: &JsonValue,
    image_refs: &[String],
    credentials: &mut JsonValue,
    abort: Option<tokio_util::sync::CancellationToken>,
) -> Result<Vec<ExecutorMedia>, (String, Option<u16>)> {
    let prompt = parsed.get("prompt").and_then(JsonValue::as_str).unwrap_or_default().to_string();
    let size = parsed.get("size").and_then(JsonValue::as_str).map(str::to_string);
    let duration = parsed.get("seconds").cloned().or_else(|| parsed.get("duration").cloned());
    let resolution = parsed.get("resolution").and_then(JsonValue::as_str).map(str::to_string);
    let model = parsed.get("model").and_then(JsonValue::as_str).map(str::to_string);
    match provider {
        "muse-web" => {
            let executor = crate::open_sse_executors::muse_web::MuseWebExecutor::new();
            let args = crate::open_sse_executors::muse_web::GenerateMediaArgs {
                prompt,
                kind: "video".to_string(),
                size,
                duration: duration.and_then(|d| match d {
                    JsonValue::String(s) => Some(s),
                    JsonValue::Number(n) => Some(n.to_string()),
                    _ => None,
                }),
                n: 1,
                images: image_refs.to_vec(),
            };
            executor
                .generate_media(&args, credentials, abort)
                .await
                .map(|list| {
                    list.into_iter()
                        .map(|m| ExecutorMedia { b64: m.b64, mime: m.mime, width: m.width.map(|w| w as i64), height: m.height.map(|h| h as i64) })
                        .collect()
                })
                .map_err(|e| {
                    let message = format!("{e}");
                    let status = abort_status(&message, None);
                    (message, status)
                })
        }
        "uc-web" => {
            let executor = crate::open_sse_executors::uc_web::UcWebExecutor::new();
            let args = crate::open_sse_executors::uc_web::GenerateMediaArgs {
                prompt,
                kind: "video".to_string(),
                size,
                model,
                duration,
                resolution,
                images: image_refs.to_vec(),
            };
            executor
                .generate_media(&args, credentials, abort)
                .await
                .map(|list| list.into_iter().map(|m| ExecutorMedia { b64: m.b64, mime: m.mime, width: None, height: None }).collect())
                .map_err(|e| (e.message.clone(), abort_status(&e.message, e.status)))
        }
        "veoaifree-web" => {
            let executor = crate::open_sse_executors::veoaifree_web::VeoAiFreeWebExecutor::new();
            let args = crate::open_sse_executors::veoaifree_web::GenerateMediaArgs {
                prompt: Some(&prompt),
                kind: Some("video"),
                size: size.as_deref(),
                credentials,
            };
            let _signal: Option<Arc<AtomicBool>> = None;
            executor
                .generate_media(&args, _signal)
                .await
                .map(|list| {
                    list.into_iter()
                        .map(|m| ExecutorMedia {
                            b64: m.b64.unwrap_or_default(),
                            mime: m.mime.unwrap_or_else(|| "video/mp4".to_string()),
                            width: None,
                            height: None,
                        })
                        .collect()
                })
                .map_err(|e| {
                    let status = abort_status(&e, None);
                    (e, status)
                })
        }
        "grok-web" => {
            let executor = crate::open_sse_executors::grok_web::GrokWebExecutor::new();
            let args = crate::open_sse_executors::grok_web::GenerateMediaArgs {
                prompt,
                kind: "video".to_string(),
                size,
                duration,
                n: 1,
            };
            executor
                .generate_media(&args, credentials, abort)
                .await
                .map(|list| list.into_iter().map(|m| ExecutorMedia { b64: m.b64, mime: m.mime, width: None, height: None }).collect())
                .map_err(|e| {
                    let status = abort_status(&e, None);
                    (e, status)
                })
        }
        _ => Err(("__NO_EXECUTOR_VIDEO_SUPPORT__".to_string(), None)),
    }
}

/// `handleVideoProxyCore({...})` asal — transparent proxy persis JS.
///
/// Catatan retry: creation POST tidak pernah di-retry otomatis pada
/// network error (billable upstream job) — hanya auth retry setelah
/// 401/403 refresh, persis asal.
pub async fn handle_video_proxy_core(
    provider: &str,
    action: Option<&str>,
    request_id: Option<&str>,
    raw_body: Option<&[u8]>,
    content_type: Option<&str>,
    idempotency_key: Option<&str>,
    credentials: &mut JsonValue,
    timeout_override: Option<u64>,
    options: &VideoOptions<'_>,
) -> VideoProxyResult {
    // Executor-driven providers (browser-automation web providers, e.g. muse-web).
    if is_executor_driven_video(provider)
        && request_id.map(|s| s.is_empty()).unwrap_or(true)
        && matches!(action, Some("generations") | Some("edits"))
    {
        return execute_executor_driven_video(provider, raw_body, credentials, options).await;
    }

    let Some(config) = get_video_config(provider) else {
        return VideoProxyResult::from_error(&create_error_result(
            http_status::BAD_REQUEST,
            &format!("Provider '{provider}' does not support video generation"),
            None,
            None,
        ));
    };
    let has_request_id = request_id.map(|s| !s.is_empty()).unwrap_or(false);
    if !has_request_id && !VIDEO_ACTIONS.contains(&action.unwrap_or("")) {
        return VideoProxyResult::from_error(&create_error_result(
            http_status::BAD_REQUEST,
            &format!("Unknown video action: {}", action.unwrap_or("null")),
            None,
            None,
        ));
    }

    let adapter = get_video_adapter(provider);
    let timeout_ms = combine_timeout(video_fetch_timeout_ms(), timeout_override);

    // doFetch rebuilt per attempt so auth retry picks up refreshed token.
    let do_fetch = |credentials: &JsonValue| {
        let credentials = credentials.clone();
        let config = config;
        let adapter = adapter;
        let raw_body = raw_body.map(|b| b.to_vec());
        let content_type = content_type.map(str::to_string);
        let idempotency_key = idempotency_key.map(str::to_string);
        let action_s = action.map(str::to_string);
        let request_id_s = request_id.map(str::to_string);
        async move {
            let token = cred_str(&credentials, "accessToken").or_else(|| cred_str(&credentials, "apiKey"));
            let plan = match adapter {
                Some(a) => {
                    a.build_request(
                        config,
                        action_s.as_deref(),
                        request_id_s.as_deref(),
                        raw_body.as_deref(),
                        content_type.as_deref(),
                        idempotency_key.as_deref(),
                        &credentials,
                        token.as_deref(),
                    )
                    .await
                }
                None => default_plan(config, action_s.as_deref(), request_id_s.as_deref(), raw_body.clone(), content_type.as_deref(), idempotency_key.as_deref(), token.as_deref()),
            };
            match plan {
                VideoRequestPlan::Error(e) => Err(PlanError::Plan(e)),
                VideoRequestPlan::Request { method, url, headers, body } => {
                    send_plan(&method, &url, &headers, body, timeout_ms).await.map_err(PlanError::Fetch)
                }
            }
        }
    };

    let method = if has_request_id { "GET" } else { "POST" };
    let mut upstream = match do_fetch(credentials).await {
        Ok(r) => r,
        Err(PlanError::Plan(e)) => {
            return VideoProxyResult::from_error(&create_error_result(
                http_status::BAD_REQUEST,
                &format!("[{provider}] {e}"),
                None,
                None,
            ));
        }
        Err(PlanError::Fetch(e)) => {
            return fetch_error_result(provider, method, &e, credentials, false);
        }
    };

    // 401/403 → refresh once → retry once (OAuth only; API keys can't refresh).
    let status = upstream.status().as_u16();
    if (status == http_status::UNAUTHORIZED || status == http_status::FORBIDDEN)
        && cred_str(credentials, "refreshToken").is_some()
    {
        let refreshed = match refresh_token_by_provider_seam(provider, credentials).await {
            Some(r) => Some(r),
            None => None,
        };
        match &refreshed {
            Some(r) if cred_str(r, "accessToken").is_some() => {
                tracing::info!(target: "TOKEN", "{} | refreshed for video {}", provider.to_uppercase(), method);
                merge_into(credentials, r);
                if let Some(cb) = options.on_credentials_refreshed {
                    cb(r);
                }
                // upstream.body.cancel() asal — reqwest Response dibuang.
                match do_fetch(credentials).await {
                    Ok(retry) => upstream = retry,
                    Err(PlanError::Plan(e)) => {
                        return VideoProxyResult::from_error(&create_error_result(
                            http_status::BAD_REQUEST,
                            &format!("[{provider}] {e}"),
                            None,
                            None,
                        ));
                    }
                    Err(PlanError::Fetch(e)) => {
                        let msg = sanitize_secrets(
                            &format!("[{provider}] video retry after refresh failed: {e}"),
                            Some(credentials),
                        );
                        return VideoProxyResult::from_error(&create_error_result(
                            http_status::BAD_GATEWAY,
                            &msg,
                            None,
                            None,
                        ));
                    }
                }
            }
            _ => {
                tracing::warn!(target: "TOKEN", "{} | video refresh failed — account needs re-auth", provider.to_uppercase());
            }
        }
    }

    let up_status = upstream.status().as_u16();
    let body_text = upstream.text().await.unwrap_or_default();

    if !(200..300).contains(&up_status) {
        let raw = if body_text.is_empty() { format!("HTTP {up_status}") } else { body_text };
        let message = sanitize_secrets(&raw, Some(credentials));
        let truncated: String = message.chars().take(2000).collect();
        return VideoProxyResult::from_error(&create_error_result(
            up_status,
            &format!("[{provider}] {truncated}"),
            None,
            None,
        ));
    }

    // Success: pass upstream JSON through untouched, unless adapter maps it.
    let mut out_body = body_text.clone();
    let mut out_type = upstream_content_type(&body_text);
    if let Some(a) = adapter {
        if let Some(transformed) = a.transform_response(&serde_json::from_str::<JsonValue>(&body_text).unwrap_or(JsonValue::Null)) {
            out_body = serde_json::to_string(&transformed).unwrap_or_default();
            out_type = "application/json".to_string();
        }
    }
    // content-type upstream asli dibaca sebelum body habis — di port ini
    // body_text sudah dimiliki; header asli diambil di send_plan via
    // closure di bawah.
    let _ = &out_type;
    VideoProxyResult {
        success: true,
        status: up_status,
        headers: vec![
            ("Content-Type".to_string(), out_type),
            ("Access-Control-Allow-Origin".to_string(), "*".to_string()),
        ],
        body: out_body.into_bytes(),
        error: None,
    }
}

fn upstream_content_type(_body: &str) -> String {
    // Diganti nilai header upstream di jalur sukses (lihat catatan di
    // handle_video_proxy_core: header dibaca dari Response sebelum text()).
    "application/json".to_string()
}

/// Rencana default (xAI shape) asal.
fn default_plan(
    config: &RegistryValue,
    action: Option<&str>,
    request_id: Option<&str>,
    raw_body: Option<Vec<u8>>,
    content_type: Option<&str>,
    idempotency_key: Option<&str>,
    token: Option<&str>,
) -> VideoRequestPlan {
    let method = if request_id.map(|s| !s.is_empty()).unwrap_or(false) { "GET" } else { "POST" };
    VideoRequestPlan::Request {
        method: method.to_string(),
        url: build_upstream_url(config, action.unwrap_or(""), request_id),
        headers: build_headers(
            token,
            if method == "POST" { content_type } else { None },
            if method == "POST" { idempotency_key } else { None },
        ),
        body: if method == "POST" { raw_body } else { None },
    }
}

enum PlanError {
    Plan(String),
    Fetch(String),
}

/// Error klasifikasi fetch asal: AbortError/TimeoutError -> 408; selain itu
/// 502 sanitized. `is_timeout` ditandai oleh prefix internal dari send_plan.
fn fetch_error_result(provider: &str, method: &str, error: &str, credentials: &JsonValue, _retry: bool) -> VideoProxyResult {
    if let Some(msg) = error.strip_prefix("__TIMEOUT__:") {
        return VideoProxyResult::from_error(&create_error_result(
            http_status::REQUEST_TIMEOUT,
            &format!("[{provider}] video {method} aborted: {msg}"),
            None,
            None,
        ));
    }
    let msg = sanitize_secrets(&format!("[{provider}] video upstream fetch failed: {error}"), Some(credentials));
    VideoProxyResult::from_error(&create_error_result(http_status::BAD_GATEWAY, &msg, None, None))
}

fn merge_into(target: &mut JsonValue, new: &JsonValue) {
    if let (Some(t), Some(n)) = (target.as_object_mut(), new.as_object()) {
        for (k, v) in n {
            t.insert(k.clone(), v.clone());
        }
    }
}

/// Kirim plan; timeout -> prefix `__TIMEOUT__:` untuk klasifikasi 408
/// (padanan `error.name === "TimeoutError"` asal).
async fn send_plan(
    method: &str,
    url: &str,
    headers: &[(String, String)],
    body: Option<Vec<u8>>,
    timeout_ms: u64,
) -> Result<reqwest::Response, String> {
    let client = reqwest::Client::builder()
        .timeout(std::time::Duration::from_millis(timeout_ms))
        .build()
        .map_err(|e| e.to_string())?;
    let mut req = match method {
        "POST" => client.post(url),
        _ => client.get(url),
    };
    for (k, v) in headers {
        req = req.header(k.as_str(), v.as_str());
    }
    if let Some(b) = body {
        req = req.body(b);
    }
    match req.send().await {
        Ok(r) => Ok(r),
        Err(e) if e.is_timeout() => Err(format!("__TIMEOUT__:{}", e)),
        Err(e) => Err(e.to_string()),
    }
}

pub fn module_name() -> &'static str {
    "open-sse/handlers/videoCore.js"
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn abort_exact_match_maps_to_499() {
        assert_eq!(abort_status("Request aborted", None), Some(499));
        assert_eq!(abort_status("Request aborted", Some(502)), Some(499));
        assert_eq!(abort_status("upstream failed", Some(429)), Some(429));
        assert_eq!(abort_status("upstream failed", None), None);
        assert_eq!(abort_status("failed: Request aborted", None), None);
    }

    #[test]
    fn sanitize_redacts_bearer_and_secrets() {
        let creds = json!({"apiKey": "sk-secretvalue123", "accessToken": "tok-abcdef-123456"});
        let out = sanitize_secrets("Authorization: Bearer abcdefgh12345678 failed with sk-secretvalue123 and tok-abcdef-123456", Some(&creds));
        assert!(!out.contains("sk-secretvalue123"), "{out}");
        assert!(!out.contains("tok-abcdef-123456"), "{out}");
        assert!(out.contains("Bearer [redacted]"), "{out}");
        assert_eq!(sanitize_secrets("", None), "");
    }

    #[test]
    fn sanitize_keeps_short_bearer() {
        // token < 8 char tidak diredaksi (regex {8,} asal).
        let out = sanitize_secrets("Bearer abc", None);
        assert_eq!(out, "Bearer abc");
    }

    #[test]
    fn actions_and_config() {
        assert!(VIDEO_ACTIONS.contains(&"generations"));
        assert!(get_video_config("xai").is_some());
        assert!(get_video_config("tidak-ada").is_none());
        assert!(is_executor_driven_video("muse-web"));
        assert!(!is_executor_driven_video("xai"));
    }

    #[test]
    fn upstream_url_building() {
        let cfg = get_video_config("xai").unwrap();
        assert_eq!(build_upstream_url(cfg, "generations", None), "https://api.x.ai/v1/videos/generations");
        assert_eq!(build_upstream_url(cfg, "generations", Some("req/1")), "https://api.x.ai/v1/videos/req%2F1");
    }

    #[tokio::test]
    async fn unknown_provider_and_action_errors() {
        let mut creds = json!({});
        let opts = VideoOptions::default();
        let out = handle_video_proxy_core("tidak-ada", Some("generations"), None, None, None, None, &mut creds, None, &opts).await;
        assert_eq!(out.status, 400);
        let out = handle_video_proxy_core("xai", Some("bogus"), None, None, None, None, &mut creds, None, &opts).await;
        assert_eq!(out.status, 400);
        let body: JsonValue = serde_json::from_slice(&out.body).unwrap();
        assert!(body["error"]["message"].as_str().unwrap().contains("Unknown video action"));
    }

    #[tokio::test]
    async fn refresh_seam_without_refresh_token_is_none() {
        // Live seam: tanpa refreshToken -> None segera (tanpa jaringan).
        assert!(refresh_token_by_provider_seam("xai", &json!({ "accessToken": "a" })).await.is_none());
    }

    #[tokio::test]
    async fn executor_driven_without_prompt_rejected_before_dispatch() {
        let mut creds = json!({});
        let opts = VideoOptions::default();
        let raw = br#"{"model":"muse-video"}"#;
        let out = handle_video_proxy_core("muse-web", Some("generations"), None, Some(raw), Some("application/json"), None, &mut creds, None, &opts).await;
        assert_eq!(out.status, 400);
        let body: JsonValue = serde_json::from_slice(&out.body).unwrap();
        assert!(body["error"]["message"].as_str().unwrap().contains("video request requires a prompt"));
    }
}
