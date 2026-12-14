//! Port dari 9router `open-sse/handlers/embeddingProviders/index.js` — 1:1.
//!
//! Registry adapter embeddings. `ADAPTERS`/`OPENAI_COMPAT_PROVIDERS`/
//! `getEmbeddingAdapter` asal dipertahankan persis; objek adapter JS
//! menjadi enum [`EmbeddingAdapter`] dengan method seragam
//! (`build_url`/`build_headers`/`build_body`/`normalize`) — di atas
//! implementasi per-provider di folder ini.
//!
//! Perbedaan yang dipaksa bentuk: `build_url` asal tidak pernah menolak
//! kecuali selfhosted (`MissingBaseUrlError`); di sini kegagalan itu
//! dikembalikan sebagai `Err(String)` dari [`EmbeddingAdapter::build_url`]
//! dan `embeddingsCore` mengubahnya menjadi 400 — semantik yang sama.

#![allow(dead_code)]

use serde_json::Value as JsonValue;

use crate::open_sse_handlers_embedding_providers_gemini::GeminiEmbeddingAdapter;
use crate::open_sse_handlers_embedding_providers_github::GithubEmbeddingAdapter;
use crate::open_sse_handlers_embedding_providers_ollama_local::OllamaLocalEmbeddingAdapter;
use crate::open_sse_handlers_embedding_providers_openai::{
    create_openai_embedding_adapter, BuildBodyParams, OpenAiEmbeddingAdapter,
};
use crate::open_sse_handlers_embedding_providers_openai_compat_node::OpenAiCompatNodeAdapter;
use crate::open_sse_handlers_embedding_providers_selfhosted_embedding::SelfhostedEmbeddingAdapter;

/// `OPENAI_COMPAT_PROVIDERS` asal.
pub const OPENAI_COMPAT_PROVIDERS: &[&str] = &[
    "openai", "openrouter", "mistral", "voyage-ai", "fireworks", "together", "nebius", "nvidia",
    "jina-ai", "vercel-ai-gateway",
];

/// Satu adapter embedding (padanan objek adapter JS asal).
#[derive(Debug, Clone)]
pub enum EmbeddingAdapter {
    OpenAi(OpenAiEmbeddingAdapter),
    Gemini(GeminiEmbeddingAdapter),
    Github(GithubEmbeddingAdapter),
    Selfhosted(SelfhostedEmbeddingAdapter),
    OllamaLocal(OllamaLocalEmbeddingAdapter),
    OpenAiCompatNode(OpenAiCompatNodeAdapter),
}

impl EmbeddingAdapter {
    /// `buildUrl(model, creds, ctx)` asal — `ctx.input` hanya dibutuhkan
    /// adapter Gemini (`embedContent` vs `batchEmbedContents`).
    pub fn build_url(
        &self,
        model: &str,
        credentials: &JsonValue,
        input: &JsonValue,
    ) -> Result<String, String> {
        match self {
            EmbeddingAdapter::OpenAi(a) => a.build_url().ok_or_else(|| {
                format!("no embeddings endpoint configured for provider {}", a.provider_id)
            }),
            EmbeddingAdapter::Gemini(a) => Ok(a.build_url(model, credentials, input)),
            EmbeddingAdapter::Github(a) => a.build_url().ok_or_else(|| {
                "no embeddings endpoint configured for provider github".to_string()
            }),
            EmbeddingAdapter::Selfhosted(a) => a.build_url(credentials).map_err(|e| e.to_string()),
            EmbeddingAdapter::OllamaLocal(a) => Ok(a.build_url(credentials)),
            EmbeddingAdapter::OpenAiCompatNode(a) => Ok(a.build_url(credentials)),
        }
    }

    /// `buildHeaders(creds, ctx)` asal.
    pub fn build_headers(&self, credentials: &JsonValue) -> JsonValue {
        match self {
            EmbeddingAdapter::OpenAi(a) => a.build_headers(credentials),
            EmbeddingAdapter::Gemini(a) => a.build_headers(),
            EmbeddingAdapter::Github(a) => a.build_headers(credentials),
            EmbeddingAdapter::Selfhosted(a) => a.build_headers(credentials),
            EmbeddingAdapter::OllamaLocal(a) => a.build_headers(credentials),
            EmbeddingAdapter::OpenAiCompatNode(a) => a.build_headers(credentials),
        }
    }

    /// `buildBody(model, params)` asal. `encoding_format`/`input_type`
    /// yang tidak relevan untuk adapter tertentu diabaikan persis asal
    /// (Gemini dan Ollama tidak pernah mengirim `input_type`).
    pub fn build_body(&self, model: &str, params: &BuildBodyParams) -> JsonValue {
        match self {
            EmbeddingAdapter::OpenAi(a) => a.build_body(model, params),
            EmbeddingAdapter::Gemini(a) => a.build_body(
                model,
                &params.input,
                params.dimensions.as_ref(),
            ),
            EmbeddingAdapter::Github(a) => a.build_body(model, params),
            EmbeddingAdapter::Selfhosted(a) => a.build_body(model, params),
            EmbeddingAdapter::OllamaLocal(a) => a.build_body(
                model,
                &params.input,
                params.encoding_format.as_ref(),
                params.dimensions.as_ref(),
            ),
            EmbeddingAdapter::OpenAiCompatNode(a) => a.build_body(model, params),
        }
    }

    /// `normalize(responseBody, model)` asal.
    pub fn normalize(&self, response_body: JsonValue, model: &str) -> JsonValue {
        match self {
            EmbeddingAdapter::OpenAi(a) => a.normalize(response_body),
            EmbeddingAdapter::Gemini(a) => a.normalize(&response_body, model),
            EmbeddingAdapter::Github(a) => a.normalize(response_body),
            EmbeddingAdapter::Selfhosted(a) => a.normalize(response_body),
            EmbeddingAdapter::OllamaLocal(a) => a.normalize(response_body),
            EmbeddingAdapter::OpenAiCompatNode(a) => a.normalize(response_body),
        }
    }
}

/// `getEmbeddingAdapter(provider)` asal.
pub fn get_embedding_adapter(provider: &str) -> Option<EmbeddingAdapter> {
    if OPENAI_COMPAT_PROVIDERS.contains(&provider) {
        return Some(EmbeddingAdapter::OpenAi(create_openai_embedding_adapter(
            provider,
        )));
    }
    match provider {
        "gemini" | "google_ai_studio" => {
            Some(EmbeddingAdapter::Gemini(GeminiEmbeddingAdapter))
        }
        "github" => Some(EmbeddingAdapter::Github(GithubEmbeddingAdapter::new())),
        "selfhosted-embedding" => Some(EmbeddingAdapter::Selfhosted(
            SelfhostedEmbeddingAdapter::new(),
        )),
        "ollama-local" => Some(EmbeddingAdapter::OllamaLocal(
            OllamaLocalEmbeddingAdapter,
        )),
        _ if provider.starts_with("openai-compatible-")
            || provider.starts_with("custom-embedding-") =>
        {
            Some(EmbeddingAdapter::OpenAiCompatNode(
                OpenAiCompatNodeAdapter::new(),
            ))
        }
        _ => None,
    }
}

pub fn module_name() -> &'static str {
    "open-sse/handlers/embeddingProviders/index.js"
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn open_sse_handlers_embedding_providers_index_lookup() {
        assert!(get_embedding_adapter("openai").is_some());
        assert!(get_embedding_adapter("gemini").is_some());
        assert!(get_embedding_adapter("google_ai_studio").is_some());
        assert!(get_embedding_adapter("github").is_some());
        assert!(get_embedding_adapter("selfhosted-embedding").is_some());
        assert!(get_embedding_adapter("ollama-local").is_some());
        assert!(get_embedding_adapter("openai-compatible-x").is_some());
        assert!(get_embedding_adapter("custom-embedding-y").is_some());
        assert!(get_embedding_adapter("anthropic").is_none());
    }
}
