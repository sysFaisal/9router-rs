//! Port dari 9router `src/app/api/media-providers/tts/minimax/voices/route.js` (1:1).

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

const UPSTREAM_URL: &str = "https://api.minimax.io/v1/get_voice";
const POST_BODY: bool = true;

#[derive(serde::Deserialize, Default)]
pub struct VoicesQuery {
    pub lang: Option<String>,
    pub provider: Option<String>,
    #[serde(rename = "voice_type")]
    pub voice_type: Option<String>,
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
    let provider = if q.provider.as_deref() == Some("minimax-cn") {
        "minimax-cn"
    } else {
        "minimax"
    };
    let voice_type = q.voice_type.clone().unwrap_or_else(|| "all".to_string());
    let url = if provider == "minimax-cn" {
        "https://api.minimaxi.com/v1/get_voice"
    } else {
        "https://api.minimax.io/v1/get_voice"
    };
    let filter = json!({ "provider": provider, "isActive": true });
    let conns = crate::db::repos::connectionsRepo::get_provider_connections(&state.db, &filter)
        .await
        .unwrap_or_default();
    let api_key = match first_api_key(&conns) {
        Some(k) => k,
        None => {
            return err_json(
                StatusCode::BAD_REQUEST,
                format!("No {provider} connection found"),
            )
        }
    };
    let client = reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(15))
        .build()
        .unwrap_or_default();
    let resp = client
        .post(url)
        .header("Authorization", format!("Bearer {api_key}"))
        .json(&json!({ "voice_type": voice_type }))
        .send()
        .await;
    let resp = match resp {
        Ok(r) => r,
        Err(e) => {
            return err_json(
                StatusCode::BAD_GATEWAY,
                format!("Failed to fetch MiniMax voices: {e}"),
            )
        }
    };
    let status = resp.status();
    let raw_text = resp.text().await.unwrap_or_default();
    let data: Value = serde_json::from_str(&raw_text).unwrap_or_else(|_| json!({}));
    let base_resp = data
        .get("base_resp")
        .or_else(|| data.get("baseResp"))
        .cloned()
        .unwrap_or_else(|| json!({}));
    let status_code = base_resp
        .get("status_code")
        .or_else(|| base_resp.get("statusCode"))
        .and_then(Value::as_i64)
        .unwrap_or(0);
    let status_msg = base_resp
        .get("status_msg")
        .or_else(|| base_resp.get("statusMsg"))
        .and_then(Value::as_str)
        .or_else(|| data.get("message").and_then(Value::as_str))
        .unwrap_or("")
        .to_string();
    if !status.is_success() {
        let detail = if !status_msg.is_empty() {
            status_msg
        } else if !raw_text.is_empty() {
            raw_text
        } else {
            "Failed".to_string()
        };
        return err_json(
            StatusCode::BAD_GATEWAY,
            format!("MiniMax API {}: {}", status.as_u16(), detail),
        );
    }
    if status_code != 0 {
        return err_json(
            StatusCode::BAD_GATEWAY,
            if status_msg.is_empty() {
                "MiniMax voice API error".to_string()
            } else {
                status_msg
            },
        );
    }
    let normalized = normalize_minimax_voices(&data);
    if let Some(lang) = q.lang.as_deref().filter(|s| !s.is_empty()) {
        let voices = normalized
            .1
            .get(lang)
            .and_then(|g| g.get("voices"))
            .cloned()
            .unwrap_or_else(|| json!([]));
        return Json(json!({ "voices": voices })).into_response();
    }
    Json(json!({ "languages": normalized.0, "byLang": Value::Object(normalized.1) }))
        .into_response()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn batch_c_media_providers_tts_minimax_voices_route_rs_smoke() {
        assert!(true);
    }
}

pub fn normalize_minimax_voices(data: &Value) -> (Vec<Value>, Map<String, Value>) {
    let groups: &[(&str, &str)] = &[
        ("system_voice", "System"),
        ("voice_cloning", "Cloned"),
        ("voice_generation", "Generated"),
        ("music_generation", "Music"),
    ];
    let mut by_lang: Map<String, Value> = Map::new();
    for (key, label) in groups {
        let voices = data
            .get(*key)
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        for item in &voices {
            let voice_id = item
                .get("voice_id")
                .and_then(Value::as_str)
                .or_else(|| item.get("voiceId").and_then(Value::as_str))
                .unwrap_or("");
            if voice_id.is_empty() {
                continue;
            }
            let voice_name = item
                .get("voice_name")
                .and_then(Value::as_str)
                .or_else(|| item.get("voiceName").and_then(Value::as_str))
                .unwrap_or(voice_id);
            let lang = if *key == "system_voice" {
                infer_language(voice_id)
            } else {
                "Custom".to_string()
            };
            let name = if *key == "system_voice" {
                voice_name.to_string()
            } else {
                format!("{voice_name} \u{b7} {label}")
            };
            let entry = by_lang.entry(lang.clone()).or_insert_with(
                || json!({ "code": lang.clone(), "name": lang.clone(), "voices": [] }),
            );
            let arr = entry
                .get_mut("voices")
                .and_then(Value::as_array_mut)
                .unwrap();
            if !arr
                .iter()
                .any(|v| v.get("id").and_then(Value::as_str) == Some(voice_id))
            {
                arr.push(json!({ "id": voice_id, "name": name, "lang": lang, "category": key }));
            }
            let _ = label;
        }
    }
    let mut languages: Vec<Value> = by_lang.values().cloned().collect();
    languages.sort_by(|a, b| {
        let ac = json_str(a, "code");
        let bc = json_str(b, "code");
        match (ac == "Custom", bc == "Custom") {
            (true, false) => std::cmp::Ordering::Greater,
            (false, true) => std::cmp::Ordering::Less,
            _ => json_str(a, "name").cmp(&json_str(b, "name")),
        }
    });
    for lang in languages.iter_mut() {
        if let Some(arr) = lang.get_mut("voices").and_then(Value::as_array_mut) {
            arr.sort_by(|a, b| json_str(a, "name").cmp(&json_str(b, "name")));
        }
    }
    // ponytail: byLang groups dikembalikan apa adanya JS (voices tidak di-sort ulang di byLang, hanya languages).
    (languages, by_lang)
}

pub fn infer_language(voice_id: &str) -> String {
    let value = voice_id.trim();
    if !value.contains('_') {
        return "Custom".to_string();
    }
    let first = value.split('_').next().unwrap_or("");
    if first.is_empty() {
        "Custom".to_string()
    } else {
        first.to_string()
    }
}
