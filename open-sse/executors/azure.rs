//! Port dari 9router `open-sse/executors/azure.js` (slice executors kecil).
//!
//! `AzureExecutor extends DefaultExecutor` dengan `super("azure")`;
//! `buildUrl`, `buildHeaders`, dan `transformRequest` di-override persis asal
//! (urutan fallback env dan urutan header dipertahankan 1:1). `execute`
//! diwarisi dari `DefaultExecutor`.
//!
//! Nama fungsi mengikuti mapping JS: `buildUrl -> build_url`,
//! `buildHeaders -> build_headers`, `transformRequest -> transform_request`.

#![allow(dead_code)]

use serde_json::Value as JsonValue;

use super::base::{credential_str, headers_from_json, strip_one_trailing_slash, ExecuteArgs, Headers};
use super::default_executor::DefaultExecutor;

/// Baca `credentials.providerSpecificData[key]` (string non-kosong, truthy JS).
fn psd_str<'a>(credentials: &'a JsonValue, key: &str) -> Option<&'a str> {
    credentials
        .get("providerSpecificData")
        .and_then(|d| d.get(key))
        .and_then(JsonValue::as_str)
        .filter(|s| !s.is_empty())
}

/// `process.env[KEY]` — JS truthy: unset/kosong dianggap tidak ada.
fn env_str(key: &str) -> Option<String> {
    std::env::var(key).ok().filter(|v| !v.is_empty())
}

/// `encodeURIComponent(deployment)` (azure.js) — percent-encode semua kecuali
/// `A-Z a-z 0-9 - _ . ! ~ * ' ( )` (unreserved JS).
fn encode_uri_component(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for byte in value.bytes() {
        let unescaped = matches!(
            byte,
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'!' | b'~' | b'*' | b'\'' | b'(' | b')'
        );
        if unescaped {
            out.push(byte as char);
        } else {
            out.push_str(&format!("%{byte:02X}"));
        }
    }
    out
}

/// `AzureExecutor` (azure.js) — `DefaultExecutor("azure")` dengan override
/// url/header/body persis asal.
#[derive(Clone)]
pub struct AzureExecutor {
    pub inner: DefaultExecutor,
}

impl AzureExecutor {
    /// `constructor()`: `super("azure")`.
    pub fn new() -> Self {
        AzureExecutor {
            inner: DefaultExecutor::new("azure"),
        }
    }

    pub fn get_provider(&self) -> &str {
        &self.inner.provider
    }

    /// `buildUrl(model, stream, urlIndex = 0, credentials = null)` — port 1:1:
    /// fallback `providerSpecificData` -> env -> default; deployment menang
    /// `deploymentMode === "pool"` dengan model terisi.
    pub fn build_url(
        &self,
        model: &str,
        _stream: bool,
        _url_index: usize,
        credentials: &JsonValue,
    ) -> Result<String, String> {
        let azure_endpoint = psd_str(credentials, "azureEndpoint")
            .map(str::to_string)
            .or_else(|| env_str("AZURE_ENDPOINT"))
            .unwrap_or_else(|| "https://api.openai.com".to_string());

        let api_version = psd_str(credentials, "apiVersion")
            .map(str::to_string)
            .or_else(|| env_str("AZURE_API_VERSION"))
            .unwrap_or_else(|| "2024-10-01-preview".to_string());

        let deployment_mode = psd_str(credentials, "deploymentMode");
        let deployment = if deployment_mode == Some("pool") && !model.is_empty() {
            model.to_string()
        } else if let Some(d) = psd_str(credentials, "deployment") {
            d.to_string()
        } else if !model.is_empty() {
            model.to_string()
        } else if let Some(d) = env_str("AZURE_DEPLOYMENT") {
            d
        } else {
            "gpt-4".to_string()
        };

        let endpoint = strip_one_trailing_slash(&azure_endpoint);
        Ok(format!(
            "{endpoint}/openai/deployments/{}/chat/completions?api-version={api_version}",
            encode_uri_component(&deployment)
        ))
    }

    /// `buildHeaders(credentials, stream = true)` — port 1:1, urutan header
    /// persis asal: Content-Type, config.headers, api-key, OpenAI-Organization,
    /// Accept (streaming saja).
    pub fn build_headers(&self, credentials: &JsonValue, stream: bool) -> Headers {
        let mut headers = Headers::new();
        headers.set("Content-Type", "application/json");
        headers.assign(&headers_from_json(self.inner.base.cfg("headers")));

        let api_key = credential_str(credentials, "apiKey")
            .or_else(|| credential_str(credentials, "accessToken"))
            .map(str::to_string)
            .or_else(|| env_str("OPENAI_API_KEY"));

        if let Some(api_key) = api_key {
            headers.set("api-key", &api_key);
        }

        let organization = psd_str(credentials, "organization").map(str::to_string).or_else(|| env_str("AZURE_ORGANIZATION"));

        if let Some(organization) = organization {
            headers.set("OpenAI-Organization", &organization);
        }

        if stream {
            headers.set("Accept", "text/event-stream");
        }

        headers
    }

    /// `transformRequest(model, body, stream, credentials)`: identitas (`return body`).
    pub fn transform_request(
        &self,
        _model: &str,
        body: &JsonValue,
        _stream: bool,
        _credentials: &JsonValue,
    ) -> JsonValue {
        body.clone()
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
        // object sebelum dispatch (transformRequest azure identitas).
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
                    move |c, s, url, m, b| Ok(me.build_headers(c, s))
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

impl crate::open_sse_handlers::chat_core::ChatExecutor for AzureExecutor {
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
    "open-sse/executors/azure.js"
}
