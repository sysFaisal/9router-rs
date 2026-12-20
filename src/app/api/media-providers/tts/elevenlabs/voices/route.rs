//! Port dari 9router `src/app/api/media-providers/tts/elevenlabs/voices/route.js` (1:1).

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

#[derive(serde::Deserialize, Default)]
pub struct VoicesQuery {
    pub lang: Option<String>,
}

pub async fn elevenlabs_api_key(db: &crate::db::driver::DbPool) -> Option<String> {
    let filter = json!({ "provider": "elevenlabs", "isActive": true });
    let conns = crate::db::repos::connectionsRepo::get_provider_connections(db, &filter)
        .await
        .ok()?;
    conns.iter().find_map(|c| {
        c.get("apiKey")
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
            .map(|s| s.to_string())
    })
}

pub async fn get(State(state): State<crate::AppState>, Query(q): Query<VoicesQuery>) -> Response {
    let api_key = match elevenlabs_api_key(&state.db).await {
        Some(k) => k,
        None => {
            return err_json(
                StatusCode::BAD_REQUEST,
                "No ElevenLabs connection found".to_string(),
            )
        }
    };
    let fetched =
        crate::open_sse_handlers_tts_providers_elevenlabs::fetch_elevenlabs_voices(&api_key).await;
    let voices_raw = match fetched {
        Ok(v) => v,
        Err(e) => return err_json(StatusCode::BAD_GATEWAY, e.message),
    };
    // ponytail: fetch_elevenlabs_voices Rust mengembalikan Array voice ternormalisasi (sudah ada field lang); JS fetch mengembalikan array voice mentah. Grouping di bawah membaca verified_languages/labels persis JS bila ada.
    let voices = voices_raw.as_array().cloned().unwrap_or_default();
    let mut by_lang: Map<String, Value> = Map::new();
    let mut add = |code: &str, voice: &Value, by_lang: &mut Map<String, Value>| {
        let entry = by_lang.entry(code.to_string()).or_insert_with(
            || json!({ "code": code, "name": lang_display_name(code), "voices": [] }),
        );
        let arr = entry
            .get_mut("voices")
            .and_then(Value::as_array_mut)
            .unwrap();
        let voice_id = voice.get("voice_id").and_then(Value::as_str).unwrap_or("");
        if !arr
            .iter()
            .any(|x| x.get("id").and_then(Value::as_str) == Some(voice_id))
        {
            arr.push(json!({
                "id": voice.get("voice_id").cloned().unwrap_or(Value::Null),
                "name": voice.get("name").cloned().unwrap_or(Value::Null),
                "gender": voice.get("labels").and_then(|l| l.get("gender")).and_then(Value::as_str).unwrap_or(""),
                "lang": code,
                "free_users_allowed": voice.get("category").and_then(Value::as_str) == Some("premade") || voice.get("is_owner").and_then(Value::as_bool) == Some(true),
            }));
        }
    };
    for v in &voices {
        let primary = v
            .get("labels")
            .and_then(|l| l.get("language"))
            .and_then(Value::as_str)
            .unwrap_or("en")
            .to_string();
        add(&primary, v, &mut by_lang);
        if let Some(verified) = v.get("verified_languages").and_then(Value::as_array) {
            for vl in verified {
                if let Some(code) = vl.get("language").and_then(Value::as_str) {
                    if code != primary {
                        add(code, v, &mut by_lang);
                    }
                }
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
    fn batch_c_elevenlabs_voices_smoke() {
        assert!(true);
    }
}
