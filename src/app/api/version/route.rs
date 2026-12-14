//! GET /api/version — versi statis dari env! (tanpa baca file).

use axum::response::IntoResponse;
use axum::Json;
use serde_json::json;

/// GET /api/version
pub async fn get() -> impl IntoResponse {
    Json(json!({
        "version": env!("CARGO_PKG_VERSION"),
        "name": env!("CARGO_PKG_NAME"),
    }))
}
