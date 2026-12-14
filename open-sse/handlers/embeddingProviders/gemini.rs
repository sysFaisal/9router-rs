//! Port dari 9router `open-sse/handlers/embeddingProviders/gemini.js` — 1:1.
//!
//! Google Gemini embeddings — `embedContent` / `batchEmbedContents`.
//! `BASE` lokal, `modelPath` lokal, bentuk adapter sama seperti
//! [`super::openai::OpenAiEmbeddingAdapter`] di folder ini.

#![allow(dead_code)]

use serde_json::{json, Value as JsonValue};

/// `BASE` asal.
pub const BASE: &str = "https://generativelanguage.googleapis.com/v1beta";

/// `modelPath(model)` asal: prefix `models/` bila belum ada.
pub fn model_path(model: &str) -> String {
    if model.starts_with("models/") {
        model.to_string()
    } else {
        format!("models/{model}")
    }
}

/// `encodeURIComponent` asal (subset yang relevan untuk api key).
fn encode_uri_component(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for byte in value.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'!' | b'~' | b'*'
            | b'\'' | b'(' | b')' => out.push(byte as char),
            _ => out.push_str(&format!("%{byte:02X}")),
        }
    }
    out
}

/// Truthiness JS untuk `credentials.apiKey || credentials.accessToken`.
fn cred_token(credentials: &JsonValue, key: &str) -> Option<String> {
    credentials.get(key).and_then(JsonValue::as_str).map(str::to_string)
}

/// Adapter Gemini embeddings (objek default-export asal).
#[derive(Debug, Clone, Default)]
pub struct GeminiEmbeddingAdapter;

impl GeminiEmbeddingAdapter {
    /// `buildUrl: (model, creds, { input } = {})`.
    pub fn build_url(&self, model: &str, credentials: &JsonValue, input: &JsonValue) -> String {
        let api_key = cred_token(credentials, "apiKey")
            .filter(|s| !s.is_empty())
            .or_else(|| cred_token(credentials, "accessToken"))
            .unwrap_or_default();
        let path = model_path(model);
        let op = if input.is_array() {
            "batchEmbedContents"
        } else {
            "embedContent"
        };
        format!("{BASE}/{path}:{op}?key={}", encode_uri_component(&api_key))
    }

    /// `buildHeaders: () => ({ "Content-Type": "application/json" })`.
    pub fn build_headers(&self) -> JsonValue {
        json!({ "Content-Type": "application/json" })
    }

    /// `buildBody: (model, { input, dimensions })`.
    /// `input_type` tidak pernah dikirim adapter ini (asal persis).
    pub fn build_body(&self, model: &str, input: &JsonValue, dimensions: Option<&JsonValue>) -> JsonValue {
        let m = model_path(model);
        let output_dimensionality = dimensions.and_then(|v| match v {
            JsonValue::Number(n) => n.as_f64(),
            JsonValue::String(s) => s.trim().parse::<f64>().ok(),
            _ => None,
        });
        let has_output_dimensionality =
            output_dimensionality.map(|n| n.is_finite() && n > 0.0).unwrap_or(false);
        let make_request = |text: &JsonValue| {
            let mut request = json!({
                "model": m,
                "content": { "parts": [{ "text": js_string(text) }] },
            });
            if has_output_dimensionality {
                request["outputDimensionality"] = json!(output_dimensionality.unwrap());
            }
            request
        };
        match input {
            JsonValue::Array(items) => json!({
                "requests": items.iter().map(&make_request).collect::<Vec<_>>(),
            }),
            _ => make_request(input),
        }
    }

    /// `normalize: (responseBody, model)`.
    pub fn normalize(&self, response_body: &JsonValue, model: &str) -> JsonValue {
        if response_body.get("object").and_then(JsonValue::as_str) == Some("list")
            && response_body.get("data").map(|d| d.is_array()).unwrap_or(false)
        {
            return response_body.clone();
        }
        let mut items: Vec<JsonValue> = Vec::new();
        if let Some(embeddings) = response_body.get("embeddings").and_then(JsonValue::as_array) {
            for (idx, emb) in embeddings.iter().enumerate() {
                let values = emb
                    .get("values")
                    .cloned()
                    .unwrap_or_else(|| JsonValue::Array(Vec::new()));
                items.push(json!({
                    "object": "embedding",
                    "index": idx,
                    "embedding": values,
                }));
            }
        } else if let Some(values) = response_body
            .get("embedding")
            .and_then(|e| e.get("values"))
            .cloned()
        {
            items.push(json!({
                "object": "embedding",
                "index": 0,
                "embedding": values,
            }));
        }
        json!({
            "object": "list",
            "data": items,
            "model": model,
            "usage": { "prompt_tokens": 0, "total_tokens": 0 },
        })
    }
}

/// `String(text)` JS untuk nilai input apa pun.
fn js_string(value: &JsonValue) -> String {
    match value {
        JsonValue::String(s) => s.clone(),
        JsonValue::Null => "null".to_string(),
        JsonValue::Bool(b) => b.to_string(),
        JsonValue::Number(n) => n.to_string(),
        _ => serde_json::to_string(value).unwrap_or_default(),
    }
}

pub fn module_name() -> &'static str {
    "open-sse/handlers/embeddingProviders/gemini.js"
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn open_sse_handlers_embedding_providers_gemini_adapter() {
        let adapter = GeminiEmbeddingAdapter;
        let url = adapter.build_url(
            "gemini-embedding-001",
            &json!({ "apiKey": "k e y" }),
            &json!("halo"),
        );
        assert_eq!(
            url,
            "https://generativelanguage.googleapis.com/v1beta/models/gemini-embedding-001:embedContent?key=k%20e%20y"
        );
        let batch = adapter.build_url(
            "models/gemini-embedding-001",
            &json!({ "accessToken": "tok" }),
            &json!(["a", "b"]),
        );
        assert!(batch.ends_with(":batchEmbedContents?key=tok"));

        let body = adapter.build_body(
            "text-embedding-004",
            &json!(["a"]),
            Some(&json!(256)),
        );
        assert_eq!(body["requests"][0]["model"], "models/text-embedding-004");
        assert_eq!(body["requests"][0]["outputDimensionality"], json!(256.0));

        let normalized = adapter.normalize(
            &json!({ "embedding": { "values": [0.1, 0.2] } }),
            "gemini-embedding-001",
        );
        assert_eq!(normalized["data"][0]["embedding"], json!([0.1, 0.2]));
        assert_eq!(normalized["usage"]["total_tokens"], json!(0));
    }
}
