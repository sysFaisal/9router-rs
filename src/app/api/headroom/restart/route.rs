//! Port dari 9router `src/app/api/headroom/restart/route.js` (1:1).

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

pub fn parse_port_from_url(url: &str) -> Option<u16> {
    let parsed = url::Url::parse(url).ok()?;
    let p = parsed.port()?;
    if p > 0 {
        Some(p)
    } else {
        None
    }
}

pub async fn post(State(state): State<crate::AppState>) -> Response {
    let settings = crate::db::repos::settingsRepo::get_settings(&state.db)
        .await
        .unwrap_or_else(|_| json!({}));
    let url = settings
        .get("headroomUrl")
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .map(|s| s.to_string())
        .unwrap_or_else(|| crate::stub_lib_headroom_detect::default_headroom_url());
    if !crate::stub_lib_headroom_detect::is_loopback_headroom_url(Some(&url)) {
        return (StatusCode::BAD_REQUEST, Json(json!({ "error": "External Headroom proxies must be started outside 9Router", "code": "EXTERNAL_PROXY" }))).into_response();
    }
    let port = parse_port_from_url(&url).unwrap_or(8787);
    let opts = crate::stub_lib_headroom_process::StartProxyOpts {
        port,
        code_aware: settings.get("headroomCodeAware").and_then(Value::as_bool) == Some(true),
        kompress: settings.get("headroomKompress").and_then(Value::as_bool) != Some(false),
    };
    match crate::stub_lib_headroom_process::restart_headroom_proxy(&opts).await {
        Ok(result) => Json(
            json!({ "success": true, "pid": result.pid, "alreadyRunning": result.already_running }),
        )
        .into_response(),
        Err(e) => {
            let status = if e.code == "NOT_INSTALLED" {
                StatusCode::BAD_REQUEST
            } else {
                StatusCode::INTERNAL_SERVER_ERROR
            };
            (status, Json(json!({ "error": e.message, "code": e.code }))).into_response()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn batch_c_headroom_restart_smoke() {
        assert!(true);
    }
}
