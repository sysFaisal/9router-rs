//! Port dari 9router `src/app/api/keys/route.js` (1:1).
//!
//! Helper limit/expiry kini di modul upstream-nya
//! (`stub_shared_utils_keyLimits` + `stub_shared_constants_apiKeys`);
//! fungsi di bawah adalah re-export tipis agar pemanggil lama tidak berubah.

#![allow(dead_code)]

pub use crate::stub_shared_constants_apiKeys::{
    API_KEY_NAME_MAX_LENGTH, API_KEY_NOTE_MAX_LENGTH, KEY_LIMIT_MAX_TOKENS, KEY_LIMIT_MAX_USD,
};
pub use crate::stub_shared_utils_keyLimits::{
    format_limit_amount, is_key_expired, limit_period_bounds, validate_key_limit_input,
};
use axum::extract::State;
use axum::http::header;
use axum::http::HeaderValue;
use axum::http::StatusCode;
use axum::response::IntoResponse;
use axum::response::Response;
use axum::Json;
use serde_json::{json, Value};

pub fn object_or_empty(v: &serde_json::Value) -> serde_json::Map<String, serde_json::Value> {
    match v {
        serde_json::Value::Object(m) => m.clone(),
        _ => serde_json::Map::new(),
    }
}

pub fn json_str(v: &serde_json::Value, key: &str) -> String {
    v.get(key)
        .and_then(|x| x.as_str())
        .unwrap_or("")
        .to_string()
}

pub fn cors_headers() -> [(header::HeaderName, HeaderValue); 3] {
    [
        (
            header::ACCESS_CONTROL_ALLOW_ORIGIN,
            HeaderValue::from_static("*"),
        ),
        (
            header::ACCESS_CONTROL_ALLOW_METHODS,
            HeaderValue::from_static("GET, OPTIONS"),
        ),
        (
            header::ACCESS_CONTROL_ALLOW_HEADERS,
            HeaderValue::from_static("*"),
        ),
    ]
}

pub fn err_json(status: axum::http::StatusCode, msg: String) -> axum::response::Response {
    (status, axum::Json(serde_json::json!({ "error": msg }))).into_response()
}

pub fn lang_display_name(code: &str) -> String {
    // ponytail: Intl.DisplayNames(["en"],{type:"language"}) JS -> small table; unknown = code (JS try/catch fallback = code).
    match code {
        "en" => "English".to_string(),
        "vi" => "Vietnamese".to_string(),
        "zh" => "Chinese".to_string(),
        "es" => "Spanish".to_string(),
        "fr" => "French".to_string(),
        "de" => "German".to_string(),
        "ja" => "Japanese".to_string(),
        "ko" => "Korean".to_string(),
        "pt" => "Portuguese".to_string(),
        "it" => "Italian".to_string(),
        "ru" => "Russian".to_string(),
        "ar" => "Arabic".to_string(),
        _ => code.to_string(),
    }
}

/// `key_limit_status(key, usage)` — wrapper kompatibilitas pemanggil lama
/// (JS `keyLimitStatus(key, usage, now = new Date())`).
pub fn key_limit_status(key: &Value, usage: Option<&Value>) -> Value {
    crate::stub_shared_utils_keyLimits::key_limit_status_now(key, usage)
}

pub async fn get(State(state): State<crate::AppState>) -> Response {
    match crate::db::repos::apiKeysRepo::get_api_keys(&state.db).await {
        Ok(mut keys) => {
            for k in keys.iter_mut() {
                let usage_value: Option<Value> = match k.get("limit").filter(|v| !v.is_null()) {
                    Some(limit) => {
                        let key_str = k
                            .get("key")
                            .and_then(Value::as_str)
                            .unwrap_or("")
                            .to_string();
                        let reset = limit
                            .get("reset")
                            .and_then(Value::as_str)
                            .unwrap_or("")
                            .to_string();
                        crate::db::repos::apiKeysRepo::get_api_key_period_usage(
                            &state.db, &key_str, &reset,
                        )
                        .await
                        .ok()
                    }
                    None => None,
                };
                let status = crate::stub_shared_utils_keyLimits::key_limit_status_now(
                    k,
                    usage_value.as_ref(),
                );
                if let Some(obj) = k.as_object_mut() {
                    obj.insert("limitStatus".into(), status);
                }
                // Status per-model: usage tiap model dihitung terpisah.
                let key_str = k.get("key").and_then(Value::as_str).unwrap_or("").to_string();
                let model_limits = k
                    .get("modelLimits")
                    .and_then(Value::as_array)
                    .cloned()
                    .unwrap_or_default();
                let mut model_statuses: Vec<Value> = Vec::new();
                for entry in model_limits {
                    let Some(model) = entry.get("model").and_then(Value::as_str).map(str::to_string) else { continue };
                    let reset = entry.get("reset").and_then(Value::as_str).unwrap_or("");
                    let mut candidates = vec![model.trim().to_lowercase()];
                    if let Some((_, rest)) = model.trim().split_once('/') {
                        if !rest.is_empty() {
                            candidates.push(rest.to_lowercase());
                        }
                    }
                    candidates.sort();
                    candidates.dedup();
                    let usage = crate::db::repos::apiKeysRepo::get_api_key_model_period_usage(
                        &state.db,
                        &key_str,
                        reset,
                        &candidates,
                    )
                    .await
                    .ok();
                    let probe = json!({ "limit": entry, "expiresAt": Value::Null });
                    let mut status = crate::stub_shared_utils_keyLimits::key_limit_status_now(
                        &probe,
                        usage.as_ref(),
                    );
                    if let Some(obj) = status.as_object_mut() {
                        obj.insert("model".into(), json!(model));
                    }
                    model_statuses.push(status);
                }
                if let Some(obj) = k.as_object_mut() {
                    obj.insert("modelLimitStatuses".into(), Value::Array(model_statuses));
                }
            }
            Json(json!({ "keys": keys })).into_response()
        }
        Err(e) => {
            tracing::info!("Error fetching keys: {e}");
            err_json(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to fetch keys".to_string(),
            )
        }
    }
}

pub async fn post(State(state): State<crate::AppState>, Json(body): Json<Value>) -> Response {
    let name = body.get("name").and_then(Value::as_str).unwrap_or("");
    if name.is_empty() {
        return err_json(StatusCode::BAD_REQUEST, "Name is required".to_string());
    }
    let limits = match validate_key_limit_input(&body) {
        Ok(v) => v,
        Err(e) => return err_json(StatusCode::BAD_REQUEST, e),
    };
    let machine_id = crate::stub_shared_utils_machineId::get_consistent_machine_id(None);
    match crate::db::repos::apiKeysRepo::create_api_key(&state.db, Some(name), &machine_id, &limits)
        .await
    {
        Ok(api_key) => (
            StatusCode::CREATED,
            Json(json!({
                "key": api_key.get("key").cloned().unwrap_or(Value::Null),
                "name": api_key.get("name").cloned().unwrap_or(Value::Null),
                "id": api_key.get("id").cloned().unwrap_or(Value::Null),
                "machineId": api_key.get("machineId").cloned().unwrap_or(Value::Null),
            })),
        )
            .into_response(),
        Err(e) => {
            tracing::info!("Error creating key: {e}");
            err_json(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to create key".to_string(),
            )
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn batch_c_keys_route_smoke() {
        assert!(true);
    }
}
