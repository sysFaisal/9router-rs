//! Port dari 9router `src/app/api/v1/videos/[id]/route.js`
//! (`GET /v1/videos/{id}`, `OPTIONS`): `handleVideoGet(request, id)`.

use axum::{
    extract::{Path as AxumPath, Query, State},
    http::{HeaderMap, HeaderValue},
    response::{IntoResponse, Response},
};
use std::collections::HashMap;

fn cors_response() -> Response {
    let mut resp = Response::new(axum::body::Body::empty());
    resp.headers_mut().insert(
        "Access-Control-Allow-Origin",
        HeaderValue::from_static("*"),
    );
    resp.headers_mut().insert(
        "Access-Control-Allow-Methods",
        HeaderValue::from_static("GET, OPTIONS"),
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

/// `GET /v1/videos/{id}` — poll async video job status (xAI Grok Imagine).
pub async fn get(
    State(state): State<crate::AppState>,
    AxumPath(id): AxumPath<String>,
    headers: HeaderMap,
    Query(query): Query<HashMap<String, String>>,
) -> Response {
    crate::sse_handlers::video_generation::handle_video_get_with_db(&state.db, &headers, &id, &query)
        .await
        .into_response()
}
