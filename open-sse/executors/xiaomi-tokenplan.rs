//! Port dari 9router `open-sse/executors/xiaomi-tokenplan.js` (20 baris).
//!
//! `XiaomiTokenplanExecutor extends DefaultExecutor` dengan
//! `super("xiaomi-tokenplan")`; hanya `buildUrl` yang di-override: baseUrl dari
//! `resolveXiaomiTokenplanBaseUrl(credentials)` (config/providers.js asal),
//! format claude -> `${baseUrl.replace(/\/v1\/?$/, "")}/anthropic/v1/messages`,
//! selain itu `${baseUrl}/chat/completions`.
//!
//! Resolver region membaca `crate::registry` (Rust): provider
//! `xiaomi-tokenplan` mengekspos `transport.regions` (map id -> URL) dan
//! `transport.defaultRegion`; pemilihan region dari
//! `credentials.providerSpecificData.region`, fallback ke default region,
//! persis `resolveXiaomiTokenplanBaseUrl` asal (registry JS `PROVIDERS`
//! adalah `buildTransport(entry.transport)`, jadi `.regions`/`.defaultRegion`
//! di asal membaca `transport.regions`/`transport.defaultRegion`).

#![allow(dead_code)]

use serde_json::Value as JsonValue;

use super::base::ExecuteArgs;
use super::default_executor::DefaultExecutor;

/// `resolveXiaomiTokenplanBaseUrl(credentials)` (config/providers.js):
/// `XIAOMI_TOKENPLAN_REGIONS[region] || XIAOMI_TOKENPLAN_REGIONS[defaultRegion]`
/// dengan region = `credentials.providerSpecificData.region`. Registry Rust
/// mengekspos `transport.regions` + `transport.defaultRegion`, jadi fungsi
/// lokal ini membaca dari sana. ponytail fail-explicit: bila registry tidak
/// punya region yang cocok, kembalikan error string yang jelas (asal JS
/// mengembalikan `undefined` dan URL menjadi "undefined/chat/completions").
pub fn resolve_xiaomi_tokenplan_base_url(credentials: &JsonValue) -> Result<String, String> {
    let def = crate::registry::by_id("xiaomi-tokenplan")
        .ok_or_else(|| "xiaomi-tokenplan registry entry missing".to_string())?;
    let regions = def
        .jget(&["transport", "regions"])
        .and_then(|v| v.as_obj())
        .ok_or_else(|| "xiaomi-tokenplan transport.regions missing in registry".to_string())?;
    let region = credentials
        .get("providerSpecificData")
        .and_then(|d| d.get("region"))
        .and_then(JsonValue::as_str);
    let lookup = |key: &str| -> Option<&'static str> {
        regions
            .iter()
            .find(|(k, _)| *k == key)
            .and_then(|(_, v)| v.as_str())
    };
    if let Some(region) = region {
        if let Some(url) = lookup(region) {
            return Ok(url.to_string());
        }
    }
    let default_region = def
        .jget(&["transport", "defaultRegion"])
        .and_then(|v| v.as_str())
        .ok_or_else(|| "xiaomi-tokenplan transport.defaultRegion missing in registry".to_string())?;
    lookup(default_region)
        .map(str::to_string)
        .ok_or_else(|| {
            format!("no xiaomi-tokenplan region configured for default region {default_region:?}")
        })
}

/// `baseUrl.replace(/\/v1\/?$/, "")` — buang SATU suffix `/v1` opsional slash
/// di akhir string bila ada.
pub fn strip_trailing_v1(base_url: &str) -> &str {
    let without_slash = base_url.strip_suffix('/').unwrap_or(base_url);
    without_slash.strip_suffix("/v1").unwrap_or(base_url)
}

/// `XiaomiTokenplanExecutor` (xiaomi-tokenplan.js) — `DefaultExecutor("xiaomi-tokenplan")`
/// dengan `build_url` khusus.
#[derive(Clone)]
pub struct XiaomiTokenplanExecutor {
    pub inner: DefaultExecutor,
}

impl XiaomiTokenplanExecutor {
    /// `constructor()`: `super("xiaomi-tokenplan")`.
    pub fn new() -> Self {
        XiaomiTokenplanExecutor {
            inner: DefaultExecutor::new("xiaomi-tokenplan"),
        }
    }

    pub fn get_provider(&self) -> &str {
        &self.inner.provider
    }

    /// `buildUrl(model, stream, urlIndex = 0, credentials = null)` — port 1:1:
    /// baseUrl dari resolver; format claude -> strip `/v1` lalu
    /// `/anthropic/v1/messages`, selain itu `${baseUrl}/chat/completions`.
    pub fn build_url(
        &self,
        _model: &str,
        _stream: bool,
        _url_index: usize,
        credentials: &JsonValue,
    ) -> Result<String, String> {
        let base_url = resolve_xiaomi_tokenplan_base_url(credentials)?;
        let format = credentials
            .get("runtimeTransport")
            .and_then(|rt| rt.get("format"))
            .and_then(JsonValue::as_str);
        if format == Some(crate::open_sse_translator::FORMATS::CLAUDE) {
            return Ok(format!(
                "{}/anthropic/v1/messages",
                strip_trailing_v1(&base_url)
            ));
        }
        Ok(format!("{base_url}/chat/completions"))
    }

    /// `buildHeaders` warisan DefaultExecutor (tidak di-override di JS).
    pub fn build_headers(
        &self,
        credentials: &JsonValue,
        stream: bool,
        url: &str,
        model: &str,
        body: Option<&JsonValue>,
    ) -> Result<super::base::Headers, String> {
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

impl crate::open_sse_handlers::chat_core::ChatExecutor for XiaomiTokenplanExecutor {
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
    "open-sse/executors/xiaomi-tokenplan.js"
}
