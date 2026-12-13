//! Handler Axum port dari 9router `src/app/api/auth/logout/route.js`.
//! POST /api/auth/logout — hapus cookie auth_token + oidc_*.

use axum::http::{HeaderMap, StatusCode};
use axum::response::IntoResponse;
use axum::Json;
use serde_json::json;

use crate::auth::dashboardSession;

/// POST /api/auth/logout
pub async fn post() -> impl IntoResponse {
    let mut headers = HeaderMap::new();
    headers.append(
        axum::http::header::SET_COOKIE,
        axum::http::HeaderValue::from_str(
            &dashboardSession::clear_auth_cookie_header_value(),
        )
        .unwrap(),
    );
    for name in [
        dashboardSession::AUTH_TOKEN_COOKIE,
        crate::auth::oidc::OIDC_COOKIE_STATE,
        crate::auth::oidc::OIDC_COOKIE_NONCE,
        crate::auth::oidc::OIDC_COOKIE_VERIFIER,
    ] {
        if name != dashboardSession::AUTH_TOKEN_COOKIE {
            let v = dashboardSession::clear_cookie_header_value(name);
            if let Ok(hv) = axum::http::HeaderValue::from_str(&v) {
                headers.append(axum::http::header::SET_COOKIE, hv);
            }
        }
    }
    (
        StatusCode::OK,
        headers,
        [(axum::http::header::CACHE_CONTROL, "no-store")],
        Json(json!({ "success": true })),
    )
}
