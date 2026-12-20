//! Port dari 9router `src/app/api/v1/audio/voices/route.js`
//! (`GET /v1/audio/voices?provider&lang`, `OPTIONS`).
//!
//! ponytail: cabang non edge/local di asal self-fetch ke dashboard API
//! `/api/media-providers/tts/...` dari origin yang sama; di port ini cabang
//! itu memakai `list_tts_voices` Rust langsung (service yang sama persis
//! di balik endpoint dashboard itu) — bukan fetch HTTP ke diri sendiri.
//! Bentuk error bila provider mengembalikan `{"error":...}` dipertahankan.

use axum::{
    extract::Query,
    http::{HeaderMap, HeaderValue, StatusCode},
    response::{IntoResponse, Response},
    Json,
};
use serde_json::{json, Value};
use std::collections::HashMap;

const PROVIDER_API_KEYS: &[&str] = &[
    "elevenlabs",
    "deepgram",
    "inworld",
    "edge-tts",
    "local-device",
];

fn cors_opt() -> Response {
    let mut resp = Response::new(axum::body::Body::empty());
    resp.headers_mut()
        .insert("Access-Control-Allow-Origin", HeaderValue::from_static("*"));
    resp.headers_mut().insert(
        "Access-Control-Allow-Methods",
        HeaderValue::from_static("GET, OPTIONS"),
    );
    resp
}

fn with_cors(mut resp: Response) -> Response {
    resp.headers_mut()
        .insert("Access-Control-Allow-Origin", HeaderValue::from_static("*"));
    resp
}

/// `OPTIONS()` — CORS preflight.
pub async fn options() -> Response {
    cors_opt()
}

/// `GET /v1/audio/voices?provider={p}[&lang=xx]`
pub async fn get(Query(query): Query<HashMap<String, String>>, headers: HeaderMap) -> Response {
    let provider = query.get("provider").cloned().unwrap_or_default();
    let lang = query.get("lang").cloned();

    if provider.is_empty() || !PROVIDER_API_KEYS.contains(&provider.as_str()) {
        return with_cors((
            StatusCode::BAD_REQUEST,
            Json(json!({
                "error": {
                    "message": format!("provider must be one of: {}", PROVIDER_API_KEYS.join(", ")),
                    "type": "invalid_request_error"
                }
            })),
        )
            .into_response());
    }

    let result = async {
        // edge-tts/local-device persis asal memanggil listTtsVoices langsung.
        // Cabang lain (elevenlabs/deepgram/inworld) di asal self-fetch ke
        // /api/media-providers/tts/<p>/voices — service Rust-nya sama
        // (`list_tts_voices`); ponytail: tidak ada self-fetch HTTP. API key
        // provider dibaca dari header klien bila ada (Bearer), sama seperti
        // dashboard route membaca key dari connection/registry di asal.
        let api_key = headers
            .get("authorization")
            .and_then(|v| v.to_str().ok())
            .map(|s| s.strip_prefix("Bearer ").unwrap_or(s).to_string());
        let _ = PROVIDER_API_KEYS;
        crate::stub_lib_ttsVoices::list_tts_voices(&provider, lang.as_deref(), api_key.as_deref())
            .await
    }
    .await;

    if let Some(err) = result.get("error").cloned().filter(|v| !v.is_null()) {
        let status = if err.is_string() {
            StatusCode::BAD_GATEWAY
        } else {
            StatusCode::BAD_GATEWAY
        };
        return with_cors(
            (
                status,
                Json(json!({
                    "error": {
                        "message": match &err {
                            Value::String(s) => s.clone(),
                            v => v.to_string(),
                        },
                        "type": "server_error"
                    }
                })),
            )
                .into_response(),
        );
    }

    let raw_voices: Vec<Value> = if let Some(l) = &lang {
        if !l.is_empty() {
            result
                .get("voices")
                .and_then(Value::as_array)
                .cloned()
                .unwrap_or_default()
        } else {
            result
                .get("byLang")
                .and_then(Value::as_object)
                .map(|m| {
                    m.values()
                        .flat_map(|lv| {
                            lv.get("voices")
                                .and_then(Value::as_array)
                                .cloned()
                                .unwrap_or_default()
                        })
                        .collect()
                })
                .unwrap_or_default()
        }
    } else {
        result
            .get("byLang")
            .and_then(Value::as_object)
            .map(|m| {
                m.values()
                    .flat_map(|lv| {
                        lv.get("voices")
                            .and_then(Value::as_array)
                            .cloned()
                            .unwrap_or_default()
                    })
                    .collect()
            })
            .unwrap_or_default()
    };

    // Alias provider untuk model param /v1/audio/speech (registry Rust).
    let alias = crate::registry::by_id(&provider)
        .and_then(|p| p.alias())
        .unwrap_or(&provider)
        .to_string();

    let data_out: Vec<Value> = raw_voices
        .iter()
        .map(|v| {
            let id = v
                .get("id")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string();
            json!({
                "id": id,
                "name": v.get("name").cloned().unwrap_or(Value::Null),
                "lang": v.get("lang").and_then(Value::as_str).unwrap_or(""),
                "gender": v.get("gender").and_then(Value::as_str).unwrap_or(""),
                "model": format!("{alias}/{id}"),
            })
        })
        .collect();

    with_cors(Json(json!({ "object": "list", "data": data_out })).into_response())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn valid_providers_list_matches_js() {
        assert_eq!(
            PROVIDER_API_KEYS.join(", "),
            "elevenlabs, deepgram, inworld, edge-tts, local-device"
        );
    }
}
