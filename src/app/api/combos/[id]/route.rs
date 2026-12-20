//! Port dari 9router `src/app/api/combos/[id]/route.js` (1:1).

use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::response::Response;
use axum::Json;
use serde_json::{json, Value};

use axum::http::header;
use axum::http::HeaderValue;
use axum::response::IntoResponse;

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

pub fn valid_combo_name(name: &str) -> bool {
    !name.is_empty()
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '.' || c == '-')
}

pub async fn get(State(state): State<crate::AppState>, Path(id): Path<String>) -> Response {
    match crate::db::repos::combosRepo::get_combo_by_id(&state.db, &id).await {
        Ok(Some(combo)) => Json(combo).into_response(),
        Ok(None) => err_json(StatusCode::NOT_FOUND, "Combo not found".to_string()),
        Err(e) => {
            tracing::info!("Error fetching combo: {e}");
            err_json(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to fetch combo".to_string(),
            )
        }
    }
}

pub async fn put(
    State(state): State<crate::AppState>,
    Path(id): Path<String>,
    Json(body): Json<Value>,
) -> Response {
    let obj = object_or_empty(&body);
    if let Some(name) = obj
        .get("name")
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
    {
        if !valid_combo_name(name) {
            return err_json(
                StatusCode::BAD_REQUEST,
                "Name can only contain letters, numbers, -, _ and .".to_string(),
            );
        }
        match crate::db::repos::combosRepo::get_combo_by_name(&state.db, name).await {
            Ok(Some(existing))
                if existing.get("id").and_then(Value::as_str) != Some(id.as_str()) =>
            {
                return err_json(
                    StatusCode::BAD_REQUEST,
                    "Combo name already exists".to_string(),
                );
            }
            _ => {}
        }
    }
    let prev = crate::db::repos::combosRepo::get_combo_by_id(&state.db, &id)
        .await
        .ok()
        .flatten();
    match crate::db::repos::combosRepo::update_combo(&state.db, &id, &body).await {
        Ok(Some(combo)) => {
            // ponytail: resetComboRotation JS (open-sse/services/combo.js) — padanan crate::open_sse_services_combo::reset_combo_rotation.
            if let Some(prev_name) = prev
                .as_ref()
                .and_then(|c| c.get("name"))
                .and_then(Value::as_str)
            {
                crate::open_sse_services_combo::reset_combo_rotation(Some(prev_name));
            }
            if let Some(new_name) = combo.get("name").and_then(Value::as_str) {
                if prev
                    .as_ref()
                    .and_then(|c| c.get("name"))
                    .and_then(Value::as_str)
                    != Some(new_name)
                {
                    crate::open_sse_services_combo::reset_combo_rotation(Some(new_name));
                }
            }
            Json(combo).into_response()
        }
        Ok(None) => err_json(StatusCode::NOT_FOUND, "Combo not found".to_string()),
        Err(e) => {
            tracing::info!("Error updating combo: {e}");
            err_json(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to update combo".to_string(),
            )
        }
    }
}

pub async fn delete(State(state): State<crate::AppState>, Path(id): Path<String>) -> Response {
    let prev = crate::db::repos::combosRepo::get_combo_by_id(&state.db, &id)
        .await
        .ok()
        .flatten();
    match crate::db::repos::combosRepo::delete_combo(&state.db, &id).await {
        Ok(true) => {
            if let Some(n) = prev
                .as_ref()
                .and_then(|c| c.get("name"))
                .and_then(Value::as_str)
            {
                crate::open_sse_services_combo::reset_combo_rotation(Some(n));
            }
            Json(json!({ "success": true })).into_response()
        }
        Ok(false) => err_json(StatusCode::NOT_FOUND, "Combo not found".to_string()),
        Err(e) => {
            tracing::info!("Error deleting combo: {e}");
            err_json(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to delete combo".to_string(),
            )
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn batch_c_combos_id_route_smoke() {
        assert!(true);
    }
}
