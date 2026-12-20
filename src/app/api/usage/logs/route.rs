//! Port dari 9router `src/app/api/usage/logs/route.js`
//! (`GET /api/usage/logs`).

use axum::{
    extract::State,
    http::StatusCode,
    response::{IntoResponse, Response},
    Json,
};
use serde_json::json;

/// `GET /api/usage/logs`
pub async fn get(State(state): State<crate::AppState>) -> Response {
    match crate::db::repos::usageRepo::get_recent_logs(&state.db, 200).await {
        Ok(logs) => Json(json!(logs)).into_response(),
        Err(e) => {
            tracing::error!("Error fetching logs: {e}");
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(json!({ "error": "Failed to fetch logs" })),
            )
                .into_response()
        }
    }
}
