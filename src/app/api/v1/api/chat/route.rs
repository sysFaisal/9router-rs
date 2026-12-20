//! Port dari 9router `src/app/api/v1/api/chat/route.js`
//! (`POST /v1/api/chat`, `OPTIONS`): handleChat lalu `transformToOllama` GGUF/NDJSON.
//!
//! ponytail: `ensureInitialized/initTranslators` asal = registry statis di
//! Rust. `transformToOllama(response, model)` memakai processor stateful
//! `crate::open_sse_utils_ollama_transform::OllamaTransform` (push/flush);
//! body upstream dibaca penuh lalu di-transform (bukan streaming per-chunk
//! seperti JS TransformStream) — hasil akhir identik untuk body JSON/SSE.

use axum::{
    body::Bytes,
    extract::State,
    http::{HeaderMap, HeaderValue},
    response::{IntoResponse, Response},
};
use futures_util::StreamExt;

fn cors_headers() -> HeaderMap {
    let mut h = HeaderMap::new();
    h.insert("Access-Control-Allow-Origin", HeaderValue::from_static("*"));
    h.insert(
        "Access-Control-Allow-Methods",
        HeaderValue::from_static("GET, POST, OPTIONS"),
    );
    h.insert(
        "Access-Control-Allow-Headers",
        HeaderValue::from_static("*"),
    );
    h
}

fn raw_headers_value(headers: &HeaderMap) -> serde_json::Value {
    let mut map = serde_json::Map::new();
    for (name, value) in headers.iter() {
        if let Ok(v) = value.to_str() {
            map.insert(
                name.as_str().to_string(),
                serde_json::Value::String(v.to_string()),
            );
        }
    }
    serde_json::Value::Object(map)
}

/// `OPTIONS()` — CORS preflight.
pub async fn options() -> Response {
    let mut resp = Response::new(axum::body::Body::empty());
    *resp.headers_mut() = cors_headers();
    resp
}

/// `POST /v1/api/chat` — Ollama-compatible chat (model default `llama3.2`).
pub async fn post(
    State(state): State<crate::AppState>,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    let mut model_name = "llama3.2".to_string();
    if let Ok(parsed) = serde_json::from_slice::<serde_json::Value>(&body) {
        if let Some(m) = parsed.get("model").and_then(|v| v.as_str()) {
            if !m.is_empty() {
                model_name = m.to_string();
            }
        }
    }

    let upstream = crate::sse_handlers::chat::handle_chat_with_db_and_raw_headers(
        &state.db,
        &headers,
        &body,
        "/v1/api/chat",
        Some(raw_headers_value(&headers)),
    )
    .await;

    let status = upstream.status();
    let mut resp_headers = upstream.headers().clone();
    resp_headers.remove("content-length");

    let mut stream = upstream.into_body().into_data_stream();
    let mut transform = crate::open_sse_utils_ollama_transform::OllamaTransform::new(&model_name);
    let mut out: Vec<u8> = Vec::new();
    while let Some(chunk) = stream.next().await {
        match chunk {
            Ok(bytes) => out.extend_from_slice(&transform.push(&bytes)),
            Err(_) => break,
        }
    }
    out.extend_from_slice(&transform.flush());

    let mut resp = (status, out).into_response();
    resp.headers_mut().extend(resp_headers);
    resp.headers_mut()
        .insert("Access-Control-Allow-Origin", HeaderValue::from_static("*"));
    resp
}
