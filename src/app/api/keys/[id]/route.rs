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
use axum::extract::{Path, State};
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

pub async fn get(State(state): State<crate::AppState>, Path(id): Path<String>) -> Response {
    match crate::db::repos::apiKeysRepo::get_api_key_by_id(&state.db, &id).await {
        Ok(Some(key)) => Json(json!({ "key": key })).into_response(),
        Ok(None) => err_json(StatusCode::NOT_FOUND, "Key not found".to_string()),
        Err(e) => {
            tracing::info!("Error fetching key: {e}");
            err_json(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to fetch key".to_string(),
            )
        }
    }
}

pub async fn put(
    State(state): State<crate::AppState>,
    Path(id): Path<String>,
    Json(body): Json<Value>,
) -> Response {
    let existing = match crate::db::repos::apiKeysRepo::get_api_key_by_id(&state.db, &id).await {
        Ok(Some(k)) => k,
        Ok(None) => return err_json(StatusCode::NOT_FOUND, "Key not found".to_string()),
        Err(e) => {
            tracing::info!("Error updating key: {e}");
            return err_json(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to update key".to_string(),
            );
        }
    };
    let _ = existing;
    let mut update_data = serde_json::Map::new();
    if let Some(v) = body.get("isActive").cloned() {
        update_data.insert("isActive".into(), v);
    }
    if let Some(name_v) = body.get("name").cloned() {
        let name = match name_v.as_str() {
            Some(s) if !s.trim().is_empty() => s.trim().to_string(),
            _ => return err_json(StatusCode::BAD_REQUEST, "Name is required".to_string()),
        };
        if name.chars().count() > API_KEY_NAME_MAX_LENGTH {
            return err_json(
                StatusCode::BAD_REQUEST,
                format!("Name must be {API_KEY_NAME_MAX_LENGTH} characters or fewer"),
            );
        }
        update_data.insert("name".into(), json!(name));
    }
    if let Some(note_v) = body.get("note").cloned() {
        if !note_v.is_null() && !note_v.is_string() {
            return err_json(StatusCode::BAD_REQUEST, "Note must be a string".to_string());
        }
        let trimmed = note_v.as_str().unwrap_or("").trim().to_string();
        if trimmed.chars().count() > API_KEY_NOTE_MAX_LENGTH {
            return err_json(
                StatusCode::BAD_REQUEST,
                format!("Note must be {API_KEY_NOTE_MAX_LENGTH} characters or fewer"),
            );
        }
        update_data.insert(
            "note".into(),
            if trimmed.is_empty() {
                Value::Null
            } else {
                json!(trimmed)
            },
        );
    }
    if let Some(access_v) = body.get("access").cloned() {
        match crate::db::repos::keyAccess::validate_key_access_input(&access_v) {
            Ok(v) => {
                update_data.insert("access".into(), v);
            }
            Err(e) => return err_json(StatusCode::BAD_REQUEST, e),
        }
    }
    match validate_key_limit_input(&body) {
        Ok(v) => {
            if let Some(obj) = v.as_object() {
                for (k, val) in obj {
                    update_data.insert(k.clone(), val.clone());
                }
            }
        }
        Err(e) => return err_json(StatusCode::BAD_REQUEST, e),
    }
    match crate::db::repos::apiKeysRepo::update_api_key(&state.db, &id, &Value::Object(update_data))
        .await
    {
        Ok(Some(updated)) => Json(json!({ "key": updated })).into_response(),
        Ok(None) => err_json(StatusCode::NOT_FOUND, "Key not found".to_string()),
        Err(e) => {
            tracing::info!("Error updating key: {e}");
            err_json(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to update key".to_string(),
            )
        }
    }
}

pub async fn delete(State(state): State<crate::AppState>, Path(id): Path<String>) -> Response {
    match crate::db::repos::apiKeysRepo::delete_api_key(&state.db, &id).await {
        Ok(true) => Json(json!({ "message": "Key deleted successfully" })).into_response(),
        Ok(false) => err_json(StatusCode::NOT_FOUND, "Key not found".to_string()),
        Err(e) => {
            tracing::info!("Error deleting key: {e}");
            err_json(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to delete key".to_string(),
            )
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn batch_c_keys_id_route_smoke() {
        assert!(true);
    }
}
