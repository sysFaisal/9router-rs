//! GET/POST /api/connections — kontrak REST di atas `connectionsRepo`.
//! Error DB -> 500 {error}; body POST bukan JSON object -> 400 {error}.
//! Konflik nama provider terdeteksi repo -> 409 {error, code, existingId, existingName}.
//!
//! Filter GET list: query `?filter=<json>` diteruskan apa adanya ke
//! `get_provider_connections` bila ter-parse sebagai JSON object; selain itu
//! (absen / bukan JSON / bukan object) dipakai object kosong `{}`, sama
//! dengan default repo (`getProviderConnections(filter = {})`, hanya membaca
//! `filter.provider` / `filter.isActive`) dan pemakaian repo lain (`json!({})`).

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

/// GET /api/connections
pub async fn get(
    State(store): State<crate::proxy::auth_api::DbSettingsStore>,
    Query(params): Query<HashMap<String, String>>,
) -> impl IntoResponse {
    let filter = parse_filter(&params);
    match crate::db::repos::connectionsRepo::get_provider_connections(&store.0, &filter).await {
        Ok(connections) => (
            StatusCode::OK,
            [(axum::http::header::CACHE_CONTROL, "no-store")],
            Json(Value::Array(connections)),
        )
            .into_response(),
        Err(e) => db_error(e.to_string()),
    }
}

/// POST /api/connections
pub async fn post(
    State(store): State<crate::proxy::auth_api::DbSettingsStore>,
    Json(body): Json<Value>,
) -> impl IntoResponse {
    if !body.is_object() {
        return (
            StatusCode::BAD_REQUEST,
            [(axum::http::header::CACHE_CONTROL, "no-store")],
            Json(json!({ "error": "connection body must be a JSON object" })),
        )
            .into_response();
    }
    match crate::db::repos::connectionsRepo::create_provider_connection(&store.0, &body).await {
        Ok(connection) => (
            StatusCode::CREATED,
            [(axum::http::header::CACHE_CONTROL, "no-store")],
            Json(connection),
        )
            .into_response(),
        Err(e) => {
            if let Some(conflict) =
                e.downcast_ref::<crate::db::repos::connectionsRepo::ProviderNameConflict>()
            {
                return (
                    StatusCode::CONFLICT,
                    [(axum::http::header::CACHE_CONTROL, "no-store")],
                    Json(json!({
                        "error": conflict.message,
                        "code": "PROVIDER_NAME_CONFLICT",
                        "existingId": conflict.existing_id,
                        "existingName": conflict.existing_name,
                    })),
                )
                    .into_response();
            }
            db_error(e.to_string())
        }
    }
}
