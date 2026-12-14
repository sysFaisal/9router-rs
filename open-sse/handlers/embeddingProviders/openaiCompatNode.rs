//! Port dari 9router `open-sse/handlers/embeddingProviders/openaiCompatNode.js` — 1:1.
//!
//! Custom node providers (`openai-compatible-*` / `custom-embedding-*`):
//! baseUrl dari credentials, fallback `https://api.openai.com/v1` persis
//! asal (di atas adapter OpenAI `"openai"`).

#![allow(dead_code)]

use serde_json::{json, Value as JsonValue};

use crate::open_sse_handlers_embedding_providers_openai::{
    create_openai_embedding_adapter, BuildBodyParams, OpenAiEmbeddingAdapter,
};

/// `creds?.providerSpecificData?.baseUrl` asal (truthiness JS: string
/// kosong jatuh ke default).
fn raw_base_url<'a>(credentials: &'a JsonValue) -> Option<&'a str> {
    credentials
        .get("providerSpecificData")
        .and_then(|d| d.get("baseUrl"))
        .and_then(JsonValue::as_str)
        .filter(|s| !s.is_empty())
}

/// Adapter node kompatibel-OpenAI (`{ ...baseAdapter, buildUrl }` asal).
#[derive(Debug, Clone)]
pub struct OpenAiCompatNodeAdapter {
    base: OpenAiEmbeddingAdapter,
}

impl Default for OpenAiCompatNodeAdapter {
    fn default() -> Self {
        Self::new()
    }
}

impl OpenAiCompatNodeAdapter {
    pub fn new() -> Self {
        Self {
            base: create_openai_embedding_adapter("openai"),
        }
    }

    /// `buildUrl: (_model, creds)` — strip SATU trailing `/` lalu SATU
    /// `/embeddings` (regex asal tanpa `g`), lalu + `/embeddings`.
    pub fn build_url(&self, credentials: &JsonValue) -> String {
        let raw = raw_base_url(credentials).unwrap_or("https://api.openai.com/v1");
        let base_url = raw
            .strip_suffix('/')
            .unwrap_or(raw)
            .strip_suffix("/embeddings")
            .unwrap_or(raw.strip_suffix('/').unwrap_or(raw));
        format!("{base_url}/embeddings")
    }

    /// `buildHeaders`/`buildBody`/`normalize` warisan base adapter.
    pub fn build_headers(&self, credentials: &JsonValue) -> JsonValue {
        self.base.build_headers(credentials)
    }

    pub fn build_body(&self, model: &str, params: &BuildBodyParams) -> JsonValue {
        self.base.build_body(model, params)
    }

    pub fn normalize(&self, response_body: JsonValue) -> JsonValue {
        self.base.normalize(response_body)
    }
}

pub fn module_name() -> &'static str {
    "open-sse/handlers/embeddingProviders/openaiCompatNode.js"
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn open_sse_handlers_embedding_providers_openai_compat_node_url() {
        let adapter = OpenAiCompatNodeAdapter::new();
        assert_eq!(
            adapter.build_url(&json!({})),
            "https://api.openai.com/v1/embeddings"
        );
        assert_eq!(
            adapter.build_url(&json!({
                "providerSpecificData": { "baseUrl": "http://h/v1/embeddings" }
            })),
            "http://h/v1/embeddings"
        );
    }
}
