//! GET /api/usage/history, /api/usage/stats, /api/usage/providers.
//! Filter history hanya field yang dibaca repo (provider, model,
//! startDate, endDate); period stats default "all" (default repo).

use std::collections::HashMap;

use axum::extract::{Query, State};
use axum::http::StatusCode;
use axum::response::IntoResponse;
use axum::Json;
use serde_json::{json, Map, Value};

fn db_error(e: String) -> axum::response::Response {
    (
        StatusCode::INTERNAL_SERVER_ERROR,
        Json(json!({ "error": e })),
    )
        .into_response()
}

/// GET /api/usage/history?provider=&model=&startDate=&endDate=
pub async fn history<S: crate::proxy::keys_api::KeysStore>(
    State(store): State<S>,
    Query(params): Query<HashMap<String, String>>,
) -> impl IntoResponse {
    let mut filter = Map::new();
    for k in ["provider", "model", "startDate", "endDate"] {
        if let Some(v) = params.get(k) {
            filter.insert(k.to_string(), Value::String(v.clone()));
        }
    }
    match crate::db::repos::usageRepo::get_usage_history(&store.pool(), &Value::Object(filter)).await {
        Ok(rows) => (StatusCode::OK, Json(Value::Array(rows))).into_response(),
        Err(e) => db_error(e.to_string()),
    }
}

/// GET /api/usage/stats?period=... (default "all", sama seperti repo)
pub async fn stats<S: crate::proxy::keys_api::KeysStore>(
    State(store): State<S>,
    Query(params): Query<HashMap<String, String>>,
) -> impl IntoResponse {
    let period = params.get("period").map(String::as_str).unwrap_or("all");
    match crate::db::repos::usageRepo::get_usage_stats(&store.pool(), period).await {
        Ok(stats) => (StatusCode::OK, Json(stats)).into_response(),
        Err(e) => db_error(e.to_string()),
    }
}

/// GET /api/usage/providers
pub async fn providers<S: crate::proxy::keys_api::KeysStore>(
    State(store): State<S>,
) -> impl IntoResponse {
    match crate::db::repos::requestDetailsRepo::get_distinct_providers(&store.pool()).await {
        Ok(providers) => {
            let arr: Vec<Value> = providers.into_iter().map(Value::String).collect();
            (StatusCode::OK, Json(Value::Array(arr))).into_response()
        }
        Err(e) => db_error(e.to_string()),
    }
}
