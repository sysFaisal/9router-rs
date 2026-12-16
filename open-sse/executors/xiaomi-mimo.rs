//! Port dari 9router `open-sse/executors/xiaomi-mimo.js` (116 baris).
//!
//! `XiaomiMimoExecutor extends DefaultExecutor("xiaomi-mimo")`:
//! - Model v2.6 duel-route (`ACCOUNT_MODELS`): bila ada kredensial sesi
//!   desktop (`mimoPassToken` di `providerSpecificData`) ATAU cookie yang
//!   sudah ter-resolve di `credentials[COOKIE_KEY]`, request pergi ke
//!   account-service (`{resolveMimoServerBase}/api/route/chat/completions`)
//!   dengan header Cookie sesi (bukan API key), agar konsumsi kuota mingguan.
//! - `execute`: resolve cookie sesi secara async sebelum dispatch; gagal
//!   resolve -> fallback jalur cloud persis asal. Respons 401 -> buang cache,
//!   resolve cookie segar SEKALI, retry sekali bila dapat cookie baru.
//! - `transformRequest` rute akun: `reasoning_effort` (dari transform super,
//!   body, atau `output_config.effort`) di-bridge ke `output_config.effort`
//!   (lowercase, `xhigh` -> `high`); `temperature` default `1.0` dan `top_p`
//!   default `0.95` hanya bila null/absen.
//!
//! Cookie sesi tidak pernah masuk log/tracing/error text.
//!
//! ponytail (mutasi credentials): JS menyetel `credentials[COOKIE_KEY]` pada
//! object kredensial yang sama agar `buildHeaders` (sync) bisa membacanya.
//! Di kontrak Rust, `build_url`/`build_headers`/`transform_request` menerima
//! credentials terkloning per-request; executor menyetel key persis asal
//! (`__mimoAccountCookie`) pada kloning lokal sebelum dispatch ulang, hanya
//! untuk request itu sendiri.

#![allow(dead_code)]

use serde_json::{json, Value as JsonValue};

use super::base::Headers;
use super::default_executor::DefaultExecutor;
use crate::open_sse_executors::mimo_account::{
    get_mimo_account_cookie, invalidate_mimo_account_cookie_cache, resolve_mimo_server_base,
    MIMO_API_UA,
};
use crate::open_sse_utils_proxy_fetch::ProxyOptions;

/// `ACCOUNT_MODELS` (xiaomi-mimo.js) — model v2.6 duel-route persis asal.
pub const ACCOUNT_MODELS: &[&str] = &[
    "mimo-v2.6-pro",
    "mimo-v2.6-flash",
    "mimo-v2.6-pro-ultraspeed",
];
/// `COOKIE_KEY` (xiaomi-mimo.js) — key cookie sesi di credentials object.
pub const COOKIE_KEY: &str = "__mimoAccountCookie";

/// `bareModel(model)`: string setelah `/` pertama, atau string itu sendiri.
pub fn bare_model(model: &str) -> &str {
    match model.find('/') {
        Some(index) => &model[index + 1..],
        None => model,
    }
}

/// Kredensial sesi truthy untuk salah satu key: JS `Boolean(v)` atas nilai
/// apa pun — string non-kosong, atau nilai non-string non-null (number/
/// object/bool true). Null/absent/false/0/"" dianggap tidak ada.
fn credential_truthy<'a>(credentials: Option<&'a JsonValue>, key: &str) -> Option<&'a str> {
    let value = credentials?.get(key)?;
    match value {
        JsonValue::Null | JsonValue::Bool(false) => None,
        JsonValue::Bool(true) => Some(""),
        JsonValue::String(s) => {
            if s.is_empty() {
                None
            } else {
                Some(s.as_str())
            }
        }
        JsonValue::Number(n) => {
            if n.as_f64().is_some_and(|f| f != 0.0) {
                Some("")
            } else {
                None
            }
        }
        JsonValue::Array(items) => {
            if items.is_empty() {
                None
            } else {
                Some("")
            }
        }
        JsonValue::Object(_) => Some(""),
    }
}

/// `XiaomiMimoExecutor.isAccountRoute(model, credentials)` statis asal.
pub fn is_account_route(model: &str, credentials: Option<&JsonValue>) -> bool {
    if !ACCOUNT_MODELS.contains(&bare_model(model)) {
        return false;
    }
    if credential_truthy(credentials, COOKIE_KEY).is_some() {
        return true;
    }
    credential_truthy(
        credentials.and_then(|c| c.get("providerSpecificData")),
        "mimoPassToken",
    )
    .is_some()
}

/// `XiaomiMimoExecutor extends DefaultExecutor` dengan `super("xiaomi-mimo")`.
#[derive(Clone)]
pub struct XiaomiMimoExecutor {
    pub inner: DefaultExecutor,
}

impl XiaomiMimoExecutor {
    /// `constructor()`: `super("xiaomi-mimo")`.
    pub fn new() -> Self {
        XiaomiMimoExecutor {
            inner: DefaultExecutor::new("xiaomi-mimo"),
        }
    }

    pub fn get_provider(&self) -> &str {
        &self.inner.provider
    }

    /// `isAccountRoute(model, credentials)` instance asal.
    pub fn is_account_route(&self, model: &str, credentials: Option<&JsonValue>) -> bool {
        is_account_route(model, credentials)
    }

    /// `buildUrl(model, stream, urlIndex = 0, credentials = null)`:
    /// rute akun -> account-service; selain itu super.buildUrl persis
    /// (termasuk jalur runtimeTransport/`/anthropic/v1/messages` default).
    pub fn build_url(
        &self,
        model: &str,
        stream: bool,
        url_index: usize,
        credentials: &JsonValue,
    ) -> Result<String, String> {
        if is_account_route(model, Some(credentials)) {
            let psd = credentials.get("providerSpecificData");
            return Ok(format!(
                "{}/api/route/chat/completions",
                resolve_mimo_server_base(psd)
            ));
        }
        self.inner.build_url(model, stream, url_index, credentials)
    }

    /// `buildHeaders(credentials, stream = true, url, model)`:
    /// rute akun + cookie ter-resolve -> header sesi persis asal
    /// (tanpa Authorization API key); selain itu super.buildHeaders.
    pub fn build_headers(
        &self,
        credentials: &JsonValue,
        stream: bool,
        url: &str,
        model: &str,
        body: Option<&JsonValue>,
    ) -> Result<Headers, String> {
        if is_account_route(model, Some(credentials)) {
            if let Some(cookie) = credential_truthy(Some(credentials), COOKIE_KEY) {
                let mut headers = Headers::new();
                headers.set("Content-Type", "application/json");
                headers.set(
                    "Accept",
                    if stream {
                        "text/event-stream"
                    } else {
                        "application/json"
                    },
                );
                headers.set("User-Agent", MIMO_API_UA);
                headers.set("Cookie", cookie);
                return Ok(headers);
            }
        }
        self.inner.build_headers(credentials, stream, url, model, body)
    }

    /// `transformRequest(model, body, stream, credentials)` — port 1:1:
    /// super.transformRequest dulu, lalu bridge rute akun (lihat header modul).
    pub fn transform_request(
        &self,
        model: &str,
        body: &JsonValue,
        stream: bool,
        credentials: &JsonValue,
    ) -> JsonValue {
        let mut out = self.inner.transform_request(model, body, stream, credentials);
        if is_account_route(model, Some(credentials)) {
            let raw_effort = out
                .get("reasoning_effort")
                .filter(|v| !matches!(v, JsonValue::Null))
                .cloned()
                .or_else(|| body.get("reasoning_effort").filter(|v| !matches!(v, JsonValue::Null)).cloned())
                .or_else(|| {
                    body.get("output_config")
                        .and_then(|c| c.get("effort"))
                        .filter(|v| !matches!(v, JsonValue::Null))
                        .cloned()
                });
            if let Some(raw_effort) = raw_effort {
                // `if (rawEffort)`: nilai falsy (false/0/"") tidak memicu bridge.
                let truthy = match &raw_effort {
                    JsonValue::String(s) => !s.is_empty(),
                    JsonValue::Bool(b) => *b,
                    JsonValue::Number(n) => n.as_f64().is_some_and(|f| f != 0.0),
                    JsonValue::Array(items) => !items.is_empty(),
                    JsonValue::Object(_) => true,
                    JsonValue::Null => false,
                };
                if truthy {
                    let effort_text = text_of(&raw_effort);
                    let lower = effort_text.to_lowercase();
                    let norm = if lower == "xhigh" { "high".to_string() } else { lower };
                    if let Some(obj) = out.as_object_mut() {
                        obj.remove("reasoning_effort");
                        let mut effort = obj
                            .get("output_config")
                            .and_then(JsonValue::as_object)
                            .cloned()
                            .unwrap_or_default();
                        effort.insert("effort".to_string(), JsonValue::String(norm));
                        obj.insert("output_config".to_string(), JsonValue::Object(effort));
                    }
                }
            }

            if let Some(obj) = out.as_object_mut() {
                if obj.get("temperature").is_none_or(|v| v.is_null()) {
                    obj.insert("temperature".to_string(), json!(1.0));
                }
                if obj.get("top_p").is_none_or(|v| v.is_null()) {
                    obj.insert("top_p".to_string(), json!(0.95));
                }
            }
        }
        out
    }

    /// Dispatch lewat inner DefaultExecutor dengan override lokal
    /// (mirror `execute_common` XiaomiTokenplanExecutor): URL/header/body
    /// memakai build_* /transform_request milik executor ini.
    async fn execute_dispatch(
        &self,
        model: &str,
        body: &JsonValue,
        stream: bool,
        credentials: &JsonValue,
        abort: Option<tokio_util::sync::CancellationToken>,
    ) -> Result<reqwest::Response, String> {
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
                super::base::ExecuteArgs {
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

    /// `executeCommon(model, body, stream, credentials)` dengan semantik
    /// `execute(args)` asal: rute non-akun langsung super; rute akun resolve
    /// cookie dulu (gagal -> super persis asal), 401 -> invalidate + resolve
    /// segar sekali + retry sekali.
    async fn execute_common(
        &self,
        model: &str,
        body: &JsonValue,
        stream: bool,
        credentials: &JsonValue,
        abort: Option<tokio_util::sync::CancellationToken>,
    ) -> Result<reqwest::Response, String> {
        if !is_account_route(model, Some(credentials)) {
            return self.execute_dispatch(model, body, stream, credentials, abort.clone()).await;
        }
        let proxy_options = ProxyOptions::from_json(credentials.get("proxyOptions"));
        let psd = credentials.get("providerSpecificData");
        let cookie = get_mimo_account_cookie(psd, Some(&proxy_options)).await;
        let Some(cookie) = cookie else {
            return self.execute_dispatch(model, body, stream, credentials, abort.clone()).await;
        };
        let mut with_cookie = credentials.clone();
        if let Some(obj) = with_cookie.as_object_mut() {
            obj.insert(COOKIE_KEY.to_string(), JsonValue::String(cookie));
        }
        let result = self
            .execute_dispatch(model, body, stream, &with_cookie, abort.clone())
            .await?;
        if result.status().as_u16() == 401 {
            invalidate_mimo_account_cookie_cache();
            let fresh = get_mimo_account_cookie(psd, Some(&proxy_options)).await;
            if let Some(fresh) = fresh {
                if let Some(obj) = with_cookie.as_object_mut() {
                    obj.insert(COOKIE_KEY.to_string(), JsonValue::String(fresh));
                }
                return self.execute_dispatch(model, body, stream, &with_cookie, abort.clone()).await;
            }
        }
        Ok(result)
    }
}

/// `String(rawEffort)` JS ringkas untuk nilai JSON effort (string persis,
/// number/bool ke representasi teks JS, lainnya ke JSON text).
fn text_of(value: &JsonValue) -> String {
    match value {
        JsonValue::String(s) => s.clone(),
        JsonValue::Number(n) => n.to_string(),
        JsonValue::Bool(b) => b.to_string(),
        JsonValue::Null => "null".to_string(),
        other => other.to_string(),
    }
}

impl crate::open_sse_handlers::chat_core::ChatExecutor for XiaomiMimoExecutor {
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
    "open-sse/executors/xiaomi-mimo.js"
}
