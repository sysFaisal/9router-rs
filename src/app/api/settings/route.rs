//! Handler Axum port dari 9router `src/app/api/settings/route.js`.
//! GET /api/settings   — settings hasil mergeWithDefaults apa adanya.
//! PUT /api/settings   — body JSON object; update lalu kembalikan hasilnya.
//! Error DB -> 500 JSON {error}; body bukan JSON object -> 400 JSON.

use axum::extract::State;
use axum::http::StatusCode;
use axum::response::IntoResponse;
use axum::Json;
use serde_json::{json, Value};

fn db_error(e: String) -> axum::response::Response {
    (
        StatusCode::INTERNAL_SERVER_ERROR,
        Json(json!({ "error": e })),
    )
        .into_response()
}

/// GET /api/settings
pub async fn get<S: crate::proxy::auth_api::SettingsStore>(
    State(store): State<S>,
) -> impl IntoResponse {
    match store.get_settings().await {
        Ok(settings) => (StatusCode::OK, Json(settings)).into_response(),
        Err(e) => db_error(e),
    }
}

/// POST /api/settings/require-login — body {requireLogin: bool}.
pub async fn require_login<S: crate::proxy::auth_api::SettingsStore>(
    State(store): State<S>,
    Json(body): Json<Value>,
) -> impl IntoResponse {
    let Some(require_login) = body.get("requireLogin").and_then(Value::as_bool) else {
        return (
            StatusCode::BAD_REQUEST,
            Json(json!({ "error": "requireLogin (bool) is required" })),
        )
            .into_response();
    };
    match store.update_settings(json!({ "requireLogin": require_login })).await {
        Ok(settings) => (StatusCode::OK, Json(settings)).into_response(),
        Err(e) => db_error(e),
    }
}

/// PUT /api/settings
pub async fn put<S: crate::proxy::auth_api::SettingsStore>(
    State(store): State<S>,
    Json(body): Json<Value>,
) -> impl IntoResponse {
    if !body.is_object() {
        return (
            StatusCode::BAD_REQUEST,
            Json(json!({ "error": "settings body must be a JSON object" })),
        )
            .into_response();
    }
    match store.update_settings(body).await {
        Ok(settings) => (StatusCode::OK, Json(settings)).into_response(),
        Err(e) => db_error(e),
    }
}
