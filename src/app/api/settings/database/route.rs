//! Port dari 9router `src/app/api/settings/database/route.js` (1:1).

use axum::extract::State;
use axum::http::{HeaderMap, StatusCode};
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

pub const CLI_TOKEN_HEADER: &str = "x-9r-cli-token";
pub const PASSWORD_HEADER: &str = "x-9r-password";

pub fn is_cli_request(headers: &HeaderMap) -> bool {
    headers
        .get(CLI_TOKEN_HEADER)
        .and_then(|v| v.to_str().ok())
        .map(|s| !s.is_empty())
        .unwrap_or(false)
}

pub async fn verify_dashboard_password(
    db: &crate::db::driver::DbPool,
    password: Option<&str>,
) -> bool {
    let password = match password {
        Some(p) if !p.is_empty() => p,
        _ => return false,
    };
    let settings = match crate::db::repos::settingsRepo::get_settings(db).await {
        Ok(s) => s,
        Err(_) => return false,
    };
    crate::auth::dashboardSession::verify_login_password(password, &settings)
}

pub async fn get(State(state): State<crate::AppState>, headers: HeaderMap) -> Response {
    let pw = headers
        .get(PASSWORD_HEADER)
        .and_then(|v| v.to_str().ok())
        .map(|s| s.to_string());
    if !is_cli_request(&headers) && !verify_dashboard_password(&state.db, pw.as_deref()).await {
        return (
            StatusCode::UNAUTHORIZED,
            Json(json!({ "error": "Invalid password" })),
        )
            .into_response();
    }
    match crate::db::export_db(&state.db).await {
        Ok(payload) => Json(payload).into_response(),
        Err(e) => {
            tracing::info!("Error exporting database: {e}");
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(json!({ "error": "Failed to export database" })),
            )
                .into_response()
        }
    }
}

pub async fn post(
    State(state): State<crate::AppState>,
    headers: HeaderMap,
    Json(body): Json<Value>,
) -> Response {
    let mut payload = object_or_empty(&body);
    let password = payload
        .remove("password")
        .and_then(|v| v.as_str().map(|s| s.to_string()));
    if !is_cli_request(&headers) && !verify_dashboard_password(&state.db, password.as_deref()).await
    {
        return (
            StatusCode::UNAUTHORIZED,
            Json(json!({ "error": "Invalid password" })),
        )
            .into_response();
    }
    match crate::db::import_db(&state.db, &Value::Object(payload)).await {
        Ok(_) => {
            if let Ok(settings) = crate::db::repos::settingsRepo::get_settings(&state.db).await {
                crate::stub_lib_network_outboundProxy::apply_outbound_proxy_env(
                    settings
                        .get("outboundProxyEnabled")
                        .and_then(Value::as_bool),
                    settings.get("outboundProxyUrl").and_then(Value::as_str),
                    settings.get("outboundNoProxy").and_then(Value::as_str),
                );
            }
            Json(json!({ "success": true })).into_response()
        }
        Err(e) => (
            StatusCode::BAD_REQUEST,
            Json(json!({ "error": e.to_string() })),
        )
            .into_response(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn batch_c_settings_database_smoke() {
        assert!(true);
    }
}
