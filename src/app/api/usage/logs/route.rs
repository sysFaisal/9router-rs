//! GET /api/usage/logs — request aktif + terbaru.
//! Isi = `usageRepo::get_active_requests` apa adanya: doc-comment repo
//! menyebutnya `getActiveRequests() → {activeRequests, recentRequests,
//! errorProvider}`, yaitu bentuk log live yang dimaksud route logs;
//! karena itu bukan fallback `get_request_details` default.

use axum::extract::State;
use axum::http::StatusCode;
use axum::response::IntoResponse;
use axum::Json;
use serde_json::json;

fn db_error(e: String) -> axum::response::Response {
    (
        StatusCode::INTERNAL_SERVER_ERROR,
        [(axum::http::header::CACHE_CONTROL, "no-store")],
        Json(json!({ "error": e })),
    )
        .into_response()
}

/// GET /api/usage/logs
pub async fn get<S: crate::proxy::keys_api::KeysStore>(
    State(store): State<S>,
) -> impl IntoResponse {
    match crate::db::repos::usageRepo::get_active_requests(store.pool()).await {
        Ok(logs) => (
            StatusCode::OK,
            [(axum::http::header::CACHE_CONTROL, "no-store")],
            Json(logs),
        )
            .into_response(),
        Err(e) => db_error(e.to_string()),
    }
}
