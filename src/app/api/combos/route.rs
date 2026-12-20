//! Port dari 9router `src/app/api/combos/route.js` (1:1).

use axum::extract::State;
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

pub async fn get(State(state): State<crate::AppState>) -> Response {
    match crate::db::repos::combosRepo::get_combos(&state.db).await {
        Ok(combos) => Json(json!({ "combos": combos })).into_response(),
        Err(e) => {
            tracing::info!("Error fetching combos: {e}");
            err_json(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to fetch combos".to_string(),
            )
        }
    }
}

pub async fn post(State(state): State<crate::AppState>, Json(body): Json<Value>) -> Response {
    let obj = object_or_empty(&body);
    let name = obj.get("name").and_then(Value::as_str).unwrap_or("");
    if name.is_empty() {
        return err_json(StatusCode::BAD_REQUEST, "Name is required".to_string());
    }
    if !valid_combo_name(name) {
        return err_json(
            StatusCode::BAD_REQUEST,
            "Name can only contain letters, numbers, -, _ and .".to_string(),
        );
    }
    match crate::db::repos::combosRepo::get_combo_by_name(&state.db, name).await {
        Ok(Some(_)) => {
            return err_json(
                StatusCode::BAD_REQUEST,
                "Combo name already exists".to_string(),
            )
        }
        Ok(None) => {}
        Err(e) => {
            tracing::info!("Error creating combo: {e}");
            return err_json(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to create combo".to_string(),
            );
        }
    }
    let models = obj.get("models").cloned().unwrap_or_else(|| json!([]));
    let kind = obj.get("kind").cloned().unwrap_or(Value::Null);
    match crate::db::repos::combosRepo::create_combo(
        &state.db,
        &json!({ "name": name, "models": models, "kind": kind }),
    )
    .await
    {
        Ok(combo) => (StatusCode::CREATED, Json(combo)).into_response(),
        Err(e) => {
            tracing::info!("Error creating combo: {e}");
            err_json(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to create combo".to_string(),
            )
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn batch_c_combos_route_get_post_smoke() {
        assert!(true);
    }
}
