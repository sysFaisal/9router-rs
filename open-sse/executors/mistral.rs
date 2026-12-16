//! Port dari 9router `open-sse/executors/mistral.js` (25 baris).
//!
//! `MistralExecutor extends DefaultExecutor` dengan `super("mistral")`;
//! hanya `transformRequest` yang di-override: setelah `super.transformRequest`,
//! merge `metadata.call_source = "vibe_code"` (default `DEFAULT_METADATA` asal)
//! hanya untuk key yang `undefined`/null/""; metadata non-object/array
//! diganti object kosong sebelum merge; body non-object/array dikembalikan
//! apa adanya. Dispatch lain diwarisi dari `DefaultExecutor`.

#![allow(dead_code)]

use serde_json::Value as JsonValue;

use super::base::ExecuteArgs;
use super::default_executor::DefaultExecutor;

/// `DEFAULT_METADATA` (mistral.js).
pub const DEFAULT_METADATA: &[(&str, &str)] = &[("call_source", "vibe_code")];

/// `MistralExecutor` (mistral.js) — `DefaultExecutor("mistral")` dengan
/// override `transform_request`.
#[derive(Clone)]
pub struct MistralExecutor {
    pub inner: DefaultExecutor,
}

impl MistralExecutor {
    /// `constructor()`: `super("mistral")`.
    pub fn new() -> Self {
        MistralExecutor {
            inner: DefaultExecutor::new("mistral"),
        }
    }

    pub fn get_provider(&self) -> &str {
        &self.inner.provider
    }

    /// `transformRequest(model, body, stream, credentials)` — port 1:1:
    /// `super.transformRequest`, lalu merge `metadata.call_source` default
    /// `"vibe_code"` hanya untuk key yang undefined/null/kosong.
    pub fn transform_request(
        &self,
        model: &str,
        body: &JsonValue,
        stream: bool,
        credentials: &JsonValue,
    ) -> JsonValue {
        let mut transformed = self.inner.transform_request(model, body, stream, credentials);
        // `!transformed || typeof !== "object" || Array.isArray` — di Rust:
        // hanya object yang di-merge, sisanya apa adanya.
        let Some(obj) = transformed.as_object_mut() else {
            return transformed;
        };
        let meta_is_object = matches!(
            obj.get("metadata"),
            Some(v) if v.is_object() && !v.is_array()
        );
        if !meta_is_object {
            obj.insert(
                "metadata".to_string(),
                JsonValue::Object(serde_json::Map::new()),
            );
        }
        if let Some(meta) = obj.get_mut("metadata").and_then(JsonValue::as_object_mut) {
            for (key, value) in DEFAULT_METADATA {
                // `merged[key] === undefined || merged[key] === null || merged[key] === ""`
                let needs_default = match meta.get(*key) {
                    None => true,
                    Some(JsonValue::Null) => true,
                    Some(JsonValue::String(s)) => s.is_empty(),
                    Some(_) => false,
                };
                if needs_default {
                    meta.insert(key.to_string(), JsonValue::String((*value).to_string()));
                }
            }
        }
        transformed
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
        // object sebelum dispatch (transformRequest mistral tidak menyentuhnya,
        // super.transformRequest juga tidak).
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
                    move |m, s, idx, c| me.inner.build_url(m, s, idx, c)
                },
                {
                    let me = me.clone();
                    move |c, s, url, m, b| me.inner.build_headers(c, s, url, m, Some(b))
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

impl crate::open_sse_handlers::chat_core::ChatExecutor for MistralExecutor {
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
    "open-sse/executors/mistral.js"
}
