//! Port dari 9router `open-sse/handlers/imageProviders/comfyui.js` — 1:1.
//! ComfyUI — local, noAuth (placeholder; full graph workflow not implemented).

#![allow(dead_code)]

use serde_json::{json, Value as JsonValue};

use crate::open_sse_handlers_image_providers__base::image_base_url;

/// `noAuth: true` asal.
pub const NO_AUTH: bool = true;

/// `buildUrl()` asal.
pub fn build_url() -> String {
    image_base_url("comfyui").unwrap_or_default().to_string()
}

/// `buildHeaders()` asal.
pub fn build_headers() -> Vec<(String, String)> {
    vec![("Content-Type".to_string(), "application/json".to_string())]
}

/// `buildBody(_model, body)` asal.
pub fn build_body(body: &JsonValue) -> JsonValue {
    json!({"prompt": body.get("prompt").cloned().unwrap_or(JsonValue::Null)})
}

/// `normalize: (responseBody) => responseBody` asal.
pub fn normalize(response_body: JsonValue) -> JsonValue {
    response_body
}

pub fn module_name() -> &'static str {
    "open-sse/handlers/imageProviders/comfyui.js"
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn comfyui_basics() {
        assert_eq!(build_url(), "http://localhost:8188");
        assert_eq!(build_body(&serde_json::json!({"prompt": "x"}))["prompt"], "x");
        assert!(NO_AUTH);
    }
}
