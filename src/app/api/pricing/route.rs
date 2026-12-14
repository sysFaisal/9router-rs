//! GET/PUT /api/pricing — kontrak REST di atas `pricingRepo`.
//! Error DB -> 500 {error}; body PUT bukan JSON object -> 400 {error}.
//!
//! `base_pricing` untuk `get_pricing`/`get_pricing_for_model`: repo
//! menyatakan base = PROVIDER_PRICING statis (`{}` sampai port katalog
//! Agent E selesai; modul `crate::providers_pricing` saat ini hanya
//! memport `match_pattern`, belum ada konstanta katalog). Pemakai lain
//! (`save_request_usage`) juga menerima base dari pemanggil. Karena itu
//! handler meneruskan object kosong `{}`, sama seperti pola pemakaian
//! repo lain (`json!({})`), sampai katalog statis terport.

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

/// GET /api/pricing
pub async fn get(
    State(store): State<crate::proxy::auth_api::DbSettingsStore>,
) -> impl IntoResponse {
    match crate::db::repos::pricingRepo::get_pricing(&store.0, &json!({})).await {
        Ok(pricing) => (
            StatusCode::OK,
            [(axum::http::header::CACHE_CONTROL, "no-store")],
            Json(pricing),
        )
            .into_response(),
        Err(e) => db_error(e.to_string()),
    }
}

/// PUT /api/pricing
pub async fn put(
    State(store): State<crate::proxy::auth_api::DbSettingsStore>,
    Json(body): Json<Value>,
) -> impl IntoResponse {
    if !body.is_object() {
        return (
            StatusCode::BAD_REQUEST,
            [(axum::http::header::CACHE_CONTROL, "no-store")],
            Json(json!({ "error": "pricing body must be a JSON object" })),
        )
            .into_response();
    }
    match crate::db::repos::pricingRepo::update_pricing(&store.0, &body).await {
        Ok(pricing) => (
            StatusCode::OK,
            [(axum::http::header::CACHE_CONTROL, "no-store")],
            Json(pricing),
        )
            .into_response(),
        Err(e) => db_error(e.to_string()),
    }
}
