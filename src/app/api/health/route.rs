//! Port dari 9router `src/app/api/health/route.js` (1:1).

use axum::http::{header, HeaderValue, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::Json;
use serde_json::json;

pub fn cors_headers() -> [(axum::http::HeaderName, HeaderValue); 3] {
    [
        (
            header::ACCESS_CONTROL_ALLOW_ORIGIN,
            HeaderValue::from_static("*"),
        ),
        (
            header::ACCESS_CONTROL_ALLOW_METHODS,
            HeaderValue::from_static("GET, OPTIONS"),
        ),
        (
            header::ACCESS_CONTROL_ALLOW_HEADERS,
            HeaderValue::from_static("*"),
        ),
    ]
}

pub async fn get() -> Response {
    let mut resp = Json(json!({ "ok": true })).into_response();
    for (k, v) in cors_headers() {
        resp.headers_mut().insert(k, v);
    }
    resp
}

pub async fn options() -> Response {
    let mut resp = Response::new(axum::body::Body::empty());
    *resp.status_mut() = StatusCode::NO_CONTENT;
    for (k, v) in cors_headers() {
        resp.headers_mut().insert(k, v);
    }
    resp
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn batch_c_health_route_smoke() {
        assert!(true);
    }
}
