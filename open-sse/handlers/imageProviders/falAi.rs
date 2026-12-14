//! Port dari 9router `open-sse/handlers/imageProviders/falAi.js` — 1:1.
//! Fal.ai — async submit + queue polling.

#![allow(dead_code)]

use serde_json::{json, Value as JsonValue};

use crate::open_sse_handlers_image_providers__base::{
    cred_key, image_base_url, now_ms, now_sec, size_to_aspect_ratio, sleep, POLL_INTERVAL_MS,
    POLL_TIMEOUT_MS,
};

/// `async: true` asal.
pub const IS_ASYNC: bool = true;

/// `buildUrl(model)` asal.
pub fn build_url(model: &str) -> String {
    format!("{}/{}", image_base_url("fal-ai").unwrap_or_default(), model)
}

/// `buildHeaders(creds)` asal — `Authorization: Key {key}`.
pub fn build_headers(creds: &JsonValue) -> Vec<(String, String)> {
    let key = cred_key(creds).unwrap_or_default();
    vec![
        ("Content-Type".to_string(), "application/json".to_string()),
        ("Authorization".to_string(), format!("Key {key}")),
    ]
}

/// `buildBody(_model, body)` asal.
pub fn build_body(body: &JsonValue) -> JsonValue {
    let mut req = serde_json::Map::new();
    req.insert(
        "prompt".to_string(),
        body.get("prompt").cloned().unwrap_or(JsonValue::Null),
    );
    req.insert(
        "num_images".to_string(),
        body.get("n").cloned().unwrap_or_else(|| json!(1)),
    );
    if let Some(size) = body.get("size").and_then(JsonValue::as_str).filter(|s| !s.is_empty()) {
        req.insert("image_size".to_string(), JsonValue::String(size_to_aspect_ratio(Some(size)).to_string()));
    }
    if let Some(image) = body.get("image").and_then(JsonValue::as_str).filter(|s| !s.is_empty()) {
        req.insert("image_url".to_string(), JsonValue::String(image.to_string()));
    }
    JsonValue::Object(req)
}

/// `parseResponse(response, { headers })` asal — async polling.
pub async fn parse_response(
    response: reqwest::Response,
    headers: &[(String, String)],
) -> Result<JsonValue, String> {
    let data: JsonValue = response.json().await.map_err(|e| e.to_string())?;
    let status_url = data.get("status_url").and_then(JsonValue::as_str).unwrap_or_default().to_string();
    let response_url = data.get("response_url").and_then(JsonValue::as_str).unwrap_or_default().to_string();
    let client = reqwest::Client::new();
    let deadline = now_ms() + POLL_TIMEOUT_MS as u128;
    while now_ms() < deadline {
        sleep(POLL_INTERVAL_MS).await;
        let r = send_with_headers(&client, &status_url, headers).await?;
        if !r.status().is_success() {
            return Err(format!("Fal status {}", r.status().as_u16()));
        }
        let s: JsonValue = r.json().await.map_err(|e| e.to_string())?;
        match s.get("status").and_then(JsonValue::as_str) {
            Some("COMPLETED") => {
                let fr = send_with_headers(&client, &response_url, headers).await?;
                return fr.json().await.map_err(|e| e.to_string());
            }
            Some("FAILED") => {
                return Err(s
                    .get("error")
                    .and_then(JsonValue::as_str)
                    .unwrap_or("Fal generation failed")
                    .to_string())
            }
            _ => {}
        }
    }
    Err("Fal polling timeout".to_string())
}

async fn send_with_headers(
    client: &reqwest::Client,
    url: &str,
    headers: &[(String, String)],
) -> Result<reqwest::Response, String> {
    let mut req = client.get(url);
    for (k, v) in headers {
        req = req.header(k.as_str(), v.as_str());
    }
    req.send().await.map_err(|e| e.to_string())
}

/// `normalize(responseBody)` asal.
pub fn normalize(response_body: &JsonValue) -> JsonValue {
    let images: Vec<JsonValue> = match response_body.get("images") {
        Some(JsonValue::Array(arr)) => arr.clone(),
        _ => match response_body.get("image") {
            Some(v @ (JsonValue::Object(_) | JsonValue::String(_))) => vec![v.clone()],
            _ => Vec::new(),
        },
    };
    let data: Vec<JsonValue> = images
        .iter()
        .map(|img| {
            let url = img
                .get("url")
                .cloned()
                .filter(|v| !v.is_null())
                .unwrap_or_else(|| img.clone());
            json!({"url": url})
        })
        .collect();
    json!({"created": now_sec(), "data": data})
}

pub fn module_name() -> &'static str {
    "open-sse/handlers/imageProviders/falAi.js"
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn build_body_ratio_and_image_url() {
        let out = build_body(&serde_json::json!({"prompt": "p", "n": 3, "size": "1792x1024", "image": "https://x/i.png"}));
        assert_eq!(out["num_images"], 3);
        assert_eq!(out["image_size"], "16:9");
        assert_eq!(out["image_url"], "https://x/i.png");
    }

    #[test]
    fn normalize_images_and_single() {
        let out = normalize(&serde_json::json!({"images": [{"url": "https://x/1.png"}, {"url": "https://x/2.png"}]}));
        assert_eq!(out["data"][1]["url"], "https://x/2.png");
        let out = normalize(&serde_json::json!({"image": {"url": "https://x/1.png"}}));
        assert_eq!(out["data"][0]["url"], "https://x/1.png");
    }
}
