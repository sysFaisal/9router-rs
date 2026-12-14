//! Port dari 9router `open-sse/handlers/imageProviders/stabilityAi.js` — 1:1.
//! Stability AI v2 — sync, returns `{ image: "<b64>" }`.

#![allow(dead_code)]

use serde_json::{json, Value as JsonValue};

use crate::open_sse_handlers_image_providers__base::{cred_key, image_base_url, now_sec, size_to_aspect_ratio, str_field};

/// `modelToEndpoint(model)` asal.
fn model_to_endpoint(model: &str) -> &'static str {
    if model.contains("ultra") {
        "ultra"
    } else if model.contains("sd3") {
        "sd3"
    } else {
        "core"
    }
}

/// `buildUrl(model)` asal.
pub fn build_url(model: &str) -> String {
    format!(
        "{}/{}",
        image_base_url("stability-ai").unwrap_or_default(),
        model_to_endpoint(model)
    )
}

/// `buildHeaders(creds)` asal.
pub fn build_headers(creds: &JsonValue) -> Vec<(String, String)> {
    let key = cred_key(creds).unwrap_or_default();
    vec![
        ("Content-Type".to_string(), "application/json".to_string()),
        ("Authorization".to_string(), format!("Bearer {key}")),
        ("Accept".to_string(), "application/json".to_string()),
    ]
}

/// `buildBody(model, body)` asal.
pub fn build_body(model: &str, body: &JsonValue) -> JsonValue {
    let fmt = str_field(body, "output_format")
        .unwrap_or_else(|| "png".to_string())
        .to_lowercase();
    let mut req = serde_json::Map::new();
    req.insert(
        "prompt".to_string(),
        body.get("prompt").cloned().unwrap_or(JsonValue::Null),
    );
    req.insert("output_format".to_string(), JsonValue::String(fmt));
    if let Some(size) = body.get("size").and_then(JsonValue::as_str).filter(|s| !s.is_empty()) {
        req.insert(
            "aspect_ratio".to_string(),
            JsonValue::String(size_to_aspect_ratio(Some(size)).to_string()),
        );
    }
    if let Some(style) = str_field(body, "style") {
        req.insert("style_preset".to_string(), JsonValue::String(style));
    }
    if model.contains("sd3") {
        req.insert("model".to_string(), JsonValue::String(model.to_string()));
    }
    JsonValue::Object(req)
}

/// `normalize(responseBody)` asal.
pub fn normalize(response_body: &JsonValue) -> JsonValue {
    if let Some(image) = response_body.get("image").and_then(JsonValue::as_str).filter(|s| !s.is_empty()) {
        return json!({"created": now_sec(), "data": [{"b64_json": image}]});
    }
    json!({"created": now_sec(), "data": []})
}

pub fn module_name() -> &'static str {
    "open-sse/handlers/imageProviders/stabilityAi.js"
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn endpoint_mapping() {
        assert!(build_url("stable-image-ultra").ends_with("/ultra"));
        assert!(build_url("sd3.5-large").ends_with("/sd3"));
        assert!(build_url("stable-image-core").ends_with("/core"));
    }

    #[test]
    fn build_body_sd3_includes_model() {
        let out = build_body("sd3.5-large", &serde_json::json!({"prompt": "p", "size": "1024x1792", "style": "photo"}));
        assert_eq!(out["aspect_ratio"], "9:16");
        assert_eq!(out["style_preset"], "photo");
        assert_eq!(out["model"], "sd3.5-large");
        assert_eq!(out["output_format"], "png");
    }

    #[test]
    fn normalize_image() {
        let out = normalize(&serde_json::json!({"image": "QUJD"}));
        assert_eq!(out["data"][0]["b64_json"], "QUJD");
    }
}
