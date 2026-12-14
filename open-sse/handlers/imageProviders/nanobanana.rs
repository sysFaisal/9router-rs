//! Port dari 9router `open-sse/handlers/imageProviders/nanobanana.js` — 1:1.
//! NanoBanana API — async submit + poll record-info.

#![allow(dead_code)]

use serde_json::{json, Value as JsonValue};

use crate::open_sse_handlers_image_providers__base::{
    cred_key, image_config, now_ms, now_sec, size_to_aspect_ratio, sleep, POLL_INTERVAL_MS,
    POLL_TIMEOUT_MS,
};

/// `async: true` asal.
pub const IS_ASYNC: bool = true;

/// `SUBMIT_URL` asal.
fn submit_url() -> String {
    image_config("nanobanana")
        .and_then(|c| c.get("baseUrl"))
        .and_then(|v| v.as_str())
        .unwrap_or_default()
        .to_string()
}

/// `POLL_BASE` asal.
fn poll_base() -> String {
    image_config("nanobanana")
        .and_then(|c| c.get("pollUrl"))
        .and_then(|v| v.as_str())
        .unwrap_or_default()
        .to_string()
}

/// `buildUrl()` asal.
pub fn build_url() -> String {
    submit_url()
}

/// `buildHeaders(creds)` asal.
pub fn build_headers(creds: &JsonValue) -> Vec<(String, String)> {
    let mut headers = vec![("Content-Type".to_string(), "application/json".to_string())];
    if let Some(key) = cred_key(creds) {
        headers.push(("Authorization".to_string(), format!("Bearer {key}")));
    }
    headers
}

/// `buildBody(_model, body)` asal — typo upstream `IMAGETOIAMGE`/`TEXTTOIAMGE`
/// dipertahankan persis asal.
pub fn build_body(body: &JsonValue) -> JsonValue {
    let ratio = size_to_aspect_ratio(body.get("size").and_then(JsonValue::as_str));
    let has_images = body.get("images").and_then(JsonValue::as_array).map(|a| !a.is_empty()).unwrap_or(false);
    let is_edit = body.get("image").and_then(JsonValue::as_str).map(|s| !s.is_empty()).unwrap_or(false) || has_images;
    let mut req = serde_json::Map::new();
    req.insert(
        "prompt".to_string(),
        body.get("prompt").cloned().unwrap_or(JsonValue::Null),
    );
    req.insert(
        "type".to_string(),
        JsonValue::String(if is_edit { "IMAGETOIAMGE" } else { "TEXTTOIAMGE" }.to_string()),
    );
    req.insert(
        "numImages".to_string(),
        body.get("n").cloned().unwrap_or_else(|| json!(1)),
    );
    req.insert("image_size".to_string(), JsonValue::String(ratio.to_string()));
    req.insert(
        "callBackUrl".to_string(),
        JsonValue::String("https://localhost/callback".to_string()),
    );
    if is_edit {
        let mut urls: Vec<JsonValue> = match body.get("images") {
            Some(JsonValue::Array(arr)) => arr
                .iter()
                .filter(|v| !v.is_null())
                .cloned()
                .collect(),
            _ => Vec::new(),
        };
        if let Some(image) = body.get("image").and_then(JsonValue::as_str).filter(|s| !s.is_empty()) {
            urls.push(JsonValue::String(image.to_string()));
        }
        req.insert("imageUrls".to_string(), JsonValue::Array(urls));
    }
    JsonValue::Object(req)
}

/// `parseResponse(response, { headers })` asal — poll sampai SUCCESS.
pub async fn parse_response(
    response: reqwest::Response,
    headers: &[(String, String)],
) -> Result<JsonValue, String> {
    let submit: JsonValue = response.json().await.map_err(|e| e.to_string())?;
    let code = submit.get("code").and_then(|c| c.as_i64());
    if code != Some(200) {
        return Err(submit
            .get("msg")
            .and_then(JsonValue::as_str)
            .unwrap_or("NanoBanana submit failed")
            .to_string());
    }
    let task_id = submit
        .get("data")
        .and_then(|d| d.get("taskId"))
        .and_then(JsonValue::as_str)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| "NanoBanana: no taskId returned".to_string())?
        .to_string();
    let poll_url = format!("{}?taskId={}", poll_base(), url_encode(&task_id));
    let client = reqwest::Client::new();
    let deadline = now_ms() + POLL_TIMEOUT_MS as u128;
    while now_ms() < deadline {
        sleep(POLL_INTERVAL_MS).await;
        let mut req = client.get(&poll_url);
        for (k, v) in headers {
            req = req.header(k.as_str(), v.as_str());
        }
        let r = req.send().await.map_err(|e| e.to_string())?;
        if !r.status().is_success() {
            return Err(format!("NanoBanana status {}", r.status().as_u16()));
        }
        let s: JsonValue = r.json().await.map_err(|e| e.to_string())?;
        let flag = s.get("data").and_then(|d| d.get("successFlag")).and_then(|f| f.as_i64());
        match flag {
            Some(1) => {
                return Ok(s.get("data").cloned().unwrap_or(JsonValue::Null));
            }
            Some(2) | Some(3) => {
                return Err(s
                    .get("data")
                    .and_then(|d| d.get("errorMessage"))
                    .and_then(JsonValue::as_str)
                    .unwrap_or("NanoBanana generation failed")
                    .to_string())
            }
            _ => {}
        }
    }
    Err("NanoBanana polling timeout".to_string())
}

fn url_encode(s: &str) -> String {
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

/// `normalize(responseBody, prompt)` asal.
pub fn normalize(response_body: &JsonValue, prompt: &str) -> JsonValue {
    let response = response_body.get("response");
    let url = response
        .and_then(|r| r.get("resultImageUrl"))
        .or_else(|| response.and_then(|r| r.get("originImageUrl")))
        .and_then(JsonValue::as_str)
        .filter(|s| !s.is_empty());
    match url {
        Some(u) => json!({"created": now_sec(), "data": [{"url": u, "revised_prompt": prompt}]}),
        None => json!({"created": now_sec(), "data": []}),
    }
}

pub fn module_name() -> &'static str {
    "open-sse/handlers/imageProviders/nanobanana.js"
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn build_body_text_to_image_typo_preserved() {
        let out = build_body(&serde_json::json!({"prompt": "p", "size": "1024x1792"}));
        assert_eq!(out["type"], "TEXTTOIAMGE");
        assert_eq!(out["image_size"], "9:16");
        assert_eq!(out["callBackUrl"], "https://localhost/callback");
        assert!(out.get("imageUrls").is_none());
    }

    #[test]
    fn build_body_edit_collects_urls() {
        let out = build_body(&serde_json::json!({"prompt": "p", "image": "data:x", "images": ["data:y"]}));
        assert_eq!(out["type"], "IMAGETOIAMGE");
        assert_eq!(out["imageUrls"][0], "data:y");
        assert_eq!(out["imageUrls"][1], "data:x");
    }

    #[test]
    fn normalize_result_url() {
        let out = normalize(&serde_json::json!({"response": {"resultImageUrl": "https://x/i.png"}}), "p");
        assert_eq!(out["data"][0]["url"], "https://x/i.png");
        assert_eq!(out["data"][0]["revised_prompt"], "p");
    }
}
