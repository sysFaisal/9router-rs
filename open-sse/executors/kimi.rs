//! Port dari 9router `open-sse/executors/kimi.js` (30 baris).
//!
//! `KimiExecutor extends DefaultExecutor` dengan `super("kimi")`;
//! `withPlatformTransport`, `buildUrl`, `buildHeaders` di-override persis asal.
//! Key platform Moonshot (bukan prefix `sk-kimi-`) diarahkan ke endpoint
//! platform per format transport; `urlSuffix: undefined` asal berarti key
//! dihapus dari objek transport di Rust.
//!
//! Dependensi service: `open-sse/services/kimi.rs` terdaftar sekali di
//! crate root sebagai `crate::open_sse_services_kimi` (deklarasi lokal
//! sementara dihapus koordinator agar file tidak terkompilasi dua kali).

#![allow(dead_code)]

use serde_json::Value as JsonValue;

use super::base::ExecuteArgs;
use super::default_executor::DefaultExecutor;

use crate::open_sse_services_kimi::{is_kimi_platform_api_key, kimi_platform_endpoint};

/// `KimiExecutor` (kimi.js) — `DefaultExecutor("kimi")` dengan override
/// transport platform.
#[derive(Clone)]
pub struct KimiExecutor {
    pub inner: DefaultExecutor,
}

impl KimiExecutor {
    /// `constructor()`: `super("kimi")`.
    pub fn new() -> Self {
        KimiExecutor {
            inner: DefaultExecutor::new("kimi"),
        }
    }

    pub fn get_provider(&self) -> &str {
        &self.inner.provider
    }

    /// `withPlatformTransport(credentials)` — port 1:1: hanya bila
    /// `authType === "apikey"` DAN `isKimiPlatformApiKey(apiKey)`; transport =
    /// `credentials.runtimeTransport || this.config`; baseUrl dari endpoint map
    /// berdasar `transport.format || FORMATS.CLAUDE`.
    pub fn with_platform_transport(&self, credentials: &JsonValue) -> JsonValue {
        let auth_type = credentials.get("authType").and_then(JsonValue::as_str);
        let api_key = credentials.get("apiKey").and_then(JsonValue::as_str).unwrap_or("");
        if auth_type != Some("apikey") || !is_kimi_platform_api_key(api_key) {
            return credentials.clone();
        }
        let transport: JsonValue = credentials
            .get("runtimeTransport")
            .filter(|rt| !rt.is_null())
            .cloned()
            .unwrap_or_else(|| self.inner.base.config.clone().unwrap_or(JsonValue::Null));
        let format = transport
            .get("format")
            .and_then(JsonValue::as_str)
            .filter(|f| !f.is_empty())
            .unwrap_or(crate::open_sse_translator::FORMATS::CLAUDE);
        let Some(base_url) = kimi_platform_endpoint(format) else {
            return credentials.clone();
        };
        let mut next_transport = match transport {
            JsonValue::Object(map) => map,
            other => {
                let mut map = serde_json::Map::new();
                if !other.is_null() {
                    // JS spread non-object tetap menghasilkan object dari
                    // own-keys-nya; untuk nilai primitif/null hasilnya {}.
                    // Transport registry selalu object, jadi jalur ini hanya
                    // untuk runtimeTransport non-object yang aneh.
                    if let Some(obj) = other.as_object() {
                        for (k, v) in obj {
                            map.insert(k.clone(), v.clone());
                        }
                    }
                }
                map
            }
        };
        next_transport.insert(
            "baseUrl".to_string(),
            JsonValue::String(base_url.to_string()),
        );
        // `urlSuffix: undefined` — JS: key ada dengan nilai undefined. Di Rust
        // key dihapus agar `build_url` default tidak membacanya.
        next_transport.remove("urlSuffix");
        // `auth: { ...transport.auth, hooks: [] }`
        let mut auth_map = match next_transport.get("auth").cloned() {
            Some(JsonValue::Object(map)) => map,
            _ => serde_json::Map::new(),
        };
        auth_map.insert("hooks".to_string(), JsonValue::Array(Vec::new()));
        next_transport.insert("auth".to_string(), JsonValue::Object(auth_map));

        let mut next_credentials = match credentials.clone() {
            JsonValue::Object(map) => map,
            _ => return credentials.clone(),
        };
        next_credentials.insert("runtimeTransport".to_string(), JsonValue::Object(next_transport));
        JsonValue::Object(next_credentials)
    }

    /// `buildUrl(model, stream, urlIndex = 0, credentials = null)` — delegasi
    /// ke `DefaultExecutor.buildUrl` dengan credentials hasil transform.
    pub fn build_url(
        &self,
        model: &str,
        stream: bool,
        url_index: usize,
        credentials: &JsonValue,
    ) -> Result<String, String> {
        let transformed = self.with_platform_transport(credentials);
        self.inner.build_url(model, stream, url_index, &transformed)
    }

    /// `buildHeaders(credentials, stream = true, url, model, body = null)` —
    /// delegasi ke `DefaultExecutor.buildHeaders` dengan credentials hasil
    /// transform.
    pub fn build_headers(
        &self,
        credentials: &JsonValue,
        stream: bool,
        url: &str,
        model: &str,
        body: Option<&JsonValue>,
    ) -> Result<super::base::Headers, String> {
        let transformed = self.with_platform_transport(credentials);
        self.inner.build_headers(&transformed, stream, url, model, body)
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
        // object sebelum dispatch (transformRequest warisan tidak menyentuhnya).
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

impl crate::open_sse_handlers::chat_core::ChatExecutor for KimiExecutor {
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
    "open-sse/executors/kimi.js"
}
