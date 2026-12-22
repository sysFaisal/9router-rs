//! Port dari 9router `src/app/api/models/custom/route.js`
//! (`GET/POST/DELETE /api/models/custom`).

use axum::{
    body::Bytes,
    extract::{Query, State},
    http::StatusCode,
    response::{IntoResponse, Response},
    Json,
};
use serde_json::{json, Map, Value};
use std::collections::HashMap;

// Capability scalars yang boleh dideklarasikan user per custom model.
// Boolean masuk apa adanya; teks/angka/objek divalidasi per tipe. Key di luar
// daftar ini tidak pernah disimpan, jadi tidak bisa bocor ke `/v1/models`.
const CAPABILITY_BOOL_KEYS: &[&str] = &[
    "vision",
    "pdf",
    "audioInput",
    "videoInput",
    "imageOutput",
    "audioOutput",
    "search",
    "tools",
    "reasoning",
    "thinkingCanDisable",
    "thinkingEffortSupported",
    "forcedToolChoice",
    "longDecode",
];
const CAPABILITY_TEXT_KEYS: &[&str] = &["thinkingFormat", "thinkingOffType"];
const CAPABILITY_INT_KEYS: &[&str] = &["contextWindow", "maxOutput"];
const CAPABILITY_TEXT_MAX_CHARS: usize = 64;
const CAPABILITY_INT_MAX: i64 = 10_000_000;

// STT_TRANSPORT_META asal (src/shared/constants/models.js).
const STT_TRANSPORT_KEYS: &[&str] = &["gemini-live"];

fn is_stt_transport(transport: &str) -> bool {
    STT_TRANSPORT_KEYS.contains(&transport.trim())
}

fn sanitize_cap_text(raw: Option<&Value>) -> Option<String> {
    let s = raw.and_then(Value::as_str)?;
    let trimmed = s.trim();
    if trimmed.is_empty()
        || trimmed.chars().count() > CAPABILITY_TEXT_MAX_CHARS
        || trimmed.contains(['\r', '\n', '\0'])
    {
        return None;
    }
    Some(trimmed.to_string())
}

fn sanitize_cap_int(raw: Option<&Value>) -> Option<i64> {
    raw.and_then(Value::as_i64)
        .filter(|n| *n > 0 && *n <= CAPABILITY_INT_MAX)
}

/// Batas thinking boleh 0 (mis. `min: 0` = tanpa minimum).
fn sanitize_cap_range_int(raw: Option<&Value>) -> Option<i64> {
    raw.and_then(Value::as_i64)
        .filter(|n| *n >= 0 && *n <= CAPABILITY_INT_MAX)
}

fn sanitize_caps(caps: Option<&Value>) -> Option<Value> {
    let Some(obj) = caps.and_then(Value::as_object) else {
        return None;
    };
    let mut clean = Map::new();
    for key in CAPABILITY_BOOL_KEYS {
        if let Some(v) = obj.get(*key).and_then(Value::as_bool) {
            clean.insert((*key).to_string(), Value::Bool(v));
        }
    }
    for key in CAPABILITY_TEXT_KEYS {
        if let Some(v) = sanitize_cap_text(obj.get(*key)) {
            clean.insert((*key).to_string(), Value::String(v));
        }
    }
    for key in CAPABILITY_INT_KEYS {
        if let Some(n) = sanitize_cap_int(obj.get(*key)) {
            clean.insert((*key).to_string(), json!(n));
        }
    }
    if let Some(range) = obj.get("thinkingRange").and_then(Value::as_object) {
        let min = sanitize_cap_range_int(range.get("min"));
        let max = sanitize_cap_range_int(range.get("max"));
        if let (Some(min), Some(max)) = (min, max) {
            if min <= max {
                clean.insert("thinkingRange".into(), json!({ "min": min, "max": max }));
            }
        }
    }
    if clean.is_empty() {
        None
    } else {
        Some(Value::Object(clean))
    }
}

fn sanitize_transport(transport: Option<&str>, typ: &str) -> Option<String> {
    let t = transport?;
    if typ != "stt" || !is_stt_transport(t) {
        return None;
    }
    Some(t.trim().to_string())
}

fn sanitize_upstream_model_id(raw: Option<&Value>) -> Option<String> {
    let s = raw.and_then(Value::as_str)?;
    let trimmed = s.trim();
    if trimmed.is_empty() || trimmed.chars().count() > 256 || trimmed.contains(['\r', '\n', '\0']) {
        return None;
    }
    Some(trimmed.to_string())
}

/// `GET /api/models/custom`
pub async fn get(State(state): State<crate::AppState>) -> Response {
    match crate::db::repos::aliasRepo::get_custom_models(&state.db).await {
        Ok(models) => Json(json!({ "models": models })).into_response(),
        Err(e) => {
            tracing::error!("Error fetching custom models: {e}");
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(json!({ "error": "Failed to fetch custom models" })),
            )
                .into_response()
        }
    }
}

/// `POST /api/models/custom`
pub async fn post(State(state): State<crate::AppState>, body: Bytes) -> Response {
    let parsed: Value = serde_json::from_slice(&body).unwrap_or(Value::Null);
    let provider_alias = parsed
        .get("providerAlias")
        .and_then(Value::as_str)
        .unwrap_or("");
    let id = parsed.get("id").and_then(Value::as_str).unwrap_or("");
    if provider_alias.is_empty() || id.is_empty() {
        return (
            StatusCode::BAD_REQUEST,
            Json(json!({ "error": "providerAlias and id required" })),
        )
            .into_response();
    }
    let typ = parsed
        .get("type")
        .and_then(Value::as_str)
        .map(str::to_string);
    let clean_caps = sanitize_caps(parsed.get("caps"));
    let clean_transport = sanitize_transport(
        parsed.get("transport").and_then(Value::as_str),
        typ.as_deref().unwrap_or("llm"),
    );
    let clean_upstream = sanitize_upstream_model_id(parsed.get("upstreamModelId"));

    let input = crate::db::repos::aliasRepo::NewCustomModel {
        provider_alias: provider_alias.to_string(),
        id: id.to_string(),
        typ: typ.clone(),
        name: parsed
            .get("name")
            .and_then(Value::as_str)
            .map(str::to_string),
        caps: clean_caps,
        transport: clean_transport.map(Value::String),
        upstream_model_id: clean_upstream,
    };
    match crate::db::repos::aliasRepo::add_custom_model(&state.db, &input).await {
        Ok(added) => {
            // Caps di-cache 5s di reader capabilities; refresh segera agar
            // /v1/models dan jalur chat memakai deklarasi baru.
            crate::open_sse_providers_custom_caps_override::reload_custom_caps();
            Json(json!({ "success": true, "added": added })).into_response()
        }
        Err(e) => {
            tracing::error!("Error adding custom model: {e}");
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(json!({ "error": "Failed to add custom model" })),
            )
                .into_response()
        }
    }
}

/// `DELETE /api/models/custom?providerAlias& id&type`
pub async fn delete(
    State(state): State<crate::AppState>,
    Query(query): Query<HashMap<String, String>>,
) -> Response {
    let provider_alias = query.get("providerAlias").cloned().unwrap_or_default();
    let id = query.get("id").cloned().unwrap_or_default();
    let typ = query
        .get("type")
        .cloned()
        .unwrap_or_else(|| "llm".to_string());
    if provider_alias.is_empty() || id.is_empty() {
        return (
            StatusCode::BAD_REQUEST,
            Json(json!({ "error": "providerAlias and id required" })),
        )
            .into_response();
    }
    match crate::db::repos::aliasRepo::delete_custom_model(
        &state.db,
        &provider_alias,
        &id,
        Some(&typ),
    )
    .await
    {
        Ok(()) => {
            crate::open_sse_providers_custom_caps_override::reload_custom_caps();
            Json(json!({ "success": true })).into_response()
        }
        Err(e) => {
            tracing::error!("Error deleting custom model: {e}");
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(json!({ "error": "Failed to delete custom model" })),
            )
                .into_response()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sanitize_caps_keeps_whitelisted_scalars_only() {
        let out = sanitize_caps(Some(
            &json!({
                "vision": true,
                "reasoning": false,
                "thinkingFormat": "openai",
                "thinkingCanDisable": false,
                "thinkingEffortSupported": true,
                "thinkingRange": { "min": 1024, "max": 32768 },
                "contextWindow": 128000,
                "maxOutput": 64000,
                "evil": true,
                "search": "x"
            }),
        ))
        .unwrap();
        assert_eq!(out["vision"], true);
        assert_eq!(out["reasoning"], false);
        assert_eq!(out["thinkingFormat"], json!("openai"));
        assert_eq!(out["thinkingCanDisable"], false);
        assert_eq!(out["thinkingEffortSupported"], true);
        assert_eq!(out["thinkingRange"], json!({ "min": 1024, "max": 32768 }));
        assert_eq!(out["contextWindow"], json!(128000));
        assert_eq!(out["maxOutput"], json!(64000));
        assert!(out.get("evil").is_none());
        // `search` bukan boolean valid di body ini, jadi dibuang.
        assert!(out.get("search").is_none());
    }

    #[test]
    fn sanitize_caps_rejects_bad_range_and_text() {
        let out = sanitize_caps(Some(&json!({
            "thinkingRange": { "min": 32768, "max": 1024 },
            "thinkingFormat": "a\nb",
            "thinkingOffType": "",
            "contextWindow": 0
        })));
        assert!(out.is_none());
    }

    #[test]
    fn sanitize_caps_whitelists_booleans_only() {
        let out = sanitize_caps(Some(
            &json!({ "vision": true, "reasoning": false, "evil": true, "search": "x" }),
        ))
        .unwrap();
        assert_eq!(out["vision"], true);
        assert!(out.get("evil").is_none());
        assert!(out.get("search").is_none());
        assert!(sanitize_caps(Some(&json!({}))).is_none());
    }

    #[test]
    fn sanitize_upstream_rejects_bad_values() {
        assert_eq!(
            sanitize_upstream_model_id(Some(&json!(" ok "))),
            Some("ok".to_string())
        );
        assert_eq!(sanitize_upstream_model_id(Some(&json!("a\nb"))), None);
        assert_eq!(sanitize_upstream_model_id(Some(&json!(""))), None);
        assert_eq!(
            sanitize_upstream_model_id(Some(&Value::Number(1.into()))),
            None
        );
    }
}
