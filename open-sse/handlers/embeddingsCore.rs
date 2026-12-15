//! Port dari 9router `open-sse/handlers/embeddingsCore.js` — 1:1.
//!
//! Orchestrator embeddings: validasi input, adapter per provider
//! (`embeddingProviders/index.js`), fetch upstream, retrysekali sesudah
//! refresh token pada 401/403, normalisasi respons.
//!
//! Mapping JS: `handleEmbeddingsCore -> handle_embeddings_core`,
//! `resolveDeclaredInputType -> resolve_declared_input_type`.
//!
//! Perbedaan yang dipaksa bahasa:
//! - `log?.debug/info/warn("EMBEDDINGS", ...)` asal diganti trait
//!   [`EmbeddingsLogger`] (default: [`TracingEmbeddingsLogger`] ke target
//!   `EMBEDDINGS`/`TOKEN` — pesan sama, token tidak pernah di-log).
//! - `onCredentialsRefreshed`/`onRequestSuccess` async asal diganti
//!   closure sinkron di [`HandleEmbeddingsParams`] (pemanggil membungkus
//!   efek sampingnya sendiri; urutan panggil persis asal).
//! - Refresh token: seam [`CredentialRefresher`]. Bila caller tidak
//!   memasangnya (seperti `src/sse/handlers/embeddings.rs` saat ini,
//!   yang hanya memasang callback DB), [`DefaultExecutorRefresher`]
//!   dipakai: `get_executor(provider)` dispatch seragam
//!   (`Executor::{no_auth, refresh_credentials}`; varian tanpa override
//!   -> `None` seperti base asal) dibungkus [`refresh_with_retry`]
//!   (port durasi/attempt asal dari `services/tokenRefresh.js`:
//!   3 attempt, jeda `attempt*1000`ms).
//! - `AbortSignal.timeout(FETCH_CONNECT_TIMEOUT_MS)` asal (60s, env) diganti
//!   [`fetch_connect_timeout_ms`] lokal dengan nilai yang sama dari
//!   `config/runtimeConfig.js` (modul itu belum terdaftar di crate root;
//!   koordinator hoist ke sana saat mendaftarkan `runtimeConfig`).
//! - `Response` sukses diganti [`EmbeddingsResult`] (`success`, `usage`,
//!   `response{status,headers,body}`) — pola yang sama dengan
//!   `CreateErrorResult.response` di `crate::open_sse_utils_error`.

#![allow(dead_code)]

use std::time::Duration;

use serde_json::{json, Value as JsonValue};

use crate::open_sse_config_embedding_params::resolve_input_type;
use crate::open_sse_handlers_embedding_providers_index::get_embedding_adapter;
use crate::open_sse_utils_error::{
    create_error_result, format_provider_error, parse_upstream_error, CreateErrorResult,
};

/// `HTTP_STATUS` (`config/runtimeConfig.js`) — nilai yang dipakai file ini.
pub mod http_status {
    pub const BAD_REQUEST: u16 = 400;
    pub const UNAUTHORIZED: u16 = 401;
    pub const FORBIDDEN: u16 = 403;
    pub const BAD_GATEWAY: u16 = 502;
}

/// `FETCH_CONNECT_TIMEOUT_MS` = `envMs("FETCH_CONNECT_TIMEOUT_MS", 60*1000)`.
pub fn fetch_connect_timeout_ms() -> u64 {
    match std::env::var("FETCH_CONNECT_TIMEOUT_MS") {
        Ok(raw) if !raw.is_empty() => raw
            .trim()
            .parse::<i64>()
            .ok()
            .filter(|n| *n > 0)
            .map(|n| n as u64)
            .unwrap_or(60_000),
        _ => 60_000,
    }
}

/// `log` asal (`log?.debug?./info?./warn?.(...)`) sebagai trait kecil.
pub trait EmbeddingsLogger: Send + Sync {
    fn debug(&self, target: &str, message: &str);
    fn info(&self, target: &str, message: &str);
    fn warn(&self, target: &str, message: &str);
}

/// Logger default: ke `tracing` dengan target yang sama seperti JS.
#[derive(Debug, Default)]
pub struct TracingEmbeddingsLogger;

impl EmbeddingsLogger for TracingEmbeddingsLogger {
    fn debug(&self, _target: &str, message: &str) {
        tracing::debug!(target: "EMBEDDINGS", "{message}");
    }
    fn info(&self, _target: &str, message: &str) {
        tracing::info!(target: "TOKEN", "{message}");
    }
    fn warn(&self, _target: &str, message: &str) {
        tracing::warn!(target: "EMBEDDINGS", "{message}");
    }
}

/// Seam refresh kredensial (async asal `executor.refreshCredentials` +
/// `refreshWithRetry(..., 3, log)`).
pub trait CredentialRefresher: Send + Sync {
    /// `true` padanan `executor.noAuth`.
    fn no_auth(&self, provider: &str) -> bool;
    /// Satu attempt refresh; `None` padanan `null` JS.
    fn refresh_once<'a>(
        &'a self,
        provider: &'a str,
        credentials: &'a JsonValue,
    ) -> std::pin::Pin<Box<dyn std::future::Future<Output = Option<JsonValue>> + Send + 'a>>;
}

/// Refresher default: dispatch `Executor` seragam per provider.
/// Dipakai bila `HandleEmbeddingsParams.credential_refresher` = `None`
/// (caller di `src/sse/handlers/embeddings.rs` belum memasang refresher —
/// lihat laporan wiring; file caller di luar owner task ini).
#[derive(Debug, Default)]
pub struct DefaultExecutorRefresher;

impl CredentialRefresher for DefaultExecutorRefresher {
    fn no_auth(&self, provider: &str) -> bool {
        crate::open_sse_executors::get_executor(provider).no_auth()
    }

    fn refresh_once<'a>(
        &'a self,
        provider: &'a str,
        credentials: &'a JsonValue,
    ) -> std::pin::Pin<Box<dyn std::future::Future<Output = Option<JsonValue>> + Send + 'a>> {
        Box::pin(async move {
            crate::open_sse_executors::get_executor(provider)
                .refresh_credentials(credentials)
                .await
        })
    }
}

/// `refreshWithRetry(refreshFn, 3, log)` asal: jeda `attempt*1000`ms sebelum
/// attempt > 0, exception per attempt ditelan (log warn), semua gagal ->
/// `None`. `refresh_fn` di sini per-attempt (dipanggil ulang tiap percobaan).
pub async fn refresh_with_retry<F, Fut>(
    mut refresh_fn: F,
    max_retries: usize,
    log: &dyn EmbeddingsLogger,
) -> Option<JsonValue>
where
    F: FnMut() -> Fut,
    Fut: std::future::Future<Output = Option<JsonValue>>,
{
    for attempt in 0..max_retries {
        if attempt > 0 {
            let delay = attempt as u64 * 1000;
            log.debug(
                "TOKEN_REFRESH",
                &format!("Retry {attempt}/{max_retries} after {delay}ms"),
            );
            tokio::time::sleep(Duration::from_millis(delay)).await;
        }
        match refresh_fn().await {
            Some(result) => return Some(result),
            None => {
                log.warn(
                    "TOKEN_REFRESH",
                    &format!("Attempt {}/{} failed", attempt + 1, max_retries),
                );
            }
        }
    }
    log.warn(
        "TOKEN_REFRESH",
        &format!("All {max_retries} retry attempts failed"),
    );
    None
}

/// `PROVIDER_ID_TO_ALIAS[provider] || provider` dari registry statis
/// (sumber yang sama persis dengan `config/providerModels.js` asal).
fn provider_alias(provider: &str) -> String {
    crate::registry::by_id(provider)
        .and_then(|d| d.alias())
        .unwrap_or(provider)
        .to_string()
}

/// `getModelParams(aliasOrId, modelId)` asal: `models[].params` entri model
/// (suffix thinking `(...)` dibuang seperti `findModel` asal bila perlu).
fn get_model_params(alias_or_id: &str, model: &str) -> Vec<String> {
    let Some(models) = crate::registry::by_id(alias_or_id)
        .or_else(|| {
            crate::registry::all()
                .iter()
                .find(|p| p.alias().unwrap_or(p.id) == alias_or_id)
                .copied()
        })
        .and_then(|d| d.models())
    else {
        return Vec::new();
    };
    let base = match model.find('(') {
        Some(idx) if model.ends_with(')') => model[..idx].trim(),
        _ => model,
    };
    let entry = models.iter().find(|m| {
        let id = m.get("id").and_then(|v| v.as_str());
        id == Some(model) || id == Some(base)
    });
    match entry.and_then(|e| e.get("params")).and_then(|v| v.as_arr()) {
        Some(params) => params
            .iter()
            .filter_map(|p| p.as_str().map(str::to_string))
            .collect(),
        None => Vec::new(),
    }
}

/// `resolveDeclaredInputType(provider, model, body)` asal.
fn resolve_declared_input_type(
    provider: &str,
    model: &str,
    body: &JsonValue,
) -> Option<String> {
    let alias = provider_alias(provider);
    let params = get_model_params(&alias, model);
    let refs: Vec<&str> = params.iter().map(|s| s.as_str()).collect();
    let client_value = body
        .get("input_type")
        .and_then(JsonValue::as_str)
        .unwrap_or("");
    resolve_input_type(&refs, client_value)
}

/// Padanan `new Response(JSON.stringify(normalized), { headers })` asal.
#[derive(Debug, Clone)]
pub struct EmbeddingsResponseData {
    pub status: u16,
    pub headers: Vec<(String, String)>,
    pub body: String,
}

/// Hasil sukses `{ success, usage, response }` asal.
#[derive(Debug, Clone)]
pub struct EmbeddingsResult {
    pub success: bool,
    pub usage: Option<JsonValue>,
    pub response: EmbeddingsResponseData,
}

/// Padanan argumen objek `handleEmbeddingsCore({...})` asal.
pub struct HandleEmbeddingsParams<'a> {
    pub body: JsonValue,
    pub provider: String,
    pub model: String,
    pub credentials: JsonValue,
    pub log: &'a dyn EmbeddingsLogger,
    pub on_credentials_refreshed: Option<&'a (dyn Fn(&JsonValue) + Send + Sync)>,
    pub on_request_success: Option<&'a (dyn Fn() + Send + Sync)>,
    pub credential_refresher: Option<&'a dyn CredentialRefresher>,
}

impl<'a> HandleEmbeddingsParams<'a> {
    pub fn new(
        body: JsonValue,
        provider: impl Into<String>,
        model: impl Into<String>,
        credentials: JsonValue,
        log: &'a dyn EmbeddingsLogger,
    ) -> Self {
        Self {
            body,
            provider: provider.into(),
            model: model.into(),
            credentials,
            log,
            on_credentials_refreshed: None,
            on_request_success: None,
            credential_refresher: None,
        }
    }
}

/// Header JSON -> `HeaderMap` reqwest (nilai non-string di-skip seperti
/// perilaku header JS yang menolak nilai tak valid).
fn headers_map(value: &JsonValue) -> axum::http::HeaderMap {
    let mut map = axum::http::HeaderMap::new();
    if let Some(obj) = value.as_object() {
        for (k, v) in obj {
            if let Some(s) = v.as_str() {
                if let (Ok(name), Ok(val)) = (
                    axum::http::HeaderName::from_bytes(k.as_bytes()),
                    axum::http::HeaderValue::from_str(s),
                ) {
                    map.insert(name, val);
                }
            }
        }
    }
    map
}

/// `handleEmbeddingsCore({...})` asal — port 1:1.
pub async fn handle_embeddings_core(
    params: HandleEmbeddingsParams<'_>,
) -> Result<EmbeddingsResult, CreateErrorResult> {
    let HandleEmbeddingsParams {
        body,
        provider,
        model,
        mut credentials,
        log,
        on_credentials_refreshed,
        on_request_success,
        credential_refresher,
    } = params;

    // Validate input
    let input = body.get("input").cloned().unwrap_or(JsonValue::Null);
    if input.is_null() {
        return Err(create_error_result(
            http_status::BAD_REQUEST,
            "Missing required field: input",
            None,
            None,
        ));
    }
    if !input.is_string() && !input.is_array() {
        return Err(create_error_result(
            http_status::BAD_REQUEST,
            "input must be a string or array of strings",
            None,
            None,
        ));
    }

    let Some(adapter) = get_embedding_adapter(&provider) else {
        return Err(create_error_result(
            http_status::BAD_REQUEST,
            &format!("Provider '{provider}' does not support embeddings."),
            None,
            None,
        ));
    };

    let ctx_input = input.clone();
    let input_type = resolve_declared_input_type(&provider, &model, &body);
    let encoding_format = body
        .get("encoding_format")
        .filter(|v| !v.is_null())
        .cloned()
        .unwrap_or_else(|| json!("float"));
    let dimensions = body.get("dimensions").cloned();

    // buildUrl/buildHeaders/buildBody di dalam try asal: error konfigurasi
    // (mis. selfhosted tanpa baseUrl) menjadi 400 dengan alasannya.
    let (url, headers, request_body) = match (|| -> Result<_, String> {
        let url = adapter.build_url(&model, &credentials, &ctx_input)?;
        let headers = adapter.build_headers(&credentials);
        let request_body = adapter.build_body(
            &model,
            &crate::open_sse_handlers_embedding_providers_openai::BuildBodyParams {
                input: input.clone(),
                encoding_format: Some(encoding_format.clone()),
                dimensions: dimensions.clone(),
                input_type: input_type
                    .as_ref()
                    .map(|t| JsonValue::String(t.clone())),
            },
        );
        Ok((url, headers, request_body))
    })() {
        Ok(v) => v,
        Err(e) => {
            log.debug("EMBEDDINGS", &format!("Request build failed: {e}"));
            return Err(create_error_result(
                http_status::BAD_REQUEST,
                &format!("[{provider}/{model}] {e}"),
                None,
                None,
            ));
        }
    };

    let input_desc = if let Some(arr) = input.as_array() {
        format!("array[{}]", arr.len())
    } else {
        "string".to_string()
    };
    let input_type_desc = input_type
        .as_ref()
        .map(|t| format!(" | input_type={t}"))
        .unwrap_or_default();
    log.debug(
        "EMBEDDINGS",
        &format!(
            "{} | {} | input={}{}",
            provider.to_uppercase(),
            model,
            input_desc,
            input_type_desc
        ),
    );

    let client = reqwest::Client::new();
    let mut provider_response = match tokio::time::timeout(
        Duration::from_millis(fetch_connect_timeout_ms()),
        client
            .post(&url)
            .headers(headers_map(&headers))
            .json(&request_body)
            .send(),
    )
    .await
    {
        Ok(Ok(resp)) => resp,
        Ok(Err(e)) => {
            let err_msg = format_provider_error(
                Some(&e.to_string()),
                None,
                None,
                None,
                Some(&provider),
                Some(&model),
                Some(&http_status::BAD_GATEWAY.to_string()),
            );
            log.debug("EMBEDDINGS", &format!("Fetch error: {err_msg}"));
            return Err(create_error_result(
                http_status::BAD_GATEWAY,
                &err_msg,
                None,
                None,
            ));
        }
        Err(_) => {
            let err_msg = format_provider_error(
                Some("upstream request timed out"),
                None,
                None,
                None,
                Some(&provider),
                Some(&model),
                Some(&http_status::BAD_GATEWAY.to_string()),
            );
            log.debug("EMBEDDINGS", &format!("Fetch error: {err_msg}"));
            return Err(create_error_result(
                http_status::BAD_GATEWAY,
                &err_msg,
                None,
                None,
            ));
        }
    };

    // Handle 401/403 — try token refresh (skip for noAuth providers).
    // Tanpa refresher eksplisit dari caller, default Executor dispatch.
    let default_refresher = DefaultExecutorRefresher;
    let credential_refresher = credential_refresher.or(Some(&default_refresher as &dyn CredentialRefresher));
    let status = provider_response.status().as_u16();
    let no_auth = credential_refresher
        .map(|r| r.no_auth(&provider))
        .unwrap_or(false);
    if !no_auth
        && (status == http_status::UNAUTHORIZED || status == http_status::FORBIDDEN)
    {
        if let Some(refresher) = credential_refresher {
            let creds_snapshot = credentials.clone();
            let provider_for_refresh = provider.clone();
            let new_credentials = refresh_with_retry(
                || refresher.refresh_once(&provider_for_refresh, &creds_snapshot),
                3,
                log,
            )
            .await;
            let has_token = new_credentials
                .as_ref()
                .map(|c| {
                    c.get("accessToken")
                        .and_then(JsonValue::as_str)
                        .map(|s| !s.is_empty())
                        .unwrap_or(false)
                        || c.get("apiKey")
                            .and_then(JsonValue::as_str)
                            .map(|s| !s.is_empty())
                            .unwrap_or(false)
                })
                .unwrap_or(false);
            if has_token {
                let new_credentials = new_credentials.unwrap();
                log.info(
                    "TOKEN",
                    &format!("{} | refreshed for embeddings", provider.to_uppercase()),
                );
                if let (Some(target), Some(source)) =
                    (credentials.as_object_mut(), new_credentials.as_object())
                {
                    for (k, v) in source {
                        target.insert(k.clone(), v.clone());
                    }
                }
                if let Some(callback) = on_credentials_refreshed {
                    callback(&new_credentials);
                }
                // Retry dengan header/URL baru (body sama persis asal).
                let retry_target = (|| -> Result<(String, JsonValue), String> {
                    let retry_headers = adapter.build_headers(&credentials);
                    let retry_url =
                        adapter.build_url(&model, &credentials, &ctx_input)?;
                    Ok((retry_url, retry_headers))
                })();
                match retry_target {
                    Ok((retry_url, retry_headers)) => match client
                        .post(&retry_url)
                        .headers(headers_map(&retry_headers))
                        .json(&request_body)
                        .send()
                        .await
                    {
                        Ok(resp) => provider_response = resp,
                        Err(_) => {
                            log.warn(
                                "TOKEN",
                                &format!(
                                    "{} | retry after refresh failed",
                                    provider.to_uppercase()
                                ),
                            );
                        }
                    },
                    Err(_) => {
                        log.warn(
                            "TOKEN",
                            &format!(
                                "{} | retry after refresh failed",
                                provider.to_uppercase()
                            ),
                        );
                    }
                }
            } else {
                log.warn(
                    "TOKEN",
                    &format!("{} | refresh failed", provider.to_uppercase()),
                );
            }
        }
    }

    if !provider_response.status().is_success() {
        let status_code = provider_response.status().as_u16();
        let body_text = provider_response.text().await.unwrap_or_default();
        let parsed = parse_upstream_error::<fn(&str) -> Option<(Option<u16>, Option<String>, Option<i64>)>>(
            status_code,
            &body_text,
            None,
        );
        let err_msg = format_provider_error(
            Some(&parsed.message),
            None,
            None,
            None,
            Some(&provider),
            Some(&model),
            Some(&parsed.status_code.to_string()),
        );
        log.debug("EMBEDDINGS", &format!("Provider error: {err_msg}"));
        return Err(create_error_result(
            parsed.status_code,
            &err_msg,
            None,
            None,
        ));
    }

    let response_body: JsonValue = match provider_response.json().await {
        Ok(v) => v,
        Err(_) => {
            return Err(create_error_result(
                http_status::BAD_GATEWAY,
                &format!("Invalid JSON response from {provider}"),
                None,
                None,
            ));
        }
    };

    if let Some(callback) = on_request_success {
        callback();
    }

    let normalized = adapter.normalize(response_body, &model);
    let usage = normalized.get("usage").cloned();
    log.debug(
        "EMBEDDINGS",
        &format!(
            "Success | usage={}",
            serde_json::to_string(usage.as_ref().unwrap_or(&json!({})))
                .unwrap_or_default()
        ),
    );

    Ok(EmbeddingsResult {
        success: true,
        usage: usage.clone(),
        response: EmbeddingsResponseData {
            status: 200,
            headers: vec![
                ("Content-Type".into(), "application/json".into()),
                ("Access-Control-Allow-Origin".into(), "*".into()),
            ],
            body: serde_json::to_string(&normalized).unwrap_or_default(),
        },
    })
}

pub fn module_name() -> &'static str {
    "open-sse/handlers/embeddingsCore.js"
}

#[cfg(test)]
mod tests {
    use super::*;

    struct NoopLogger;
    impl EmbeddingsLogger for NoopLogger {
        fn debug(&self, _t: &str, _m: &str) {}
        fn info(&self, _t: &str, _m: &str) {}
        fn warn(&self, _t: &str, _m: &str) {}
    }

    struct NeverRefresher;
    impl CredentialRefresher for NeverRefresher {
        fn no_auth(&self, _p: &str) -> bool {
            false
        }
        fn refresh_once<'a>(
            &'a self,
            _p: &'a str,
            _c: &'a JsonValue,
        ) -> std::pin::Pin<Box<dyn std::future::Future<Output = Option<JsonValue>> + Send + 'a>> {
            Box::pin(async { None })
        }
    }

    #[tokio::test]
    async fn open_sse_handlers_embeddings_core_validation() {
        let log = NoopLogger;
        let err = handle_embeddings_core(HandleEmbeddingsParams::new(
            json!({}),
            "openai",
            "text-embedding-3-small",
            json!({ "apiKey": "k" }),
            &log,
        ))
        .await
        .unwrap_err();
        assert_eq!(err.status, 400);
        assert_eq!(err.error, "Missing required field: input");

        let refresher = NeverRefresher;
        let mut params = HandleEmbeddingsParams::new(
            json!({ "input": 42 }),
            "openai",
            "text-embedding-3-small",
            json!({ "apiKey": "k" }),
            &log,
        );
        params.credential_refresher = Some(&refresher);
        let err = handle_embeddings_core(params).await.unwrap_err();
        assert_eq!(err.error, "input must be a string or array of strings");

        let params = HandleEmbeddingsParams::new(
            json!({ "input": "halo" }),
            "anthropic",
            "m",
            json!({ "apiKey": "k" }),
            &log,
        );
        let err = handle_embeddings_core(params).await.unwrap_err();
        assert_eq!(err.error, "Provider 'anthropic' does not support embeddings.");
    }

    #[tokio::test]
    async fn default_refresher_dispatches_executor() {
        let r = DefaultExecutorRefresher;
        assert!(r.no_auth("opencode"));
        assert!(!r.no_auth("claude"));
        // claude base variant: refresh None tanpa jaringan (fail-closed).
        assert!(r.refresh_once("claude", &json!({ "accessToken": "a" })).await.is_none());
        assert!(r.refresh_once("qoder", &json!({ "accessToken": "a" })).await.is_none());
    }

    #[test]
    fn open_sse_handlers_embeddings_core_declared_input_type() {
        // nvidia nemotron embed models declare params: ["input_type"].
        let resolved = resolve_declared_input_type(
            "nvidia",
            "nvidia/nemotron-3.5-embed-8b",
            &json!({ "input_type": "passage" }),
        );
        assert_eq!(resolved.as_deref(), Some("passage"));
        let resolved = resolve_declared_input_type(
            "nvidia",
            "nvidia/nvclip",
            &json!({ "input_type": "passage" }),
        );
        assert_eq!(resolved, None);
    }
}
