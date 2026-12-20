//! Port GET /api/providers/suggested-models (1:1 dari 9router) + SSRF guard.
//!
//! Upstream fetch `url` dari query apa adanya (tanpa guard) — port ini
//! fail-closed: URL wajib lolos `assert_public_url_resolved` (lapis 1+2
//! ssrfGuard terport) sebelum di-fetch, dan fetch memakai `fetch_public`
//! (lapis 3, redirect manual tervalidasi). Penolakan guard / fetch gagal /
//! response non-ok → `{data:[]}` seperti jalur catch asal. SECURITY: URL
//! dari query adalah input tak tepercaya — jangan longgarkan urutan ini.
use axum::{
    extract::Query,
    http::StatusCode,
    response::{IntoResponse, Response},
    Json,
};
use serde_json::{json, Value};
use std::collections::HashMap;

pub async fn get(Query(q): Query<HashMap<String, String>>) -> Response {
    let url = q.get("url").map(|s| s.as_str()).unwrap_or("");
    let typ = q.get("type").map(|s| s.as_str()).unwrap_or("");
    if url.is_empty() || typ.is_empty() {
        return (
            StatusCode::BAD_REQUEST,
            Json(json!({ "error": "Missing url or type" })),
        )
            .into_response();
    }
    if super::filters::filter_models(typ, &[]).is_none() {
        return (
            StatusCode::BAD_REQUEST,
            Json(json!({ "error": "Unknown filter type" })),
        )
            .into_response();
    }
    if crate::stub_shared_utils_ssrfGuard::assert_public_url_resolved(url)
        .await
        .is_err()
    {
        return Json(json!({ "data": [] })).into_response();
    }
    let init = crate::stub_shared_utils_ssrfGuard::FetchInit::default();
    let res =
        match crate::stub_shared_utils_ssrfGuard::fetch_public(url, &init, 5, &[], Some(10000))
            .await
        {
            Ok(r) => r,
            Err(_) => return Json(json!({ "data": [] })).into_response(),
        };
    if !res.status().is_success() {
        return Json(json!({ "data": [] })).into_response();
    }
    let parsed: Value = match res.json().await {
        Ok(v) => v,
        Err(_) => return Json(json!({ "data": [] })).into_response(),
    };
    let raw = parsed
        .get("data")
        .or_else(|| parsed.get("models"))
        .cloned()
        .unwrap_or(parsed);
    let items: Vec<Value> = match raw {
        Value::Array(a) => a,
        Value::Object(_) => vec![raw],
        _ => vec![],
    };
    let data = super::filters::filter_models(typ, &items).unwrap_or_default();
    Json(json!({ "data": data })).into_response()
}
