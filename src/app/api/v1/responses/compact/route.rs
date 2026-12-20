//! Port dari 9router `src/app/api/v1/responses/compact/route.js`
//! (`POST /v1/responses/compact`, `OPTIONS`).
//!
//! ponytail: `ensureInitialized/initTranslators` asal = registry statis di
//! Rust (tidak ada init runtime). Perilaku `_compact=true` dan endpoint
//! diteruskan ke handleChat apa adanya — chat handler yang menafsirkan
//! marker compact (`body._compact`), sama seperti proxy live.

use axum::{
    body::Bytes,
    extract::State,
    http::{HeaderMap, HeaderValue, StatusCode},
    response::{IntoResponse, Response},
    Json,
};
use serde_json::{json, Value};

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

/// `POST /v1/responses/compact` — set `body._compact = true`, lalu handleChat.
pub async fn post(
    State(state): State<crate::AppState>,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    let mut parsed: Value = match serde_json::from_slice(&body) {
        Ok(v) => v,
        Err(_) => {
            return (
                StatusCode::BAD_REQUEST,
                Json(json!({ "error": "Invalid JSON body" })),
            )
                .into_response()
        }
    };
    if let Some(obj) = parsed.as_object_mut() {
        obj.insert("_compact".to_string(), Value::Bool(true));
    }
    let rebuilt = serde_json::to_vec(&parsed).unwrap_or_default();
    crate::sse_handlers::chat::handle_chat_with_db_and_raw_headers(
        &state.db,
        &headers,
        &rebuilt,
        "/v1/responses/compact",
        Some(raw_headers_value(&headers)),
    )
    .await
    .into_response()
}
