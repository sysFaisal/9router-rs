//! Port dari 9router `src/app/api/v1/audio/transcriptions/route.js`
//! (`POST /v1/audio/transcriptions`, `OPTIONS`): delegasi ke `handleStt`.
//! ponytail: `maxDuration = 300` asal (Next route segment config) tidak ada
//! padanan di Axum — timeout handler server mengaturnya.

use axum::{
    body::Bytes,
    extract::State,
    http::{HeaderMap, HeaderValue},
    response::{IntoResponse, Response},
};
use std::sync::{atomic::AtomicBool, Arc};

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

/// `POST /v1/audio/transcriptions` — OpenAI Whisper compatible STT.
pub async fn post(
    State(state): State<crate::AppState>,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    crate::sse_handlers::stt::handle_stt_with_db(
        &state.db,
        &headers,
        &body,
        Arc::new(AtomicBool::new(false)),
    )
    .await
    .into_response()
}
