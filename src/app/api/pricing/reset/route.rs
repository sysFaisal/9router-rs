//! POST /api/pricing/reset — kontrak REST di atas `pricingRepo::reset_pricing`.
//! Body `{provider, model?}`; provider hilang/kosong -> 400 {error}.
//! `model` absent/null/kosong berarti reset seluruh provider;
//! model terisi berarti hapus satu entri model. Repo mengembalikan
//! user pricing tersisa -> 200 dengan body itu. Error DB -> 500 {error}.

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

/// POST /api/pricing/reset
pub async fn post(
    State(store): State<crate::proxy::auth_api::DbSettingsStore>,
    Json(body): Json<Value>,
) -> impl IntoResponse {
    if !body.is_object() {
        return (
            StatusCode::BAD_REQUEST,
            [(axum::http::header::CACHE_CONTROL, "no-store")],
            Json(json!({ "error": "pricing reset body must be a JSON object" })),
        )
            .into_response();
    }
    let provider = body
        .get("provider")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|p| !p.is_empty());
    let Some(provider) = provider else {
        return (
            StatusCode::BAD_REQUEST,
            [(axum::http::header::CACHE_CONTROL, "no-store")],
            Json(json!({ "error": "provider is required" })),
        )
            .into_response();
    };
    let model = body
        .get("model")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|m| !m.is_empty());
    match crate::db::repos::pricingRepo::reset_pricing(&store.0, provider, model).await {
        Ok(pricing) => (
            StatusCode::OK,
            [(axum::http::header::CACHE_CONTROL, "no-store")],
            Json(pricing),
        )
            .into_response(),
        Err(e) => db_error(e.to_string()),
    }
}
