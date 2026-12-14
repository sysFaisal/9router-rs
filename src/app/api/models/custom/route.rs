//! GET/POST/DELETE /api/models/custom — kontrak REST di atas `aliasRepo`.
//! Error DB -> 500 {error}; body/query tidak valid -> 400 {error}.
//!
//! POST body = field JSON `NewCustomModel`:
//! `{providerAlias, id, type?, name?, caps?, transport?, upstreamModelId?}`.
//! `providerAlias` dan `id` wajib non-kosong. Repo: `add_custom_model`
//! true = record baru terinsert; false = record existing terupdate
//! (bukan error, bukan duplikat yang ditolak) — hubungan itu dipetakan
//! ke 201 vs 200 dengan body record yang tersimpan apa adanya.
//!
//! DELETE query: `providerAlias` + `id` wajib; `type` opsional
//! (default repo `"llm"`). Nama param mengikuti field JSON repo/frontend.

use axum::extract::{Query, State};
use axum::http::StatusCode;
use axum::response::IntoResponse;
use axum::Json;
use serde_json::{json, Value};
use std::collections::HashMap;

fn db_error(e: String) -> axum::response::Response {
    (
        StatusCode::INTERNAL_SERVER_ERROR,
        [(axum::http::header::CACHE_CONTROL, "no-store")],
        Json(json!({ "error": e })),
    )
        .into_response()
}

fn bad_request(msg: &str) -> axum::response::Response {
    (
        StatusCode::BAD_REQUEST,
        [(axum::http::header::CACHE_CONTROL, "no-store")],
        Json(json!({ "error": msg })),
    )
        .into_response()
}

fn opt_string<'a>(body: &'a Value, key: &str) -> Option<String> {
    body.get(key).and_then(Value::as_str).map(str::to_string)
}

/// GET /api/models/custom
pub async fn get(
    State(store): State<crate::proxy::auth_api::DbSettingsStore>,
) -> impl IntoResponse {
    match crate::db::repos::aliasRepo::get_custom_models(&store.0).await {
        Ok(models) => (
            StatusCode::OK,
            [(axum::http::header::CACHE_CONTROL, "no-store")],
            Json(Value::Array(models)),
        )
            .into_response(),
        Err(e) => db_error(e.to_string()),
    }
}

/// POST /api/models/custom
pub async fn post(
    State(store): State<crate::proxy::auth_api::DbSettingsStore>,
    Json(body): Json<Value>,
) -> impl IntoResponse {
    if !body.is_object() {
        return bad_request("custom model body must be a JSON object");
    }
    let provider_alias = opt_string(&body, "providerAlias")
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());
    let Some(provider_alias) = provider_alias else {
        return bad_request("providerAlias is required");
    };
    let id = opt_string(&body, "id")
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());
    let Some(id) = id else {
        return bad_request("id is required");
    };
    let typ = opt_string(&body, "type").filter(|s| !s.trim().is_empty());
    let name = opt_string(&body, "name");
    let caps = body.get("caps").cloned().filter(|v| !v.is_null());
    let transport = body.get("transport").cloned().filter(|v| !v.is_null());
    let upstream_model_id = opt_string(&body, "upstreamModelId");
    let input = crate::db::repos::aliasRepo::NewCustomModel {
        provider_alias,
        id,
        typ,
        name,
        caps,
        transport,
        upstream_model_id,
    };
    match crate::db::repos::aliasRepo::add_custom_model(&store.0, &input).await {
        Ok(added) => {
            let status = if added {
                StatusCode::CREATED
            } else {
                StatusCode::OK
            };
            (
                status,
                [(axum::http::header::CACHE_CONTROL, "no-store")],
                Json(json!({
                    "providerAlias": input.provider_alias,
                    "id": input.id,
                    "type": input.typ.clone().unwrap_or_else(|| "llm".to_string()),
                    "name": input.name.clone().unwrap_or_else(|| input.id.clone()),
                    "caps": input.caps.clone().unwrap_or(Value::Null),
                    "transport": input.transport.clone().unwrap_or(Value::Null),
                    "upstreamModelId": input.upstream_model_id.clone().map(Value::String).unwrap_or(Value::Null),
                    "added": added,
                })),
            )
                .into_response()
        }
        Err(e) => db_error(e.to_string()),
    }
}

/// DELETE /api/models/custom?providerAlias=...&id=...[&type=...]
pub async fn delete(
    State(store): State<crate::proxy::auth_api::DbSettingsStore>,
    Query(params): Query<HashMap<String, String>>,
) -> impl IntoResponse {
    let required = |key: &str| {
        params
            .get(key)
            .map(|v| v.trim())
            .filter(|v| !v.is_empty())
    };
    let (Some(provider_alias), Some(id)) = (required("providerAlias"), required("id")) else {
        return bad_request("providerAlias and id query parameters are required");
    };
    let typ = params.get("type").map(|v| v.trim()).filter(|v| !v.is_empty());
    match crate::db::repos::aliasRepo::delete_custom_model(&store.0, provider_alias, id, typ).await {
        Ok(()) => (
            StatusCode::NO_CONTENT,
            [(axum::http::header::CACHE_CONTROL, "no-store")],
        )
            .into_response(),
        Err(e) => db_error(e.to_string()),
    }
}
