//! Port dari 9router `src/app/api/v1/messages/count_tokens/route.js`
//! (`POST /v1/messages/count_tokens`, `OPTIONS`, `estimateAnthropicInputTokens`).
//! Estimasi chars/4 persis asal (JS `String.length` = UTF-16 code units;
//! di Rust dihitung per-char = code points — beda untuk surrogate pair,
//! diterima sebagai padanan terdekat strlen JS tanpa crate UTF-16).

use axum::{
    body::Bytes,
    http::{HeaderMap, HeaderValue, StatusCode},
    response::{IntoResponse, Response},
    Json,
};
use serde_json::{json, Value};

fn cors_headers() -> HeaderMap {
    let mut h = HeaderMap::new();
    h.insert("Access-Control-Allow-Origin", HeaderValue::from_static("*"));
    h.insert(
        "Access-Control-Allow-Methods",
        HeaderValue::from_static("POST, OPTIONS"),
    );
    h.insert(
        "Access-Control-Allow-Headers",
        HeaderValue::from_static("*"),
    );
    h
}

fn count_value_chars(value: Option<&Value>) -> i64 {
    match value {
        None | Some(Value::Null) => 0,
        Some(Value::String(s)) => s.chars().count() as i64,
        Some(Value::Number(n)) => n.to_string().len() as i64,
        Some(Value::Bool(b)) => b.to_string().len() as i64,
        Some(Value::Array(arr)) => arr.iter().map(|v| count_value_chars(Some(v))).sum(),
        Some(Value::Object(obj)) => obj
            .iter()
            .map(|(k, v)| k.chars().count() as i64 + count_value_chars(Some(v)))
            .sum(),
    }
}

fn count_content_block_chars(block: Option<&Value>) -> i64 {
    match block {
        None | Some(Value::Null) => 0,
        Some(Value::String(s)) => s.chars().count() as i64,
        Some(v) if !v.is_object() => count_value_chars(Some(v)),
        Some(v) => match v.get("type").and_then(Value::as_str) {
            Some("text") => count_value_chars(v.get("text")),
            Some("tool_use") => {
                count_value_chars(v.get("name")) + count_value_chars(v.get("input"))
            }
            Some("tool_result") => count_value_chars(v.get("content")),
            Some("thinking") => count_value_chars(v.get("thinking")),
            _ => count_value_chars(Some(v)),
        },
    }
}

fn count_message_chars(message: &Value) -> i64 {
    if !message.is_object() {
        return 0;
    }
    match message.get("content") {
        Some(Value::String(s)) => s.chars().count() as i64,
        Some(Value::Array(arr)) => arr.iter().map(|b| count_content_block_chars(Some(b))).sum(),
        other => count_value_chars(other),
    }
}

/// `estimateAnthropicInputTokens(body)` — chars/4 dibulatkan ke atas.
pub fn estimate_anthropic_input_tokens(body: &Value) -> i64 {
    let messages: Vec<&Value> = body
        .get("messages")
        .and_then(Value::as_array)
        .map(|a| a.iter().collect())
        .unwrap_or_default();
    let mut total = count_value_chars(body.get("system")) + count_value_chars(body.get("tools"));
    for msg in messages {
        total += count_message_chars(msg);
    }
    (total + 3) / 4
}

/// `OPTIONS()` — CORS preflight.
pub async fn options() -> Response {
    let mut resp = Response::new(axum::body::Body::empty());
    *resp.headers_mut() = cors_headers();
    resp
}

/// `POST /v1/messages/count_tokens` — mock token count.
pub async fn post(body: Bytes) -> Response {
    let parsed: Value = match serde_json::from_slice(&body) {
        Ok(v) => v,
        Err(_) => {
            let mut resp = (
                StatusCode::BAD_REQUEST,
                Json(json!({ "error": "Invalid JSON body" })),
            )
                .into_response();
            resp.headers_mut().extend(cors_headers());
            return resp;
        }
    };
    let input_tokens = estimate_anthropic_input_tokens(&parsed);
    let mut resp = Json(json!({ "input_tokens": input_tokens })).into_response();
    resp.headers_mut().extend(cors_headers());
    resp
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn estimate_counts_system_tools_and_message_text() {
        let body = json!({
            "system": "abcd",
            "tools": [{"name": "x"}],
            "messages": [
                {"role": "user", "content": "hello world"},
                {"role": "assistant", "content": [{"type": "thinking", "thinking": "abcd"}, {"type": "text", "text": "efgh"}]}
            ]
        });
        // system 4 + tools: "name" 4 + "x" 1 = 5; msg1 11; msg2 4+4=8 → 28/4 = 7
        assert_eq!(estimate_anthropic_input_tokens(&body), 7);
    }

    #[test]
    fn estimate_empty_body_zero() {
        assert_eq!(estimate_anthropic_input_tokens(&json!({})), 0);
    }
}
