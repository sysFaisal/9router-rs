//! Port dari 9router `src/app/api/v1/responses/route.js`
//! (`POST /v1/responses`, `OPTIONS`).
//!
//! ponytail: `ensureInitialized/initTranslators` asal = side-import registry
//! translator; di Rust registry statis, tidak ada init runtime. Handler
//! mendelegasikan ke `sse_handlers::chat::handle_chat_with_db_and_raw_headers`
//! dengan endpoint `/v1/responses` — jalur yang sama dengan proxy.rs live
//! (koordinator wiring ulang bila perlu; file ini TIDAK mengubah proxy).

use axum::{
    body::Bytes,
    extract::State,
    http::{HeaderMap, HeaderValue},
    response::{IntoResponse, Response},
};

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

fn cors_response() -> Response {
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
    cors_response()
}

/// `POST /v1/responses` — OpenAI Responses API (handleChat).
pub async fn post(
    State(state): State<crate::AppState>,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    crate::sse_handlers::chat::handle_chat_with_db_and_raw_headers(
        &state.db,
        &headers,
        &body,
        "/v1/responses",
        Some(raw_headers_value(&headers)),
    )
    .await
    .into_response()
}
