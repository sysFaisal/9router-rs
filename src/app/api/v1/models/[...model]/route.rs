//! Port 1:1 dari 9router `src/app/api/v1/models/[...model]/route.js`.
//! `GET /v1/models/{kind}` (image/tts/stt/embedding/image-to-text/web) dan
//! `GET /v1/models/{provider}/{model}` (single lookup di katalog LLM).

#![allow(dead_code)]

use axum::{
    extract::{Path, State},
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Response},
    Json,
};
use serde_json::{json, Value};

use super::super::route::{
    build_models_list, filter_models_list_for_key, get_key_access_context,
    options as route_options, LLM_KIND,
};

/// `KIND_SLUG_MAP` (slug URL → service kinds).
const KIND_SLUG_MAP: &[(&str, &[&str])] = &[
    ("image", &["image"]),
    ("tts", &["tts"]),
    ("stt", &["stt"]),
    ("embedding", &["embedding"]),
    ("image-to-text", &["imageToText"]),
    ("web", &["webSearch", "webFetch"]),
];

/// `OPTIONS()` — sama persis dengan route induk.
pub async fn options() -> Response {
    route_options().await
}

fn json_resp(data: Value, status: StatusCode) -> Response {
    let mut resp = (status, Json(data)).into_response();
    resp.headers_mut().insert(
        axum::http::header::ACCESS_CONTROL_ALLOW_ORIGIN,
        axum::http::HeaderValue::from_static("*"),
    );
    resp
}

/// `GET(request, { params })` — param catch-all `[...model]`
/// (axum: route `/v1/models/{*rest}`, `Path<String>` berisi sisa path).
pub async fn get(
    State(state): State<crate::AppState>,
    headers: HeaderMap,
    Path(rest): Path<String>,
) -> Response {
    let identifier = rest
        .split('/')
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join("/");
    let db = &state.db;

    // kindFilter bila tepat satu segmen dan merupakan slug kind yang dikenal.
    let kind_filter: Option<Vec<&'static str>> = if !identifier.contains('/') {
        KIND_SLUG_MAP
            .iter()
            .find(|(slug, _)| *slug == identifier.as_str())
            .map(|(_, kinds)| kinds.to_vec())
    } else {
        None
    };

    // keyAccess context — mengikuti asal [...model]/route.js GET.
    let mut key_ctx = match get_key_access_context(db, &headers).await {
        Ok(c) => c,
        Err(e) => {
            return json_resp(
                json!({ "error": { "message": e, "type": "server_error" } }),
                StatusCode::INTERNAL_SERVER_ERROR,
            );
        }
    };

    match kind_filter {
        Some(kinds) => {
            let list = match build_models_list(db, &kinds, false).await {
                Ok(l) => l,
                Err(e) => {
                    return json_resp(
                        json!({ "error": { "message": e, "type": "server_error" } }),
                        StatusCode::INTERNAL_SERVER_ERROR,
                    );
                }
            };
            let data = filter_models_list_for_key(db, &mut key_ctx, list).await;
            json_resp(json!({ "object": "list", "data": data }), StatusCode::OK)
        }
        None => {
            // Single lookup di katalog LLM yang sama dengan GET /v1/models.
            let list = match build_models_list(db, &[LLM_KIND], false).await {
                Ok(l) => l,
                Err(e) => {
                    return json_resp(
                        json!({ "error": { "message": e, "type": "server_error" } }),
                        StatusCode::INTERNAL_SERVER_ERROR,
                    );
                }
            };
            let list = filter_models_list_for_key(db, &mut key_ctx, list).await;
            match list
                .iter()
                .find(|m| m.get("id").and_then(Value::as_str) == Some(identifier.as_str()))
            {
                Some(matched) => json_resp(matched.clone(), StatusCode::OK),
                None => json_resp(
                    json!({
                        "error": {
                            "message": format!("The model '{identifier}' does not exist or you do not have access to it."),
                            "type": "invalid_request_error",
                            "code": "model_not_found",
                        }
                    }),
                    StatusCode::NOT_FOUND,
                ),
            }
        }
    }
}

pub fn module_name() -> &'static str {
    "src/app/api/v1/models/[...model]/route.js"
}
