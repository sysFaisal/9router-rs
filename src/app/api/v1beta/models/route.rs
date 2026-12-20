//! Port dari 9router `src/app/api/v1beta/models/route.js`
//! (`GET /v1beta/models`, `OPTIONS`): daftar model format Gemini.
//!
//! ponytail: `PROVIDER_MODELS` asal (`open-sse/config/providerModels.js`)
//! dibangun dari registry; sumber Rust padanannya adalah
//! `crate::registry::all()` (ProviderDef.models()). Urutan provider
//! mengikuti urutan registry asal (`index.js`).

use axum::{
    http::{HeaderValue, StatusCode},
    response::{IntoResponse, Response},
    Json,
};
use serde_json::{json, Value};
use std::collections::HashSet;

fn cors_opt() -> Response {
    let mut resp = Response::new(axum::body::Body::empty());
    resp.headers_mut()
        .insert("Access-Control-Allow-Origin", HeaderValue::from_static("*"));
    resp.headers_mut().insert(
        "Access-Control-Allow-Methods",
        HeaderValue::from_static("GET, OPTIONS"),
    );
    resp.headers_mut().insert(
        "Access-Control-Allow-Headers",
        HeaderValue::from_static("*"),
    );
    resp
}

/// `OPTIONS()` — CORS preflight.
pub async fn options() -> Response {
    cors_opt()
}

fn build_models() -> Vec<Value> {
    let mut models: Vec<Value> = Vec::new();
    let mut seen: HashSet<String> = HashSet::new();

    let mut add = |name: String, display_name: String, description: String, methods: &[&str]| {
        if seen.contains(&name) {
            return;
        }
        seen.insert(name.clone());
        models.push(json!({
            "name": name,
            "displayName": display_name,
            "description": description,
            "supportedGenerationMethods": methods,
            "inputTokenLimit": 128000,
            "outputTokenLimit": 8192,
        }));
    };

    for def in crate::registry::all() {
        let provider = def.id;
        let Some(list) = def.models() else { continue };
        for m in list {
            let Some(id) = m.get("id").and_then(crate::registry::Value::as_str) else {
                continue;
            };
            let display = m
                .get("name")
                .and_then(crate::registry::Value::as_str)
                .unwrap_or(id);
            add(
                format!("models/{provider}/{id}"),
                display.to_string(),
                format!("{provider} model: {display}"),
                &["generateContent"],
            );
            if provider == "gemini" {
                add(
                    format!("models/{id}"),
                    display.to_string(),
                    format!("Gemini model: {display}"),
                    &["generateContent", "streamGenerateContent"],
                );
            }
        }
    }
    models
}

/// `GET /v1beta/models` — Gemini compatible models list.
pub async fn get() -> Response {
    match std::panic::catch_unwind(build_models) {
        Ok(models) => Json(json!({ "models": models })).into_response(),
        Err(_) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({ "error": { "message": "failed to build model list" } })),
        )
            .into_response(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builds_gemini_and_provider_entries() {
        let models = build_models();
        assert!(!models.is_empty());
        for m in &models {
            assert!(m.get("name").is_some());
            assert_eq!(m["inputTokenLimit"], json!(128000));
        }
        // gemini entries carry streamGenerateContent at least once
        assert!(models.iter().any(|m| {
            m.get("supportedGenerationMethods")
                .and_then(Value::as_array)
                .is_some_and(|a| a.iter().any(|x| x == "streamGenerateContent"))
        }));
    }
}
