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
    pub provider: Option<String>,
    pub lang: Option<String>,
    pub model: Option<String>,
    #[serde(rename = "apiKey")]
    pub api_key: Option<String>,
}

fn voice_json(id: &str, name: &str) -> Value {
    json!({ "id": id, "name": name, "type": "tts" })
}

fn capitalize_first(s: &str) -> String {
    let mut chars = s.chars();
    match chars.next() {
        Some(c) => format!("{}{}", c.to_uppercase(), chars.as_str()),
        None => String::new(),
    }
}

fn google_tts_voices_response() -> Value {
    use crate::open_sse_config_google_tts_languages::google_tts_languages;
    let mut langs: Vec<_> = google_tts_languages.to_vec();
    langs.sort_by(|a, b| a.name.cmp(b.name));

    let voices: Vec<Value> = langs.iter().map(|l| voice_json(l.id, l.name)).collect();
    let mut languages: Vec<Value> = Vec::with_capacity(langs.len());
    let mut by_lang = serde_json::Map::new();
    for l in &langs {
        let entry = json!({
            "code": l.id,
            "name": l.name,
            "voices": [voice_json(l.id, l.name)],
        });
        languages.push(entry.clone());
        by_lang.insert(l.id.to_string(), entry);
    }

    json!({
        "voices": voices,
        "languages": languages,
        "byLang": by_lang,
    })
}

fn voices_from_slice(slice: &[crate::open_sse_config_tts_models::Voice]) -> Vec<Value> {
    slice.iter().map(|v| voice_json(v.id, v.name)).collect()
}

/// Hardcoded TTS models & per-model voices backed by `open-sse/config/ttsModels.rs`.
fn hardcoded_tts_voices_response(provider: &str, model: Option<&str>) -> Option<Value> {
    use crate::open_sse_config_tts_models::{
        get_tts_voices_for_model, OPENROUTER_ELEVENLABS_VOICES, PHONON_DEFAULT_VOICE,
        PHONON_VOICES_FULL, TTS_MODELS_CONFIG, VOICES_FULL, VOICES_STANDARD,
    };

    if provider == "elevenlabs" {
        return None;
    }
    let (_, cfg) = TTS_MODELS_CONFIG
        .entries
        .iter()
        .find(|(id, _)| *id == provider)?;

    let mut models: Vec<Value> = if provider == "openrouter" {
        vec![
            json!({ "id": "elevenlabs/eleven-v4-turbo", "name": "Eleven v4 Turbo", "type": "tts" }),
            json!({ "id": "fish-audio/drama-3", "name": "Fish Audio Drama 3", "type": "tts" }),
        ]
    } else {
        Vec::new()
    };
    models.extend(
        cfg.models
            .iter()
            .map(|m| json!({ "id": m.id, "name": m.name, "type": m.type_ })),
    );

    let effective_model = model
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .or_else(|| {
            models
                .first()
                .and_then(|m| m.get("id"))
                .and_then(Value::as_str)
        })
        .unwrap_or("");

    let voices: Vec<Value> = match (provider, effective_model) {
        ("openai", "tts-1" | "tts-1-hd") | ("openrouter", "openai/tts-1" | "openai/tts-1-hd") => {
            voices_from_slice(VOICES_STANDARD)
        }
        ("openai", _) | ("openrouter", "openai/gpt-4o-mini-tts") => voices_from_slice(VOICES_FULL),
        ("openrouter", "elevenlabs/eleven-v4-turbo") => OPENROUTER_ELEVENLABS_VOICES
            .iter()
            .map(|id| voice_json(id, &capitalize_first(id)))
            .collect(),
        ("openrouter", "fish-audio/drama-3") => Vec::new(),
        ("openrouter", _) => voices_from_slice(VOICES_FULL),
        ("ollama-local", m)
            if matches!(
                m,
                "" | "phonon:latest" | "phonon" | "phonon:en" | "phonon:31m-en" | "phonon:40m-en"
            ) =>
        {
            voices_from_slice(PHONON_VOICES_FULL)
        }
        ("ollama-local", _) => vec![voice_json(
            PHONON_DEFAULT_VOICE.id,
            PHONON_DEFAULT_VOICE.name,
        )],
        _ => get_tts_voices_for_model(provider, effective_model)
            .map(voices_from_slice)
            .unwrap_or_default(),
    };

    Some(json!({ "models": models, "voices": voices }))
}

pub async fn get(State(_state): State<crate::AppState>, Query(q): Query<VoicesQuery>) -> Response {
    // ponytail: JS default provider "edge-tts" bila param kosong (list_tts_voices menangani provider dikenal/tidak).
    let provider = q
        .provider
        .clone()
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "edge-tts".to_string());
    if provider == "google-tts" {
        return (StatusCode::OK, Json(google_tts_voices_response())).into_response();
    }
    if let Some(payload) = hardcoded_tts_voices_response(&provider, q.model.as_deref()) {
        return (StatusCode::OK, Json(payload)).into_response();
    }
    let data = crate::stub_lib_ttsVoices::list_tts_voices(
        &provider,
        q.lang.as_deref(),
        q.api_key.as_deref(),
    )
    .await;
    let status = if data.get("error").is_some() {
        StatusCode::BAD_REQUEST
    } else {
        StatusCode::OK
    };
    (status, Json(data)).into_response()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn google_tts_returns_languages_and_bylang() {
        let out = google_tts_voices_response();
        let langs = out["languages"].as_array().expect("languages array");
        assert!(!langs.is_empty());
        assert_eq!(out["byLang"]["en"]["code"], "en");
    }

    #[test]
    fn hardcoded_tts_returns_per_model_voices() {
        let std = hardcoded_tts_voices_response("openai", Some("tts-1")).unwrap();
        assert_eq!(std["voices"].as_array().unwrap().len(), 9);
        let full = hardcoded_tts_voices_response("openai", Some("gpt-4o-mini-tts")).unwrap();
        assert_eq!(full["voices"].as_array().unwrap().len(), 13);
        let or_el = hardcoded_tts_voices_response("openrouter", Some("elevenlabs/eleven-v4-turbo"))
            .unwrap();
        assert_eq!(or_el["voices"].as_array().unwrap().len(), 21);
        let phonon_de = hardcoded_tts_voices_response("ollama-local", Some("phonon:de")).unwrap();
        assert_eq!(phonon_de["voices"][0]["id"], "default");
        assert!(hardcoded_tts_voices_response("elevenlabs", None).is_none());
    }
}
