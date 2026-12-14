//! Port dari 9router `open-sse/handlers/imageProviders/blackForestLabs.js` — 1:1.
//! Black Forest Labs (FLUX) — async submit + polling_url.

#![allow(dead_code)]

use serde_json::{json, Value as JsonValue};

use crate::open_sse_handlers_image_providers__base::{
    cred_key, image_base_url, now_ms, now_sec, parse_size_dims, sleep, POLL_INTERVAL_MS,
    POLL_TIMEOUT_MS,
};

/// `async: true` asal.
pub const IS_ASYNC: bool = true;

/// `BASE_URL` asal (`PROVIDER_MEDIA["black-forest-labs"].imageConfig.baseUrl`).
fn base_url() -> String {
    image_base_url("black-forest-labs").unwrap_or_default().to_string()
}

/// `buildUrl(model)` asal.
pub fn build_url(model: &str) -> String {
    format!("{}/{}", base_url(), model)
}

/// `buildHeaders(creds)` asal.
pub fn build_headers(creds: &JsonValue) -> Vec<(String, String)> {
    let key = cred_key(creds).unwrap_or_default();
    vec![
        ("Content-Type".to_string(), "application/json".to_string()),
        ("x-key".to_string(), key),
    ]
}

/// `buildBody(_model, body)` asal.
pub fn build_body(body: &JsonValue) -> JsonValue {
    let mut req = serde_json::Map::new();
    req.insert(
        "prompt".to_string(),
        body.get("prompt").cloned().unwrap_or(JsonValue::Null),
    );
    if let Some(size) = body.get("size").and_then(JsonValue::as_str) {
        if !size.is_empty() {
            let (w, h) = parse_size_dims(size);
            // JS: `if (w) req.width = w` — NaN/0 falsy.
            if !w.is_nan() && w != 0.0 {
                req.insert("width".to_string(), json!(w as i64));
            }
            if !h.is_nan() && h != 0.0 {
                req.insert("height".to_string(), json!(h as i64));
            }
        }
    }
    if let Some(image) = body.get("image").filter(|v| !v.is_null()) {
        req.insert("image_prompt".to_string(), image.clone());
    }
    JsonValue::Object(req)
}

/// `parseResponse(response, { headers })` asal — async polling. `headers`
/// adalah header request build yang mengandung `x-key` (pola imageCore).
pub async fn parse_response(
    response: reqwest::Response,
    headers: &[(String, String)],
) -> Result<JsonValue, String> {
    let data: JsonValue = response.json().await.map_err(|e| e.to_string())?;
    let polling_url = data
        .get("polling_url")
        .and_then(JsonValue::as_str)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| "BFL: no polling_url returned".to_string())?
        .to_string();
    let x_key = headers
        .iter()
        .find(|(k, _)| k.eq_ignore_ascii_case("x-key"))
        .map(|(_, v)| v.clone())
        .unwrap_or_default();
    let deadline = now_ms() + POLL_TIMEOUT_MS as u128;
    let client = reqwest::Client::new();
    while now_ms() < deadline {
        sleep(POLL_INTERVAL_MS).await;
        let r = client
            .get(&polling_url)
            .header("x-key", &x_key)
            .header("Accept", "application/json")
            .send()
            .await
            .map_err(|e| e.to_string())?;
        if !r.status().is_success() {
            return Err(format!("BFL status {}", r.status().as_u16()));
        }
        let s: JsonValue = r.json().await.map_err(|e| e.to_string())?;
        match s.get("status").and_then(JsonValue::as_str) {
            Some("Ready") => return Ok(s),
            Some("Error") | Some("Failed") => {
                return Err(s
                    .get("error")
                    .and_then(JsonValue::as_str)
                    .unwrap_or("BFL generation failed")
                    .to_string())
            }
            _ => {}
        }
    }
    Err("BFL polling timeout".to_string())
}

/// `normalize(responseBody)` asal.
pub fn normalize(response_body: &JsonValue) -> JsonValue {
    let sample = response_body
        .get("result")
        .and_then(|r| r.get("sample"))
        .and_then(JsonValue::as_str)
        .filter(|s| !s.is_empty());
    match sample {
        Some(url) => json!({"created": now_sec(), "data": [{"url": url}]}),
        None => json!({"created": now_sec(), "data": []}),
    }
}

pub fn module_name() -> &'static str {
    "open-sse/handlers/imageProviders/blackForestLabs.js"
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn build_body_dims_and_image() {
        let out = build_body(&serde_json::json!({"prompt": "p", "size": "1024x768", "image": "img"}));
        assert_eq!(out["width"], 1024);
        assert_eq!(out["height"], 768);
        assert_eq!(out["image_prompt"], "img");
    }

    #[test]
    fn normalize_sample() {
        let out = normalize(&serde_json::json!({"result": {"sample": "https://x/y.png"}}));
        assert_eq!(out["data"][0]["url"], "https://x/y.png");
        assert_eq!(normalize(&serde_json::json!({}))["data"], serde_json::json!([]));
    }

    #[test]
    fn headers_carry_x_key() {
        let creds = serde_json::json!({"apiKey": "k1"});
        let h = build_headers(&creds);
        assert!(h.iter().any(|(k, v)| k == "x-key" && v == "k1"));
        assert_eq!(build_url("flux-dev"), "https://api.bfl.ai/v1/flux-dev");
    }
}
