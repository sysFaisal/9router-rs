//! Port dari 9router `open-sse/handlers/embeddingProviders/ollamaLocal.js` — 1:1.
//!
//! `resolveOllamaLocalHost(creds)` sudah terport di
//! `crate::open_sse_config_providers::resolve_ollama_local_host`
//! (terdaftar sebagai `open_sse_config_providers`); dipakai apa adanya di
//! sini tanpa re-implementasi.

#![allow(dead_code)]

use serde_json::{json, Value as JsonValue};

use crate::open_sse_config_providers::resolve_ollama_local_host;

/// Adapter Ollama lokal (objek default-export asal).
#[derive(Debug, Clone, Default)]
pub struct OllamaLocalEmbeddingAdapter;

impl OllamaLocalEmbeddingAdapter {
    /// `buildUrl: (_model, creds)` — strip trailing `/`, `/v1/embeddings`,
    /// `/v1` (masing-masing satu kali, urutan asal), lalu + `/v1/embeddings`.
    pub fn build_url(&self, credentials: &JsonValue) -> String {
        let raw_host = resolve_ollama_local_host(Some(credentials));
        let host = raw_host
            .trim_end_matches('/')
            .strip_suffix("/v1/embeddings")
            .unwrap_or(raw_host.trim_end_matches('/'))
            .strip_suffix("/v1")
            .unwrap_or(raw_host.trim_end_matches('/'));
        format!("{host}/v1/embeddings")
    }

    /// `buildHeaders: (creds)` — `Authorization` hanya bila `apiKey` truthy.
    pub fn build_headers(&self, credentials: &JsonValue) -> JsonValue {
        let mut headers = json!({ "Content-Type": "application/json" });
        if let Some(api_key) = credentials
            .get("apiKey")
            .and_then(JsonValue::as_str)
            .filter(|s| !s.is_empty())
        {
            headers["Authorization"] = json!(format!("Bearer {api_key}"));
        }
        headers
    }

    /// `buildBody: (model, { input, encoding_format, dimensions })`
    /// (tanpa `input_type` — asal persis).
    pub fn build_body(
        &self,
        model: &str,
        input: &JsonValue,
        encoding_format: Option<&JsonValue>,
        dimensions: Option<&JsonValue>,
    ) -> JsonValue {
        let mut body = json!({ "model": model, "input": input });
        if let Some(enc) = encoding_format {
            if !enc.is_null() && enc != &JsonValue::Bool(false) {
                body["encoding_format"] = enc.clone();
            }
        }
        if let Some(dimensions) = dimensions {
            if !dimensions.is_null() && dimensions != &JsonValue::String(String::new()) {
                let dim = match dimensions {
                    JsonValue::Number(n) => n.as_f64().unwrap_or(f64::NAN),
                    JsonValue::String(s) => s.trim().parse::<f64>().unwrap_or(f64::NAN),
                    _ => f64::NAN,
                };
                if dim.is_finite() && dim > 0.0 {
                    body["dimensions"] = json!(dim);
                }
            }
        }
        body
    }

    /// `normalize: (responseBody) => responseBody`.
    pub fn normalize(&self, response_body: JsonValue) -> JsonValue {
        response_body
    }
}

pub fn module_name() -> &'static str {
    "open-sse/handlers/embeddingProviders/ollamaLocal.js"
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn open_sse_handlers_embedding_providers_ollama_local_adapter() {
        let adapter = OllamaLocalEmbeddingAdapter;
        assert_eq!(
            adapter.build_url(&json!({})),
            "http://localhost:11434/v1/embeddings"
        );
        assert_eq!(
            adapter.build_url(&json!({
                "providerSpecificData": { "baseUrl": "http://h:11434/v1/" }
            })),
            "http://h:11434/v1/embeddings"
        );
        let headers = adapter.build_headers(&json!({ "apiKey": "k" }));
        assert_eq!(headers["Authorization"], "Bearer k");
        let body = adapter.build_body("nomic-embed-text", &json!("x"), None, Some(&json!(768)));
        assert_eq!(body["dimensions"], json!(768.0));
    }
}
