//! Port dari 9router `open-sse/handlers/imageProviders/sdwebui.js` — 1:1.
//! SD WebUI (AUTOMATIC1111) — local, noAuth.

#![allow(dead_code)]

use serde_json::{json, Value as JsonValue};

use crate::open_sse_handlers_image_providers__base::{image_base_url, now_sec, parse_size_dims};

/// `noAuth: true` asal.
pub const NO_AUTH: bool = true;

/// `buildUrl()` asal.
pub fn build_url() -> String {
    image_base_url("sdwebui").unwrap_or_default().to_string()
}

/// `buildHeaders()` asal.
pub fn build_headers() -> Vec<(String, String)> {
    vec![("Content-Type".to_string(), "application/json".to_string())]
}

/// `buildBody(_model, body)` asal: `{ prompt, width: width || 512,
/// height: height || 512, steps: 20, batch_size: n }`; `size` default
/// `"1024x1024"`, `n` default 1.
pub fn build_body(body: &JsonValue) -> JsonValue {
    let prompt = body.get("prompt").cloned().unwrap_or(JsonValue::Null);
    let n = body.get("n").cloned().unwrap_or_else(|| json!(1));
    let size = body
        .get("size")
        .and_then(JsonValue::as_str)
        .filter(|s| !s.is_empty())
        .unwrap_or("1024x1024");
    let (w, h) = parse_size_dims(size);
    // JS: `width || 512` — NaN/0 falsy -> 512.
    let width = if w.is_nan() || w == 0.0 { 512 } else { w as i64 };
    let height = if h.is_nan() || h == 0.0 { 512 } else { h as i64 };
    json!({
        "prompt": prompt,
        "width": width,
        "height": height,
        "steps": 20,
        "batch_size": n,
    })
}

/// `normalize(responseBody)` asal.
pub fn normalize(response_body: &JsonValue) -> JsonValue {
    let images: Vec<JsonValue> = match response_body.get("images") {
        Some(JsonValue::Array(arr)) => arr
            .iter()
            .map(|img| json!({"b64_json": img}))
            .collect(),
        _ => Vec::new(),
    };
    json!({"created": now_sec(), "data": images})
}

pub fn module_name() -> &'static str {
    "open-sse/handlers/imageProviders/sdwebui.js"
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn build_body_dims() {
        let out = build_body(&json!({"prompt": "p", "size": "768x512", "n": 2}));
        assert_eq!(out["width"], 768);
        assert_eq!(out["height"], 512);
        assert_eq!(out["steps"], 20);
        assert_eq!(out["batch_size"], 2);
    }

    #[test]
    fn build_body_defaults_and_fallback_512() {
        let out = build_body(&json!({"prompt": "p"}));
        assert_eq!(out["width"], 1024);
        assert_eq!(out["batch_size"], 1);
        let out = build_body(&json!({"prompt": "p", "size": "abc"}));
        assert_eq!(out["width"], 512);
        assert_eq!(out["height"], 512);
    }

    #[test]
    fn normalize_maps_images() {
        let out = normalize(&json!({"images": ["AAA", "BBB"]}));
        assert_eq!(out["data"][1]["b64_json"], "BBB");
        assert_eq!(normalize(&json!({}))["data"], json!([]));
    }
}
