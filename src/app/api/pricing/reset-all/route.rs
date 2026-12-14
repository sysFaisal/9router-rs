//! POST /api/pricing/reset-all — kontrak REST di atas `pricingRepo::reset_all_pricing`.
//! Tanpa body wajib; repo mengembalikan `{}` -> 200. Error DB -> 500 {error}.

use axum::extract::State;
use axum::http::StatusCode;
use axum::response::IntoResponse;
use axum::Json;
use serde_json::json;

fn db_error(e: String) -> axum::response::Response {
    (
        StatusCode::INTERNAL_SERVER_ERROR,
        [(axum::http::header::CACHE_CONTROL, "no-store")],
        Json(json!({ "error": e })),
    )
        .into_response()
}

/// POST /api/pricing/reset-all
pub async fn post(
    State(store): State<crate::proxy::auth_api::DbSettingsStore>,
) -> impl IntoResponse {
    match crate::db::repos::pricingRepo::reset_all_pricing(&store.0).await {
        Ok(pricing) => (
            StatusCode::OK,
            [(axum::http::header::CACHE_CONTROL, "no-store")],
            Json(pricing),
        )
            .into_response(),
        Err(e) => db_error(e.to_string()),
    }
}
