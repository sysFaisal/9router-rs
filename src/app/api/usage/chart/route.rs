//! GET /api/usage/chart?period=... — data grafik per bucket.
//! Fungsi khusus chart memang ada: `usageRepo::get_chart_data(db, period)`
//! (`getChartData(period = "7d") → [{label, tokens, cost, requests}]`),
//! jadi handler memakai fungsi itu apa adanya, bukan fallback stats.
//! Default period mengikuti repo chart: "7d" bila query absen/kosong.

use std::collections::HashMap;

use axum::extract::{Query, State};
use axum::http::StatusCode;
use axum::response::IntoResponse;
use axum::Json;
use serde_json::{json, Value};

fn db_error(e: String) -> axum::response::Response {
    (
        StatusCode::INTERNAL_SERVER_ERROR,
        [(axum::http::header::CACHE_CONTROL, "no-store")],
        Json(json!({ "error": e })),
    )
        .into_response()
}

/// GET /api/usage/chart?period=7d|30d|today|24h|all
pub async fn get<S: crate::proxy::keys_api::KeysStore>(
    State(store): State<S>,
    Query(params): Query<HashMap<String, String>>,
) -> impl IntoResponse {
    let period = params
        .get("period")
        .map(|p| p.trim())
        .filter(|p| !p.is_empty())
        .unwrap_or("7d");
    match crate::db::repos::usageRepo::get_chart_data(store.pool(), period).await {
        Ok(rows) => (
            StatusCode::OK,
            [(axum::http::header::CACHE_CONTROL, "no-store")],
            Json(Value::Array(rows)),
        )
            .into_response(),
        Err(e) => db_error(e.to_string()),
    }
}
