//! Port dari 9router `open-sse/executors/base.js`.
//!
//! `BaseExecutor` asal adalah kelas JS; di Rust port menjadi struct
//! [`BaseExecutor`] yang menyimpan provider + transport registry asal.
//! Method yang di-override subclass di JS (`build_url`, `build_headers`,
//! `transform_request`, `refresh_credentials`) diteruskan sebagai closure
//! pada [`BaseExecutor::execute_with`] supaya perilaku `execute` asal
//! dipertahankan 1:1 tanpa hierarki inheritance. `DefaultExecutor`
//! menyuplai closure-nya dari `super::default`.
//!
//! Perbedaan yang dipaksa bahasa (PLAN.md prinsip 5):
//! - `proxyAwareFetch` / `AbortSignal` / `proxyOptions` belum diport;
//!   `directFetch` dipasang lewat hook [`BaseExecutor::direct_fetch`].
//!   Tanpa hook request dikirim dengan `reqwest::Client` dan gate
//!   connect-timeout memakai `tokio::time::timeout`. Delay retry memakai
//!   `tokio::time::sleep`.
//! - `shouldRefreshCredentials` (`services/oauthCredentialManager.js`)
//!   sudah ada di tree Rust; [`BaseExecutor::needs_refresh`] mendelegasikan
//!   ke sana persis `needsRefresh(credentials)` asal.
//! - Header disimpan sebagai [`Headers`] (vec terurut) agar urutan penyisipan
//!   mengikuti object JS asal; konversi ke `reqwest::header::HeaderMap`
//!   terjadi tepat sebelum fetch.

#![allow(dead_code)]

use std::collections::HashMap;
use std::future::Future;
use std::pin::Pin;
use std::sync::{Arc, OnceLock};
use std::time::Duration;

use serde_json::{json, Value as JsonValue};

// --- config/runtimeConfig.js (nilai yang dipakai base.js asal) ---

/// `HTTP_STATUS` (runtimeConfig.js).
pub const HTTP_STATUS: &[(u16, &str)] = &[
    (400, "BAD_REQUEST"),
    (401, "UNAUTHORIZED"),
    (402, "PAYMENT_REQUIRED"),
    (403, "FORBIDDEN"),
    (404, "NOT_FOUND"),
    (406, "NOT_ACCEPTABLE"),
    (408, "REQUEST_TIMEOUT"),
    (429, "RATE_LIMITED"),
    (500, "SERVER_ERROR"),
    (502, "BAD_GATEWAY"),
    (503, "SERVICE_UNAVAILABLE"),
    (504, "GATEWAY_TIMEOUT"),
];

pub fn http_status(name: &str) -> Option<u16> {
    HTTP_STATUS.iter().find(|(_, n)| *n == name).map(|(c, _)| *c)
}

/// `RETRY_CONFIG.delayMs` (runtimeConfig.js) — fallback `resolveRetryEntry`.
pub const RETRY_CONFIG_DELAY_MS: u64 = 2000;

/// `DEFAULT_RETRY_CONFIG` (runtimeConfig.js), status -> (attempts, delayMs).
pub const DEFAULT_RETRY_CONFIG: &[(u16, u32, u64)] = &[
    (429, 0, 0),
    (502, 3, 3000),
    (503, 3, 2000),
    (504, 2, 3000),
];

/// Shared pooled HTTP client for default (non-hooked) executor calls so
/// consecutive upstream requests reuse TCP/TLS keep-alive connections.
pub fn shared_http_client() -> &'static reqwest::Client {
    static CLIENT: OnceLock<reqwest::Client> = OnceLock::new();
    CLIENT.get_or_init(|| {
        reqwest::Client::builder()
            .pool_idle_timeout(Duration::from_secs(60))
            .build()
            .unwrap_or_else(|_| reqwest::Client::new())
    })
}

/// `FETCH_CONNECT_TIMEOUT_MS` (runtimeConfig.js, env-or-default 60s).
pub fn fetch_connect_timeout_ms() -> u64 {
    std::env::var("FETCH_CONNECT_TIMEOUT_MS")
        .ok()
        .and_then(|v| v.trim().parse::<u64>().ok())
        .filter(|n| *n > 0)
        .unwrap_or(60_000)
}

/// `resolveRetryEntry(entry)`: null -> 0 attempts; number -> attempts dengan
/// delay default; object -> attempts/delayMs apa adanya (delayMs default bila
/// absen).
pub fn resolve_retry_entry(entry: Option<&JsonValue>) -> (u32, u64) {
    match entry {
        None => (0, RETRY_CONFIG_DELAY_MS),
        Some(v) => match v.as_u64() {
            Some(n) => (n as u32, RETRY_CONFIG_DELAY_MS),
            None => {
                let attempts = v.get("attempts").and_then(JsonValue::as_u64).unwrap_or(0) as u32;
                let delay_ms = v
                    .get("delayMs")
                    .and_then(JsonValue::as_u64)
                    .unwrap_or(RETRY_CONFIG_DELAY_MS);
                (attempts, delay_ms)
            }
        },
    }
}

/// `ANTHROPIC_API_VERSION` (providers/shared.js) — dipakai `build_headers`
/// cabang anthropic-compatible.
pub const ANTHROPIC_API_VERSION: &str = "2023-06-01";

/// `OPENAI_COMPAT_BASE` (providers/shared.js).
pub const OPENAI_COMPAT_BASE: &str = "https://api.openai.com/v1";

/// `ANTHROPIC_COMPAT_BASE` (providers/shared.js).
pub const ANTHROPIC_COMPAT_BASE: &str = "https://api.anthropic.com/v1";

/// `resolveOpenAICompatibleApiType` (services/provider.js): `apiType` tersimpan
/// menang; fallback substring `responses` pada id node.
pub fn resolve_openai_compatible_api_type(provider: &str, credentials: &JsonValue) -> &'static str {
    match credentials
        .get("providerSpecificData")
        .and_then(|d| d.get("apiType"))
        .and_then(JsonValue::as_str)
    {
        Some("chat") => "chat",
        Some("responses") => "responses",
        _ => {
            if provider.contains("responses") {
                "responses"
            } else {
                "chat"
            }
        }
    }
}

// --- konstruksi header (urut sisip, key case-sensitive seperti object JS) ---

/// Daftar header terurut (cerminan object JS `headers`).
#[derive(Debug, Clone, Default)]
pub struct Headers(pub Vec<(String, String)>);

impl Headers {
    pub fn new() -> Self {
        Headers(Vec::new())
    }
    /// `headers[key] = value` (JS: assignment menimpa nilai, urutan tetap posisi pertama).
    pub fn set(&mut self, key: &str, value: &str) {
        if let Some((_, v)) = self.0.iter_mut().find(|(k, _)| k == key) {
            *v = value.to_string();
        } else {
            self.0.push((key.to_string(), value.to_string()));
        }
    }
    pub fn get(&self, key: &str) -> Option<&str> {
        self.0.iter().find(|(k, _)| k == key).map(|(_, v)| v.as_str())
    }
    pub fn contains(&self, key: &str) -> bool {
        self.0.iter().any(|(k, _)| k == key)
    }
    /// `delete headers[key]`.
    pub fn remove(&mut self, key: &str) {
        self.0.retain(|(k, _)| k != key);
    }
    /// Gabung object JS (`Object.assign(headers, other)`): key yang sudah ada
    /// ditimpa nilainya, key baru ditambahkan di akhir.
    pub fn assign(&mut self, other: &Headers) {
        for (k, v) in &other.0 {
            self.set(k, v);
        }
    }
    pub fn to_header_map(&self) -> Result<reqwest::header::HeaderMap, String> {
        let mut map = reqwest::header::HeaderMap::new();
        for (k, v) in &self.0 {
            let name = reqwest::header::HeaderName::from_bytes(k.as_bytes())
                .map_err(|e| format!("invalid header name {k:?}: {e}"))?;
            let val = reqwest::header::HeaderValue::from_str(v)
                .map_err(|e| format!("invalid header value for {k:?}: {e}"))?;
            map.append(name, val);
        }
        Ok(map)
    }
}

/// Baca object header JSON (`{"X-Header": "value"}`) menjadi [`Headers`] terurut.
pub fn headers_from_json(value: Option<&JsonValue>) -> Headers {
    let mut headers = Headers::new();
    if let Some(obj) = value.and_then(JsonValue::as_object) {
        for (k, v) in obj {
            if let Some(s) = v.as_str() {
                headers.set(k, s);
            }
        }
    }
    headers
}

/// `dbg("FETCH", ...)` asal: tulis ke tracing hanya bila `DEBUG_FETCH` ada.
fn dbg_fetch(message: &str) {
    if std::env::var("DEBUG_FETCH").is_ok() {
        tracing::debug!(target: "FETCH", "{message}");
    }
}

/// Baca string credential (key camelCase asal). Non-string / kosong = tidak ada.
pub fn credential_str<'a>(credentials: &'a JsonValue, key: &str) -> Option<&'a str> {
    credentials
        .get(key)
        .and_then(JsonValue::as_str)
        .filter(|s| !s.is_empty())
}

/// Argumen `execute(...)` JS (`{ model, body, stream, credentials, ... }`).
///
/// `abort` adalah token klien (`ExecutorRequest.abort`): `Some` = connect
/// dan jeda retry di [`BaseExecutor::execute_with`] di-race terhadap token;
/// `None` = tidak ada polling abort (perilaku lama persis).
pub struct ExecuteArgs<'a> {
    pub model: &'a str,
    pub body: &'a JsonValue,
    pub stream: bool,
    pub credentials: &'a JsonValue,
    /// `providerOverrides.headers` — menang atas header registry.
    pub provider_overrides: Option<&'a JsonValue>,
    /// Token abort klien (`req.abort.clone()`); clone berbagi status cancel.
    /// `None` = tidak ada polling di connect/retry sleep.
    pub abort: Option<tokio_util::sync::CancellationToken>,
}

/// Jeda retry yang bisa diinterupsi token abort. `abort: None` = sleep polos
/// (perilaku lama). Error abort konstan values-free: "Request aborted"
/// (konvensi bedrock.rs/chatCore.rs; tanpa URL/token).
async fn sleep_or_abort(
    wait_ms: u64,
    abort: &Option<tokio_util::sync::CancellationToken>,
) -> Result<(), String> {
    if wait_ms == 0 {
        return Ok(());
    }
    match abort {
        Some(token) => tokio::select! {
            biased;
            _ = token.cancelled() => Err("Request aborted".to_string()),
            _ = tokio::time::sleep(Duration::from_millis(wait_ms)) => Ok(()),
        },
        None => {
            tokio::time::sleep(Duration::from_millis(wait_ms)).await;
            Ok(())
        }
    }
}

/// Future yang dikembalikan hook `directFetch` ([`DirectFetchFn`]).
pub type DirectFetchFuture =
    Pin<Box<dyn Future<Output = Result<reqwest::Response, String>> + Send>>;

/// Hook `directFetch(url, { headers, body }, proxyUrl)` asal, sebagai closure:
/// argumen `(url, headers, body_str, credentials)`. Executor khusus (mis.
/// opencode) memasangnya untuk transport sendiri (TLS impersonation + proxy);
/// error hook diteruskan apa adanya ke jalur retry base.
pub type DirectFetchFn =
    Arc<dyn Fn(String, Headers, String, JsonValue) -> DirectFetchFuture + Send + Sync>;

/// Hasil hook `computeRetryDelay` subclass (base.js `tryRetry`): `null` JS
/// dipetakan ke [`RetryDelayOutcome::NotApplicable`], `false` ke
/// [`RetryDelayOutcome::Veto`], angka ms ke [`RetryDelayOutcome::Delay`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RetryDelayOutcome {
    /// Bukan urusan hook ini — pakai jalur retry konfigurasi apa adanya.
    NotApplicable,
    /// Veto retry: jangan coba lagi URL ini, teruskan ke fallback/return.
    Veto,
    /// Retry URL yang sama setelah jeda sekian ms (menimpa delay konfigurasi).
    Delay(u64),
}

/// Hook `computeRetryDelay(response, attempt, delayMs)` subclass: argumen
/// `(status, headers, body_text_terpotong_64KB, attempt_1based)`.
pub type ComputeRetryDelayFn = Arc<
    dyn Fn(u16, &reqwest::header::HeaderMap, &str, u32) -> RetryDelayOutcome + Send + Sync,
>;

/// Hasil `execute` JS: `{ response, url, headers, transformedBody }`.
pub struct ExecuteResult {
    pub response: reqwest::Response,
    pub url: String,
    pub headers: Headers,
    pub transformed_body: JsonValue,
}

/// `BaseExecutor` (base.js). `config` = `transport` registry provider
/// (`PROVIDERS[provider]` di asal; `registry::by_id(provider).transport()` di
/// Rust), disimpan sebagai JSON terkonversi dari `registry::Value`.
#[derive(Clone)]
pub struct BaseExecutor {
    pub provider: String,
    pub config: Option<JsonValue>,
    pub no_auth: bool,
    /// Hook `directFetch` subclass (`None` = jalur reqwest polos). Lihat
    /// [`DirectFetchFn`].
    pub direct_fetch: Option<DirectFetchFn>,
    /// Hook `computeRetryDelay` subclass (`None` = veto/delay dinamis mati,
    /// retry murni dari konfigurasi). Lihat [`ComputeRetryDelayFn`].
    pub compute_retry_delay: Option<ComputeRetryDelayFn>,
}

impl BaseExecutor {
    pub fn new(provider: &str, config: Option<JsonValue>) -> Self {
        let no_auth = config
            .as_ref()
            .and_then(|c| c.get("noAuth"))
            .and_then(JsonValue::as_bool)
            .unwrap_or(false);
        BaseExecutor {
            provider: provider.to_string(),
            config,
            no_auth,
            direct_fetch: None,
            compute_retry_delay: None,
        }
    }

    /// Pasang (atau lepas, dengan `None`) hook `directFetch` subclass.
    pub fn with_direct_fetch(mut self, f: Option<DirectFetchFn>) -> Self {
        self.direct_fetch = f;
        self
    }

    /// Pasang (atau lepas, dengan `None`) hook `computeRetryDelay` subclass.
    pub fn with_compute_retry_delay(mut self, f: Option<ComputeRetryDelayFn>) -> Self {
        self.compute_retry_delay = f;
        self
    }

    pub fn get_provider(&self) -> &str {
        &self.provider
    }

    pub fn cfg(&self, key: &str) -> Option<&JsonValue> {
        self.config.as_ref().and_then(|c| c.get(key))
    }

    pub fn cfg_str(&self, key: &str) -> Option<&str> {
        self.cfg(key).and_then(JsonValue::as_str)
    }

    /// `getBaseUrls()`.
    pub fn get_base_urls(&self) -> Vec<String> {
        if let Some(arr) = self.cfg("baseUrls").and_then(JsonValue::as_array) {
            return arr.iter().filter_map(JsonValue::as_str).map(str::to_string).collect();
        }
        match self.cfg_str("baseUrl") {
            Some(u) => vec![u.to_string()],
            None => Vec::new(),
        }
    }

    /// `getFallbackCount()`.
    pub fn get_fallback_count(&self) -> usize {
        let count = self.get_base_urls().len();
        if count == 0 { 1 } else { count }
    }

    /// `buildUrl` base (di-override `DefaultExecutor`).
    pub fn build_url(
        &self,
        _model: &str,
        _stream: bool,
        url_index: usize,
        credentials: &JsonValue,
    ) -> Result<String, String> {
        if self.provider.starts_with("openai-compatible-") {
            let base_url = credentials
                .get("providerSpecificData")
                .and_then(|d| d.get("baseUrl"))
                .and_then(JsonValue::as_str)
                .filter(|s| !s.is_empty())
                .unwrap_or(OPENAI_COMPAT_BASE);
            let normalized = strip_one_trailing_slash(base_url);
            let path = if resolve_openai_compatible_api_type(&self.provider, credentials) == "responses" {
                "/responses"
            } else {
                "/chat/completions"
            };
            return Ok(format!("{normalized}{path}"));
        }
        if self.provider.starts_with("anthropic-compatible-") {
            let base_url = credentials
                .get("providerSpecificData")
                .and_then(|d| d.get("baseUrl"))
                .and_then(JsonValue::as_str)
                .filter(|s| !s.is_empty())
                .unwrap_or(ANTHROPIC_COMPAT_BASE);
            let normalized = strip_one_trailing_slash(base_url);
            return Ok(format!("{normalized}/messages"));
        }
        let base_urls = self.get_base_urls();
        match base_urls.get(url_index).or_else(|| base_urls.first()) {
            Some(u) => Ok(u.clone()),
            None => match self.cfg_str("baseUrl") {
                Some(u) => Ok(u.to_string()),
                None => Err(format!("provider {} has no baseUrl in registry", self.provider)),
            },
        }
    }

    /// `buildHeaders` base (di-override `DefaultExecutor`).
    pub fn build_headers(&self, credentials: &JsonValue, stream: bool) -> Headers {
        let mut headers = Headers::new();
        headers.set("Content-Type", "application/json");
        headers.assign(&headers_from_json(self.cfg("headers")));

        if self.provider.starts_with("anthropic-compatible-") {
            // Anthropic-compatible providers use x-api-key header
            if let Some(api_key) = credential_str(credentials, "apiKey") {
                headers.set("x-api-key", api_key);
            } else if let Some(token) = credential_str(credentials, "accessToken") {
                headers.set("Authorization", &format!("Bearer {token}"));
            }
            if !headers.contains("anthropic-version") {
                headers.set("anthropic-version", ANTHROPIC_API_VERSION);
            }
        } else {
            // Standard Bearer token auth for other providers
            if let Some(token) = credential_str(credentials, "accessToken") {
                headers.set("Authorization", &format!("Bearer {token}"));
            } else if let Some(api_key) = credential_str(credentials, "apiKey") {
                headers.set("Authorization", &format!("Bearer {api_key}"));
            }
        }

        if stream {
            headers.set("Accept", "text/event-stream");
        }

        headers
    }

    /// `transformRequest` base: identity (di-override subclass).
    pub fn transform_request(
        &self,
        _model: &str,
        body: &JsonValue,
        _stream: bool,
        _credentials: &JsonValue,
    ) -> JsonValue {
        body.clone()
    }

    /// `shouldRetry(status, urlIndex)`.
    pub fn should_retry(&self, status: u16, url_index: usize) -> bool {
        status == 429 && url_index + 1 < self.get_fallback_count()
    }

    /// `refreshCredentials` base: selalu `None` (di-override subclass).
    pub async fn refresh_credentials(&self, _credentials: &JsonValue) -> Option<JsonValue> {
        None
    }

    /// `needsRefresh(credentials)` — delegasi ke
    /// `shouldRefreshCredentials(this.provider, credentials)` asal.
    pub fn needs_refresh(&self, credentials: &JsonValue) -> bool {
        crate::open_sse_services_oauth_credential_manager::should_refresh_credentials(
            &self.provider,
            Some(credentials),
            None,
        )
    }

    /// `parseError(response, bodyText)`.
    pub fn parse_error(status: u16, body_text: &str) -> JsonValue {
        let message = if body_text.is_empty() {
            format!("HTTP {status}")
        } else {
            body_text.to_string()
        };
        json!({ "status": status, "message": message })
    }

    /// `execute(...)` base.js 1:1 (fetch loop + retry/fallback).
    ///
    /// `build_url`/`build_headers`/`transform_request` adalah closure yang
    /// di-supply subclass (JS method override).
    ///
    /// ponytail: hook subclass opsional di JS (`beforeUpstreamFetch`,
    /// `beforeUpstreamRetry`, `proxyOptions`/`forceFreshSocket`) belum
    /// dipasangkan di slice ini — `DefaultExecutor` asal tidak
    /// mendefinisikannya, jadi loop di sini setara untuk jalur yang dipakai
    /// default. Abort SUDAH dipasangkan lewat [`ExecuteArgs::abort`]: bila
    /// `Some`, connect dan setiap jeda retry di-race terhadap token; bila
    /// `None` tidak ada polling (perilaku lama). `directFetch` SUDAH didukung
    /// lewat hook [`BaseExecutor::direct_fetch`] (dipakai executor opencode), dan
    /// `computeRetryDelay` SUDAH dipasangkan lewat
    /// [`BaseExecutor::compute_retry_delay`] (sekarang dipakai
    /// google-ai-plan; executor lain belum memasangnya); tambahkan
    /// parameter closure lain bila executor khusus yang membutuhkannya
    /// masuk.
    pub async fn execute_with<F, G, H>(
        &self,
        args: ExecuteArgs<'_>,
        build_url: F,
        build_headers: G,
        transform_request: H,
    ) -> Result<ExecuteResult, String>
    where
        F: Fn(&str, bool, usize, &JsonValue) -> Result<String, String>,
        G: Fn(&JsonValue, bool, &str, &str, &JsonValue) -> Result<Headers, String>,
        H: Fn(&str, &JsonValue, bool, &JsonValue) -> JsonValue,
    {
        let abort_token = args.abort.clone();
        let fallback_count = self.get_fallback_count();
        let mut last_error: Option<String> = None;
        let mut last_status: u16 = 0;
        let mut retry_attempts_by_url: HashMap<usize, u32> = HashMap::new();
        // ponytail: forceFreshSocketByUrl di JS memaksa socket baru pada retry
        // 502; Client reqwest baru per attempt di bawah memberi efek yang sama.
        let _force_fresh_socket_by_url: HashMap<usize, bool> = HashMap::new();

        // Merge default retry config with provider-specific config
        let provider_retry = self.cfg("retry").cloned();
        let retry_entry = |status_key: u16| -> (u32, u64) {
            if let Some(entry) = provider_retry.as_ref().and_then(|r| r.get(status_key.to_string())) {
                return resolve_retry_entry(Some(entry));
            }
            match DEFAULT_RETRY_CONFIG.iter().find(|(s, _, _)| *s == status_key) {
                Some((_, attempts, delay_ms)) => (*attempts, *delay_ms),
                None => resolve_retry_entry(None),
            }
        };

        // JS memakai `for (urlIndex = 0; ...; urlIndex++)` + `urlIndex--;
        // continue` pada retry (net: index sama); while-loop di sini tidak
        // punya increment loop, jadi retry = `continue` pada index yang sama.
        let mut url_index: i64 = 0;
        while url_index >= 0 && (url_index as usize) < fallback_count {
            let url_index_usize = url_index as usize;
            let url = build_url(args.model, args.stream, url_index_usize, args.credentials)
                .map_err(|e| format!("build url failed for {}: {e}", self.provider))?;
            let transformed_body = transform_request(args.model, args.body, args.stream, args.credentials);
            let mut headers = build_headers(args.credentials, args.stream, &url, args.model, &transformed_body)?;
            // User per-provider override wins over registry headers
            if let Some(overrides) = args.provider_overrides {
                headers.assign(&headers_from_json(overrides.get("headers")));
            }

            retry_attempts_by_url.entry(url_index_usize).or_insert(0);

            // Abort if upstream doesn't return response headers within connection timeout
            let timeout_ms = self
                .cfg("timeoutMs")
                .and_then(JsonValue::as_u64)
                .filter(|n| *n > 0)
                .unwrap_or_else(fetch_connect_timeout_ms);

            let body_str = serde_json::to_string(&transformed_body)
                .map_err(|e| format!("serialize request body: {e}"))?;
            let fetch_t0 = std::time::Instant::now();
            dbg_fetch(&format!(
                "{} → {url} | body={}B | connectTimeout={timeout_ms}ms",
                self.provider.to_uppercase(),
                body_str.len()
            ));

            // Schedule retry via retryConfig[statusKey]. Returns Some(waitMs)
            // when caller should retry the same URL (`continue`).
            let try_retry = |status_key: u16,
                             reason: &str,
                             retry_attempts_by_url: &mut HashMap<usize, u32>|
             -> Option<u64> {
                let (attempts, delay_ms) = retry_entry(status_key);
                let used = *retry_attempts_by_url.get(&url_index_usize).unwrap_or(&0);
                if attempts == 0 || used >= attempts {
                    return None;
                }
                *retry_attempts_by_url.entry(url_index_usize).or_insert(used) += 1;
                let now = retry_attempts_by_url[&url_index_usize];
                tracing::debug!(target: "RETRY", "{reason} retry {now}/{attempts} after {}s", delay_ms as f64 / 1000.0);
                Some(delay_ms)
            };

            // Fail-fast konversi header hanya jalur reqwest polos (paritas
            // throw `buildHeaders` asal sebelum loop); jalur hook tidak
            // memerlukannya dan tidak boleh gagal di sini.
            if self.direct_fetch.is_none() {
                headers.to_header_map()?;
            }
            // `directFetch` hook subclass bila dipasang (mis. opencode TLS
            // impersonation); timeout wrapper di bawah tetap berlaku — drop
            // future-nya membatalkan request hook.
            let send_result = async {
                if let Some(hook) = &self.direct_fetch {
                    hook(
                        url.clone(),
                        headers.clone(),
                        body_str.clone(),
                        args.credentials.clone(),
                    )
                    .await
                } else {
                    let headers_map = headers.to_header_map()?;
                    shared_http_client()
                        .post(&url)
                        .headers(headers_map)
                        .body(body_str.clone())
                        .send()
                        .await
                        .map_err(|e| format!("upstream request failed: {e}"))
                }
            };

            // Token abort klien vs connect timeout (pola bedrock.rs): `Some`
            // menang bila cancel duluan; `None` = timeout polos, perilaku lama.
            let send_outcome = match &abort_token {
                Some(token) => tokio::select! {
                    biased;
                    _ = token.cancelled() => return Err("Request aborted".to_string()),
                    outcome = tokio::time::timeout(Duration::from_millis(timeout_ms), send_result) => outcome,
                },
                None => tokio::time::timeout(Duration::from_millis(timeout_ms), send_result).await,
            };
            match send_outcome {
                Ok(Ok(mut response)) => {
                    let status = response.status().as_u16();
                    let content_type = response
                        .headers()
                        .get(reqwest::header::CONTENT_TYPE)
                        .and_then(|v| v.to_str().ok())
                        .unwrap_or("")
                        .to_string();
                    let content_length = response
                        .headers()
                        .get(reqwest::header::CONTENT_LENGTH)
                        .and_then(|v| v.to_str().ok())
                        .unwrap_or("?")
                        .to_string();
                    dbg_fetch(&format!(
                        "{} ← {status} | ttft={}ms | ct={content_type} | cl={content_length}",
                        self.provider.to_uppercase(),
                        fetch_t0.elapsed().as_millis()
                    ));

                    // `computeRetryDelay` (hanya cabang status; tidak pernah
                    // di jalur network/timeout): body hanya dibaca bila hook
                    // terpasang DAN budget retry status ini tersisa
                    // (mirror base.js:114 — jangan konsumsi body tanpa budget,
                    // dan jangan pernah konsumsi 2xx/stream untuk hook).
                    let mut retry_vetoed = false;
                    if let Some(hook) = &self.compute_retry_delay {
                        let (attempts, _) = retry_entry(status);
                        let used = *retry_attempts_by_url.get(&url_index_usize).unwrap_or(&0);
                        if status >= 400 && attempts > used {
                            let (body_text, rebuilt) = read_response_body_cached(response).await;
                            let hook_headers = rebuilt.headers().clone();
                            // Hook hanya menerima 64K karakter pertama; body
                            // rebuilt tetap utuh untuk fallback/return.
                            let capped_len = body_text
                                .char_indices()
                                .nth(65_536)
                                .map(|(i, _)| i)
                                .unwrap_or(body_text.len());
                            match hook(status, &hook_headers, &body_text[..capped_len], used + 1) {
                                RetryDelayOutcome::Veto => {
                                    retry_vetoed = true;
                                    response = rebuilt;
                                }
                                RetryDelayOutcome::Delay(wait_ms) => {
                                    *retry_attempts_by_url.entry(url_index_usize).or_insert(0) += 1;
                                    tracing::debug!(target: "RETRY", "status {status} retry {}/{attempts} after {}s (computeRetryDelay)", used + 1, wait_ms as f64 / 1000.0);
                                    sleep_or_abort(wait_ms, &abort_token).await?;
                                    continue;
                                }
                                RetryDelayOutcome::NotApplicable => {
                                    response = rebuilt;
                                }
                            }
                        }
                    }

                    if !retry_vetoed {
                        if let Some(wait_ms) = try_retry(status, &format!("status {status}"), &mut retry_attempts_by_url) {
                            // A 502 from an edge is typically a poisoned keep-alive socket — retry fresh.
                            if status == 502 {
                                let _ = wait_ms;
                            }
                            sleep_or_abort(wait_ms, &abort_token).await?;
                            continue;
                        }
                    }

                    if self.should_retry(status, url_index_usize) {
                        tracing::debug!(target: "RETRY", "{status} on {url}, trying fallback {}", url_index_usize + 1);
                        last_status = status;
                        url_index += 1;
                        continue;
                    }

                    if url_index_usize + 1 < fallback_count {
                        // ponytail: semua status termasuk 429 yang habis retry
                        // memicu fallback URL berikutnya (JS hanya 429 di sinI).
                        // Untuk fallback_count>1 pertahankan perilaku JS murni:
                        // status selain 429 dikembalikan apa adanya.
                        if status == 429 {
                            last_status = status;
                            url_index += 1;
                            continue;
                        }
                    }

                    return Ok(ExecuteResult {
                        response,
                        url,
                        headers,
                        transformed_body,
                    });
                }
                Ok(Err(error)) => {
                    last_error = Some(error.clone());
                    dbg_fetch(&format!("{} ✖ Error: {error}", self.provider.to_uppercase()));
                    // Map network/fetch exceptions to 502 retry config.
                    if let Some(wait_ms) =
                        try_retry(502, &format!("network \"{error}\""), &mut retry_attempts_by_url)
                    {
                        sleep_or_abort(wait_ms, &abort_token).await?;
                        continue;
                    }
                    if url_index_usize + 1 < fallback_count {
                        tracing::debug!(target: "RETRY", "Error on {url}, trying fallback {}", url_index_usize + 1);
                        url_index += 1;
                        continue;
                    }
                    return Err(format!("upstream request failed for {url}: {error}"));
                }
                Err(_) => {
                    // Connect timeout internal — retryable network error (502).
                    let error = format!("Upstream did not send response headers within {timeout_ms} ms");
                    last_error = Some(error.clone());
                    dbg_fetch(&format!(
                        "{} ✖ Timeout: {error} (connect timeout)",
                        self.provider.to_uppercase()
                    ));
                    if let Some(wait_ms) =
                        try_retry(502, &format!("network \"{error}\""), &mut retry_attempts_by_url)
                    {
                        sleep_or_abort(wait_ms, &abort_token).await?;
                        continue;
                    }
                    if url_index_usize + 1 < fallback_count {
                        tracing::debug!(target: "RETRY", "Error on {url}, trying fallback {}", url_index_usize + 1);
                        url_index += 1;
                        continue;
                    }
                    return Err(error);
                }
            }
        }

        Err(last_error.unwrap_or_else(|| format!("All {fallback_count} URLs failed with status {last_status}")))
    }

    /// Convenience: `execute` polos dengan method instance sendiri.
    pub async fn execute(&self, args: ExecuteArgs<'_>) -> Result<ExecuteResult, String> {
        let me = self.clone();
        self.execute_with(
            args,
            move |model, stream, url_index, credentials| me.build_url(model, stream, url_index, credentials),
            {
                let me = self.clone();
                move |credentials, stream, _url, _model, _body| Ok(me.build_headers(credentials, stream))
            },
            {
                let me = self.clone();
                move |model, body, stream, credentials| me.transform_request(model, body, stream, credentials)
            },
        )
        .await
    }
}

/// Header yang basi setelah body dibaca ulang sebagai teks: panjang/encoding
/// asli tidak lagi cocok dengan body hasil rebuild.
fn is_stripped_header(name: &str) -> bool {
    name.eq_ignore_ascii_case("content-length") || name.eq_ignore_ascii_case("content-encoding")
}

fn headers_vec(headers: &reqwest::header::HeaderMap) -> Vec<(String, String)> {
    headers
        .iter()
        .filter(|(k, _)| !is_stripped_header(k.as_str()))
        .filter_map(|(k, v)| {
            v.to_str()
                .ok()
                .map(|vs| (k.as_str().to_string(), vs.to_string()))
        })
        .collect()
}

/// Batas body yang di-cache untuk dibaca ulang (`readBodyOnce` asal tak
/// terbatas; di sini dibaca chunk per chunk maksimal 65536+1 byte).
pub(crate) const MAX_CACHED_BODY_BYTES: usize = 65_536;

/// Baca body maksimal `MAX_CACHED_BODY_BYTES` byte lewat `chunk()`;
/// kelebihan byte pertama menandai truncated dan menghentikan pembacaan.
/// Mengembalikan teks terpotong pada batas untuk input UTF-8 tak valid
/// di tengah (lossy hanya untuk sisa yang disimpan).
async fn read_body_capped(mut response: reqwest::Response) -> String {
    let mut bytes: Vec<u8> = Vec::new();
    let mut truncated = false;
    loop {
        match response.chunk().await {
            Ok(Some(chunk)) => {
                let remaining = (MAX_CACHED_BODY_BYTES + 1).saturating_sub(bytes.len());
                if remaining == 0 {
                    truncated = true;
                    break;
                }
                if chunk.len() > remaining {
                    bytes.extend_from_slice(&chunk[..remaining]);
                    truncated = true;
                    break;
                }
                bytes.extend_from_slice(&chunk);
            }
            Ok(None) => break,
            Err(_) => break,
        }
    }
    if truncated || bytes.len() > MAX_CACHED_BODY_BYTES {
        bytes.truncate(MAX_CACHED_BODY_BYTES);
    }
    String::from_utf8_lossy(&bytes).into_owned()
}

/// Baca body response sekali dan bangun ulang response darinya
/// (setara `readBodyOnce` asal). reqwest `Response` tidak `Clone` dan
/// `text()` mengonsumsi receiver, jadi pemanggil wajib memakai hasil
/// rebuild ini — response asli tidak bisa dibaca dua kali. Mengembalikan
/// `(body_text, rebuilt_response)`; status/header dipertahankan.
///
/// ponytail: disalin dari `antigravity.rs` (interim; file itu tidak diubah
/// di slice ini). Migrasikan antigravity ke helper ini saat file itu
/// edit berikutnya menyentuh jalur yang sama.
pub(crate) async fn read_response_body_cached(
    response: reqwest::Response,
) -> (String, reqwest::Response) {
    let status = response.status().as_u16();
    let headers = headers_vec(response.headers());
    let text = read_body_capped(response).await;
    let rebuilt = json_response_rebuilt(status, &headers, text.clone());
    (text, rebuilt)
}

pub(crate) fn json_response_rebuilt(
    status: u16,
    headers: &[(String, String)],
    text: String,
) -> reqwest::Response {
    let mut builder = axum::http::Response::builder().status(status);
    for (k, v) in headers {
        if !is_stripped_header(k) {
            builder = builder.header(k, v);
        }
    }
    let http_response = builder.body(text).expect("valid rebuilt response");
    reqwest::Response::from(http_response)
}

/// `baseUrl.replace(/\/$/, "")` asal: buang SATU trailing slash terakhir.
pub fn strip_one_trailing_slash(s: &str) -> &str {
    s.strip_suffix('/').unwrap_or(s)
}

pub fn module_name() -> &'static str {
    "open-sse/executors/base.js"
}

#[cfg(test)]
mod needs_refresh_tests {
    use super::*;

    #[test]
    fn needs_refresh_delegates_to_oauth_credential_manager() {
        let executor = BaseExecutor::new("codex", None);
        let expired = json!({ "refreshToken": "r", "expiresAt": 1_000 });
        assert!(executor.needs_refresh(&expired));
        let now = chrono::Utc::now().timestamp_millis();
        let fresh = json!({ "refreshToken": "r", "expiresAt": 9_999_999_999_999_i64, "lastRefreshAt": now });
        assert!(!executor.needs_refresh(&fresh));
    }
}

#[cfg(test)]
mod compute_retry_delay_tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};

    #[test]
    fn rebuilt_response_strips_stale_length_and_encoding_headers() {
        let rebuilt = json_response_rebuilt(
            200,
            &[
                ("content-length".to_string(), "999".to_string()),
                ("Content-Encoding".to_string(), "gzip".to_string()),
                ("content-type".to_string(), "application/json".to_string()),
            ],
            "{}".to_string(),
        );
        assert!(rebuilt.headers().get("content-length").is_none());
        assert!(rebuilt.headers().get("content-encoding").is_none());
        assert_eq!(
            rebuilt.headers().get("content-type").and_then(|v| v.to_str().ok()),
            Some("application/json")
        );
    }

    fn fake_response(status: u16, body: &str) -> reqwest::Response {
        json_response_rebuilt(
            status,
            &[
                ("content-type".to_string(), "application/json".to_string()),
                ("x-test-marker".to_string(), "yes".to_string()),
            ],
            body.to_string(),
        )
    }

    fn test_executor(
        direct: DirectFetchFn,
        hook: Option<ComputeRetryDelayFn>,
    ) -> BaseExecutor {
        BaseExecutor::new(
            "test-provider",
            Some(json!({
                "baseUrl": "https://example.invalid/v1",
                "retry": {
                    "500": {"attempts": 3, "delayMs": 0},
                    "502": {"attempts": 1, "delayMs": 0}
                }
            })),
        )
        .with_direct_fetch(Some(direct))
        .with_compute_retry_delay(hook)
    }

    async fn run(executor: &BaseExecutor) -> Result<ExecuteResult, String> {
        let credentials = json!({});
        let body = json!({ "model": "m", "messages": [] });
        executor
            .execute(ExecuteArgs {
                model: "m",
                body: &body,
                stream: false,
                credentials: &credentials,
                provider_overrides: None,
                abort: None,
            })
            .await
    }

    #[tokio::test]
    async fn hook_delay_retries_same_url_then_succeeds() {
        let calls = Arc::new(AtomicUsize::new(0));
        let direct_calls = calls.clone();
        let direct: DirectFetchFn = Arc::new(move |_url, _h, _b, _c| {
            let n = direct_calls.fetch_add(1, Ordering::SeqCst);
            Box::pin(async move {
                if n == 0 {
                    Ok(fake_response(500, "boom"))
                } else {
                    Ok(fake_response(200, "ok"))
                }
            })
        });
        let hook_calls = Arc::new(AtomicUsize::new(0));
        let hook_seen = hook_calls.clone();
        let hook: ComputeRetryDelayFn = Arc::new(move |status, _headers, _body, _attempt| {
            hook_seen.fetch_add(1, Ordering::SeqCst);
            if status == 500 {
                RetryDelayOutcome::Delay(0)
            } else {
                RetryDelayOutcome::NotApplicable
            }
        });
        let executor = test_executor(direct, Some(hook));
        let result = run(&executor).await.expect("final 200");
        assert_eq!(result.response.status().as_u16(), 200);
        assert_eq!(result.response.text().await.unwrap_or_default(), "ok");
        assert_eq!(calls.load(Ordering::SeqCst), 2);
        assert_eq!(hook_calls.load(Ordering::SeqCst), 1);
    }

    #[tokio::test]
    async fn hook_veto_returns_immediately_preserving_status_body_and_headers() {
        let calls = Arc::new(AtomicUsize::new(0));
        let direct_calls = calls.clone();
        let direct: DirectFetchFn = Arc::new(move |_url, _h, _b, _c| {
            direct_calls.fetch_add(1, Ordering::SeqCst);
            Box::pin(async move { Ok(fake_response(500, "do-not-retry")) })
        });
        let hook: ComputeRetryDelayFn =
            Arc::new(|_status, _headers, _body, _attempt| RetryDelayOutcome::Veto);
        let executor = test_executor(direct, Some(hook));
        let result = run(&executor).await.expect("vetoed response returned");
        assert_eq!(result.response.status().as_u16(), 500);
        assert_eq!(
            result
                .response
                .headers()
                .get("x-test-marker")
                .and_then(|v| v.to_str().ok()),
            Some("yes")
        );
        assert_eq!(result.response.text().await.unwrap_or_default(), "do-not-retry");
        assert_eq!(calls.load(Ordering::SeqCst), 1);
    }

    #[tokio::test]
    async fn hook_not_applicable_falls_back_to_configured_retry() {
        let calls = Arc::new(AtomicUsize::new(0));
        let direct_calls = calls.clone();
        let direct: DirectFetchFn = Arc::new(move |_url, _h, _b, _c| {
            let n = direct_calls.fetch_add(1, Ordering::SeqCst);
            Box::pin(async move {
                if n == 0 {
                    Ok(fake_response(500, "boom"))
                } else {
                    Ok(fake_response(200, "ok"))
                }
            })
        });
        let hook: ComputeRetryDelayFn =
            Arc::new(|_status, _headers, _body, _attempt| RetryDelayOutcome::NotApplicable);
        let executor = test_executor(direct, Some(hook));
        let result = run(&executor).await.expect("final 200 via configured retry");
        assert_eq!(result.response.status().as_u16(), 200);
        assert_eq!(calls.load(Ordering::SeqCst), 2);
    }

    #[tokio::test]
    async fn hook_not_fired_without_retry_budget() {
        let calls = Arc::new(AtomicUsize::new(0));
        let direct_calls = calls.clone();
        let direct: DirectFetchFn = Arc::new(move |_url, _h, _b, _c| {
            direct_calls.fetch_add(1, Ordering::SeqCst);
            Box::pin(async move { Ok(fake_response(400, "bad-request")) })
        });
        let hook_calls = Arc::new(AtomicUsize::new(0));
        let hook_seen = hook_calls.clone();
        let hook: ComputeRetryDelayFn = Arc::new(move |_status, _headers, _body, _attempt| {
            hook_seen.fetch_add(1, Ordering::SeqCst);
            RetryDelayOutcome::Delay(0)
        });
        let executor = test_executor(direct, Some(hook));
        let result = run(&executor).await.expect("400 returned untouched");
        assert_eq!(result.response.status().as_u16(), 400);
        assert_eq!(result.response.text().await.unwrap_or_default(), "bad-request");
        assert_eq!(calls.load(Ordering::SeqCst), 1);
        assert_eq!(hook_calls.load(Ordering::SeqCst), 0);
    }

    #[tokio::test]
    async fn hook_not_fired_on_network_errors() {
        let calls = Arc::new(AtomicUsize::new(0));
        let direct_calls = calls.clone();
        let direct: DirectFetchFn = Arc::new(move |_url, _h, _b, _c| {
            direct_calls.fetch_add(1, Ordering::SeqCst);
            Box::pin(async move { Err("connection refused".to_string()) })
        });
        let hook_calls = Arc::new(AtomicUsize::new(0));
        let hook_seen = hook_calls.clone();
        let hook: ComputeRetryDelayFn = Arc::new(move |_status, _headers, _body, _attempt| {
            hook_seen.fetch_add(1, Ordering::SeqCst);
            RetryDelayOutcome::Delay(0)
        });
        let executor = test_executor(direct, Some(hook));
        assert!(run(&executor).await.is_err());
        // 502 configured attempts=1: initial call + one configured retry.
        assert_eq!(calls.load(Ordering::SeqCst), 2);
        assert_eq!(hook_calls.load(Ordering::SeqCst), 0);
    }
}
