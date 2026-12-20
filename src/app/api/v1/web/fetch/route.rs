//! Port dari 9router `src/app/api/v1/web/fetch/route.js`
//! (`POST /v1/web/fetch`, `OPTIONS`): delegasi ke `handleFetch`.

use axum::{
    body::Bytes,
    extract::State,
    http::{HeaderMap, HeaderValue},
    response::{IntoResponse, Response},
};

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

/// `POST /v1/web/fetch` — web URL fetch/extract endpoint.
pub async fn post(
    State(state): State<crate::AppState>,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    crate::sse_handlers::fetch::handle_fetch_with_db(&state.db, &headers, &body, "/v1/web/fetch")
        .await
        .into_response()
}
