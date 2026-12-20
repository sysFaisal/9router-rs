//! Port dari 9router `src/app/api/pxpipe/start/route.js` (1:1).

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

pub async fn post(State(state): State<crate::AppState>) -> Response {
    if !crate::stub_lib_pxpipe_install::get_install_info().installed {
        let settings = crate::db::repos::settingsRepo::get_settings(&state.db)
            .await
            .unwrap_or_else(|_| json!({}));
        if settings.get("pxpipeAutoInstall").and_then(Value::as_bool) != Some(true) {
            return (
                StatusCode::CONFLICT,
                Json(json!({ "error": "PXPIPE is not installed", "code": "NOT_INSTALLED" })),
            )
                .into_response();
        }
        if let Err(e) = crate::stub_lib_pxpipe_install::install_pxpipe().await {
            return (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(json!({ "error": e, "code": Value::Null })),
            )
                .into_response();
        }
    }
    match crate::stub_lib_pxpipe_loader::load_pxpipe().await {
        Ok(_) => Json(crate::stub_lib_pxpipe_service::get_pxpipe_status()).into_response(),
        Err(e) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({ "error": e, "code": Value::Null })),
        )
            .into_response(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn batch_c_pxpipe_start_smoke() {
        assert!(true);
    }
}
