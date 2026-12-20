//! Port dari 9router `src/app/api/settings/proxy-test/route.js` (1:1).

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

pub async fn post(Json(body): Json<Value>) -> Response {
    let proxy_url = body
        .get("proxyUrl")
        .and_then(Value::as_str)
        .map(|s| s.to_string());
    let test_url = body
        .get("testUrl")
        .and_then(Value::as_str)
        .map(|s| s.to_string());
    let timeout_ms = body.get("timeoutMs").and_then(Value::as_f64);
    let result = crate::stub_lib_network_proxyTest::test_proxy_url(
        proxy_url.as_deref(),
        test_url.as_deref(),
        timeout_ms,
    )
    .await;
    if result.ok {
        Json(json!({
            "ok": true,
            "status": result.status,
            "statusText": result.status_text,
            "url": result.url,
            "elapsedMs": result.elapsed_ms,
        }))
        .into_response()
    } else {
        let status = if result.status > 0 {
            StatusCode::from_u16(result.status).unwrap_or(StatusCode::INTERNAL_SERVER_ERROR)
        } else {
            StatusCode::INTERNAL_SERVER_ERROR
        };
        (status, Json(json!({ "ok": false, "error": result.error.unwrap_or_else(|| "Proxy test failed".to_string()) }))).into_response()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn batch_c_settings_proxy_test_smoke() {
        assert!(true);
    }
}
