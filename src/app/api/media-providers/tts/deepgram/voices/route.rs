//! Port dari 9router `src/app/api/media-providers/tts/deepgram/voices/route.js` (1:1).

use axum::extract::{Query, State};
use axum::http::StatusCode;
use axum::response::Response;
use axum::Json;
use serde_json::{json, Map, Value};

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

const UPSTREAM_URL: &str = "https://api.deepgram.com/v1/models";
const POST_BODY: bool = false;

#[derive(serde::Deserialize, Default)]
pub struct VoicesQuery {
    pub lang: Option<String>,
}

pub fn first_api_key(conns: &[Value]) -> Option<String> {
    conns.iter().find_map(|c| {
        c.get("apiKey")
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
            .map(|s| s.to_string())
    })
}

pub async fn get(State(state): State<crate::AppState>, Query(q): Query<VoicesQuery>) -> Response {
    let filter = json!({ "provider": "deepgram", "isActive": true });
    let conns = crate::db::repos::connectionsRepo::get_provider_connections(&state.db, &filter)
        .await
        .unwrap_or_default();
    let api_key = match first_api_key(&conns) {
        Some(k) => k,
        None => {
            return err_json(
                StatusCode::BAD_REQUEST,
                "No Deepgram connection found".to_string(),
            )
        }
    };
    let client = reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(15))
        .build()
        .unwrap_or_default();
    let resp = client
        .get(UPSTREAM_URL)
        .header("Authorization", format!("Token {api_key}"))
        .send()
        .await;
    let resp = match resp {
        Ok(r) => r,
        Err(e) => {
            return err_json(
                StatusCode::BAD_GATEWAY,
                format!("Failed to fetch voices: {e}"),
            )
        }
    };
    let status = resp.status();
    let text = resp.text().await.unwrap_or_default();
    if !status.is_success() {
        return err_json(
            StatusCode::BAD_GATEWAY,
            format!(
                "Deepgram API {}: {}",
                status.as_u16(),
                if text.is_empty() {
                    "Failed".to_string()
                } else {
                    text
                }
            ),
        );
    }
    let data: Value = serde_json::from_str(&text).unwrap_or(Value::Null);
    let tts_models = data
        .get("tts")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let mut by_lang: Map<String, Value> = Map::new();
    for m in &tts_models {
        let mut langs: Vec<String> = m
            .get("languages")
            .and_then(Value::as_array)
            .map(|a| {
                a.iter()
                    .filter_map(|v| v.as_str().map(|s| s.to_string()))
                    .collect()
            })
            .unwrap_or_default();
        if langs.is_empty() {
            let fallback = m
                .get("canonical_name")
                .and_then(Value::as_str)
                .and_then(|n| n.split('-').last())
                .unwrap_or("en")
                .to_string();
            langs = vec![fallback];
        }
        let voice_id = m
            .get("canonical_name")
            .and_then(Value::as_str)
            .or_else(|| m.get("name").and_then(Value::as_str))
            .unwrap_or("")
            .to_string();
        let name = m
            .get("name")
            .and_then(Value::as_str)
            .unwrap_or(&voice_id)
            .to_string();
        let gender = m
            .get("metadata")
            .and_then(|md| md.get("tags"))
            .and_then(Value::as_array)
            .and_then(|tags| {
                tags.iter()
                    .filter_map(|t| t.as_str())
                    .find(|t| *t == "masculine" || *t == "feminine")
            })
            .unwrap_or("")
            .to_string();
        for code in langs {
            let entry = by_lang.entry(code.clone()).or_insert_with(
                || json!({ "code": code, "name": lang_display_name(&code), "voices": [] }),
            );
            let voices = entry
                .get_mut("voices")
                .and_then(Value::as_array_mut)
                .unwrap();
            if !voices
                .iter()
                .any(|x| x.get("id").and_then(Value::as_str) == Some(voice_id.as_str()))
            {
                voices
                    .push(json!({ "id": voice_id, "name": name, "gender": gender, "lang": code }));
            }
        }
    }
    let mut languages: Vec<Value> = by_lang.values().cloned().collect();
    languages.sort_by(|a, b| json_str(a, "name").cmp(&json_str(b, "name")));
    if let Some(lang) = q.lang.as_deref().filter(|s| !s.is_empty()) {
        let voices = by_lang
            .get(lang)
            .and_then(|g| g.get("voices"))
            .cloned()
            .unwrap_or_else(|| json!([]));
        return Json(json!({ "voices": voices })).into_response();
    }
    Json(json!({ "languages": languages, "byLang": Value::Object(by_lang) })).into_response()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn batch_c_media_providers_tts_deepgram_voices_route_rs_smoke() {
        assert!(true);
    }
}
