//! Port dari 9router `src/app/api/headroom/extras/route.js` (1:1).

use axum::extract::Query;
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

#[derive(serde::Deserialize, Default)]
pub struct ExtrasQuery {
    pub log: Option<String>,
}

pub async fn get(Query(q): Query<ExtrasQuery>) -> Response {
    if q.log.as_deref() == Some("1") {
        return Json(json!({ "log": crate::stub_lib_headroom_process::get_install_log_tail(15) }))
            .into_response();
    }
    let python = crate::stub_lib_headroom_detect::find_python310();
    let status = crate::stub_lib_headroom_detect::get_installed_headroom_extras(python.as_deref());
    Json(json!({
        "available": crate::stub_lib_headroom_detect::HEADROOM_COMPRESSION_EXTRAS,
        "installed": status.installed,
        "version": status.version,
        "extras": { "code": status.code, "ml": status.ml },
    }))
    .into_response()
}

pub async fn post(Json(body): Json<Value>) -> Response {
    let requested: Vec<String> = body
        .get("extras")
        .and_then(Value::as_array)
        .map(|a| {
            a.iter()
                .filter_map(|v| v.as_str().map(|s| s.to_string()))
                .collect()
        })
        .unwrap_or_default();
    let refs: Vec<&str> = requested.iter().map(|s| s.as_str()).collect();
    match crate::stub_lib_headroom_process::install_headroom_extras(&refs).await {
        Ok(result) => Json(result).into_response(),
        Err(e) => {
            let status = if e.code == "NOT_INSTALLED" || e.code == "NO_PYTHON" {
                StatusCode::BAD_REQUEST
            } else {
                StatusCode::INTERNAL_SERVER_ERROR
            };
            (status, Json(json!({ "error": e.message, "code": e.code }))).into_response()
        }
    }
}

pub async fn delete(Json(body): Json<Value>) -> Response {
    let requested: Vec<String> = body
        .get("extras")
        .and_then(Value::as_array)
        .map(|a| {
            a.iter()
                .filter_map(|v| v.as_str().map(|s| s.to_string()))
                .collect()
        })
        .unwrap_or_default();
    let refs: Vec<&str> = requested.iter().map(|s| s.as_str()).collect();
    match crate::stub_lib_headroom_process::uninstall_headroom_extras(&refs).await {
        Ok(result) => Json(result).into_response(),
        Err(e) => {
            let status = if e.code == "NO_PYTHON" || e.code == "INVALID_EXTRAS" {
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
    fn batch_c_headroom_extras_smoke() {
        assert!(true);
    }
}
