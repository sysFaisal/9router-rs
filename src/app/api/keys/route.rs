//! GET/POST /api/keys. Field `key` dikembalikan mentah apa adanya dari repo.

use axum::extract::State;
use axum::http::StatusCode;
use axum::response::IntoResponse;
use axum::Json;
use serde_json::{json, Map, Value};

use super::KeysStore;

fn db_error(e: String) -> axum::response::Response {
    (
        StatusCode::INTERNAL_SERVER_ERROR,
        Json(json!({ "error": e })),
    )
        .into_response()
}

fn bad_request(msg: &str) -> axum::response::Response {
    (
        StatusCode::BAD_REQUEST,
        Json(json!({ "error": msg })),
    )
        .into_response()
}

/// GET /api/keys
pub async fn get<S: KeysStore>(
    State(store): State<S>,
) -> impl IntoResponse {
    match crate::db::repos::apiKeysRepo::get_api_keys(&store.pool()).await {
        Ok(keys) => (StatusCode::OK, Json(Value::Array(keys))).into_response(),
        Err(e) => db_error(e.to_string()),
    }
}

/// POST /api/keys — body {name?, limits?}; machineId selalu dari server.
pub async fn post<S: KeysStore>(
    State(store): State<S>,
    Json(body): Json<Value>,
) -> impl IntoResponse {
    let Some(obj) = body.as_object() else {
        return bad_request("keys body must be a JSON object");
    };
    let machine_id = crate::stub_shared_utils_machineId::get_consistent_machine_id(None);
    let name = obj.get("name").and_then(Value::as_str);
    let limits = obj.get("limits").cloned().unwrap_or_else(|| Value::Object(Map::new()));
    match crate::db::repos::apiKeysRepo::create_api_key(&store.pool(), name, &machine_id, &limits).await {
        Ok(created) => (StatusCode::CREATED, Json(created)).into_response(),
        Err(e) => db_error(e.to_string()),
    }
}
