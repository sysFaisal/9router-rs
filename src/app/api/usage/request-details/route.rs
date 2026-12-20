//! Port dari 9router `src/app/api/usage/request-details/route.js`
//! (`GET /api/usage/request-details` — redaksi payload percakapan).

use axum::{
    extract::{Query, State},
    http::StatusCode,
    response::{IntoResponse, Response},
    Json,
};
use serde_json::{json, Value};
use std::collections::HashMap;

fn parse_int(s: Option<&str>) -> Option<i64> {
    s.and_then(|v| v.parse::<i64>().ok())
}

/// `GET /api/usage/request-details`
pub async fn get(
    State(state): State<crate::AppState>,
    Query(query): Query<HashMap<String, String>>,
) -> Response {
    // JS: parseInt(searchParams.get("page")) — NaN → 1; pageSize NaN → 20.
    let page = parse_int(query.get("page").map(|s| s.as_str())).unwrap_or(1);
    let page_size = parse_int(query.get("pageSize").map(|s| s.as_str())).unwrap_or(20);

    if page < 1 {
        return (
            StatusCode::BAD_REQUEST,
            Json(json!({ "error": "Page must be >= 1" })),
        )
            .into_response();
    }
    if !(1..=100).contains(&page_size) {
        return (
            StatusCode::BAD_REQUEST,
            Json(json!({ "error": "PageSize must be between 1 and 100" })),
        )
            .into_response();
    }

    let filter = crate::db::repos::requestDetailsRepo::RequestDetailsFilter {
        provider: query.get("provider").filter(|s| !s.is_empty()).cloned(),
        model: query.get("model").filter(|s| !s.is_empty()).cloned(),
        connection_id: query.get("connectionId").filter(|s| !s.is_empty()).cloned(),
        status: query.get("status").filter(|s| !s.is_empty()).cloned(),
        start_date: query.get("startDate").filter(|s| !s.is_empty()).cloned(),
        end_date: query.get("endDate").filter(|s| !s.is_empty()).cloned(),
        page: Some(page),
        page_size: Some(page_size),
    };

    let result =
        match crate::db::repos::requestDetailsRepo::get_request_details(&state.db, &filter).await {
            Ok(v) => v,
            Err(e) => {
                tracing::error!("[API] Failed to get request details: {e}");
                return (
                    StatusCode::INTERNAL_SERVER_ERROR,
                    Json(json!({ "error": "Failed to fetch request details" })),
                )
                    .into_response();
            }
        };

    // Redact conversation payloads — persis asal.
    let mut out = result.as_object().cloned().unwrap_or_default();
    let details = result.get("details").cloned().unwrap_or_else(|| json!([]));
    let redacted: Vec<Value> = details
        .as_array()
        .map(|arr| {
            arr.iter()
                .map(|d| {
                    let mut obj = d.as_object().cloned().unwrap_or_default();
                    for key in ["request", "providerRequest", "providerResponse", "response"] {
                        if obj.contains_key(key) {
                            obj.insert(key.into(), json!({ "redacted": true }));
                        }
                    }
                    Value::Object(obj)
                })
                .collect()
        })
        .unwrap_or_default();
    out.insert("details".into(), Value::Array(redacted));
    Json(Value::Object(out)).into_response()
}
