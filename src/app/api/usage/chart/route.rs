//! Port dari 9router `src/app/api/usage/chart/route.js`
//! (`GET /api/usage/chart?period`).

use axum::{
    extract::{Query, State},
    http::StatusCode,
    response::{IntoResponse, Response},
    Json,
};
use serde_json::json;
use std::collections::HashSet;

const VALID_PERIODS: &[&str] = &["today", "24h", "7d", "30d", "60d", "all"];

/// `GET /api/usage/chart`
pub async fn get(
    State(state): State<crate::AppState>,
    Query(query): Query<std::collections::HashMap<String, String>>,
) -> Response {
    let valid: HashSet<&str> = VALID_PERIODS.iter().copied().collect();
    let period = query
        .get("period")
        .cloned()
        .unwrap_or_else(|| "7d".to_string());
    if !valid.contains(period.as_str()) {
        return (
            StatusCode::BAD_REQUEST,
            Json(json!({ "error": "Invalid period" })),
        )
            .into_response();
    }
    match crate::db::repos::usageRepo::get_chart_data(&state.db, &period).await {
        Ok(data) => Json(json!(data)).into_response(),
        Err(e) => {
            tracing::error!("Failed to get chart data: {e}");
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(json!({ "error": "Failed to fetch chart data" })),
            )
                .into_response()
        }
    }
}
