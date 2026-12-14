//! Port dari 9router `open-sse/handlers/imageProviders/gemini.js` — 1:1.
//! Adapter Google Gemini (Nano Banana models) asal.

#![allow(dead_code)]

use serde_json::{json, Value as JsonValue};

use crate::open_sse_handlers_image_providers__base::{cred_key, image_base_url, now_sec};

const GEMINI_ADAPTER_ID: &str = "gemini";

/// `resolveImageInput(input)` asal.
fn resolve_image_input(input: &str) -> Option<JsonValue> {
    if let Some(rest) = input.strip_prefix("data:") {
        if let Some((mime, data)) = rest.split_once(";base64,") {
            if mime.starts_with("image/") {
                return Some(json!({"inlineData": {"mimeType": mime, "data": data}}));
            }
        }
    }
    if input.len() > 100
        && !input.starts_with("http")
        && input.chars().next().map(|c| c.is_ascii_alphanumeric() || c == '+' || c == '/').unwrap_or(false)
    {
        return Some(json!({"inlineData": {"mimeType": "image/png", "data": input}}));
    }
    None
}

/// `buildUrl(model, creds)` asal.
pub fn build_url(model: &str, creds: &JsonValue) -> String {
    let api_key = cred_key(creds).unwrap_or_default();
    let model_id = model.strip_prefix("models/").unwrap_or(model);
    let base = image_base_url(GEMINI_ADAPTER_ID).unwrap_or_default();
    format!("{base}/{model_id}:generateContent?key={}", url_encode_query(&api_key))
}

/// `buildHeaders()` asal.
pub fn build_headers() -> Vec<(String, String)> {
    vec![("Content-Type".to_string(), "application/json".to_string())]
}

/// `buildBody(_model, body)` asal.
pub fn build_body(body: &JsonValue) -> JsonValue {
    let mut parts: Vec<JsonValue> = vec![json!({"text": body.get("prompt").cloned().unwrap_or(JsonValue::Null)})];
    let image_input = body
        .get("image")
        .and_then(JsonValue::as_str)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .or_else(|| {
            body.get("images")
                .and_then(JsonValue::as_array)
                .and_then(|a| a.first())
                .and_then(JsonValue::as_str)
                .map(str::to_string)
        });
    // JS: truthiness `body.image || images[0]` — string kosong lewati.
    if let Some(img) = image_input {
        if let Some(inline) = resolve_image_input(&img) {
            parts.insert(0, inline);
        }
    }
    json!({
        "contents": [{"parts": parts}],
        "generationConfig": {"responseModalities": ["TEXT", "IMAGE"]},
    })
}

/// `normalize(responseBody, prompt)` asal.
pub fn normalize(response_body: &JsonValue, prompt: &str) -> JsonValue {
    let parts = response_body
        .get("candidates")
        .and_then(JsonValue::as_array)
        .and_then(|a| a.first())
        .and_then(|c| c.get("content"))
        .and_then(|c| c.get("parts"))
        .and_then(JsonValue::as_array)
        .cloned()
        .unwrap_or_default();
    let images: Vec<JsonValue> = parts
        .iter()
        .filter_map(|p| {
            p.get("inlineData")
                .and_then(|d| d.get("data"))
                .and_then(JsonValue::as_str)
                .filter(|s| !s.is_empty())
                .map(|d| json!({"b64_json": d}))
        })
        .collect();
    json!({
        "created": now_sec(),
        "data": if images.is_empty() {
            vec![json!({"b64_json": "", "revised_prompt": prompt})]
        } else {
            images
        },
    })
}

/// Encode komponen query (`encodeURIComponent` asal).
fn url_encode_query(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for byte in s.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'!' | b'~' | b'*' | b'\'' | b'(' | b')' => {
                out.push(byte as char)
            }
            _ => out.push_str(&format!("%{byte:02X}")),
        }
    }
    out
}

pub fn module_name() -> &'static str {
    "open-sse/handlers/imageProviders/gemini.js"
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn build_body_text_only() {
        let out = build_body(&json!({"prompt": "a cat"}));
        assert_eq!(out["contents"][0]["parts"][0]["text"], "a cat");
        assert_eq!(out["generationConfig"]["responseModalities"][1], "IMAGE");
    }

    #[test]
    fn build_body_with_data_uri_image_unshifts_inline() {
        let img = format!("data:image/png;base64,{}", "A".repeat(200));
        let out = build_body(&json!({"prompt": "a cat", "image": img}));
        let parts = out["contents"][0]["parts"].as_array().unwrap();
        assert_eq!(parts.len(), 2);
        assert_eq!(parts[0]["inlineData"]["mimeType"], "image/png");
        assert_eq!(parts[1]["text"], "a cat");
    }

    #[test]
    fn normalize_maps_inline_data() {
        let resp = json!({"candidates": [{"content": {"parts": [
            {"text": "hi"},
            {"inlineData": {"data": "QUJD", "mimeType": "image/png"}}
        ]}}]});
        let out = normalize(&resp, "a cat");
        assert_eq!(out["data"][0]["b64_json"], "QUJD");
    }

    #[test]
    fn normalize_empty_fallback_revised_prompt() {
        let out = normalize(&json!({}), "a cat");
        assert_eq!(out["data"][0]["b64_json"], "");
        assert_eq!(out["data"][0]["revised_prompt"], "a cat");
    }

    #[test]
    fn build_url_strips_models_prefix() {
        let creds = json!({"apiKey": "key123"});
        let url = build_url("models/gemini-2.5-flash-image", &creds);
        assert!(url.ends_with("/gemini-2.5-flash-image:generateContent?key=key123"), "{url}");
    }
}
