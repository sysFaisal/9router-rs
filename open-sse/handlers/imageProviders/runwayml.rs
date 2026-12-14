//! Port dari 9router `open-sse/handlers/imageProviders/runwayml.js` — 1:1.
//! Runway ML — async submit + /tasks/{id} polling.

#![allow(dead_code)]

use serde_json::{json, Value as JsonValue};

use crate::open_sse_handlers_image_providers__base::{
    cred_key, image_base_url, now_ms, now_sec, size_to_aspect_ratio, sleep, POLL_INTERVAL_MS,
    POLL_TIMEOUT_MS,
};

/// `async: true` asal.
pub const IS_ASYNC: bool = true;

/// `buildUrl(model)` asal: image models -> text_to_image; video -> image_to_video.
pub fn build_url(model: &str) -> String {
    let base = image_base_url("runwayml").unwrap_or_default();
    let kind = if model.contains("image") { "text_to_image" } else { "image_to_video" };
    format!("{base}/{kind}")
}

/// `buildHeaders(creds)` asal.
pub fn build_headers(creds: &JsonValue) -> Vec<(String, String)> {
    let key = cred_key(creds).unwrap_or_default();
    vec![
        ("Content-Type".to_string(), "application/json".to_string()),
        ("Authorization".to_string(), format!("Bearer {key}")),
        ("X-Runway-Version".to_string(), "2024-11-06".to_string()),
    ]
}

/// `buildBody(model, body)` asal.
pub fn build_body(model: &str, body: &JsonValue) -> JsonValue {
    let is_video = !model.contains("image");
    let ratio = size_to_aspect_ratio(body.get("size").and_then(JsonValue::as_str));
    let prompt = body.get("prompt").cloned().unwrap_or(JsonValue::Null);
    if is_video {
        let mut req = serde_json::Map::new();
        req.insert("promptText".to_string(), prompt);
        req.insert("model".to_string(), JsonValue::String(model.to_string()));
        req.insert("ratio".to_string(), JsonValue::String(ratio.to_string()));
        req.insert("duration".to_string(), json!(5));
        if let Some(image) = body.get("image").and_then(JsonValue::as_str).filter(|s| !s.is_empty()) {
            req.insert("promptImage".to_string(), JsonValue::String(image.to_string()));
        }
        return JsonValue::Object(req);
    }
    let mut req = serde_json::Map::new();
    req.insert("promptText".to_string(), prompt);
    req.insert("model".to_string(), JsonValue::String(model.to_string()));
    req.insert("ratio".to_string(), JsonValue::String(ratio.to_string()));
    if let Some(image) = body.get("image").and_then(JsonValue::as_str).filter(|s| !s.is_empty()) {
        req.insert("referenceImages".to_string(), json!([{"uri": image}]));
    }
    JsonValue::Object(req)
}

/// `parseResponse(response, { headers })` asal — async polling.
pub async fn parse_response(
    response: reqwest::Response,
    headers: &[(String, String)],
) -> Result<JsonValue, String> {
    let data: JsonValue = response.json().await.map_err(|e| e.to_string())?;
    let id = data
        .get("id")
        .and_then(JsonValue::as_str)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| "Runway: no task id returned".to_string())?
        .to_string();
    let base = image_base_url("runwayml").unwrap_or_default();
    let task_url = format!("{base}/tasks/{id}");
    let client = reqwest::Client::new();
    let deadline = now_ms() + POLL_TIMEOUT_MS as u128;
    while now_ms() < deadline {
        sleep(POLL_INTERVAL_MS).await;
        let mut req = client.get(&task_url);
        for (k, v) in headers {
            req = req.header(k.as_str(), v.as_str());
        }
        let r = req.send().await.map_err(|e| e.to_string())?;
        if !r.status().is_success() {
            return Err(format!("Runway status {}", r.status().as_u16()));
        }
        let s: JsonValue = r.json().await.map_err(|e| e.to_string())?;
        match s.get("status").and_then(JsonValue::as_str) {
            Some("SUCCEEDED") => return Ok(s),
            Some("FAILED") | Some("CANCELLED") => {
                return Err(s
                    .get("failure")
                    .and_then(JsonValue::as_str)
                    .unwrap_or("Runway task failed")
                    .to_string())
            }
            _ => {}
        }
    }
    Err("Runway polling timeout".to_string())
}

/// `normalize(responseBody)` asal.
pub fn normalize(response_body: &JsonValue) -> JsonValue {
    let outputs: Vec<JsonValue> = match response_body.get("output") {
        Some(JsonValue::Array(arr)) => arr
            .iter()
            .map(|url| json!({"url": url}))
            .collect(),
        _ => Vec::new(),
    };
    json!({"created": now_sec(), "data": outputs})
}

pub fn module_name() -> &'static str {
    "open-sse/handlers/imageProviders/runwayml.js"
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn build_url_by_model_kind() {
        assert!(build_url("gen4_image_turbo").ends_with("/text_to_image"));
        assert!(build_url("gen4_turbo").ends_with("/image_to_video"));
    }

    #[test]
    fn build_body_image_and_video() {
        let img = build_body("gen4_image", &serde_json::json!({"prompt": "p", "size": "1024x1792", "image": "data:x"}));
        assert_eq!(img["ratio"], "9:16");
        assert_eq!(img["referenceImages"][0]["uri"], "data:x");
        let vid = build_body("gen4_turbo", &serde_json::json!({"prompt": "p", "image": "data:y"}));
        assert_eq!(vid["duration"], 5);
        assert_eq!(vid["promptImage"], "data:y");
    }

    #[test]
    fn normalize_outputs() {
        let out = normalize(&serde_json::json!({"output": ["https://x/1.mp4"]}));
        assert_eq!(out["data"][0]["url"], "https://x/1.mp4");
    }
}
