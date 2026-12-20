//! Port dari 9router `src/app/api/provider-nodes/validate/route.js`
//! (`POST /api/provider-nodes/validate`).
//!
//! ponytail: `assertPublicUrl` asal = layer-1 literal SSRF di
//! `open_sse_handlers_search_callers::assert_public_url` (sumber sama,
//! `src/shared/utils/ssrfGuard.rs` Rust masih stub). Guard ini hanya
//! fail-closed untuk caller non-local (isLocalRequest), persis asal.

use axum::{
    body::Bytes,
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Response},
    Json,
};
use serde_json::{json, Value};
use std::error::Error as _;
use std::time::Duration;

fn is_valid_url(raw: &str) -> bool {
    url::Url::parse(raw).is_ok()
}

fn get_models_error_message(status: u16) -> String {
    match status {
        401 | 403 => "API key unauthorized".to_string(),
        404 => "/models endpoint not found - try chat validation with model ID".to_string(),
        s if s >= 500 => "Server error - try again later".to_string(),
        _ => format!("Unexpected response ({status})"),
    }
}

fn get_chat_error_message(status: u16) -> String {
    match status {
        401 | 403 => "API key unauthorized".to_string(),
        400 => "Invalid model or bad request".to_string(),
        404 => "Chat endpoint not found".to_string(),
        s if s >= 500 => "Server error - try again later".to_string(),
        _ => format!("Chat request failed ({status})"),
    }
}

async fn fetch_with_timeout(
    client: &reqwest::Client,
    url: &str,
    method: reqwest::Method,
    headers: Vec<(String, String)>,
    body: Option<Value>,
) -> Result<reqwest::Response, reqwest::Error> {
    let mut req = client.request(method, url);
    for (k, v) in headers {
        req = req.header(k, v);
    }
    if let Some(b) = body {
        req = req.json(&b);
    }
    req.timeout(Duration::from_secs(10)).send().await
}

fn get_error_message(e: &reqwest::Error) -> String {
    if e.is_timeout() {
        return "Request timeout (>10s) - provider node not responding".to_string();
    }
    if e.is_connect() {
        if let Some(source) = e.source() {
            let text = source.to_string();
            if text.contains("connection refused") {
                return "Connection refused - provider node offline or unreachable".to_string();
            }
        }
        return "Network connection failed - check URL and network connectivity".to_string();
    }
    "Network connection failed - check URL and network connectivity".to_string()
}

/// `POST /api/provider-nodes/validate`
pub async fn post(headers: HeaderMap, body: Bytes) -> Response {
    let parsed: Value = match serde_json::from_slice(&body) {
        Ok(v) => v,
        Err(_) => {
            return (StatusCode::INTERNAL_SERVER_ERROR, Json(json!({ "valid": false, "error": "Network connection failed - check URL and network connectivity" }))).into_response()
        }
    };
    let base_url = parsed
        .get("baseUrl")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    let api_key = parsed
        .get("apiKey")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    let node_type = parsed
        .get("type")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    let model_id = parsed
        .get("modelId")
        .and_then(Value::as_str)
        .map(str::to_string);

    if base_url.is_empty() || api_key.is_empty() {
        return (
            StatusCode::BAD_REQUEST,
            Json(json!({ "error": "Base URL and API key required" })),
        )
            .into_response();
    }
    if !is_valid_url(&base_url) {
        return (
            StatusCode::BAD_REQUEST,
            Json(json!({ "error": "Invalid URL format" })),
        )
            .into_response();
    }

    if !crate::stub_dashboardGuard::is_local_request(&headers) {
        if crate::open_sse_handlers_search_callers::assert_public_url(&base_url).is_err() {
            return (
                StatusCode::BAD_REQUEST,
                Json(json!({ "error": "URL not allowed" })),
            )
                .into_response();
        }
    }

    let client = reqwest::Client::new();
    let validate = async || -> Result<Response, reqwest::Error> {
        // Custom Embedding: POST /embeddings langsung
        if node_type == "custom-embedding" {
            let normalized = base_url
                .trim()
                .strip_suffix('/')
                .unwrap_or(base_url.trim())
                .to_string();
            let Some(model_id) = model_id.clone().filter(|m| !m.trim().is_empty()) else {
                return Ok(Json(json!({ "valid": false, "error": "Model ID required for embedding validation" })).into_response());
            };
            let res = fetch_with_timeout(
                &client,
                &format!("{normalized}/embeddings"),
                reqwest::Method::POST,
                vec![
                    ("authorization".into(), format!("Bearer {api_key}")),
                    ("content-type".into(), "application/json".into()),
                ],
                Some(json!({ "model": model_id.trim(), "input": "ping" })),
            )
            .await?;
            let status = res.status();
            if status.is_success() {
                let data: Value = res.json().await.unwrap_or(Value::Null);
                let dims = data
                    .get("data")
                    .and_then(Value::as_array)
                    .and_then(|a| a.first())
                    .and_then(|d| d.get("embedding"))
                    .and_then(Value::as_array)
                    .map(|a| a.len());
                return Ok(Json(
                    json!({ "valid": true, "method": "embeddings", "dimensions": dims }),
                )
                .into_response());
            }
            if status.as_u16() == 401 || status.as_u16() == 403 {
                return Ok(
                    Json(json!({ "valid": false, "error": "API key unauthorized" }))
                        .into_response(),
                );
            }
            let err_body = res.text().await.unwrap_or_default();
            let truncated: String = err_body.chars().take(200).collect();
            return Ok(Json(json!({
                "valid": false,
                "error": format!("Embeddings request failed ({}){}", status.as_u16(), if truncated.is_empty() { String::new() } else { format!(": {truncated}") }),
                "method": "embeddings"
            }))
            .into_response());
        }

        // Anthropic Compatible: GET /models lalu fallback chat
        if node_type == "anthropic-compatible" {
            let mut normalized = base_url
                .trim()
                .strip_suffix('/')
                .unwrap_or(base_url.trim())
                .to_string();
            if let Some(s) = normalized.strip_suffix("/messages") {
                normalized = s.to_string();
            }
            let res = fetch_with_timeout(
                &client,
                &format!("{normalized}/models"),
                reqwest::Method::GET,
                vec![
                    ("x-api-key".into(), api_key.clone()),
                    ("anthropic-version".into(), "2023-06-01".into()),
                    ("authorization".into(), format!("Bearer {api_key}")),
                ],
                None,
            )
            .await?;
            if res.status().is_success() {
                return Ok(Json(json!({ "valid": true })).into_response());
            }
            if res.status().as_u16() == 401 || res.status().as_u16() == 403 {
                return Ok(
                    Json(json!({ "valid": false, "error": "API key unauthorized" }))
                        .into_response(),
                );
            }
            if let Some(model_id) = model_id.clone() {
                let chat_res = fetch_with_timeout(
                    &client,
                    &format!("{normalized}/chat/completions"),
                    reqwest::Method::POST,
                    vec![
                        ("authorization".into(), format!("Bearer {api_key}")),
                        ("content-type".into(), "application/json".into()),
                        ("x-api-key".into(), api_key.clone()),
                        ("anthropic-version".into(), "2023-06-01".into()),
                    ],
                    Some(json!({
                        "model": model_id,
                        "messages": [{ "role": "user", "content": "ping" }],
                        "max_tokens": 1
                    })),
                )
                .await?;
                if chat_res.status().is_success() {
                    return Ok(Json(json!({ "valid": true, "method": "chat" })).into_response());
                }
                let st = chat_res.status().as_u16();
                return Ok(Json(json!({ "valid": false, "error": get_chat_error_message(st), "method": "chat" })).into_response());
            }
            let st = res.status().as_u16();
            return Ok(
                Json(json!({ "valid": false, "error": get_models_error_message(st) }))
                    .into_response(),
            );
        }

        // OpenAI Compatible (default): GET /models lalu fallback chat
        let normalized = base_url
            .trim()
            .strip_suffix('/')
            .unwrap_or(base_url.trim())
            .to_string();
        let res = fetch_with_timeout(
            &client,
            &format!("{normalized}/models"),
            reqwest::Method::GET,
            vec![("authorization".into(), format!("Bearer {api_key}"))],
            None,
        )
        .await?;
        if res.status().is_success() {
            return Ok(Json(json!({ "valid": true })).into_response());
        }
        if res.status().as_u16() == 401 || res.status().as_u16() == 403 {
            return Ok(
                Json(json!({ "valid": false, "error": "API key unauthorized" })).into_response(),
            );
        }
        if let Some(model_id) = model_id.clone() {
            let chat_res = fetch_with_timeout(
                &client,
                &format!("{normalized}/chat/completions"),
                reqwest::Method::POST,
                vec![
                    ("authorization".into(), format!("Bearer {api_key}")),
                    ("content-type".into(), "application/json".into()),
                ],
                Some(json!({
                    "model": model_id,
                    "messages": [{ "role": "user", "content": "ping" }],
                    "max_tokens": 1
                })),
            )
            .await?;
            if chat_res.status().is_success() {
                return Ok(Json(json!({ "valid": true, "method": "chat" })).into_response());
            }
            let st = chat_res.status().as_u16();
            return Ok(Json(
                json!({ "valid": false, "error": get_chat_error_message(st), "method": "chat" }),
            )
            .into_response());
        }
        let st = res.status().as_u16();
        Ok(Json(json!({ "valid": false, "error": get_models_error_message(st) })).into_response())
    };
    let result = validate().await;

    match result {
        Ok(resp) => resp,
        Err(e) => {
            // ponytail: error cause codes JS (ECONNREFUSED/dll) tidak ada
            // padanan langsung di reqwest; pesan generik dipertahankan.
            let _ = get_error_message(&e);
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(json!({ "valid": false, "error": get_error_message(&e) })),
            )
                .into_response()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn url_validation_and_messages_match_js() {
        assert!(is_valid_url("https://example.com/v1"));
        assert!(!is_valid_url("not a url"));
        assert_eq!(get_models_error_message(401), "API key unauthorized");
        assert_eq!(get_chat_error_message(400), "Invalid model or bad request");
    }
}
