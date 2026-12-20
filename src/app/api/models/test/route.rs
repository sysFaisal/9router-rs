//! Port dari 9router `src/app/api/models/test/route.js`
//! (`POST /api/models/test` → `pingModelByKind`).

use axum::{
    body::Bytes,
    extract::State,
    http::StatusCode,
    response::{IntoResponse, Response},
    Json,
};
use serde_json::{json, Value};

fn default_base_url() -> String {
    let port = std::env::var("PORT")
        .ok()
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "20228".to_string());
    format!("http://127.0.0.1:{port}")
}

/// `POST /api/models/test`
pub async fn post(State(state): State<crate::AppState>, body: Bytes) -> Response {
    let parsed: Value = serde_json::from_slice(&body).unwrap_or(Value::Null);
    let model = parsed
        .get("model")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    if model.is_empty() {
        return (
            StatusCode::BAD_REQUEST,
            Json(json!({ "error": "Model required" })),
        )
            .into_response();
    }
    let kind = parsed
        .get("kind")
        .and_then(Value::as_str)
        .unwrap_or("llm")
        .to_string();
    let base_url = default_base_url();
    let result = super::ping::ping_model_by_kind(&state.db, &model, &kind, &base_url).await;
    Json(result).into_response()
}
