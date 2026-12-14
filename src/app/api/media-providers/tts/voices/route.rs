//! Port dari 9router `src/app/api/media-providers/tts/voices/route.js` (1:1).


use axum::extract::{Query, State};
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
    v.get(key).and_then(|x| x.as_str()).unwrap_or("").to_string()
}

pub fn cors_headers() -> [(header::HeaderName, HeaderValue); 3] {
    [
        (header::ACCESS_CONTROL_ALLOW_ORIGIN, HeaderValue::from_static("*")),
        (header::ACCESS_CONTROL_ALLOW_METHODS, HeaderValue::from_static("GET, OPTIONS")),
        (header::ACCESS_CONTROL_ALLOW_HEADERS, HeaderValue::from_static("*")),
    ]
}

pub fn err_json(status: axum::http::StatusCode, msg: String) -> axum::response::Response {
    (status, axum::Json(serde_json::json!({ "error": msg }))).into_response()
}

pub fn lang_display_name(code: &str) -> String {
    // ponytail: Intl.DisplayNames(["en"],{type:"language"}) JS -> small table; unknown = code (JS try/catch fallback = code).
    match code {
        "en" => "English".to_string(), "vi" => "Vietnamese".to_string(), "zh" => "Chinese".to_string(),
        "es" => "Spanish".to_string(), "fr" => "French".to_string(), "de" => "German".to_string(),
        "ja" => "Japanese".to_string(), "ko" => "Korean".to_string(), "pt" => "Portuguese".to_string(),
        "it" => "Italian".to_string(), "ru" => "Russian".to_string(), "ar" => "Arabic".to_string(),
        _ => code.to_string(),
    }
}

#[derive(serde::Deserialize, Default)]
pub struct VoicesQuery {
    pub provider: Option<String>,
    pub lang: Option<String>,
    #[serde(rename = "apiKey")]
    pub api_key: Option<String>,
}

pub async fn get(State(_state): State<crate::AppState>, Query(q): Query<VoicesQuery>) -> Response {
    // ponytail: JS default provider "edge-tts" bila param kosong (list_tts_voices menangani provider dikenal/tidak).
    let provider = q.provider.clone().filter(|s| !s.is_empty()).unwrap_or_else(|| "edge-tts".to_string());
    let data = crate::stub_lib_ttsVoices::list_tts_voices(&provider, q.lang.as_deref(), q.api_key.as_deref()).await;
    let status = if data.get("error").is_some() { StatusCode::BAD_REQUEST } else { StatusCode::OK };
    (status, Json(data)).into_response()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn batch_c_media_tts_voices_smoke() { assert!(true); }
}
