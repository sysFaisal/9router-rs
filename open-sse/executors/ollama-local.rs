//! Port dari 9router `open-sse/executors/ollama-local.js` (slice executors kecil).
//!
//! `OllamaLocalExecutor extends DefaultExecutor` dengan `super("ollama-local")`;
//! hanya `buildUrl` yang di-override: host dari
//! `resolveOllamaLocalHost(credentials)` (config/providers.js) + `/api/chat`.
//! Header/body (`buildHeaders`/`transformRequest`) diwarisi persis dari
//! [`super::default::DefaultExecutor`].
//!
//! Nama fungsi mengikuti mapping JS: `buildUrl -> build_url`,
//! `resolveOllamaLocalHost -> resolve_ollama_local_host`.

#![allow(dead_code)]

use serde_json::Value as JsonValue;

use super::base::{strip_one_trailing_slash, ExecuteArgs, Headers};
use super::default_executor::DefaultExecutor;

/// `OLLAMA_LOCAL_DEFAULT_HOST` (config/providers.js).
pub const OLLAMA_LOCAL_DEFAULT_HOST: &str = "http://localhost:11434";

/// `resolveOllamaLocalHost(credentials)`:
/// `credentials?.providerSpecificData?.baseUrl?.trim() || OLLAMA_LOCAL_DEFAULT_HOST`,
/// lalu buang satu trailing slash (`replace(/\/$/, "")`).
pub fn resolve_ollama_local_host(credentials: &JsonValue) -> String {
    let raw = credentials
        .get("providerSpecificData")
        .and_then(|d| d.get("baseUrl"))
        .and_then(JsonValue::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(OLLAMA_LOCAL_DEFAULT_HOST);
    strip_one_trailing_slash(raw).to_string()
}

/// `OllamaLocalExecutor` (ollama-local.js) — `DefaultExecutor("ollama-local")`
/// dengan `build_url` khusus.
#[derive(Clone)]
pub struct OllamaLocalExecutor {
    pub inner: DefaultExecutor,
}

impl OllamaLocalExecutor {
    /// `constructor()`: `super("ollama-local")`.
    pub fn new() -> Self {
        OllamaLocalExecutor {
            inner: DefaultExecutor::new("ollama-local"),
        }
    }

    pub fn get_provider(&self) -> &str {
        &self.inner.provider
    }

    /// `buildUrl(model, stream, urlIndex = 0, credentials = null)` — override asal:
    /// `` `${resolveOllamaLocalHost(credentials)}/api/chat` ``.
    pub fn build_url(
        &self,
        _model: &str,
        _stream: bool,
        _url_index: usize,
        credentials: &JsonValue,
    ) -> Result<String, String> {
        Ok(format!("{}/api/chat", resolve_ollama_local_host(credentials)))
    }

    /// `buildHeaders` warisan DefaultExecutor (tidak di-override di JS).
    pub fn build_headers(
        &self,
        credentials: &JsonValue,
        stream: bool,
        url: &str,
        model: &str,
        body: Option<&JsonValue>,
    ) -> Result<Headers, String> {
        self.inner.build_headers(credentials, stream, url, model, body)
    }

    /// `transformRequest` warisan DefaultExecutor (tidak di-override di JS).
    pub fn transform_request(
        &self,
        model: &str,
        body: &JsonValue,
        stream: bool,
        credentials: &JsonValue,
    ) -> JsonValue {
        self.inner.transform_request(model, body, stream, credentials)
    }

    async fn execute_common(
        &self,
        model: &str,
        body: &JsonValue,
        stream: bool,
        credentials: &JsonValue,
        abort: Option<tokio_util::sync::CancellationToken>,
    ) -> Result<reqwest::Response, String> {
        // Mirror DefaultExecutor::execute_common: sisipkan model/stream ke body
        // object sebelum dispatch (transformRequest asal tidak menyentuhnya).
        let mut effective_body = body.clone();
        if let Some(obj) = effective_body.as_object_mut() {
            obj.insert("model".to_string(), JsonValue::String(model.to_string()));
            obj.insert("stream".to_string(), JsonValue::Bool(stream));
        }
        let me = self.clone();
        let result = self
            .inner
            .base
            .execute_with(
                ExecuteArgs {
                    model,
                    body: &effective_body,
                    stream,
                    credentials,
                    provider_overrides: None,
                    abort,
                },
                {
                    let me = me.clone();
                    move |m, s, idx, c| me.build_url(m, s, idx, c)
                },
                {
                    let me = me.clone();
                    move |c, s, url, m, b| me.build_headers(c, s, url, m, Some(b))
                },
                {
                    let me = me.clone();
                    move |m, b, s, c| me.transform_request(m, b, s, c)
                },
            )
            .await?;
        Ok(result.response)
    }
}

impl crate::open_sse_handlers::chat_core::ChatExecutor for OllamaLocalExecutor {
    async fn execute_streaming(
        &self,
        req: crate::open_sse_handlers::chat_core::ExecutorRequest,
    ) -> Result<reqwest::Response, String> {
        self.execute_common(&req.model, &req.body, true, &req.credentials, Some(req.abort.clone())).await
    }

    async fn execute_json(
        &self,
        req: crate::open_sse_handlers::chat_core::ExecutorRequest,
    ) -> Result<reqwest::Response, String> {
        self.execute_common(&req.model, &req.body, false, &req.credentials, Some(req.abort.clone())).await
    }
}

pub fn module_name() -> &'static str {
    "open-sse/executors/ollama-local.js"
}
