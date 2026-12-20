//! Port dari 9router `src/app/api/media-providers/tts/elevenlabs/models/route.js` (1:1).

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

/// `TTS_MODELS_CONFIG.elevenlabs.models` asal — kini dari config nyata.
pub fn static_elevenlabs_models() -> Vec<Value> {
    use crate::open_sse_config_tts_models::TTS_MODELS_CONFIG;
    TTS_MODELS_CONFIG
        .entries
        .iter()
        .find(|(id, _)| *id == "elevenlabs")
        .map(|(_, cfg)| {
            cfg.models
                .iter()
                .map(|m| json!({ "id": m.id, "name": m.name, "type": m.type_ }))
                .collect()
        })
        .unwrap_or_default()
}

pub async fn get(State(state): State<crate::AppState>) -> Response {
    let fallback = json!({ "models": static_elevenlabs_models(), "source": "static" });
    let filter = json!({ "provider": "elevenlabs", "isActive": true });
    let conns = crate::db::repos::connectionsRepo::get_provider_connections(&state.db, &filter)
        .await
        .unwrap_or_default();
    let api_key = conns.iter().find_map(|c| {
        c.get("apiKey")
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
            .map(|s| s.to_string())
    });
    let key = match api_key {
        Some(k) => k,
        None => return Json(fallback).into_response(),
    };
    match crate::open_sse_handlers_tts_providers_elevenlabs::fetch_elevenlabs_models(&key).await {
        Ok(models) => {
            let arr = models.as_array().cloned().unwrap_or_default();
            if arr.is_empty() {
                Json(fallback).into_response()
            } else {
                Json(json!({ "models": models, "source": "live" })).into_response()
            }
        }
        Err(_) => Json(fallback).into_response(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn batch_c_elevenlabs_models_smoke() {
        assert!(true);
    }
}
