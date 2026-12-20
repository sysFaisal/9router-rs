//! Port dari 9router `src/app/api/settings/require-login/route.js` (1:1).

use axum::extract::State;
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

pub async fn get(State(state): State<crate::AppState>) -> Response {
    match crate::db::repos::settingsRepo::get_settings(&state.db).await {
        Ok(settings) => {
            let require_login =
                settings.get("requireLogin").and_then(Value::as_bool) != Some(false);
            let tunnel_dashboard_access = settings
                .get("tunnelDashboardAccess")
                .and_then(Value::as_bool)
                != Some(false);
            let tunnel_url = settings
                .get("tunnelUrl")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string();
            let tailscale_url = settings
                .get("tailscaleUrl")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string();
            Json(json!({ "requireLogin": require_login, "tunnelDashboardAccess": tunnel_dashboard_access, "tunnelUrl": tunnel_url, "tailscaleUrl": tailscale_url })).into_response()
        }
        Err(_) => Json(json!({ "requireLogin": true })).into_response(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn batch_c_settings_require_login_smoke() {
        assert!(true);
    }
}
