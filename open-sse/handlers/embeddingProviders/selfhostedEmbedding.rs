//! Port dari 9router `open-sse/handlers/embeddingProviders/selfhostedEmbedding.js` — 1:1.
//!
//! Self-hosted embeddings — seperti openaiCompatNode, tapi baseUrl WAJIB.
//! Tanpa baseUrl: [`MissingBaseUrlError`] (bukan fallback ke OpenAI) —
//! `embeddingsCore` mengubahnya menjadi error 400 konfigurasi.

#![allow(dead_code)]

use serde_json::{json, Value as JsonValue};
use std::fmt;

use crate::open_sse_handlers_embedding_providers_openai::{
    create_openai_embedding_adapter, BuildBodyParams, OpenAiEmbeddingAdapter,
};

/// `MissingBaseUrlError` asal (`name`/`isConfigError` dipertahankan sebagai
/// field agar pemanggil bisa membedakan error konfigurasi).
#[derive(Debug, Clone)]
pub struct MissingBaseUrlError {
    pub message: String,
    pub name: &'static str,
    pub is_config_error: bool,
}

impl MissingBaseUrlError {
    pub fn new() -> Self {
        Self {
            message: "Self-hosted Embedding needs an endpoint: set this connection's baseUrl to \
                      the OpenAI base URL of your server, e.g. http://host:8080/v1 (note the /v1 — \
                      \"/embeddings\" is appended to it). Refusing to fall back to api.openai.com, \
                      which would send your input and API key to OpenAI."
                .to_string(),
            name: "MissingBaseUrlError",
            is_config_error: true,
        }
    }
}

impl Default for MissingBaseUrlError {
    fn default() -> Self {
        Self::new()
    }
}

impl fmt::Display for MissingBaseUrlError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.message)
    }
}

impl std::error::Error for MissingBaseUrlError {}

/// Adapter self-hosted (`{ ...baseAdapter, buildUrl }` asal).
#[derive(Debug, Clone)]
pub struct SelfhostedEmbeddingAdapter {
    base: OpenAiEmbeddingAdapter,
}

impl Default for SelfhostedEmbeddingAdapter {
    fn default() -> Self {
        Self::new()
    }
}

impl SelfhostedEmbeddingAdapter {
    pub fn new() -> Self {
        Self {
            base: create_openai_embedding_adapter("openai"),
        }
    }

    /// `buildUrl: (_model, creds)` asal — trim, strip SATU trailing `/`
    /// lalu SATU `/embeddings`, lalu + `/embeddings`; kosong ->
    /// [`MissingBaseUrlError`].
    pub fn build_url(
        &self,
        credentials: &JsonValue,
    ) -> Result<String, MissingBaseUrlError> {
        let raw = credentials
            .get("providerSpecificData")
            .and_then(|d| d.get("baseUrl"));
        let raw_str = raw.and_then(JsonValue::as_str).unwrap_or("");
        let trimmed = raw_str.trim();
        if trimmed.is_empty() {
            return Err(MissingBaseUrlError::new());
        }
        let base_url = trimmed
            .strip_suffix('/')
            .unwrap_or(trimmed)
            .strip_suffix("/embeddings")
            .unwrap_or(trimmed.strip_suffix('/').unwrap_or(trimmed));
        Ok(format!("{base_url}/embeddings"))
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
    "open-sse/handlers/embeddingProviders/selfhostedEmbedding.js"
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn open_sse_handlers_embedding_providers_selfhosted_requires_base_url() {
        let adapter = SelfhostedEmbeddingAdapter::new();
        let err = adapter.build_url(&json!({})).unwrap_err();
        assert_eq!(err.name, "MissingBaseUrlError");
        assert!(err.is_config_error);
        assert!(err.message.contains("Refusing to fall back to api.openai.com"));
        assert_eq!(
            adapter
                .build_url(&json!({
                    "providerSpecificData": { "baseUrl": " http://h:8080/v1 " }
                }))
                .unwrap(),
            "http://h:8080/v1/embeddings"
        );
    }
}
