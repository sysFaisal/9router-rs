//! Port dari 9router `open-sse/executors/iflow.js` (108 baris).
//!
//! `IFlowExecutor extends BaseExecutor` dengan `super("iflow",
//! PROVIDERS.iflow)`. Override: `generateUUID` (crypto.randomUUID),
//! `createIFlowSignature` (HMAC-SHA256 hex atas
//! `${userAgent}:${sessionID}:${timestamp}`, "" bila apiKey kosong),
//! `buildHeaders` (config.headers + session-id/x-iflow-timestamp/
//! x-iflow-signature, Authorization hanya dari `credentials.apiKey`,
//! Accept text/event-stream hanya bila stream), `buildUrl`
//! (`config.baseUrl`), `transformRequest` (suntik
//! `stream_options.include_usage` hanya bila stream && messages ada
//! && stream_options absen).
//!
//! Dependensi: crate `hmac` + `sha2` dan crate `uuid` (v4) SUDAH ada di
//! Cargo.toml tree ini (dipakai juga auth/dashboardSession) — dipakai
//! langsung, tanpa menambah dependency.
//!
//! Nama fungsi mengikuti mapping JS: `generateUUID -> generate_uuid`,
//! `createIFlowSignature -> create_iflow_signature`,
//! `buildHeaders -> build_headers`, `buildUrl -> build_url`,
//! `transformRequest -> transform_request`.

#![allow(dead_code)]

use std::time::{SystemTime, UNIX_EPOCH};

use hmac::{Hmac, Mac};
use serde_json::{json, Value as JsonValue};
use sha2::Sha256;

use super::base::{credential_str, headers_from_json, BaseExecutor, ExecuteArgs, Headers};
use super::default_executor::registry_value_to_json;

type HmacSha256 = Hmac<Sha256>;

/// `generateUUID()`: `crypto.randomUUID()` — UUID v4 dari crate `uuid`
/// (sudah ada di Cargo.toml; juga dipakai `default.rs`/`sessionManager.rs`).
pub fn generate_uuid() -> String {
    uuid::Uuid::new_v4().to_string()
}

/// `createIFlowSignature(userAgent, sessionID, timestamp, apiKey)`:
/// payload `${ua}:${sessionID}:${timestamp}`, HMAC-SHA256 hex;
/// apiKey kosong -> "" (persis asal `if (!apiKey) return ""`).
pub fn create_iflow_signature(
    user_agent: &str,
    session_id: &str,
    timestamp_ms: u128,
    api_key: &str,
) -> String {
    if api_key.is_empty() {
        return String::new();
    }
    let payload = format!("{user_agent}:{session_id}:{timestamp_ms}");
    let mut mac = HmacSha256::new_from_slice(api_key.as_bytes())
        .expect("HMAC accepts any key length");
    mac.update(payload.as_bytes());
    let digest = mac.finalize().into_bytes();
    let mut hex = String::with_capacity(digest.len() * 2);
    for byte in digest.iter() {
        hex.push_str(&format!("{byte:02x}"));
    }
    hex
}

/// `IFlowExecutor` (iflow.js) — `BaseExecutor("iflow")` langsung.
#[derive(Clone)]
pub struct IFlowExecutor {
    pub base: BaseExecutor,
}

impl IFlowExecutor {
    /// `constructor()`: `super("iflow", PROVIDERS.iflow)`.
    pub fn new() -> Self {
        let config = crate::registry::by_id("iflow")
            .and_then(|d| d.transport())
            .map(registry_value_to_json);
        IFlowExecutor {
            base: BaseExecutor::new("iflow", config),
        }
    }

    pub fn get_provider(&self) -> &str {
        &self.base.provider
    }

    /// `buildUrl(model, stream, urlIndex = 0, credentials = null)`:
    /// `return this.config.baseUrl`.
    pub fn build_url(
        &self,
        _model: &str,
        _stream: bool,
        _url_index: usize,
        _credentials: &JsonValue,
    ) -> Result<String, String> {
        self.base
            .cfg_str("baseUrl")
            .map(str::to_string)
            .ok_or_else(|| "provider iflow has no baseUrl in registry".to_string())
    }

    /// `buildHeaders(credentials, stream = true)` — urutan persis asal:
    /// Content-Type, config.headers, session-id, x-iflow-timestamp,
    /// x-iflow-signature, Authorization (hanya `credentials.apiKey`),
    /// Accept (streaming saja).
    pub fn build_headers(&self, credentials: &JsonValue, stream: bool) -> Headers {
        let session_id = format!("session-{}", generate_uuid());
        let timestamp_ms = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_millis())
            .unwrap_or(0);
        // User-Agent dari config.headers ("User-Agent"), fallback "iFlow-Cli".
        let config_headers = headers_from_json(self.base.cfg("headers"));
        let user_agent = config_headers
            .get("User-Agent")
            .unwrap_or("iFlow-Cli")
            .to_string();
        // apiKey untuk signature: credentials.apiKey || credentials.accessToken || ""
        let api_key = credential_str(credentials, "apiKey")
            .or_else(|| credential_str(credentials, "accessToken"))
            .unwrap_or("");
        let signature = create_iflow_signature(&user_agent, &session_id, timestamp_ms, api_key);

        let mut headers = Headers::new();
        headers.set("Content-Type", "application/json");
        headers.assign(&config_headers);
        headers.set("session-id", &session_id);
        headers.set("x-iflow-timestamp", &timestamp_ms.to_string());
        headers.set("x-iflow-signature", &signature);
        // Authorization hanya dari credentials.apiKey (bukan accessToken).
        if let Some(api_key_value) = credential_str(credentials, "apiKey") {
            headers.set("Authorization", &format!("Bearer {api_key_value}"));
        }
        if stream {
            headers.set("Accept", "text/event-stream");
        }
        headers
    }

    /// `transformRequest(model, body, stream, credentials)`: suntik
    /// `stream_options = { include_usage: true }` hanya bila
    /// `stream && body.messages && !body.stream_options`.
    /// JS truthiness: messages/stream_options falsy (null/undefined/
    /// false/0/"") = absen; array/object kosong tetap truthy.
    pub fn transform_request(
        &self,
        _model: &str,
        body: &JsonValue,
        stream: bool,
        _credentials: &JsonValue,
    ) -> JsonValue {
        fn js_truthy(value: Option<&JsonValue>) -> bool {
            match value {
                None | Some(JsonValue::Null) | Some(JsonValue::Bool(false)) => false,
                Some(JsonValue::Bool(true)) => true,
                Some(JsonValue::Number(n)) => n.as_f64().map(|f| f != 0.0).unwrap_or(true),
                Some(JsonValue::String(s)) => !s.is_empty(),
                Some(JsonValue::Array(_)) | Some(JsonValue::Object(_)) => true,
            }
        }
        let inject = stream
            && js_truthy(body.get("messages"))
            && !js_truthy(body.get("stream_options"));
        if !inject {
            return body.clone();
        }
        let mut next = body.clone();
        if let Some(obj) = next.as_object_mut() {
            obj.insert(
                "stream_options".to_string(),
                json!({ "include_usage": true }),
            );
        }
        next
    }

    async fn execute_common(
        &self,
        model: &str,
        body: &JsonValue,
        stream: bool,
        credentials: &JsonValue,
        abort: Option<tokio_util::sync::CancellationToken>,
    ) -> Result<reqwest::Response, String> {
        let me = self.clone();
        let result = self
            .base
            .execute_with(
                ExecuteArgs {
                    model,
                    body,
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
                    move |c, s, _url, _m, _b| Ok(me.build_headers(c, s))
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

impl crate::open_sse_handlers::chat_core::ChatExecutor for IFlowExecutor {
    async fn execute_streaming(
        &self,
        req: crate::open_sse_handlers::chat_core::ExecutorRequest,
    ) -> Result<reqwest::Response, String> {
        self.execute_common(&req.model, &req.body, true, &req.credentials, Some(req.abort.clone()))
            .await
    }

    async fn execute_json(
        &self,
        req: crate::open_sse_handlers::chat_core::ExecutorRequest,
    ) -> Result<reqwest::Response, String> {
        self.execute_common(&req.model, &req.body, false, &req.credentials, Some(req.abort.clone()))
            .await
    }
}

pub fn module_name() -> &'static str {
    "open-sse/executors/iflow.js"
}
