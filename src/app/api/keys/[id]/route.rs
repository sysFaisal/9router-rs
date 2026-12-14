//! GET/PUT/DELETE /api/keys/{id}. Field `key` mentah di respons.

use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::response::IntoResponse;
use axum::Json;
use serde_json::{json, Value};

use super::super::KeysStore;

fn db_error(e: String) -> axum::response::Response {
    (
        StatusCode::INTERNAL_SERVER_ERROR,
        Json(json!({ "error": e })),
    )
        .into_response()
}

fn not_found() -> axum::response::Response {
    (
        StatusCode::NOT_FOUND,
        Json(json!({ "error": "key not found" })),
    )
        .into_response()
}

/// GET /api/keys/{id}
pub async fn get<S: KeysStore>(
    State(store): State<S>,
    Path(id): Path<String>,
) -> impl IntoResponse {
    match crate::db::repos::apiKeysRepo::get_api_key_by_id(&store.pool(), &id).await {
        Ok(Some(key)) => (StatusCode::OK, Json(key)).into_response(),
        Ok(None) => not_found(),
        Err(e) => db_error(e.to_string()),
    }
}

/// PUT /api/keys/{id} — body object (merge di repo).
pub async fn put<S: KeysStore>(
    State(store): State<S>,
    Path(id): Path<String>,
    Json(body): Json<Value>,
) -> impl IntoResponse {
    if !body.is_object() {
        return (
            StatusCode::BAD_REQUEST,
            Json(json!({ "error": "keys body must be a JSON object" })),
        )
            .into_response();
    }
    match crate::db::repos::apiKeysRepo::update_api_key(&store.pool(), &id, &body).await {
        Ok(Some(key)) => (StatusCode::OK, Json(key)).into_response(),
        Ok(None) => not_found(),
        Err(e) => db_error(e.to_string()),
    }
}

/// DELETE /api/keys/{id} — 204 bila terhapus, 404 bila tidak ada.
pub async fn delete<S: KeysStore>(
    State(store): State<S>,
    Path(id): Path<String>,
) -> impl IntoResponse {
    match crate::db::repos::apiKeysRepo::delete_api_key(&store.pool(), &id).await {
        Ok(true) => StatusCode::NO_CONTENT.into_response(),
        Ok(false) => not_found(),
        Err(e) => db_error(e.to_string()),
    }
}
