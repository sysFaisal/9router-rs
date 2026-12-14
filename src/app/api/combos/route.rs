//! GET/POST /api/combos — kontrak REST di atas `combosRepo`.
//! Error DB -> 500 {error}; body POST bukan JSON object -> 400 {error}.

use axum::extract::State;
use axum::http::StatusCode;
use axum::response::IntoResponse;
use axum::Json;
use serde_json::{json, Value};

fn db_error(e: String) -> axum::response::Response {
    (
        StatusCode::INTERNAL_SERVER_ERROR,
        [(axum::http::header::CACHE_CONTROL, "no-store")],
        Json(json!({ "error": e })),
    )
        .into_response()
}

/// GET /api/combos
pub async fn get(
    State(store): State<crate::proxy::auth_api::DbSettingsStore>,
) -> impl IntoResponse {
    match crate::db::repos::combosRepo::get_combos(&store.0).await {
        Ok(combos) => (
            StatusCode::OK,
            [(axum::http::header::CACHE_CONTROL, "no-store")],
            Json(Value::Array(combos)),
        )
            .into_response(),
        Err(e) => db_error(e.to_string()),
    }
}

/// POST /api/combos
pub async fn post(
    State(store): State<crate::proxy::auth_api::DbSettingsStore>,
    Json(body): Json<Value>,
) -> impl IntoResponse {
    if !body.is_object() {
        return (
            StatusCode::BAD_REQUEST,
            [(axum::http::header::CACHE_CONTROL, "no-store")],
            Json(json!({ "error": "combo body must be a JSON object" })),
        )
            .into_response();
    }
    match crate::db::repos::combosRepo::create_combo(&store.0, &body).await {
        Ok(combo) => (
            StatusCode::CREATED,
            [(axum::http::header::CACHE_CONTROL, "no-store")],
            Json(combo),
        )
            .into_response(),
        Err(e) => db_error(e.to_string()),
    }
}
