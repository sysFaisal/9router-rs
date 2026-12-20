//! GET/PUT/DELETE /api/connections/{id} — kontrak REST di atas `connectionsRepo`.
//! Tidak ditemukan -> 404; error DB -> 500 {error};
//! body PUT bukan JSON object -> 400 {error}.

use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::response::IntoResponse;
use axum::Json;
use serde_json::{json, Value};

fn db_error(e: String) -> axum::response::Response {
    tracing::error!("connections API DB error: {e}");
    (
        StatusCode::INTERNAL_SERVER_ERROR,
        [(axum::http::header::CACHE_CONTROL, "no-store")],
        Json(json!({ "error": e })),
    )
        .into_response()
}

fn not_found() -> axum::response::Response {
    (
        StatusCode::NOT_FOUND,
        [(axum::http::header::CACHE_CONTROL, "no-store")],
        Json(json!({ "error": "connection not found" })),
    )
        .into_response()
}

/// GET /api/connections/{id}
pub async fn get(
    State(store): State<crate::proxy::auth_api::DbSettingsStore>,
    Path(id): Path<String>,
) -> impl IntoResponse {
    match crate::db::repos::connectionsRepo::get_provider_connection_by_id(&store.0, &id).await {
        Ok(Some(connection)) => (
            StatusCode::OK,
            [(axum::http::header::CACHE_CONTROL, "no-store")],
            Json(connection),
        )
            .into_response(),
        Ok(None) => not_found(),
        Err(e) => db_error(e.to_string()),
    }
}

/// PUT /api/connections/{id}
pub async fn put(
    State(store): State<crate::proxy::auth_api::DbSettingsStore>,
    Path(id): Path<String>,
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
    match crate::db::repos::connectionsRepo::update_provider_connection(&store.0, &id, &body).await
    {
        Ok(Some(connection)) => (
            StatusCode::OK,
            [(axum::http::header::CACHE_CONTROL, "no-store")],
            Json(connection),
        )
            .into_response(),
        Ok(None) => not_found(),
        Err(e) => db_error(e.to_string()),
    }
}

/// DELETE /api/connections/{id}
pub async fn delete(
    State(store): State<crate::proxy::auth_api::DbSettingsStore>,
    Path(id): Path<String>,
) -> impl IntoResponse {
    match crate::db::repos::connectionsRepo::delete_provider_connection(&store.0, &id).await {
        Ok(true) => (
            StatusCode::NO_CONTENT,
            [(axum::http::header::CACHE_CONTROL, "no-store")],
        )
            .into_response(),
        Ok(false) => not_found(),
        Err(e) => db_error(e.to_string()),
    }
}
