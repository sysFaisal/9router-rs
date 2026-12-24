//! Port dari 9router `src/app/api/v1beta/models/[...path]/route.js`
//! (`POST /v1beta/models/{provider}/{model}:{generateContent|streamGenerateContent}`,
//! `POST /v1beta/models/{model}:...`, `OPTIONS`).
//!
//! ponytail: `initTranslators`/ensureInitialized asal = registry statis di
//! Rust. Jalur native TTS Gemini (forward langsung) memakai
//! `get_provider_credentials` + reqwest dengan timeout
//! `GEMINI_NATIVE_TTS_FETCH_TIMEOUT_MS`; mark/clear error memakai seam lokal
//! embeddings handler yang sudah ada. Jalur biasa mengonversi Gemini→internal
//! lalu memanggil `handle_chat_with_db_and_raw_headers`, persis asal.

use axum::{
    body::Bytes,
    extract::{Path as AxumPath, Query, State},
    http::{HeaderMap, HeaderValue, StatusCode},
    response::{IntoResponse, Response},
    Json,
};
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};
use std::time::Duration;

const GEMINI_NATIVE_BASE_URL: &str = "https://generativelanguage.googleapis.com/v1beta/models";
// Gemini model id charset (matches sanitizeGeminiFunctionName); blocks path traversal in upstream URL.
const GEMINI_NATIVE_MODEL_PATTERN_OK: fn(&str) -> bool = |m| {
    !m.is_empty()
        && m.chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '.' | ':' | '-'))
};
// GEMINI_NATIVE_TTS_FETCH_TIMEOUT_MS — runtimeConfig asal: env-or-45s
// (`env_ms`), dibaca sekali via OnceLock karena const tidak bisa memanggil fn.
fn gemini_native_tts_fetch_timeout_ms() -> u64 {
    static TIMEOUT_MS: std::sync::OnceLock<u64> = std::sync::OnceLock::new();
    *TIMEOUT_MS.get_or_init(|| {
        crate::open_sse_config_runtime_config::env_ms("GEMINI_NATIVE_TTS_FETCH_TIMEOUT_MS", 45_000)
    })
}

fn cors_opt() -> Response {
    let mut resp = Response::new(axum::body::Body::empty());
    resp.headers_mut()
        .insert("Access-Control-Allow-Origin", HeaderValue::from_static("*"));
    resp.headers_mut().insert(
        "Access-Control-Allow-Methods",
        HeaderValue::from_static("GET, POST, OPTIONS"),
    );
    resp.headers_mut().insert(
        "Access-Control-Allow-Headers",
        HeaderValue::from_static("*"),
    );
    resp
}

/// `OPTIONS()` — CORS preflight.
pub async fn options() -> Response {
    cors_opt()
}

fn extract_gemini_client_api_key(
    headers: &HeaderMap,
    query: &HashMap<String, String>,
) -> Option<String> {
    if let Some(auth) = headers.get("authorization").and_then(|v| v.to_str().ok()) {
        if let Some(k) = auth.strip_prefix("Bearer ") {
            return Some(k.to_string());
        }
    }
    if let Some(k) = headers.get("x-goog-api-key").and_then(|v| v.to_str().ok()) {
        return Some(k.to_string());
    }
    query.get("key").cloned()
}

fn normalize_gemini_native_model(model: &str) -> &str {
    model
        .strip_prefix("models/")
        .unwrap_or(model)
        .strip_prefix("gemini/")
        .unwrap_or(model)
        .strip_prefix("models/")
        .unwrap_or(model)
        .strip_prefix("gemini/")
        .unwrap_or(model)
}

fn get_gemini_tts_model_ids() -> HashSet<String> {
    let mut ids: HashSet<String> = HashSet::new();
    for provider in ["gemini", "gemini-tts-models"] {
        if let Some(def) = crate::registry::by_id(provider) {
            if let Some(list) = def.models() {
                for m in list {
                    let kind = m
                        .get("kind")
                        .or_else(|| m.get("type"))
                        .and_then(crate::registry::Value::as_str);
                    if provider == "gemini-tts-models" || kind == Some("tts") {
                        if let Some(id) = m.get("id").and_then(crate::registry::Value::as_str) {
                            ids.insert(id.to_string());
                        }
                    }
                }
            }
        }
    }
    ids
}

fn has_audio_response_modality(body: &Value) -> bool {
    body.get("generationConfig")
        .and_then(|g| g.get("responseModalities"))
        .and_then(Value::as_array)
        .is_some_and(|arr| {
            arr.iter()
                .any(|m| m.as_str().is_some_and(|s| s.eq_ignore_ascii_case("AUDIO")))
        })
}

fn is_gemini_native_tts_request(model: &str, body: &Value) -> bool {
    if model.contains('/') && !model.starts_with("gemini/") && !model.starts_with("models/") {
        return false;
    }
    let model_id = normalize_gemini_native_model(model);
    has_audio_response_modality(body) || get_gemini_tts_model_ids().contains(model_id)
}

fn build_gemini_native_url(query: &HashMap<String, String>, model: &str, action: &str) -> String {
    let mut url = format!(
        "{GEMINI_NATIVE_BASE_URL}/{}{action}",
        normalize_gemini_native_model(model)
    );
    let mut first = true;
    for (k, v) in query {
        if k == "key" {
            continue;
        }
        url.push(if first { '?' } else { '&' });
        first = false;
        url.push_str(&format!("{}={}", k, v));
    }
    url
}

fn cors_headers_from(headers: &HeaderMap) -> HeaderMap {
    let mut out = headers.clone();
    out.remove("content-encoding");
    out.remove("content-length");
    out.remove("transfer-encoding");
    out.insert("access-control-allow-origin", HeaderValue::from_static("*"));
    out
}

fn get_safe_gemini_connection_label(credentials: &Value) -> String {
    let connection_id = credentials
        .get("connectionId")
        .and_then(Value::as_str)
        .unwrap_or("unknown");
    let short_id: String = connection_id.chars().take(8).collect();
    let connection_name = credentials
        .get("connectionName")
        .and_then(Value::as_str)
        .unwrap_or("");
    if connection_name.is_empty() || connection_name.contains('@') {
        short_id
    } else {
        format!("{connection_name}:{short_id}")
    }
}

async fn validate_gemini_native_client_key(
    db: &crate::db::driver::DbPool,
    headers: &HeaderMap,
    query: &HashMap<String, String>,
) -> Option<Response> {
    let settings = crate::db::repos::settingsRepo::get_settings(db)
        .await
        .ok()?;
    if settings.get("requireApiKey").and_then(Value::as_bool) != Some(true) {
        return None;
    }
    let Some(api_key) = extract_gemini_client_api_key(headers, query) else {
        return Some(
            (
                StatusCode::UNAUTHORIZED,
                Json(json!({ "error": { "message": "Missing API key" } })),
            )
                .into_response(),
        );
    };
    match crate::sse_services::auth::is_valid_api_key(db, &api_key).await {
        Ok(true) => None,
        _ => Some(
            (
                StatusCode::UNAUTHORIZED,
                Json(json!({ "error": { "message": "Invalid API key" } })),
            )
                .into_response(),
        ),
    }
}

fn build_gemini_native_auth_headers(credentials: &Value) -> Option<Vec<(String, String)>> {
    if let Some(k) = credentials
        .get("apiKey")
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
    {
        return Some(vec![("x-goog-api-key".into(), k.to_string())]);
    }
    if let Some(t) = credentials
        .get("accessToken")
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
    {
        return Some(vec![("authorization".into(), format!("Bearer {t}"))]);
    }
    None
}

/// Jalur native TTS Gemini: forward langsung dengan fallback antar-kredensial.
async fn forward_gemini_native_request(
    db: &crate::db::driver::DbPool,
    headers: &HeaderMap,
    query: &HashMap<String, String>,
    body: &Value,
    model: &str,
    action: &str,
) -> Response {
    if let Some(resp) = validate_gemini_native_client_key(db, headers, query).await {
        return resp;
    }
    let model_id = normalize_gemini_native_model(model).to_string();
    if !GEMINI_NATIVE_MODEL_PATTERN_OK(&model_id) {
        return (
            StatusCode::BAD_REQUEST,
            Json(json!({ "error": { "message": "Invalid model" } })),
        )
            .into_response();
    }

    // Per-key access control: path ini memanggil Gemini langsung di luar
    // handleChat, jadi restricted keys dicek di sini sebelum lookup kredensial.
    let mut key_ctx = crate::sse_services::key_access::get_key_access_context(
        db,
        headers,
        query.get("key").map(|s| s.as_str()),
    )
    .await
    .ok()
    .flatten();
    match crate::sse_services::key_access::enforce_key_access_resolved(
        db,
        key_ctx.as_mut(),
        model,
        Some("gemini"),
        Some(&model_id),
    )
    .await
    {
        Ok(Some(denied)) => {
            let mut resp = (
                StatusCode::from_u16(denied.status).unwrap_or(StatusCode::FORBIDDEN),
                denied.body.to_string(),
            )
                .into_response();
            for (k, v) in &denied.headers {
                if let (Ok(n), Ok(vv)) = (
                    axum::http::HeaderName::from_bytes(k.as_bytes()),
                    HeaderValue::from_str(v),
                ) {
                    resp.headers_mut().insert(n, vv);
                }
            }
            return resp;
        }
        _ => {}
    }

    let mut exclude: Vec<String> = Vec::new();
    let body_text = body.to_string();
    let mut last_error: Option<String> = None;
    let mut last_status: Option<u16> = None;

    loop {
        let credentials = match crate::sse_services::auth::get_provider_credentials(
            db,
            "gemini",
            &exclude,
            Some(&model_id),
            None,
        )
        .await
        {
            Ok(Some(c)) => c,
            _ => Value::Null,
        };

        if credentials.is_null()
            || credentials.get("allRateLimited").and_then(Value::as_bool) == Some(true)
        {
            let status = last_status
                .or_else(|| {
                    credentials
                        .get("lastErrorCode")
                        .and_then(Value::as_u64)
                        .map(|n| n as u16)
                })
                .unwrap_or(503);
            let message = last_error
                .clone()
                .or_else(|| {
                    credentials
                        .get("lastError")
                        .and_then(Value::as_str)
                        .map(str::to_string)
                })
                .unwrap_or_else(|| "No active credentials for provider: gemini".to_string());
            return (
                StatusCode::from_u16(status).unwrap_or(StatusCode::SERVICE_UNAVAILABLE),
                Json(json!({ "error": { "message": message } })),
            )
                .into_response();
        }

        let Some(auth_headers) = build_gemini_native_auth_headers(&credentials) else {
            return (
                StatusCode::NOT_FOUND,
                Json(json!({ "error": { "message": "No Gemini API key configured" } })),
            )
                .into_response();
        };

        let safe_connection = get_safe_gemini_connection_label(&credentials);
        let started = std::time::Instant::now();
        let upstream_url = build_gemini_native_url(query, &model_id, action);
        let connection_id = credentials
            .get("connectionId")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();

        let mut req = crate::open_sse_executors::base::shared_http_client()
            .post(&upstream_url)
            .header(
            "content-type",
            headers
                .get("content-type")
                .and_then(|v| v.to_str().ok())
                .unwrap_or("application/json"),
        );
        for (k, v) in &auth_headers {
            req = req.header(k.as_str(), v.as_str());
        }

        let fetch_result = req
            .timeout(Duration::from_millis(gemini_native_tts_fetch_timeout_ms()))
            .body(body_text.clone())
            .send()
            .await;

        match fetch_result {
            Ok(resp) => {
                let status = resp.status();
                let mut resp_headers = resp.headers().clone();
                resp_headers.remove("content-encoding");
                resp_headers.remove("content-length");
                resp_headers.remove("transfer-encoding");
                if status.is_success() {
                    crate::sse_handlers::embeddings::clear_account_error(
                        db,
                        &connection_id,
                        &credentials,
                        Some(&model_id),
                    )
                    .await;
                    let bytes = resp.bytes().await.unwrap_or_default();
                    let mut out = Response::new(axum::body::Body::from(bytes));
                    *out.status_mut() = status;
                    out.headers_mut().extend(cors_headers_from(&resp_headers));
                    out.headers_mut()
                        .insert("access-control-allow-origin", HeaderValue::from_static("*"));
                    return out;
                }
                let error_text = resp.text().await.unwrap_or_default();
                let should_fallback = crate::sse_handlers::embeddings::mark_account_unavailable(
                    db,
                    &connection_id,
                    status.as_u16(),
                    &error_text,
                    Some("gemini"),
                    Some(&model_id),
                    None,
                )
                .await;
                if should_fallback {
                    exclude.push(connection_id.clone());
                    last_error = Some(error_text);
                    last_status = Some(status.as_u16());
                    continue;
                }
                let mut out = Response::new(axum::body::Body::from(error_text));
                *out.status_mut() = status;
                out.headers_mut().extend(cors_headers_from(&resp_headers));
                out.headers_mut()
                    .insert("access-control-allow-origin", HeaderValue::from_static("*"));
                return out;
            }
            Err(e) => {
                let timed_out = e.is_timeout();
                let _ = started;
                let _ = safe_connection;
                let status: u16 = if timed_out { 504 } else { 502 };
                let error_text = format!(
                    "{} ({})",
                    e,
                    if timed_out {
                        "HeadersTimeoutError"
                    } else {
                        "UNKNOWN"
                    }
                );
                let should_fallback = crate::sse_handlers::embeddings::mark_account_unavailable(
                    db,
                    &connection_id,
                    status,
                    &error_text,
                    Some("gemini"),
                    Some(&model_id),
                    None,
                )
                .await;
                if should_fallback {
                    exclude.push(connection_id.clone());
                    last_error = Some(error_text);
                    last_status = Some(status);
                    continue;
                }
                return (
                    StatusCode::from_u16(status).unwrap_or(StatusCode::BAD_GATEWAY),
                    Json(json!({ "error": { "message": error_text } })),
                )
                    .into_response();
            }
        }
    }
}

/// `convertGeminiToInternal(body, model, stream)` asal.
fn convert_gemini_to_internal(gemini_body: &Value, model: &str, stream: bool) -> Value {
    let mut messages: Vec<Value> = Vec::new();
    if let Some(sys) = gemini_body.get("systemInstruction") {
        let text = sys
            .get("parts")
            .and_then(Value::as_array)
            .map(|arr| {
                arr.iter()
                    .filter_map(|p| p.get("text").and_then(Value::as_str))
                    .collect::<Vec<_>>()
                    .join("\n")
            })
            .unwrap_or_default();
        if !text.is_empty() {
            messages.push(json!({ "role": "system", "content": text }));
        }
    }
    if let Some(contents) = gemini_body.get("contents").and_then(Value::as_array) {
        for content in contents {
            let role = if content.get("role").and_then(Value::as_str) == Some("model") {
                "assistant"
            } else {
                "user"
            };
            let text = content
                .get("parts")
                .and_then(Value::as_array)
                .map(|arr| {
                    arr.iter()
                        .filter_map(|p| p.get("text").and_then(Value::as_str))
                        .collect::<Vec<_>>()
                        .join("\n")
                })
                .unwrap_or_default();
            messages.push(json!({ "role": role, "content": text }));
        }
    }
    let gen = gemini_body.get("generationConfig");
    json!({
        "model": model,
        "messages": messages,
        "stream": stream,
        "max_tokens": gen.and_then(|g| g.get("maxOutputTokens")).cloned().unwrap_or(Value::Null),
        "temperature": gen.and_then(|g| g.get("temperature")).cloned().unwrap_or(Value::Null),
        "top_p": gen.and_then(|g| g.get("topP")).cloned().unwrap_or(Value::Null),
    })
}

const FINISH_REASON_MAP: &[(&str, &str)] = &[
    ("stop", "STOP"),
    ("length", "MAX_TOKENS"),
    ("tool_calls", "STOP"),
    ("content_filter", "SAFETY"),
];

fn gemini_finish_reason(openai: Option<&str>) -> &'static str {
    match openai {
        Some(k) => FINISH_REASON_MAP
            .iter()
            .find(|(a, _)| *a == k)
            .map(|(_, v)| *v)
            .unwrap_or("STOP"),
        None => "STOP",
    }
}

fn usage_metadata(usage: &Value) -> Value {
    let mut meta = json!({
        "promptTokenCount": usage.get("prompt_tokens").and_then(Value::as_u64).unwrap_or(0),
        "candidatesTokenCount": usage.get("completion_tokens").and_then(Value::as_u64).unwrap_or(0),
        "totalTokenCount": usage.get("total_tokens").and_then(Value::as_u64).unwrap_or(0),
    });
    if let Some(rt) = usage
        .get("completion_tokens_details")
        .and_then(|d| d.get("reasoning_tokens"))
        .cloned()
        .filter(|v| !v.is_null())
    {
        if let Some(obj) = meta.as_object_mut() {
            obj.insert("thoughtsTokenCount".into(), rt);
        }
    }
    meta
}

/// `transformOpenAISSEToGeminiSSE` asal: stateful per-line seperti decoder JS.
fn transform_openai_sse_to_gemini_sse(body: &[u8], model: &str) -> Vec<u8> {
    let text = String::from_utf8_lossy(body);
    let mut out: Vec<u8> = Vec::new();
    for line in text.split('\n') {
        let Some(data) = line.strip_prefix("data:") else {
            continue;
        };
        let data = data.trim();
        if data.is_empty() || data == "[DONE]" {
            continue;
        }
        let Ok(parsed) = serde_json::from_str::<Value>(data) else {
            continue;
        };
        let Some(choice) = parsed
            .get("choices")
            .and_then(Value::as_array)
            .and_then(|a| a.first())
        else {
            continue;
        };
        let delta = choice.get("delta").cloned().unwrap_or(Value::Null);
        let mut parts: Vec<Value> = Vec::new();
        if let Some(rc) = delta
            .get("reasoning_content")
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
        {
            parts.push(json!({ "text": rc, "thought": true }));
        }
        if let Some(c) = delta
            .get("content")
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
        {
            parts.push(json!({ "text": c }));
        }
        let finish_reason = choice.get("finish_reason").and_then(Value::as_str);
        if parts.is_empty() && finish_reason.is_none() {
            continue;
        }
        let mut candidate = json!({
            "content": {
                "role": "model",
                "parts": if parts.is_empty() { vec![json!({ "text": "" })] } else { parts },
            },
            "index": 0,
        });
        if let Some(fr) = finish_reason {
            candidate
                .as_object_mut()
                .unwrap()
                .insert("finishReason".into(), json!(gemini_finish_reason(Some(fr))));
        }
        let mut chunk = json!({ "candidates": [candidate] });
        if finish_reason.is_some() {
            if let Some(usage) = parsed.get("usage") {
                chunk
                    .as_object_mut()
                    .unwrap()
                    .insert("usageMetadata".into(), usage_metadata(usage));
                chunk.as_object_mut().unwrap().insert(
                    "modelVersion".into(),
                    json!(parsed.get("model").and_then(Value::as_str).unwrap_or(model)),
                );
            }
        }
        out.extend_from_slice(format!("data: {}\r\n\r\n", chunk).as_bytes());
    }
    out
}

/// `convertOpenAIResponseToGemini(response, model)` asal (body sudah dibaca).
fn convert_openai_response_to_gemini(status: StatusCode, body: &Value, model: &str) -> Response {
    if body.get("candidates").is_some() {
        let mut resp = Json(body.clone()).into_response();
        resp.headers_mut()
            .insert("access-control-allow-origin", HeaderValue::from_static("*"));
        return resp;
    }
    if body.get("error").is_some() {
        let mut resp = (status, Json(body.clone())).into_response();
        resp.headers_mut()
            .insert("access-control-allow-origin", HeaderValue::from_static("*"));
        return resp;
    }
    let Some(choice) = body
        .get("choices")
        .and_then(Value::as_array)
        .and_then(|a| a.first())
        .cloned()
    else {
        let mut resp = Json(body.clone()).into_response();
        resp.headers_mut()
            .insert("access-control-allow-origin", HeaderValue::from_static("*"));
        return resp;
    };
    let message = choice.get("message").cloned().unwrap_or(Value::Null);
    let mut parts: Vec<Value> = Vec::new();
    if let Some(rc) = message
        .get("reasoning_content")
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
    {
        parts.push(json!({ "text": rc, "thought": true }));
    }
    parts.push(json!({ "text": message.get("content").and_then(Value::as_str).unwrap_or("") }));
    let mut gemini = json!({
        "candidates": [{
            "content": { "role": "model", "parts": parts },
            "finishReason": gemini_finish_reason(choice.get("finish_reason").and_then(Value::as_str)),
            "index": 0,
        }],
        "modelVersion": body.get("model").and_then(Value::as_str).unwrap_or(model),
    });
    if let Some(usage) = body.get("usage") {
        gemini
            .as_object_mut()
            .unwrap()
            .insert("usageMetadata".into(), usage_metadata(usage));
    }
    let mut resp = Json(gemini).into_response();
    resp.headers_mut()
        .insert("access-control-allow-origin", HeaderValue::from_static("*"));
    resp
}

/// `POST /v1beta/models/{...path}` dengan catch-all path (router Axum
/// mendaftarkan `params` sebagai beberapa segmen; model:action di segmen terakhir).
pub async fn post(
    State(state): State<crate::AppState>,
    headers: HeaderMap,
    AxumPath(path): AxumPath<Vec<String>>,
    Query(query): Query<HashMap<String, String>>,
    body: Bytes,
) -> Response {
    let (model, action) = if path.len() >= 2 {
        let provider = &path[0];
        let model_action = &path[1];
        let action = if model_action.contains(":streamGenerateContent") {
            ":streamGenerateContent"
        } else {
            ":generateContent"
        };
        let name = model_action
            .replace(":streamGenerateContent", "")
            .replace(":generateContent", "");
        (format!("{provider}/{name}"), action)
    } else if let Some(first) = path.first() {
        let action = if first.contains(":streamGenerateContent") {
            ":streamGenerateContent"
        } else {
            ":generateContent"
        };
        (
            first
                .replace(":streamGenerateContent", "")
                .replace(":generateContent", ""),
            action,
        )
    } else {
        (String::new(), ":generateContent")
    };

    let parsed_body: Value = match serde_json::from_slice(&body) {
        Ok(v) => v,
        Err(e) => {
            return (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(json!({ "error": { "message": e.to_string(), "code": 500 } })),
            )
                .into_response()
        }
    };

    if is_gemini_native_tts_request(&model, &parsed_body) {
        return forward_gemini_native_request(
            &state.db,
            &headers,
            &query,
            &parsed_body,
            &model,
            action,
        )
        .await;
    }

    let stream = action == ":streamGenerateContent";
    let converted = convert_gemini_to_internal(&parsed_body, &model, stream);
    let converted_bytes = serde_json::to_vec(&converted).unwrap_or_default();

    let mut raw_map = serde_json::Map::new();
    for (name, value) in headers.iter() {
        if let Ok(v) = value.to_str() {
            raw_map.insert(name.as_str().to_string(), Value::String(v.to_string()));
        }
    }

    let upstream = crate::sse_handlers::chat::handle_chat_with_db_and_raw_headers(
        &state.db,
        &headers,
        &converted_bytes,
        "/v1beta/models/:generateContent",
        Some(Value::Object(raw_map)),
    )
    .await;

    let status = upstream.status();
    let upstream_body = match axum::body::to_bytes(
        upstream.into_body(),
        crate::open_sse_config_runtime_config::MAX_BUFFER_BODY_BYTES,
    )
    .await
    {
        Ok(b) => b,
        Err(e) => {
            tracing::error!("[v1beta] upstream response body unreadable or over limit: {e}");
            return (
                StatusCode::BAD_GATEWAY,
                Json(json!({ "error": { "message": format!("Upstream response unreadable: {e}"), "code": 502 } })),
            )
                .into_response();
        }
    };

    if stream {
        if !status.is_success() && upstream_body.is_empty() {
            return (status, upstream_body).into_response();
        }
        let transformed = transform_openai_sse_to_gemini_sse(&upstream_body, &model);
        let mut resp = Response::new(axum::body::Body::from(transformed));
        *resp.status_mut() = StatusCode::OK;
        resp.headers_mut().insert(
            "content-type",
            HeaderValue::from_static("text/event-stream"),
        );
        resp.headers_mut()
            .insert("cache-control", HeaderValue::from_static("no-cache"));
        resp.headers_mut()
            .insert("access-control-allow-origin", HeaderValue::from_static("*"));
        resp
    } else {
        if !status.is_success() {
            let mut resp = Response::new(axum::body::Body::from(upstream_body));
            *resp.status_mut() = status;
            return resp;
        }
        let parsed: Value = match serde_json::from_slice(&upstream_body) {
            Ok(v) => v,
            Err(_) => {
                let mut resp = Response::new(axum::body::Body::from(upstream_body));
                *resp.status_mut() = status;
                return resp;
            }
        };
        convert_openai_response_to_gemini(status, &parsed, &model)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn convert_gemini_to_internal_maps_system_and_contents() {
        let body = json!({
            "systemInstruction": {"parts": [{"text": "be nice"}]},
            "contents": [{"role": "model", "parts": [{"text": "hi"}]}, {"parts": [{"text": "yo"}]}],
            "generationConfig": {"maxOutputTokens": 10, "temperature": 0.5, "topP": 0.9}
        });
        let out = convert_gemini_to_internal(&body, "gemini/x", false);
        assert_eq!(out["messages"][0]["role"], "system");
        assert_eq!(out["messages"][1]["role"], "assistant");
        assert_eq!(out["messages"][2]["role"], "user");
        assert_eq!(out["max_tokens"], 10);
    }

    #[test]
    fn transform_sse_drops_done_and_maps_finish() {
        let input = b"data: {\"choices\":[{\"delta\":{\"content\":\"Hi\"},\"finish_reason\":null}]}\n\ndata: {\"choices\":[{\"delta\":{},\"finish_reason\":\"stop\"}],\"usage\":{\"prompt_tokens\":3,\"completion_tokens\":2,\"total_tokens\":5}}\n\ndata: [DONE]\n\n";
        let out = transform_openai_sse_to_gemini_sse(input, "m");
        let s = String::from_utf8_lossy(&out);
        assert!(s.contains("\"Hi\""));
        assert!(s.contains("\"finishReason\":\"STOP\""));
        assert!(s.contains("\"totalTokenCount\":5"));
        assert!(!s.contains("[DONE]"));
    }

    #[test]
    fn native_model_pattern_blocks_traversal() {
        assert!(GEMINI_NATIVE_MODEL_PATTERN_OK("gemini-2.5-flash-tts"));
        assert!(!GEMINI_NATIVE_MODEL_PATTERN_OK("../etc/passwd"));
        assert!(!GEMINI_NATIVE_MODEL_PATTERN_OK(""));
    }
}
