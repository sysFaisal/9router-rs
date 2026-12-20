//! Port dari 9router `src/app/api/usage/history/route.js`
//! (`GET /api/usage/history`).
//!
//! Asal memanggil `getUsageStats()` tanpa argumen → default `"all"`.

use axum::{
    extract::State,
    http::StatusCode,
    response::{IntoResponse, Response},
    Json,
};
use serde_json::json;

/// `GET /api/usage/history`
pub async fn get(State(state): State<crate::AppState>) -> Response {
    match crate::db::repos::usageRepo::get_usage_stats(&state.db, "all").await {
        Ok(stats) => Json(stats).into_response(),
        Err(e) => {
            tracing::error!("Error fetching usage stats: {e}");
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(json!({ "error": "Failed to fetch usage stats" })),
            )
                .into_response()
        }
    }
}
