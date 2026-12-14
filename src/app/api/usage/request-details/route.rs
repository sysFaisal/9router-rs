//! GET /api/usage/request-details — daftar request detail terfilter.
//! Origin/main hanya punya `request-details/route.vue` (tanpa `[id]`),
//! jadi tidak ada handler detail per-id di slice ini.
//! Query dipetakan ke `RequestDetailsFilter`; `page`/`pageSize` yang
//! gagal parse i64 diabaikan (None -> default repo page=1, pageSize=50),
//! bukan 400. Respons = nilai repo apa adanya `{details, pagination}`.

use std::collections::HashMap;

use axum::extract::{Query, State};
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

fn parse_i64(params: &HashMap<String, String>, key: &str) -> Option<i64> {
    params.get(key).and_then(|v| v.trim().parse::<i64>().ok())
}

/// GET /api/usage/request-details?provider=&model=&connectionId=&status=&startDate=&endDate=&page=&pageSize=
pub async fn get<S: crate::proxy::keys_api::KeysStore>(
    State(store): State<S>,
    Query(params): Query<HashMap<String, String>>,
) -> impl IntoResponse {
    let filter = crate::db::repos::requestDetailsRepo::RequestDetailsFilter {
        provider: params.get("provider").cloned(),
        model: params.get("model").cloned(),
        connection_id: params.get("connectionId").cloned(),
        status: params.get("status").cloned(),
        start_date: params.get("startDate").cloned(),
        end_date: params.get("endDate").cloned(),
        page: parse_i64(&params, "page"),
        page_size: parse_i64(&params, "pageSize"),
    };
    match crate::db::repos::requestDetailsRepo::get_request_details(store.pool(), &filter).await {
        Ok(details) => (
            StatusCode::OK,
            [(axum::http::header::CACHE_CONTROL, "no-store")],
            Json(details),
        )
            .into_response(),
        Err(e) => db_error(e.to_string()),
    }
}
