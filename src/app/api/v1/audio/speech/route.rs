//! Port dari 9router `src/app/api/v1/audio/speech/route.js`
//! (`POST /v1/audio/speech`, `OPTIONS`): delegasi ke `handleTts`.

use axum::{
    body::Bytes,
    extract::{Query, State},
    http::{HeaderMap, HeaderValue},
    response::{IntoResponse, Response},
};
use std::collections::HashMap;

fn cors_response() -> Response {
    let mut resp = Response::new(axum::body::Body::empty());
    resp.headers_mut()
        .insert("Access-Control-Allow-Origin", HeaderValue::from_static("*"));
    resp.headers_mut().insert(
        "Access-Control-Allow-Methods",
        HeaderValue::from_static("POST, OPTIONS"),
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

/// `POST /v1/audio/speech` — OpenAI-compatible TTS endpoint.
pub async fn post(
    State(state): State<crate::AppState>,
    headers: HeaderMap,
    Query(query): Query<HashMap<String, String>>,
    body: Bytes,
) -> Response {
    crate::sse_handlers::tts::handle_tts_with_db(
        &state.db,
        &headers,
        &body,
        "/v1/audio/speech",
        &query,
    )
    .await
    .into_response()
}
