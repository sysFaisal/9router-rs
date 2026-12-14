//! GET/POST /api/providers — kontrak REST di atas `nodesRepo`.
//! Error DB -> 500 {error}; body POST bukan JSON object -> 400 {error}.
//!
//! Filter GET list: query `?filter=<json>` diteruskan apa adanya ke
//! `get_provider_nodes` bila ter-parse sebagai JSON object; selain itu
//! (absen / bukan JSON / bukan object) dipakai object kosong `{}`, sama
//! dengan default repo (`getProviderNodes(filter = {})`, hanya membaca
//! `filter.type`) dan pemakaian repo lain (`json!({})`).

use axum::extract::{Query, State};
use axum::http::StatusCode;
use axum::response::IntoResponse;
use axum::Json;
use serde_json::{json, Value};
use std::collections::HashMap;

fn db_error(e: String) -> axum::response::Response {
    (
        StatusCode::INTERNAL_SERVER_ERROR,
        [(axum::http::header::CACHE_CONTROL, "no-store")],
        Json(json!({ "error": e })),
    )
        .into_response()
}

fn parse_filter(params: &HashMap<String, String>) -> Value {
    params
        .get("filter")
        .and_then(|raw| serde_json::from_str::<Value>(raw).ok())
        .filter(|v| v.is_object())
        .unwrap_or_else(|| json!({}))
}

/// GET /api/providers
pub async fn get(
    State(store): State<crate::proxy::auth_api::DbSettingsStore>,
    Query(params): Query<HashMap<String, String>>,
) -> impl IntoResponse {
    let filter = parse_filter(&params);
    match crate::db::repos::nodesRepo::get_provider_nodes(&store.0, &filter).await {
        Ok(nodes) => (
            StatusCode::OK,
            [(axum::http::header::CACHE_CONTROL, "no-store")],
            Json(Value::Array(nodes)),
        )
            .into_response(),
        Err(e) => db_error(e.to_string()),
    }
}

/// POST /api/providers
pub async fn post(
    State(store): State<crate::proxy::auth_api::DbSettingsStore>,
    Json(body): Json<Value>,
) -> impl IntoResponse {
    if !body.is_object() {
        return (
            StatusCode::BAD_REQUEST,
            [(axum::http::header::CACHE_CONTROL, "no-store")],
            Json(json!({ "error": "provider body must be a JSON object" })),
        )
            .into_response();
    }
    match crate::db::repos::nodesRepo::create_provider_node(&store.0, &body).await {
        Ok(node) => (
            StatusCode::CREATED,
            [(axum::http::header::CACHE_CONTROL, "no-store")],
            Json(node),
        )
            .into_response(),
        Err(e) => db_error(e.to_string()),
    }
}
