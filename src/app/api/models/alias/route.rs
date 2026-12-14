//! GET/POST/DELETE /api/models/alias — kontrak REST di atas `aliasRepo`.
//! Error DB -> 500 {error}; body/query tidak valid -> 400 {error}.
//!
//! POST sukses -> 200 `{ok: true}` (bentuk respons generik repo/handler
//! lain di slice ini; nilai `model` disimpan apa adanya, termasuk
//! `null` bila field absen — hanya `alias` yang divalidasi non-kosong).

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

fn bad_request(msg: &str) -> axum::response::Response {
    (
        StatusCode::BAD_REQUEST,
        [(axum::http::header::CACHE_CONTROL, "no-store")],
        Json(json!({ "error": msg })),
    )
        .into_response()
}

/// GET /api/models/alias
pub async fn get(
    State(store): State<crate::proxy::auth_api::DbSettingsStore>,
) -> impl IntoResponse {
    match crate::db::repos::aliasRepo::get_model_aliases(&store.0).await {
        Ok(aliases) => (
            StatusCode::OK,
            [(axum::http::header::CACHE_CONTROL, "no-store")],
            Json(aliases),
        )
            .into_response(),
        Err(e) => db_error(e.to_string()),
    }
}

/// POST /api/models/alias  body: {"alias": "...", "model": <value>}
pub async fn post(
    State(store): State<crate::proxy::auth_api::DbSettingsStore>,
    Json(body): Json<Value>,
) -> impl IntoResponse {
    if !body.is_object() {
        return bad_request("alias body must be a JSON object");
    }
    let alias = body
        .get("alias")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|a| !a.is_empty());
    let Some(alias) = alias else {
        return bad_request("alias is required");
    };
    let model = body.get("model").cloned().unwrap_or(Value::Null);
    match crate::db::repos::aliasRepo::set_model_alias(&store.0, alias, &model).await {
        Ok(()) => (
            StatusCode::OK,
            [(axum::http::header::CACHE_CONTROL, "no-store")],
            Json(json!({ "ok": true })),
        )
            .into_response(),
        Err(e) => db_error(e.to_string()),
    }
}

/// DELETE /api/models/alias?alias=...
pub async fn delete(
    State(store): State<crate::proxy::auth_api::DbSettingsStore>,
    Query(params): Query<HashMap<String, String>>,
) -> impl IntoResponse {
    let alias = params
        .get("alias")
        .map(|a| a.trim())
        .filter(|a| !a.is_empty());
    let Some(alias) = alias else {
        return bad_request("alias query parameter is required");
    };
    match crate::db::repos::aliasRepo::delete_model_alias(&store.0, alias).await {
        Ok(()) => (
            StatusCode::NO_CONTENT,
            [(axum::http::header::CACHE_CONTROL, "no-store")],
        )
            .into_response(),
        Err(e) => db_error(e.to_string()),
    }
}
