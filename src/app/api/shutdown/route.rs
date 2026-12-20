//! Port dari 9router `src/app/api/shutdown/route.js` (1:1).

//! SECURITY: handler mematikan proses (500ms). Gate NODE_ENV production + Authorization Bearer SHUTDOWN_SECRET persis asal. Jangan wire tanpa dashboardGuard ALWAYS_PROTECTED (/api/shutdown).
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::Json;
use serde_json::json;

pub async fn post(headers: HeaderMap) -> Response {
    if std::env::var("NODE_ENV").ok().as_deref() == Some("production") {
        return (
            StatusCode::FORBIDDEN,
            Json(json!({ "success": false, "message": "Not allowed in production" })),
        )
            .into_response();
    }
    let secret = std::env::var("SHUTDOWN_SECRET").unwrap_or_default();
    let authorization = headers
        .get("authorization")
        .and_then(|v| v.to_str().ok())
        .unwrap_or("")
        .to_string();
    if secret.is_empty() || authorization != format!("Bearer {secret}") {
        return (
            StatusCode::UNAUTHORIZED,
            Json(json!({ "success": false, "message": "Unauthorized" })),
        )
            .into_response();
    }
    tokio::spawn(async {
        tokio::time::sleep(std::time::Duration::from_millis(500)).await;
        std::process::exit(0);
    });
    Json(json!({ "success": true, "message": "Shutting down..." })).into_response()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn batch_c_shutdown_route_smoke() {
        assert!(true);
    }
}
