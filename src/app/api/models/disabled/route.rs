//! GET/POST/DELETE /api/models/disabled — kontrak REST di atas
//! `disabledModelsRepo` (getDisabledModels, getDisabledByProvider,
//! disableModels, enableModels).
//! Error DB -> 500 {error}; body/query tidak valid -> 400 {error}.
//!
//! GET: tanpa `providerAlias` -> object `{providerAlias: [ids]}`;
//! dengan `?providerAlias=...` -> array [ids] untuk provider itu.
//! POST: `{providerAlias, ids: [...]}` -> disable (merge + dedup di repo),
//! sukses 200 `{ok: true}`.
//! DELETE: query `providerAlias` + `id` (satu id) atau `ids` (JSON array
//! string ter-encode) -> enable, sukses 204.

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

/// GET /api/models/disabled[?providerAlias=...]
pub async fn get(
    State(store): State<crate::proxy::auth_api::DbSettingsStore>,
    Query(params): Query<HashMap<String, String>>,
) -> impl IntoResponse {
    if let Some(alias) = params.get("providerAlias").filter(|a| !a.trim().is_empty()) {
        return match crate::db::repos::disabledModelsRepo::get_disabled_by_provider(&store.0, alias.trim()).await {
            Ok(ids) => (
                StatusCode::OK,
                [(axum::http::header::CACHE_CONTROL, "no-store")],
                Json(Value::Array(ids)),
            )
                .into_response(),
            Err(e) => db_error(e.to_string()),
        };
    }
    match crate::db::repos::disabledModelsRepo::get_disabled_models(&store.0).await {
        Ok(all) => (
            StatusCode::OK,
            [(axum::http::header::CACHE_CONTROL, "no-store")],
            Json(all),
        )
            .into_response(),
        Err(e) => db_error(e.to_string()),
    }
}

/// POST /api/models/disabled  body: {"providerAlias": "...", "ids": [...]}
pub async fn post(
    State(store): State<crate::proxy::auth_api::DbSettingsStore>,
    Json(body): Json<Value>,
) -> impl IntoResponse {
    if !body.is_object() {
        return bad_request("disabled models body must be a JSON object");
    }
    let provider_alias = body
        .get("providerAlias")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|a| !a.is_empty());
    let Some(provider_alias) = provider_alias else {
        return bad_request("providerAlias is required");
    };
    let Some(ids) = body.get("ids").and_then(Value::as_array) else {
        return bad_request("ids must be a JSON array");
    };
    match crate::db::repos::disabledModelsRepo::disable_models(&store.0, provider_alias, ids).await {
        Ok(()) => (
            StatusCode::OK,
            [(axum::http::header::CACHE_CONTROL, "no-store")],
            Json(json!({ "ok": true })),
        )
            .into_response(),
        Err(e) => db_error(e.to_string()),
    }
}

/// DELETE /api/models/disabled?providerAlias=...&id=...  (atau &ids=<json array>)
pub async fn delete(
    State(store): State<crate::proxy::auth_api::DbSettingsStore>,
    Query(params): Query<HashMap<String, String>>,
) -> impl IntoResponse {
    let provider_alias = params
        .get("providerAlias")
        .map(|a| a.trim())
        .filter(|a| !a.is_empty());
    let Some(provider_alias) = provider_alias else {
        return bad_request("providerAlias query parameter is required");
    };
    let ids: Vec<Value> = if let Some(raw) = params.get("ids").filter(|s| !s.trim().is_empty()) {
        match serde_json::from_str::<Value>(raw).ok().and_then(|v| v.as_array().cloned()) {
            Some(arr) => arr,
            None => return bad_request("ids query parameter must be a JSON array"),
        }
    } else if let Some(id) = params.get("id").map(|s| s.trim()).filter(|s| !s.is_empty()) {
        vec![Value::String(id.to_string())]
    } else {
        return bad_request("id or ids query parameter is required");
    };
    match crate::db::repos::disabledModelsRepo::enable_models(&store.0, provider_alias, &ids).await {
        Ok(()) => (
            StatusCode::NO_CONTENT,
            [(axum::http::header::CACHE_CONTROL, "no-store")],
        )
            .into_response(),
        Err(e) => db_error(e.to_string()),
    }
}
