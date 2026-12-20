//! Port dari 9router `src/app/api/models/disabled/route.js`
//! (`GET/POST/DELETE /api/models/disabled`).

use axum::{
    body::Bytes,
    extract::{Query, State},
    http::StatusCode,
    response::{IntoResponse, Response},
    Json,
};
use serde_json::{json, Value};
use std::collections::HashMap;

/// `GET /api/models/disabled?providerAlias=xxx`
pub async fn get(
    State(state): State<crate::AppState>,
    Query(query): Query<HashMap<String, String>>,
) -> Response {
    let provider_alias = query.get("providerAlias").cloned();
    let all = match crate::db::repos::disabledModelsRepo::get_disabled_models(&state.db).await {
        Ok(v) => v,
        Err(e) => {
            tracing::error!("Error fetching disabled models: {e}");
            return (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(json!({ "error": "Failed to fetch disabled models" })),
            )
                .into_response();
        }
    };
    if let Some(alias) = provider_alias.filter(|s| !s.is_empty()) {
        let ids = all.get(&alias).cloned().unwrap_or_else(|| json!([]));
        return Json(json!({ "ids": ids })).into_response();
    }
    Json(json!({ "disabled": all })).into_response()
}

/// `POST /api/models/disabled` body `{ providerAlias, ids: [...] }`
pub async fn post(State(state): State<crate::AppState>, body: Bytes) -> Response {
    let parsed: Value = serde_json::from_slice(&body).unwrap_or(Value::Null);
    let provider_alias = parsed
        .get("providerAlias")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    let ids = parsed.get("ids").and_then(Value::as_array).cloned();
    let Some(ids) = ids else {
        return (
            StatusCode::BAD_REQUEST,
            Json(json!({ "error": "providerAlias and ids[] required" })),
        )
            .into_response();
    };
    if provider_alias.is_empty() {
        return (
            StatusCode::BAD_REQUEST,
            Json(json!({ "error": "providerAlias and ids[] required" })),
        )
            .into_response();
    }
    match crate::db::repos::disabledModelsRepo::disable_models(&state.db, &provider_alias, &ids)
        .await
    {
        Ok(()) => Json(json!({ "success": true })).into_response(),
        Err(e) => {
            tracing::error!("Error disabling models: {e}");
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(json!({ "error": "Failed to disable models" })),
            )
                .into_response()
        }
    }
}

/// `DELETE /api/models/disabled?providerAlias=xxx[&id=yyy]`
pub async fn delete(
    State(state): State<crate::AppState>,
    Query(query): Query<HashMap<String, String>>,
) -> Response {
    let provider_alias = query.get("providerAlias").cloned().unwrap_or_default();
    let id = query.get("id").cloned();
    if provider_alias.is_empty() {
        return (
            StatusCode::BAD_REQUEST,
            Json(json!({ "error": "providerAlias required" })),
        )
            .into_response();
    }
    let ids: Vec<Value> = id
        .filter(|s| !s.is_empty())
        .map(|s| vec![json!(s)])
        .unwrap_or_default();
    match crate::db::repos::disabledModelsRepo::enable_models(&state.db, &provider_alias, &ids)
        .await
    {
        Ok(()) => Json(json!({ "success": true })).into_response(),
        Err(e) => {
            tracing::error!("Error enabling models: {e}");
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(json!({ "error": "Failed to enable models" })),
            )
                .into_response()
        }
    }
}
