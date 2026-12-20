//! Port dari 9router `src/app/api/usage/stats/route.js`
//! (`GET /api/usage/stats?period`, force-dynamic).

use axum::{
    extract::{Query, State},
    http::StatusCode,
    response::{IntoResponse, Response},
    Json,
};
use serde_json::json;
use std::collections::{HashMap, HashSet};

const VALID_PERIODS: &[&str] = &["today", "24h", "7d", "30d", "60d", "all"];

/// `GET /api/usage/stats`
pub async fn get(
    State(state): State<crate::AppState>,
    Query(query): Query<HashMap<String, String>>,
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
    match crate::db::repos::usageRepo::get_usage_stats(&state.db, &period).await {
        Ok(stats) => Json(stats).into_response(),
        Err(e) => {
            tracing::error!("Failed to get usage stats: {e}");
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(json!({ "error": "Failed to fetch usage stats" })),
            )
                .into_response()
        }
    }
}
