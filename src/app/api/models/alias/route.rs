//! Port dari 9router `src/app/api/models/alias/route.js`
//! (`GET/PUT/DELETE /api/models/alias`).
//!
//! Catatan: di file ini asal memanggil `setModelAlias(alias, model)` —
//! arah sebaliknya dari `models/route.js` PUT. Dipertahankan persis per file.

use axum::{
    body::Bytes,
    extract::{Query, State},
    http::StatusCode,
    response::{IntoResponse, Response},
    Json,
};
use serde_json::json;
use std::collections::HashMap;

/// `GET /api/models/alias`
pub async fn get(State(state): State<crate::AppState>) -> Response {
    match crate::db::repos::aliasRepo::get_model_aliases(&state.db).await {
        Ok(aliases) => Json(json!({ "aliases": aliases })).into_response(),
        Err(e) => {
            tracing::error!("Error fetching aliases: {e}");
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(json!({ "error": "Failed to fetch aliases" })),
            )
                .into_response()
        }
    }
}

/// `PUT /api/models/alias`
pub async fn put(State(state): State<crate::AppState>, body: Bytes) -> Response {
    let parsed: serde_json::Value =
        serde_json::from_slice(&body).unwrap_or(serde_json::Value::Null);
    let model = parsed
        .get("model")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();
    let alias = parsed
        .get("alias")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();
    if model.is_empty() || alias.is_empty() {
        return (
            StatusCode::BAD_REQUEST,
            Json(json!({ "error": "Model and alias required" })),
        )
            .into_response();
    }
    // set_model_alias(db, alias_key, model_value) — asal: setModelAlias(alias, model)
    match crate::db::repos::aliasRepo::set_model_alias(&state.db, &alias, &json!(model)).await {
        Ok(()) => Json(json!({ "success": true, "model": model, "alias": alias })).into_response(),
        Err(e) => {
            tracing::error!("Error updating alias: {e}");
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(json!({ "error": "Failed to update alias" })),
            )
                .into_response()
        }
    }
}

/// `DELETE /api/models/alias?alias=xxx`
pub async fn delete(
    State(state): State<crate::AppState>,
    Query(query): Query<HashMap<String, String>>,
) -> Response {
    let Some(alias) = query.get("alias").filter(|s| !s.is_empty()) else {
        return (
            StatusCode::BAD_REQUEST,
            Json(json!({ "error": "Alias required" })),
        )
            .into_response();
    };
    match crate::db::repos::aliasRepo::delete_model_alias(&state.db, alias).await {
        Ok(()) => Json(json!({ "success": true })).into_response(),
        Err(e) => {
            tracing::error!("Error deleting alias: {e}");
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(json!({ "error": "Failed to delete alias" })),
            )
                .into_response()
        }
    }
}
