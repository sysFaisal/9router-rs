//! Port dari 9router `open-sse/handlers/embeddingProviders/github.js` — 1:1.
//!
//! GitHub Copilot embeddings — `api.githubcopilot.com/embeddings` dengan
//! token Copilot berumur pendek (di atas adapter OpenAI `"github"`).
//!
//! `GITHUB_COPILOT.*` asal diturunkan dari `PROVIDERS.github.copilot`
//! (`config/appConstants.js`); di Rust dibaca dari registry yang sama
//! (`transport.copilot`), pola yang sudah dipakai `executors/github.rs`.

#![allow(dead_code)]

use serde_json::{json, Value as JsonValue};

use crate::open_sse_handlers_embedding_providers_openai::{
    create_openai_embedding_adapter, OpenAiEmbeddingAdapter,
};

/// `GITHUB_COPILOT.<key>` dari registry github `transport.copilot`.
fn copilot_field(key: &str) -> String {
    crate::registry::by_id("github")
        .and_then(|d| d.jget(&["transport", "copilot", key]))
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string()
}

/// `creds.copilotToken || creds.providerSpecificData?.copilotToken ||
/// creds.accessToken` asal.
fn copilot_token(credentials: &JsonValue) -> String {
    let from = |v: Option<&JsonValue>| {
        v.and_then(JsonValue::as_str)
            .filter(|s| !s.is_empty())
            .map(str::to_string)
    };
    from(credentials.get("copilotToken"))
        .or_else(|| {
            from(
                credentials
                    .get("providerSpecificData")
                    .and_then(|d| d.get("copilotToken")),
            )
        })
        .or_else(|| from(credentials.get("accessToken")))
        .unwrap_or_default()
}

/// Adapter GitHub (`{ ...baseAdapter, buildHeaders }` asal).
#[derive(Debug, Clone)]
pub struct GithubEmbeddingAdapter {
    base: OpenAiEmbeddingAdapter,
}

impl Default for GithubEmbeddingAdapter {
    fn default() -> Self {
        Self::new()
    }
}

impl GithubEmbeddingAdapter {
    pub fn new() -> Self {
        Self {
            base: create_openai_embedding_adapter("github"),
        }
    }

    /// `buildUrl` warisan base adapter.
    pub fn build_url(&self) -> Option<String> {
        self.base.build_url()
    }

    /// `buildHeaders` asal (7 header persis, urutan sama).
    pub fn build_headers(&self, credentials: &JsonValue) -> JsonValue {
        json!({
            "Content-Type": "application/json",
            "Authorization": format!("Bearer {}", copilot_token(credentials)),
            "copilot-integration-id": "vscode-chat",
            "editor-version": format!("vscode/{}", copilot_field("vscodeVersion")),
            "editor-plugin-version": format!("copilot-chat/{}", copilot_field("chatVersion")),
            "user-agent": copilot_field("userAgent"),
            "x-github-api-version": copilot_field("apiVersion"),
        })
    }

    /// `buildBody`/`normalize` warisan base adapter.
    pub fn build_body(
        &self,
        model: &str,
        params: &crate::open_sse_handlers_embedding_providers_openai::BuildBodyParams,
    ) -> JsonValue {
        self.base.build_body(model, params)
    }

    pub fn normalize(&self, response_body: JsonValue) -> JsonValue {
        self.base.normalize(response_body)
    }
}

pub fn module_name() -> &'static str {
    "open-sse/handlers/embeddingProviders/github.js"
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn open_sse_handlers_embedding_providers_github_headers() {
        let adapter = GithubEmbeddingAdapter::new();
        let headers = adapter.build_headers(&json!({ "copilotToken": "cop" }));
        assert_eq!(headers["Authorization"], "Bearer cop");
        assert_eq!(headers["copilot-integration-id"], "vscode-chat");
        assert_eq!(headers["editor-version"], "vscode/1.110.0");
        assert_eq!(headers["user-agent"], "GitHubCopilotChat/0.38.0");
        assert_eq!(
            adapter.build_url().as_deref(),
            Some("https://api.githubcopilot.com/embeddings")
        );
    }
}
