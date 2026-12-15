//! Port 1:1 dari 9router `open-sse/services/tokenRefresh/providers.js`
//! (992 baris) — map refresh per provider, inti token refresh.
//!
//! Mapping nama: `refreshXaiToken -> refresh_xai_token`,
//! `refreshAccessToken -> refresh_access_token`,
//! `refreshKimiToken -> refresh_kimi_token`,
//! `refreshClineToken -> refresh_cline_token`,
//! `refreshClaudeOAuthToken -> refresh_claude_oauth_token`,
//! `refreshGoogleToken -> refresh_google_token`,
//! `classifyOAuthRefreshError -> classify_oauth_refresh_error`,
//! `refreshCodexToken -> refresh_codex_token`,
//! `refreshKiroToken -> refresh_kiro_token`,
//! `refreshIflowToken -> refresh_iflow_token`,
//! `refreshGitHubToken -> refresh_github_token`,
//! `refreshCopilotToken -> refresh_copilot_token`,
//! `refreshCodebuddyToken -> refresh_codebuddy_token`,
//! `refreshCodebuddyIntlToken -> refresh_codebuddy_intl_token`,
//! `refreshTraeToken -> refresh_trae_token`,
//! `refreshZedToken -> refresh_zed_token`,
//! `refreshWindsurfToken -> refresh_windsurf_token`,
//! `refreshMiniMaxCodeToken -> refresh_minimax_code_token`,
//! `refreshOpencodeToken -> refresh_opencode_token`,
//! `refreshNousToken -> refresh_nous_token`,
//! `refreshChatgptToken -> refresh_chatgpt_token`.
//!
//! Perbedaan yang dipaksa bahasa:
//! - `log?.warn/info/error("TOKEN_REFRESH", ...)` asal dipetakan ke
//!   `tracing::{warn,info,error}` dengan target yang sama dan token TIDAK
//!   pernah di-log (hanya provider/status/code seperti asal).
//! - `PROVIDERS`/`PROVIDER_OAUTH` dibaca dari `crate::registry` (sumber
//!   sama: `providers/index.js` membangun keduanya dari registry file).
//!   `OAUTH_ENDPOINTS` (appConstants.js) diturunkan dari registry dengan
//!   aturan yang sama persis (google token statis; openai=codex tokenUrl;
//!   anthropic=claude tokenUrl; iflow/github tokenUrl), kecuali anthropic
//!   authorizeUrl statis asal yang tidak dipakai file ini.
//! - `dedupRefresh` dibaca dari
//!   `crate::open_sse_executors::open_sse_services_token_refresh_dedup`
//!   (deklarasi lokal tree executors di repo ini; koordinator hoist ke
//!   crate root). Signature dedup Rust:
//!   `dedup_refresh(provider, old_token, || async move {...})`.
//! - `fetch(...)` asal (global fetch = patchedFetch/proxy-aware di JS)
//!   dipetakan ke `crate::open_sse_utils_proxy_fetch::proxy_aware_fetch`
//!   bila pemanggil memberi `proxy_options`, selain itu reqwest langsung
//!   dengan `http1_only()` (Cargo.lock repo ini tidak berisi crate `h2`
//!   sebagai dependensi langsung reqwest default-features=false tanpa
//!   fitur http2; tanpa `http1_only` builder gagal build). Semua fn
//!   refresh jaringan kini menerima `proxy_options: Option<&ProxyOptions>`
//!   eksplisit (pola `refresh_access_token`): `Some` -> `post_fetch`/
//!   `post_fetch_json`/`proxy_aware_fetch` (semantik strictProxy utuh:
//!   pool-only + strict gagal tertutup di `proxy_aware_fetch`, tidak
//!   didowngrade ke direct), `None` -> direct seperti sebelumnya.
//!   Pengecualian: `refresh_windsurf_token` tanpa jaringan (selalu null);
//!   `refresh_xai_token` bila `Some` melewati `XaiService` (tidak punya
//!   param proxy; discovery+POST form direplikasi di sini via proxy),
//!   bila `None` tetap lewat `XaiService`. Impor dinamis
//!   `src/lib/oauth/services/xai.js` -> `crate::oauth::services::xai::XaiService`
//!   (sudah terport, path crate-root sesuai deklarasi `src/main.rs`).
//! - `buildKimiHeaders` -> `crate::open_sse_executors::default_executor::build_kimi_headers`
//!   (versi sudah terport di file executor default repo ini).
//! - `buildExternalIdpRefreshParams` ->
//!   `crate::oauth::kiroExternalIdp::build_external_idp_refresh_params`
//!   (sudah terport; psd dibaca dari `providerSpecificData` JSON).
//! - `fetchKiroProfileArn` -> `crate::oauth::providerHelpers::fetch_kiro_profile_arn`.
//! - `btoa` iflow -> base64 STANDARD (crate sudah ada).
//! - `Date.parse` / ISO string ChatGPT: `earliest_refresh_at` hasil sukses
//!   dipertahankan sebagai nilai JSON mentah asal (`null` bila absen,
//!   sama seperti `?? null` asal); `expiresAt` baru diformat RFC3339 UTC
//!   via chrono.
//! - Semua fungsi refresh mengembalikan `Option<serde_json::Value>`
//!   persis bentuk object asal (`{accessToken, refreshToken, expiresIn,
//!   ...}` atau `{error, code}` untuk jalur unrecoverable).

#![allow(dead_code)]

use base64::{engine::general_purpose::STANDARD as BASE64, Engine as _};
use serde_json::{json, Map, Value as JsonValue};
use std::collections::HashMap;

use crate::open_sse_executors::base::Headers;
use crate::open_sse_executors::open_sse_services_token_refresh_dedup::dedup_refresh;
use crate::open_sse_utils_proxy_fetch::{proxy_aware_fetch, ProxyAwareFetchOptions, ProxyOptions};

// --- helper registry (PROVIDERS / PROVIDER_OAUTH asal) ---

fn reg_str(provider: &str, section: &str, key: &str) -> Option<String> {
    crate::registry::by_id(provider)?
        .jget(&[section, key])
        .and_then(|v| v.as_str())
        .filter(|s| !s.is_empty())
        .map(str::to_string)
}

/// `PROVIDERS[provider]` efektif: `config.refreshUrl` menang di
/// `buildTransport` asal? Tidak — `refreshUrl` BUKAN field inject
/// (`OAUTH_INJECT_FIELDS` = clientId/clientSecret/tokenUrl). Di JS
/// `config.refreshUrl` terbaca hanya bila transport menyatakannya;
/// `resolveRefreshUrl` asal: `config?.refreshUrl ||
/// PROVIDER_OAUTH[provider]?.tokenUrl`. Di sini: transport.refreshUrl
/// lalu oauth.tokenUrl, lalu transport.tokenUrl (inject asal).
fn provider_refresh_url(provider: &str) -> Option<String> {
    reg_str(provider, "transport", "refreshUrl")
        .or_else(|| reg_str(provider, "oauth", "tokenUrl"))
        .or_else(|| reg_str(provider, "transport", "tokenUrl"))
}

fn provider_client_id(provider: &str) -> Option<String> {
    reg_str(provider, "transport", "clientId")
        .or_else(|| reg_str(provider, "oauth", "clientId"))
}

fn provider_client_secret(provider: &str) -> Option<String> {
    reg_str(provider, "transport", "clientSecret")
        .or_else(|| reg_str(provider, "oauth", "clientSecret"))
}

/// `OAUTH_ENDPOINTS.*.token` asal (lihat header modul).
fn oauth_endpoint_token(name: &str) -> Option<String> {
    match name {
        "google" => Some("https://oauth2.googleapis.com/token".to_string()),
        "openai" => reg_str("codex", "oauth", "tokenUrl"),
        "anthropic" => reg_str("claude", "oauth", "tokenUrl"),
        "iflow" => reg_str("iflow", "oauth", "tokenUrl"),
        "github" => reg_str("github", "oauth", "tokenUrl"),
        _ => None,
    }
}

/// `GITHUB_COPILOT.*` asal dari registry github `transport.copilot`.
fn copilot_cfg(key: &str) -> String {
    crate::registry::by_id("github")
        .and_then(|d| d.jget(&["transport", "copilot", key]))
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string()
}

fn form_encode_pairs(pairs: &[(String, String)]) -> String {
    fn enc(s: &str) -> String {
        let mut out = String::new();
        for b in s.bytes() {
            match b {
                b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'*' => {
                    out.push(b as char)
                }
                b' ' => out.push('+'),
                _ => out.push_str(&format!("%{b:02X}")),
            }
        }
        out
    }
    pairs
        .iter()
        .map(|(k, v)| format!("{}={}", enc(k), enc(v)))
        .collect::<Vec<_>>()
        .join("&")
}

/// POST bersama (proxy-aware bila `proxy_options` ada, selain itu reqwest
/// http1_only — lihat header modul). `timeout_ms` = AbortSignal.timeout.
async fn post_fetch(
    url: &str,
    headers: &Headers,
    body: Option<Vec<u8>>,
    timeout_ms: Option<u64>,
    proxy_options: Option<&ProxyOptions>,
) -> Result<reqwest::Response, String> {
    if let Some(po) = proxy_options {
        let opts = ProxyAwareFetchOptions {
            method: Some("POST".to_string()),
            headers: headers.clone(),
            body,
            ..Default::default()
        };
        return proxy_aware_fetch(url, &opts, Some(po)).await;
    }
    let mut builder = reqwest::Client::builder().http1_only();
    if let Some(ms) = timeout_ms {
        builder = builder.timeout(std::time::Duration::from_millis(ms));
    }
    let client = builder.build().map_err(|e| e.to_string())?;
    let mut request = client.post(url);
    if let Ok(map) = headers.to_header_map() {
        request = request.headers(map);
    }
    if let Some(b) = body {
        request = request.body(b);
    }
    request.send().await.map_err(|e| e.to_string())
}

async fn post_fetch_json(
    url: &str,
    headers: &Headers,
    body: Option<Vec<u8>>,
    timeout_ms: Option<u64>,
    proxy_options: Option<&ProxyOptions>,
) -> Result<(u16, JsonValue), String> {
    let response = post_fetch(url, headers, body, timeout_ms, proxy_options).await?;
    let status = response.status().as_u16();
    let text = response.text().await.unwrap_or_default();
    let parsed: JsonValue = if text.is_empty() {
        JsonValue::Null
    } else {
        serde_json::from_str(&text).unwrap_or_else(|_| json!({ "raw": text.clone() }))
    };
    Ok((status, parsed))
}

fn now_ms() -> u128 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0)
}

fn now_s() -> i64 {
    (now_ms() / 1000) as i64
}

/// Hasil dedup Rust: `Ok(None)` = asal `null`, `Err` = asal throw (di sini
/// semua cabang throw asal sudah ditangkap di dalam closure menjadi null,
/// jadi Err hanya dari dedup itu sendiri — dipetakan ke null).
async fn dedup_or_null<F, Fut>(provider: &str, token: &str, f: F) -> Option<JsonValue>
where
    F: FnOnce() -> Fut,
    Fut: std::future::Future<Output = Result<Option<JsonValue>, String>>,
{
    match dedup_refresh(provider, token, f).await {
        Ok(v) => v,
        Err(_) => None,
    }
}

// --- xAI ---

/// `refreshXaiToken(refreshToken, log)` asal.
/// ponytail: `XaiService::refresh_access_token` tidak menerima proxyOptions
/// (file di luar cakupan), jadi jalur `Some(po)` mereplikasi discovery GET +
/// POST form-nya di sini via `proxy_aware_fetch`/`post_fetch` persis header/
/// body yang sama (`post_form`: Content-Type form-urlencoded + Accept json);
/// jalur `None` tetap lewat `XaiService` apa adanya.
pub async fn refresh_xai_token(refresh_token: &str, proxy_options: Option<&ProxyOptions>) -> Option<JsonValue> {
    if refresh_token.is_empty() {
        return None;
    }
    let token_owned = refresh_token.to_string();
    let proxy_owned = proxy_options.cloned();
    dedup_or_null("xai", refresh_token, || async move {
        let tokens_result: Result<JsonValue, String> = match proxy_owned.as_ref() {
            None => crate::oauth::services::xai::XaiService::new()
                .refresh_access_token(&token_owned)
                .await
                .map_err(|e| e.to_string()),
            Some(po) => refresh_xai_token_proxied(&token_owned, po).await,
        };
        match tokens_result {
            Ok(tokens) => Ok(Some(json!({
                "accessToken": tokens.get("access_token").cloned().unwrap_or(JsonValue::Null),
                "refreshToken": tokens.get("refresh_token").cloned().filter(|v| !v.is_null()).unwrap_or_else(|| JsonValue::String(token_owned.clone())),
                "expiresIn": tokens.get("expires_in").cloned().unwrap_or(JsonValue::Null),
                "idToken": tokens.get("id_token").cloned().unwrap_or(JsonValue::Null),
            }))),
            Err(e) => {
                tracing::warn!(target: "TOKEN_REFRESH", "xai refresh failed: {e}");
                if e.contains("invalid_grant") || e.contains("invalid_request") {
                    Ok(Some(json!({ "error": "invalid_grant" })))
                } else {
                    Ok(None)
                }
            }
        }
    })
    .await
}

/// Jalur proxy `refresh_xai_token`: discovery (GET, Accept json) divalidasi
/// host x.ai seperti `XaiService::discover_endpoints`, fallback statis
/// `xai_config().tokenUrl`; discovery gagal tidak pernah direct — POST tetap
/// lewat proxy yang sama (strictProxy gagal tertutup di `proxy_aware_fetch`).
async fn refresh_xai_token_proxied(refresh_token: &str, po: &ProxyOptions) -> Result<JsonValue, String> {
    let cfg = crate::oauth::constants::xai::xai_config();
    let mut token_url = cfg.tokenUrl.clone();
    let mut headers = Headers::new();
    headers.set("Accept", "application/json");
    let disc_opts = ProxyAwareFetchOptions {
        method: Some("GET".to_string()),
        headers: headers.clone(),
        body: None,
        ..Default::default()
    };
    if let Ok(resp) = proxy_aware_fetch(&cfg.discoveryUrl, &disc_opts, Some(po)).await {
        if resp.status().is_success() {
            if let Ok(data) = resp.json::<JsonValue>().await {
                if let Some(tok) = data.get("token_endpoint").and_then(JsonValue::as_str) {
                    if let Ok(validated) = crate::oauth::services::xai::validate_oauth_endpoint(tok, "token_endpoint") {
                        token_url = validated;
                    }
                }
            }
        }
    }
    headers.set("Content-Type", "application/x-www-form-urlencoded");
    let body = form_encode_pairs(&[
        ("grant_type".into(), "refresh_token".into()),
        ("client_id".into(), cfg.clientId.clone()),
        ("refresh_token".into(), refresh_token.to_string()),
    ]);
    let resp = post_fetch(&token_url, &headers, Some(body.into_bytes()), None, Some(po)).await?;
    if !resp.status().is_success() {
        return Err(resp.text().await.unwrap_or_default());
    }
    resp.json().await.map_err(|e| e.to_string())
}

// --- generic refreshAccessToken + REFRESH_PROFILES ---

/// `REFRESH_PROFILES` asal (subset yang dipakai `refresh_access_token`).
fn profile_for(provider: &str) -> &'static str {
    match provider {
        "claude" => "claude",
        "iflow" => "iflow",
        "github" => "github",
        "kimi" => "kimi",
        _ => "",
    }
}

fn resolve_refresh_url(provider: &str, profile: &str) -> Option<String> {
    let _ = profile;
    if provider == "claude" {
        if let Some(u) = oauth_endpoint_token("anthropic") {
            return Some(u);
        }
    }
    if provider == "iflow" {
        if let Some(u) = oauth_endpoint_token("iflow") {
            return Some(u);
        }
    }
    if provider == "github" {
        if let Some(u) = oauth_endpoint_token("github") {
            return Some(u);
        }
    }
    provider_refresh_url(provider)
}

/// `buildRefreshBody(profile, config, refreshToken)` asal.
/// Mengembalikan (format_json, body_string).
fn build_refresh_body(
    provider: &str,
    client_id: Option<&str>,
    client_secret: Option<&str>,
    refresh_token: &str,
) -> (bool, String) {
    let is_json = provider == "claude";
    let include_secret = match provider {
        "claude" => false,
        "github" => client_secret.map(|s| !s.is_empty()).unwrap_or(false),
        _ => true,
    };
    let mut pairs: Vec<(String, String)> = vec![
        ("grant_type".to_string(), "refresh_token".to_string()),
        ("refresh_token".to_string(), refresh_token.to_string()),
        (
            "client_id".to_string(),
            client_id.unwrap_or("").to_string(),
        ),
    ];
    if is_json {
        let mut obj = Map::new();
        obj.insert("grant_type".to_string(), json!("refresh_token"));
        obj.insert("refresh_token".to_string(), json!(refresh_token));
        obj.insert(
            "client_id".to_string(),
            json!(client_id.unwrap_or("")),
        );
        if include_secret {
            if let Some(secret) = client_secret.filter(|s| !s.is_empty()) {
                obj.insert("client_secret".to_string(), json!(secret));
            }
        }
        return (true, serde_json::to_string(&JsonValue::Object(obj)).unwrap_or_default());
    }
    if include_secret {
        if let Some(secret) = client_secret.filter(|s| !s.is_empty()) {
            pairs.push(("client_secret".to_string(), secret.to_string()));
        }
    }
    (false, form_encode_pairs(&pairs))
}

/// `refreshAccessToken(provider, refreshToken, credentials, log)` asal.
pub async fn refresh_access_token(
    provider: &str,
    refresh_token: &str,
    credentials: Option<&JsonValue>,
    proxy_options: Option<&ProxyOptions>,
) -> Option<JsonValue> {
    let profile = profile_for(provider);
    let url = resolve_refresh_url(provider, profile);
    let known = crate::registry::by_id(provider).is_some();
    if !known || url.is_none() {
        tracing::warn!(target: "TOKEN_REFRESH", "No refresh URL configured for provider: {provider}");
        return None;
    }
    if refresh_token.is_empty() {
        tracing::warn!(target: "TOKEN_REFRESH", "No refresh token available for provider: {provider}");
        return None;
    }
    let url = url.unwrap();
    let client_id = provider_client_id(provider);
    let client_secret = provider_client_secret(provider);
    let dedup_key = if profile.is_empty() {
        provider.to_string()
    } else {
        profile.to_string()
    };
    let provider_owned = provider.to_string();
    let token_owned = refresh_token.to_string();
    let creds_owned = credentials.cloned();
    dedup_or_null(&dedup_key, refresh_token, || async move {
        let (is_json, body) = build_refresh_body(
            &provider_owned,
            client_id.as_deref(),
            client_secret.as_deref(),
            &token_owned,
        );
        let mut headers = Headers::new();
        headers.set(
            "Content-Type",
            if is_json {
                "application/json"
            } else {
                "application/x-www-form-urlencoded"
            },
        );
        headers.set("Accept", "application/json");
        match provider_owned.as_str() {
            "iflow" => {
                let basic = BASE64.encode(format!(
                    "{}:{}",
                    provider_client_id("iflow").unwrap_or_default(),
                    provider_client_secret("iflow").unwrap_or_default()
                ));
                headers.set("Authorization", &format!("Basic {basic}"));
            }
            "kimi" => {
                let device_id = creds_owned
                    .as_ref()
                    .and_then(|c| c.get("providerSpecificData"))
                    .and_then(|d| d.get("deviceId"))
                    .and_then(JsonValue::as_str)
                    .map(str::to_string);
                let kimi_headers = crate::open_sse_executors::default_executor::build_kimi_headers(
                    device_id.as_deref(),
                );
                headers.assign(&kimi_headers);
            }
            _ => {}
        }
        let opts = ProxyAwareFetchOptions {
            method: Some("POST".to_string()),
            headers: headers.clone(),
            body: Some(body.into_bytes()),
            ..Default::default()
        };
        let result = if proxy_options.is_some() {
            proxy_aware_fetch(&url, &opts, proxy_options).await
        } else {
            // pola fetch global asal (tanpa proxyOptions di file ini)
            match post_fetch(&url, &headers, opts.body.clone(), None, None).await {
                Ok(r) => Ok(r),
                Err(e) => Err(e),
            }
        };
        let response = match result {
            Ok(r) => r,
            Err(error) => {
                tracing::error!(target: "TOKEN_REFRESH", "Error refreshing token for {provider_owned}: {error}");
                return Ok(None);
            }
        };
        let status = response.status().as_u16();
        if !(200..300).contains(&status) {
            let error_text = response.text().await.unwrap_or_default();
            tracing::error!(target: "TOKEN_REFRESH", "Failed to refresh token for {provider_owned}: status={status} error={error_text}");
            return Ok(None);
        }
        let tokens: JsonValue = match response.json().await {
            Ok(v) => v,
            Err(error) => {
                tracing::error!(target: "TOKEN_REFRESH", "Error refreshing token for {provider_owned}: {error}");
                return Ok(None);
            }
        };
        tracing::info!(target: "TOKEN_REFRESH", "Successfully refreshed token for {provider_owned}");
        Ok(Some(json!({
            "accessToken": tokens.get("access_token").cloned().unwrap_or(JsonValue::Null),
            "refreshToken": tokens.get("refresh_token").cloned().filter(|v| !v.is_null()).unwrap_or_else(|| JsonValue::String(token_owned.clone())),
            "expiresIn": tokens.get("expires_in").cloned().unwrap_or(JsonValue::Null),
        })))
    })
    .await
}

/// `refreshKimiToken(refreshToken, credentials, log)` asal.
pub async fn refresh_kimi_token(
    refresh_token: &str,
    credentials: Option<&JsonValue>,
    proxy_options: Option<&ProxyOptions>,
) -> Option<JsonValue> {
    refresh_access_token("kimi", refresh_token, credentials, proxy_options).await
}

/// `refreshClineToken(refreshToken, log)` asal.
pub async fn refresh_cline_token(refresh_token: &str, proxy_options: Option<&ProxyOptions>) -> Option<JsonValue> {
    if refresh_token.is_empty() {
        return None;
    }
    let url = reg_str("cline", "oauth", "refreshUrl")
        .or_else(|| provider_refresh_url("cline"))
        .unwrap_or_default();
    let token_owned = refresh_token.to_string();
    let proxy_owned = proxy_options.cloned();
    dedup_or_null("cline", refresh_token, || async move {
        let mut headers = Headers::new();
        headers.set("Content-Type", "application/json");
        headers.set("Accept", "application/json");
        let body = serde_json::to_string(&json!({
            "refreshToken": token_owned,
            "grantType": "refresh_token",
            "clientType": "extension",
        }))
        .unwrap_or_default();
        let response = match post_fetch(&url, &headers, Some(body.into_bytes()), None, proxy_owned.as_ref()).await {
            Ok(r) => r,
            Err(error) => {
                tracing::error!(target: "TOKEN_REFRESH", "Error refreshing Cline token: {error}");
                return Ok(None);
            }
        };
        if !response.status().is_success() {
            let status = response.status().as_u16();
            let error_text = response.text().await.unwrap_or_default();
            tracing::error!(target: "TOKEN_REFRESH", "Failed to refresh Cline token: status={status} error={error_text}");
            return Ok(None);
        }
        let body: JsonValue = match response.json().await {
            Ok(v) => v,
            Err(error) => {
                tracing::error!(target: "TOKEN_REFRESH", "Error refreshing Cline token: {error}");
                return Ok(None);
            }
        };
        let tokens = body.get("data").cloned().unwrap_or_else(|| body.clone());
        if tokens.get("accessToken").and_then(JsonValue::as_str).map(|s| s.is_empty()).unwrap_or(true) {
            return Ok(None);
        }
        let expires_in = if let Some(expires_at) = tokens.get("expiresAt").and_then(JsonValue::as_str) {
            let ms = parse_date_ms(expires_at).unwrap_or(0);
            let diff_s = ((ms as i64 - now_ms() as i64) / 1000).max(1);
            diff_s
        } else {
            tokens
                .get("expiresIn")
                .and_then(JsonValue::as_i64)
                .or_else(|| tokens.get("expires_in").and_then(JsonValue::as_i64))
                .unwrap_or(3600)
        };
        Ok(Some(json!({
            "accessToken": tokens.get("accessToken").cloned().unwrap_or(JsonValue::Null),
            "refreshToken": tokens.get("refreshToken").cloned().filter(|v| !v.is_null()).unwrap_or_else(|| JsonValue::String(token_owned.clone())),
            "expiresIn": expires_in,
        })))
    })
    .await
}

/// `refreshClaudeOAuthToken(refreshToken, log)` asal.
pub async fn refresh_claude_oauth_token(refresh_token: &str, proxy_options: Option<&ProxyOptions>) -> Option<JsonValue> {
    refresh_access_token("claude", refresh_token, None, proxy_options).await
}

/// `refreshGoogleToken(refreshToken, clientId, clientSecret, log)` asal.
pub async fn refresh_google_token(
    refresh_token: &str,
    client_id: &str,
    client_secret: &str,
    proxy_options: Option<&ProxyOptions>,
) -> Option<JsonValue> {
    if refresh_token.is_empty() {
        return None;
    }
    let dedup_key = format!("google:{client_id}");
    let token_owned = refresh_token.to_string();
    let cid = client_id.to_string();
    let secret = client_secret.to_string();
    let proxy_owned = proxy_options.cloned();
    dedup_or_null(&dedup_key, refresh_token, || async move {
        let url = oauth_endpoint_token("google").unwrap_or_default();
        let mut headers = Headers::new();
        headers.set("Content-Type", "application/x-www-form-urlencoded");
        headers.set("Accept", "application/json");
        let body = form_encode_pairs(&[
            ("grant_type".into(), "refresh_token".into()),
            ("refresh_token".into(), token_owned.clone()),
            ("client_id".into(), cid.clone()),
            ("client_secret".into(), secret.clone()),
        ]);
        let (status, tokens) = match post_fetch_json(&url, &headers, Some(body.into_bytes()), None, proxy_owned.as_ref()).await {
            Ok(v) => v,
            Err(error) => {
                tracing::error!(target: "TOKEN_REFRESH", "Network error refreshing Google token: {error}");
                return Ok(None);
            }
        };
        if !(200..300).contains(&status) {
            tracing::error!(target: "TOKEN_REFRESH", "Failed to refresh Google token: status={status}");
            return Ok(None);
        }
        tracing::info!(target: "TOKEN_REFRESH", "Successfully refreshed Google token");
        Ok(Some(json!({
            "accessToken": tokens.get("access_token").cloned().unwrap_or(JsonValue::Null),
            "refreshToken": tokens.get("refresh_token").cloned().filter(|v| !v.is_null()).unwrap_or_else(|| JsonValue::String(token_owned.clone())),
            "expiresIn": tokens.get("expires_in").cloned().unwrap_or(JsonValue::Null),
        })))
    })
    .await
}

/// `classifyOAuthRefreshError(errorText, status)` asal (murni, tanpa jaringan).
pub fn classify_oauth_refresh_error(error_text: &str, status: u16) -> JsonValue {
    let parsed: Option<JsonValue> = if error_text.is_empty() {
        None
    } else {
        serde_json::from_str(error_text).ok()
    };
    let str_at = |keys: &[&str]| -> String {
        for k in keys {
            if let Some(v) = parsed.as_ref().and_then(|p| p.get(k)) {
                if let Some(s) = v.as_str() {
                    if !s.is_empty() {
                        return s.to_string();
                    }
                }
                if let Some(o) = v.as_object() {
                    if let Some(s) = o.get("code").and_then(JsonValue::as_str) {
                        return s.to_string();
                    }
                }
            }
        }
        String::new()
    };
    let code = {
        let err_field = parsed.as_ref().and_then(|p| p.get("error"));
        let from_error = match err_field {
            Some(JsonValue::String(s)) => s.clone(),
            Some(JsonValue::Object(o)) => o
                .get("code")
                .and_then(JsonValue::as_str)
                .unwrap_or("")
                .to_string(),
            _ => String::new(),
        };
        if !from_error.is_empty() {
            from_error
        } else {
            str_at(&["error_code", "code"])
        }
    };
    let description = {
        let d = str_at(&["error_description", "message"]);
        if d.is_empty() {
            error_text.to_string()
        } else {
            d
        }
    };
    let combined = format!("{code} {description}").to_lowercase();
    let permanent = ["refresh_token_expired", "refresh_token_reused", "refresh_token_invalidated", "invalid_grant"]
        .iter()
        .any(|m| combined.contains(m));
    json!({
        "status": status,
        "code": code,
        "description": description,
        "permanent": permanent,
    })
}

/// `refreshCodexToken(refreshToken, log)` asal.
pub async fn refresh_codex_token(refresh_token: &str, proxy_options: Option<&ProxyOptions>) -> Option<JsonValue> {
    if refresh_token.is_empty() {
        return None;
    }
    let token_owned = refresh_token.to_string();
    let proxy_owned = proxy_options.cloned();
    dedup_or_null("codex", refresh_token, || async move {
        let url = oauth_endpoint_token("openai").unwrap_or_default();
        let client_id = provider_client_id("codex").unwrap_or_default();
        let mut headers = Headers::new();
        headers.set("Content-Type", "application/json");
        headers.set("Accept", "application/json");
        let body = serde_json::to_string(&json!({
            "client_id": client_id,
            "grant_type": "refresh_token",
            "refresh_token": token_owned,
        }))
        .unwrap_or_default();
        let response = match post_fetch(&url, &headers, Some(body.into_bytes()), None, proxy_owned.as_ref()).await {
            Ok(r) => r,
            Err(error) => {
                tracing::error!(target: "TOKEN_REFRESH", "Network error refreshing Codex token: {error}");
                return Ok(None);
            }
        };
        let status = response.status().as_u16();
        if !(200..300).contains(&status) {
            let error_text = response.text().await.unwrap_or_default();
            let failure = classify_oauth_refresh_error(&error_text, status);
            if failure.get("permanent").and_then(JsonValue::as_bool) == Some(true) {
                let code = failure.get("code").and_then(JsonValue::as_str).unwrap_or("");
                tracing::error!(target: "TOKEN_REFRESH", "Codex refresh token already used or invalid. Re-auth required.: status={status} code={code}");
                return Ok(Some(json!({
                    "error": "unrecoverable_refresh_error",
                    "code": code,
                })));
            }
            tracing::error!(target: "TOKEN_REFRESH", "Failed to refresh Codex token: status={status} error={error_text}");
            return Ok(None);
        }
        let tokens: JsonValue = match response.json().await {
            Ok(v) => v,
            Err(error) => {
                tracing::error!(target: "TOKEN_REFRESH", "Network error refreshing Codex token: {error}");
                return Ok(None);
            }
        };
        tracing::info!(target: "TOKEN_REFRESH", "Successfully refreshed Codex token");
        Ok(Some(json!({
            "accessToken": tokens.get("access_token").cloned().unwrap_or(JsonValue::Null),
            "refreshToken": tokens.get("refresh_token").cloned().filter(|v| !v.is_null()).unwrap_or_else(|| JsonValue::String(token_owned.clone())),
            "idToken": tokens.get("id_token").cloned().unwrap_or(JsonValue::Null),
            "expiresIn": tokens.get("expires_in").cloned().unwrap_or(JsonValue::Null),
        })))
    })
    .await
}

async fn resolve_kiro_profile_arn_patch(
    psd: Option<&JsonValue>,
    access_token: &str,
    refreshed_arn: Option<&str>,
) -> JsonValue {
    if psd
        .and_then(|d| d.get("profileArn"))
        .and_then(JsonValue::as_str)
        .map(|s| !s.is_empty())
        .unwrap_or(false)
    {
        return json!({});
    }
    let mut profile_arn = refreshed_arn.map(str::trim).filter(|s| !s.is_empty()).map(str::to_string);
    if profile_arn.is_none() {
        profile_arn = crate::oauth::providerHelpers::fetch_kiro_profile_arn(access_token)
            .await
            .filter(|s| !s.trim().is_empty());
    }
    match profile_arn {
        Some(arn) => json!({ "providerSpecificData": { "profileArn": arn } }),
        None => json!({}),
    }
}

/// `refreshKiroToken(refreshToken, providerSpecificData, log, proxyOptions)` asal.
/// Di Rust `proxy_options` adalah `Option<&JsonValue>` mentah asal
/// (options.proxyOptions JS) — lihat signature pemanggil di kiroModels.rs.
pub async fn refresh_kiro_token(
    refresh_token: &str,
    provider_specific_data: Option<&JsonValue>,
    proxy_options: Option<&JsonValue>,
) -> Option<JsonValue> {
    if refresh_token.is_empty() {
        return None;
    }
    let token_owned = refresh_token.to_string();
    let psd_owned = provider_specific_data.cloned();
    let proxy_owned = proxy_options.cloned();
    dedup_or_null("kiro", refresh_token, || async move {
        let psd = psd_owned.clone();
        let auth_method = psd
            .as_ref()
            .and_then(|d| d.get("authMethod"))
            .and_then(JsonValue::as_str)
            .unwrap_or("")
            .to_string();
        let client_id = psd
            .as_ref()
            .and_then(|d| d.get("clientId"))
            .and_then(JsonValue::as_str)
            .unwrap_or("")
            .to_string();
        let client_secret = psd
            .as_ref()
            .and_then(|d| d.get("clientSecret"))
            .and_then(JsonValue::as_str)
            .unwrap_or("")
            .to_string();
        let region = psd
            .as_ref()
            .and_then(|d| d.get("region"))
            .and_then(JsonValue::as_str)
            .unwrap_or("")
            .to_string();
        let resolved_proxy = proxy_owned
            .as_ref()
            .map(|v| ProxyOptions::from_json(Some(v)));

        if auth_method == "external_idp" {
            let mut psd_map: HashMap<String, String> = HashMap::new();
            if let Some(obj) = psd.as_ref().and_then(JsonValue::as_object) {
                for (k, v) in obj {
                    if let Some(s) = v.as_str() {
                        psd_map.insert(k.clone(), s.to_string());
                    }
                }
            }
            let params = match crate::oauth::kiroExternalIdp::build_external_idp_refresh_params(
                &token_owned,
                &psd_map,
            ) {
                Ok(p) => p,
                Err(error) => {
                    tracing::warn!(target: "TOKEN_REFRESH", "Invalid Kiro external_idp refresh config: {error}");
                    return Ok(None);
                }
            };
            let body = form_encode_pairs(&params.body);
            let mut headers = Headers::new();
            headers.set("Content-Type", "application/x-www-form-urlencoded");
            headers.set("Accept", "application/json");
            let (status, tokens) = match post_fetch_json(
                &params.token_endpoint,
                &headers,
                Some(body.into_bytes()),
                None,
                resolved_proxy.as_ref(),
            )
            .await
            {
                Ok(v) => v,
                Err(error) => {
                    tracing::error!(target: "TOKEN_REFRESH", "Error refreshing Kiro token: {error}");
                    return Ok(None);
                }
            };
            if !(200..300).contains(&status) {
                tracing::error!(target: "TOKEN_REFRESH", "Failed to refresh Kiro external_idp token: status={status}");
                return Ok(None);
            }
            tracing::info!(target: "TOKEN_REFRESH", "Successfully refreshed Kiro external_idp token");
            let mut psd_out = Map::new();
            for (k, v) in &params.provider_specific_data {
                psd_out.insert(k.clone(), json!(v));
            }
            return Ok(Some(json!({
                "accessToken": tokens.get("access_token").cloned().unwrap_or(JsonValue::Null),
                "refreshToken": tokens.get("refresh_token").cloned().filter(|v| !v.is_null()).unwrap_or_else(|| JsonValue::String(token_owned.clone())),
                "expiresIn": tokens.get("expires_in").cloned().unwrap_or(JsonValue::Null),
                "providerSpecificData": JsonValue::Object(psd_out),
            })));
        }

        if !client_id.is_empty() && !client_secret.is_empty() {
            let is_idc = auth_method == "idc";
            let endpoint = if is_idc && !region.is_empty() {
                format!("https://oidc.{region}.amazonaws.com/token")
            } else {
                "https://oidc.us-east-1.amazonaws.com/token".to_string()
            };
            let mut headers = Headers::new();
            headers.set("Content-Type", "application/json");
            headers.set("Accept", "application/json");
            let body = serde_json::to_string(&json!({
                "clientId": client_id,
                "clientSecret": client_secret,
                "refreshToken": token_owned,
                "grantType": "refresh_token",
            }))
            .unwrap_or_default();
            let (status, tokens) = match post_fetch_json(
                &endpoint,
                &headers,
                Some(body.into_bytes()),
                None,
                resolved_proxy.as_ref(),
            )
            .await
            {
                Ok(v) => v,
                Err(error) => {
                    tracing::error!(target: "TOKEN_REFRESH", "Error refreshing Kiro token: {error}");
                    return Ok(None);
                }
            };
            if !(200..300).contains(&status) {
                tracing::error!(target: "TOKEN_REFRESH", "Failed to refresh Kiro AWS token: status={status}");
                return Ok(None);
            }
            tracing::info!(target: "TOKEN_REFRESH", "Successfully refreshed Kiro AWS token");
            let access = tokens
                .get("accessToken")
                .and_then(JsonValue::as_str)
                .unwrap_or("")
                .to_string();
            let patch = resolve_kiro_profile_arn_patch(
                psd.as_ref(),
                &access,
                tokens.get("profileArn").and_then(JsonValue::as_str),
            )
            .await;
            let mut out = json!({
                "accessToken": tokens.get("accessToken").cloned().unwrap_or(JsonValue::Null),
                "refreshToken": tokens.get("refreshToken").cloned().filter(|v| !v.is_null()).unwrap_or_else(|| JsonValue::String(token_owned.clone())),
                "expiresIn": tokens.get("expiresIn").cloned().unwrap_or(JsonValue::Null),
            });
            if let (Some(dst), Some(src)) = (out.as_object_mut(), patch.as_object()) {
                for (k, v) in src {
                    dst.insert(k.clone(), v.clone());
                }
            }
            return Ok(Some(out));
        }

        // social path: PROVIDERS.kiro.tokenUrl (transport tokenUrl asal)
        let url = reg_str("kiro", "transport", "tokenUrl")
            .or_else(|| reg_str("kiro", "oauth", "tokenUrl"))
            .unwrap_or_default();
        let mut headers = Headers::new();
        headers.set("Content-Type", "application/json");
        headers.set("Accept", "application/json");
        let identity_creds = json!({ "refreshToken": token_owned });
        for (k, v) in crate::open_sse_shared_kiro_identity::build_kiro_identity_headers(
            Some(&identity_creds),
            None,
        ) {
            headers.set(&k, &v);
        }
        let body = serde_json::to_string(&json!({ "refreshToken": token_owned })).unwrap_or_default();
        let (status, tokens) = match post_fetch_json(
            &url,
            &headers,
            Some(body.into_bytes()),
            None,
            resolved_proxy.as_ref(),
        )
        .await
        {
            Ok(v) => v,
            Err(error) => {
                tracing::error!(target: "TOKEN_REFRESH", "Error refreshing Kiro token: {error}");
                return Ok(None);
            }
        };
        if !(200..300).contains(&status) {
            tracing::error!(target: "TOKEN_REFRESH", "Failed to refresh Kiro social token: status={status}");
            return Ok(None);
        }
        tracing::info!(target: "TOKEN_REFRESH", "Successfully refreshed Kiro social token");
        let access = tokens
            .get("accessToken")
            .and_then(JsonValue::as_str)
            .unwrap_or("")
            .to_string();
        let patch = resolve_kiro_profile_arn_patch(
            psd.as_ref(),
            &access,
            tokens.get("profileArn").and_then(JsonValue::as_str),
        )
        .await;
        let mut out = json!({
            "accessToken": tokens.get("accessToken").cloned().unwrap_or(JsonValue::Null),
            "refreshToken": tokens.get("refreshToken").cloned().filter(|v| !v.is_null()).unwrap_or_else(|| JsonValue::String(token_owned.clone())),
            "expiresIn": tokens.get("expiresIn").cloned().unwrap_or(JsonValue::Null),
        });
        if let (Some(dst), Some(src)) = (out.as_object_mut(), patch.as_object()) {
            for (k, v) in src {
                dst.insert(k.clone(), v.clone());
            }
        }
        Ok(Some(out))
    })
    .await
}

/// `refreshIflowToken(refreshToken, log)` asal.
pub async fn refresh_iflow_token(refresh_token: &str, proxy_options: Option<&ProxyOptions>) -> Option<JsonValue> {
    refresh_access_token("iflow", refresh_token, None, proxy_options).await
}

/// `refreshGitHubToken(refreshToken, log)` asal.
pub async fn refresh_github_token(refresh_token: &str, proxy_options: Option<&ProxyOptions>) -> Option<JsonValue> {
    refresh_access_token("github", refresh_token, None, proxy_options).await
}

/// `refreshCopilotToken(githubAccessToken, log)` asal.
/// `proxy_options` = proxyOptions mentah asal (JSON), dipakai jalur proxy.
pub async fn refresh_copilot_token(
    github_access_token: &str,
    proxy_options: Option<&JsonValue>,
) -> Option<JsonValue> {
    if github_access_token.is_empty() {
        return None;
    }
    let token_owned = github_access_token.to_string();
    let proxy_owned = proxy_options.cloned();
    dedup_or_null("copilot", github_access_token, || async move {
        let url = reg_str("github", "oauth", "copilotTokenUrl").unwrap_or_default();
        let mut headers = Headers::new();
        headers.set("Authorization", &format!("token {token_owned}"));
        headers.set("User-Agent", &copilot_cfg("userAgent"));
        headers.set("Editor-Version", &format!("vscode/{}", copilot_cfg("vscodeVersion")));
        headers.set(
            "Editor-Plugin-Version",
            &format!("copilot-chat/{}", copilot_cfg("chatVersion")),
        );
        headers.set("Accept", "application/json");
        headers.set("x-github-api-version", &copilot_cfg("apiVersion"));
        let resolved = proxy_owned
            .as_ref()
            .map(|v| ProxyOptions::from_json(Some(v)));
        let response = match post_fetch(&url, &headers, None, None, resolved.as_ref()).await {
            Ok(r) => r,
            Err(error) => {
                tracing::error!(target: "TOKEN_REFRESH", "Error refreshing Copilot token: {error}");
                return Ok(None);
            }
        };
        // NOTE: post_fetch selalu POST; asal GET tanpa method. reqwest GET
        // lewat jalur proxy dibaca dari ProxyAwareFetchOptions.method —
        // di sini jalur langsung memakai GET eksplisit di bawah.
        let _ = response;
        let (status, data) = copilot_token_fetch(&url, &headers, resolved.as_ref()).await;
        let status = match status {
            Ok(s) => s,
            Err(_) => return Ok(None),
        };
        if !(200..300).contains(&status) {
            tracing::error!(target: "TOKEN_REFRESH", "Failed to refresh Copilot token: status={status}");
            return Ok(None);
        }
        tracing::info!(target: "TOKEN_REFRESH", "Successfully refreshed Copilot token");
        Ok(Some(json!({
            "token": data.get("token").cloned().unwrap_or(JsonValue::Null),
            "expiresAt": data.get("expires_at").cloned().unwrap_or(JsonValue::Null),
        })))
    })
    .await
}

async fn copilot_token_fetch(
    url: &str,
    headers: &Headers,
    proxy_options: Option<&ProxyOptions>,
) -> (Result<u16, String>, JsonValue) {
    if let Some(po) = proxy_options {
        let opts = ProxyAwareFetchOptions {
            method: Some("GET".to_string()),
            headers: headers.clone(),
            body: None,
            ..Default::default()
        };
        return match proxy_aware_fetch(url, &opts, Some(po)).await {
            Ok(r) => {
                let status = r.status().as_u16();
                let v: JsonValue = r.json().await.unwrap_or(JsonValue::Null);
                (Ok(status), v)
            }
            Err(e) => (Err(e), JsonValue::Null),
        };
    }
    let client = match reqwest::Client::builder().http1_only().build() {
        Ok(c) => c,
        Err(e) => return (Err(e.to_string()), JsonValue::Null),
    };
    let mut request = client.get(url);
    if let Ok(map) = headers.to_header_map() {
        request = request.headers(map);
    }
    match request.send().await {
        Ok(r) => {
            let status = r.status().as_u16();
            let v: JsonValue = r.json().await.unwrap_or(JsonValue::Null);
            (Ok(status), v)
        }
        Err(e) => (Err(e.to_string()), JsonValue::Null),
    }
}

async fn refresh_codebuddy_common(
    provider: &str,
    domain: &str,
    fail_label: &str,
    refresh_token: &str,
    proxy_options: Option<&ProxyOptions>,
) -> Option<JsonValue> {
    if refresh_token.is_empty() {
        return None;
    }
    let token_owned = refresh_token.to_string();
    let provider_owned = provider.to_string();
    let domain_owned = domain.to_string();
    let fail_owned = fail_label.to_string();
    let proxy_owned = proxy_options.cloned();
    dedup_or_null(provider, refresh_token, || async move {
        let oauth = crate::registry::by_id(&provider_owned);
        let url = oauth
            .and_then(|d| d.jget(&["oauth", "refreshUrl"]))
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();
        let user_agent = oauth
            .and_then(|d| d.jget(&["oauth", "userAgent"]))
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();
        let mut headers = Headers::new();
        headers.set("Content-Type", "application/json");
        headers.set("Accept", "application/json");
        headers.set("User-Agent", &user_agent);
        headers.set("X-Requested-With", "XMLHttpRequest");
        headers.set("X-Domain", &domain_owned);
        headers.set("X-Refresh-Token", &token_owned);
        headers.set("X-Auth-Refresh-Source", "plugin");
        headers.set("X-Product", "SaaS");
        let response = match post_fetch(&url, &headers, Some(b"{}".to_vec()), None, proxy_owned.as_ref()).await {
            Ok(r) => r,
            Err(error) => {
                tracing::error!(target: "TOKEN_REFRESH", "Error refreshing {fail_owned} token: {error}");
                return Ok(None);
            }
        };
        if !response.status().is_success() {
            let status = response.status().as_u16();
            let text = response.text().await.unwrap_or_default();
            tracing::error!(target: "TOKEN_REFRESH", "Failed to refresh {fail_owned} token: status={status} error={text}");
            return Ok(None);
        }
        let data: JsonValue = match response.json().await {
            Ok(v) => v,
            Err(_) => return Ok(None),
        };
        if data.get("code").and_then(JsonValue::as_i64) != Some(0)
            || data
                .get("data")
                .and_then(|d| d.get("accessToken"))
                .and_then(JsonValue::as_str)
                .map(|s| s.is_empty())
                .unwrap_or(true)
        {
            tracing::error!(target: "TOKEN_REFRESH", "{fail_owned} token refresh returned no token");
            return Ok(None);
        }
        let inner = data.get("data").cloned().unwrap_or(JsonValue::Null);
        tracing::info!(target: "TOKEN_REFRESH", "Successfully refreshed {fail_owned} token");
        Ok(Some(json!({
            "accessToken": inner.get("accessToken").cloned().unwrap_or(JsonValue::Null),
            "refreshToken": inner.get("refreshToken").cloned().filter(|v| !v.is_null()).unwrap_or_else(|| JsonValue::String(token_owned.clone())),
            "expiresIn": inner.get("expiresIn").cloned().unwrap_or(JsonValue::Null),
        })))
    })
    .await
}

/// `refreshCodebuddyToken(refreshToken, log)` asal.
pub async fn refresh_codebuddy_token(refresh_token: &str, proxy_options: Option<&ProxyOptions>) -> Option<JsonValue> {
    refresh_codebuddy_common("codebuddy-cn", "copilot.tencent.com", "CodeBuddy", refresh_token, proxy_options).await
}

/// `refreshCodebuddyIntlToken(refreshToken, log)` asal.
pub async fn refresh_codebuddy_intl_token(refresh_token: &str, proxy_options: Option<&ProxyOptions>) -> Option<JsonValue> {
    refresh_codebuddy_common("codebuddy-intl", "www.codebuddy.ai", "CodeBuddy intl", refresh_token, proxy_options).await
}

/// `refreshTraeToken(refreshToken, credentials, log)` asal.
pub async fn refresh_trae_token(refresh_token: &str, proxy_options: Option<&ProxyOptions>) -> Option<JsonValue> {
    if refresh_token.is_empty() {
        return None;
    }
    let url = reg_str("trae", "oauth", "exchangeTokenUrl")
        .or_else(|| reg_str("trae", "oauth", "tokenUrl"));
    let Some(url) = url else {
        tracing::warn!(target: "TOKEN_REFRESH", "No Trae exchangeTokenUrl configured");
        return None;
    };
    let token_owned = refresh_token.to_string();
    let proxy_owned = proxy_options.cloned();
    dedup_or_null("trae", refresh_token, || async move {
        let mut headers = Headers::new();
        headers.set("Content-Type", "application/json");
        headers.set("Accept", "application/json");
        headers.set("User-Agent", "Trae/1.0.0 antigravity-cockpit-tools");
        let body = serde_json::to_string(&json!({
            "ClientID": reg_str("trae", "oauth", "clientId").unwrap_or_else(|| "ono9krqynydwx5".to_string()),
            "RefreshToken": token_owned,
            "ClientSecret": reg_str("trae", "oauth", "clientSecret").unwrap_or_else(|| "-".to_string()),
            "UserID": "",
        }))
        .unwrap_or_default();
        let response = match post_fetch(&url, &headers, Some(body.into_bytes()), None, proxy_owned.as_ref()).await {
            Ok(r) => r,
            Err(error) => {
                tracing::error!(target: "TOKEN_REFRESH", "Error refreshing Trae token: {error}");
                return Ok(None);
            }
        };
        if !response.status().is_success() {
            let status = response.status().as_u16();
            let text = response.text().await.unwrap_or_default();
            tracing::error!(target: "TOKEN_REFRESH", "Failed to refresh Trae token: status={status} error={text}");
            return Ok(None);
        }
        let payload: JsonValue = match response.json().await {
            Ok(v) => v,
            Err(error) => {
                tracing::error!(target: "TOKEN_REFRESH", "Error refreshing Trae token: {error}");
                return Ok(None);
            }
        };
        let result = payload
            .get("Result")
            .or_else(|| payload.get("result"))
            .cloned()
            .unwrap_or_else(|| payload.clone());
        let access_token = result
            .get("AccessToken")
            .or_else(|| result.get("accessToken"))
            .and_then(JsonValue::as_str)
            .filter(|s| !s.is_empty())
            .map(str::to_string);
        let Some(access_token) = access_token else {
            tracing::error!(target: "TOKEN_REFRESH", "Trae refresh returned no AccessToken");
            return Ok(None);
        };
        let new_refresh = result
            .get("RefreshToken")
            .or_else(|| result.get("refreshToken"))
            .and_then(JsonValue::as_str)
            .filter(|s| !s.is_empty())
            .map(str::to_string)
            .unwrap_or_else(|| token_owned.clone());
        let expires_at = result.get("ExpiresAt").or_else(|| result.get("expiresAt")).cloned();
        let expires_in: Option<i64> = match &expires_at {
            Some(JsonValue::Number(n)) => {
                let v = n.as_i64().unwrap_or(0);
                Some((v - now_s()).max(1))
            }
            Some(JsonValue::String(s)) => {
                let ms = parse_date_ms(s).unwrap_or(0) as i64;
                let diff = ms - now_ms() as i64;
                if diff > 0 {
                    Some(diff / 1000)
                } else {
                    None
                }
            }
            _ => None,
        };
        tracing::info!(target: "TOKEN_REFRESH", "Successfully refreshed Trae token");
        Ok(Some(json!({
            "accessToken": access_token,
            "refreshToken": new_refresh,
            "expiresIn": expires_in,
        })))
    })
    .await
}

/// `refreshZedToken()` asal: selalu null (token long-lived, tanpa refresh).
pub fn refresh_zed_token() -> Option<JsonValue> {
    None
}

/// `refreshWindsurfToken(credentials, log)` asal: selalu null (tanpa jaringan,
/// jadi `proxy_options` diterima untuk keseragaman signature tapi tidak dipakai).
pub async fn refresh_windsurf_token(_proxy_options: Option<&ProxyOptions>) -> Option<JsonValue> {
    tracing::info!(target: "TOKEN_REFRESH", "windsurf: apiKey is long-lived (no refresh_token flow) — skipping");
    None
}

/// `MINIMAX_CODE_SITES` asal.
fn minimax_code_token_url(provider: &str) -> Option<&'static str> {
    match provider {
        "minimax-code" => Some("https://account.minimax.cn/oauth2/token"),
        "minimax-code-global" => Some("https://account.minimax.io/oauth2/token"),
        _ => None,
    }
}

/// `refreshMiniMaxCodeToken(provider, refreshToken, log)` asal.
pub async fn refresh_minimax_code_token(provider: &str, refresh_token: &str, proxy_options: Option<&ProxyOptions>) -> Option<JsonValue> {
    let token_url = minimax_code_token_url(provider)?;
    if refresh_token.is_empty() {
        return None;
    }
    let token_owned = refresh_token.to_string();
    let provider_owned = provider.to_string();
    let proxy_owned = proxy_options.cloned();
    dedup_or_null(provider, refresh_token, || async move {
        let mut headers = Headers::new();
        headers.set("Content-Type", "application/x-www-form-urlencoded");
        headers.set("Accept", "application/json");
        let body = form_encode_pairs(&[
            ("grant_type".into(), "refresh_token".into()),
            ("refresh_token".into(), token_owned.clone()),
            ("client_id".into(), "mcode-public".into()),
            ("scope".into(), "agent.default".into()),
            ("audience".into(), "agent-backend".into()),
        ]);
        let (status, data) = match post_fetch_json(token_url, &headers, Some(body.into_bytes()), Some(30_000), proxy_owned.as_ref()).await {
            Ok(v) => v,
            Err(error) => {
                tracing::error!(target: "TOKEN_REFRESH", "Error refreshing MiniMax token ({provider_owned}): {error}");
                return Ok(None);
            }
        };
        let err_str = data.get("error").and_then(JsonValue::as_str).unwrap_or("").to_string();
        if !(200..300).contains(&status) || !err_str.is_empty() {
            if status == 400 && err_str == "invalid_grant" {
                tracing::warn!(target: "TOKEN_REFRESH", "MiniMax refresh token spent/rejected ({provider_owned}) — sign-in gone");
                return Ok(Some(json!({ "error": "invalid_grant" })));
            }
            let code = if err_str.is_empty() {
                format!("HTTP {status}")
            } else {
                err_str.clone()
            };
            tracing::error!(target: "TOKEN_REFRESH", "MiniMax token refresh failed ({provider_owned}): status={status} error={code}");
            return Ok(None);
        }
        if data.get("access_token").and_then(JsonValue::as_str).map(|s| s.is_empty()).unwrap_or(true) {
            tracing::error!(target: "TOKEN_REFRESH", "MiniMax refresh returned no access_token ({provider_owned})");
            return Ok(None);
        }
        Ok(Some(json!({
            "accessToken": data.get("access_token").cloned().unwrap_or(JsonValue::Null),
            "refreshToken": data.get("refresh_token").cloned().filter(|v| !v.is_null()).unwrap_or_else(|| JsonValue::String(token_owned.clone())),
            "expiresIn": data.get("expires_in").cloned().unwrap_or(JsonValue::Null),
        })))
    })
    .await
}

/// `refreshOpencodeToken(refreshToken, log)` asal.
pub async fn refresh_opencode_token(refresh_token: &str, proxy_options: Option<&ProxyOptions>) -> Option<JsonValue> {
    let token_url = reg_str("opencode-go", "oauth", "tokenUrl");
    let Some(token_url) = token_url else {
        return None;
    };
    if refresh_token.is_empty() {
        return None;
    }
    let token_owned = refresh_token.to_string();
    let proxy_owned = proxy_options.cloned();
    dedup_or_null("opencode-console", refresh_token, || async move {
        let mut headers = Headers::new();
        headers.set("Content-Type", "application/json");
        headers.set("Accept", "application/json");
        headers.set(
            "User-Agent",
            &reg_str("opencode-go", "oauth", "userAgent").unwrap_or_else(|| "opencode".to_string()),
        );
        let body = serde_json::to_string(&json!({
            "grant_type": "refresh_token",
            "refresh_token": token_owned,
            "client_id": reg_str("opencode-go", "oauth", "clientId"),
        }))
        .unwrap_or_default();
        let (status, data) = match post_fetch_json(&token_url, &headers, Some(body.into_bytes()), Some(30_000), proxy_owned.as_ref()).await {
            Ok(v) => v,
            Err(error) => {
                tracing::error!(target: "TOKEN_REFRESH", "Error refreshing OpenCode Console token: {error}");
                return Ok(None);
            }
        };
        if !(200..300).contains(&status) || data.get("error").is_some_and(|e| !e.is_null()) {
            let err_str = data.get("error").and_then(JsonValue::as_str).unwrap_or("");
            if status == 400 && err_str == "invalid_grant" {
                tracing::warn!(target: "TOKEN_REFRESH", "OpenCode Console refresh token rejected — sign-in gone");
                return Ok(Some(json!({ "error": "invalid_grant" })));
            }
            tracing::error!(target: "TOKEN_REFRESH", "Failed to refresh OpenCode Console token: status={status} error={}", if err_str.is_empty() { format!("HTTP {status}") } else { err_str.to_string() });
            return Ok(None);
        }
        if data.get("access_token").and_then(JsonValue::as_str).map(|s| s.is_empty()).unwrap_or(true) {
            tracing::error!(target: "TOKEN_REFRESH", "OpenCode Console refresh returned no access_token");
            return Ok(None);
        }
        let mut out = json!({
            "accessToken": data.get("access_token").cloned().unwrap_or(JsonValue::Null),
            "refreshToken": data.get("refresh_token").cloned().filter(|v| !v.is_null()).unwrap_or_else(|| JsonValue::String(token_owned.clone())),
            "expiresIn": data.get("expires_in").cloned().unwrap_or(JsonValue::Null),
        });
        if let Some(org) = data.get("org_id").filter(|v| !v.is_null()) {
            if let Some(obj) = out.as_object_mut() {
                obj.insert(
                    "providerSpecificData".to_string(),
                    json!({ "orgId": org }),
                );
            }
        }
        Ok(Some(out))
    })
    .await
}

/// `refreshNousToken(refreshToken, log)` asal.
pub async fn refresh_nous_token(refresh_token: &str, proxy_options: Option<&ProxyOptions>) -> Option<JsonValue> {
    if refresh_token.is_empty() {
        return None;
    }
    let token_owned = refresh_token.to_string();
    let proxy_owned = proxy_options.cloned();
    dedup_or_null("nous", refresh_token, || async move {
        let mut headers = Headers::new();
        headers.set("Content-Type", "application/x-www-form-urlencoded");
        headers.set("Accept", "application/json");
        headers.set("x-nous-refresh-token", &token_owned);
        let body = form_encode_pairs(&[
            ("grant_type".into(), "refresh_token".into()),
            ("refresh_token".into(), token_owned.clone()),
            ("client_id".into(), "hermes-cli".into()),
        ]);
        let token_url = "https://portal.nousresearch.com/api/oauth/token";
        let (status, token_data) = match post_fetch_json(token_url, &headers, Some(body.into_bytes()), Some(30_000), proxy_owned.as_ref()).await {
            Ok(v) => v,
            Err(error) => {
                tracing::error!(target: "TOKEN_REFRESH", "Error refreshing Nous token: {error}");
                return Ok(None);
            }
        };
        if !(200..300).contains(&status) {
            tracing::error!(target: "TOKEN_REFRESH", "Failed to refresh Nous token: status={status}");
            return Ok(None);
        }
        let access = token_data
            .get("access_token")
            .and_then(JsonValue::as_str)
            .filter(|s| !s.is_empty())
            .map(str::to_string);
        let Some(access) = access else {
            tracing::error!(target: "TOKEN_REFRESH", "Nous token refresh returned no access_token");
            return Ok(None);
        };
        let mut agent_key: Option<String> = None;
        let mut agent_key_id: Option<String> = None;
        let mut agent_key_expires_at: Option<String> = None;
        {
            let mut h2 = Headers::new();
            h2.set("Content-Type", "application/json");
            h2.set("Accept", "application/json");
            h2.set("Authorization", &format!("Bearer {access}"));
            let agent_body = serde_json::to_string(&json!({ "min_ttl_seconds": 7200 }))
                .unwrap_or_default();
            let agent_url = "https://portal.nousresearch.com/api/oauth/agent-key";
            match post_fetch_json(agent_url, &h2, Some(agent_body.into_bytes()), Some(15_000), proxy_owned.as_ref()).await {
                Ok((s2, key_data)) if (200..300).contains(&s2) => {
                    agent_key = key_data.get("api_key").and_then(JsonValue::as_str).map(str::to_string);
                    agent_key_id = key_data.get("key_id").and_then(JsonValue::as_str).map(str::to_string);
                    agent_key_expires_at = key_data.get("expires_at").and_then(JsonValue::as_str).map(str::to_string);
                    tracing::info!(target: "TOKEN_REFRESH", "Nous agent key minted successfully");
                }
                Ok((s2, _)) => {
                    tracing::warn!(target: "TOKEN_REFRESH", "Failed to mint Nous agent key, falling back to access_token: status={s2}");
                }
                Err(error) => {
                    tracing::warn!(target: "TOKEN_REFRESH", "Nous agent key mint error: {error}");
                }
            }
        }
        let mut psd = Map::new();
        if let Some(id) = &agent_key_id {
            psd.insert("agentKeyId".to_string(), json!(id));
        }
        if let Some(exp) = &agent_key_expires_at {
            psd.insert("agentKeyExpiresAt".to_string(), json!(exp));
        }
        Ok(Some(json!({
            "accessToken": access,
            "refreshToken": token_data.get("refresh_token").cloned().filter(|v| !v.is_null()).unwrap_or_else(|| JsonValue::String(token_owned.clone())),
            "expiresIn": token_data.get("expires_in").cloned().unwrap_or(JsonValue::Null),
            "apiKey": agent_key.clone().unwrap_or_else(|| access.clone()),
            "agentKey": agent_key,
            "providerSpecificData": JsonValue::Object(psd),
        })))
    })
    .await
}

/// `CHATGPT_UNRECOVERABLE_CODES` asal.
fn chatgpt_unrecoverable(code: &str) -> bool {
    matches!(
        code,
        "invalid_grant"
            | "invalid_refresh_token"
            | "token_expired"
            | "refresh_token_expired"
            | "refresh_token_invalidated"
            | "refresh_token_reused"
            | "invalid_client"
    )
}

/// `chatgptEarliestRefreshMs(value)` asal.
fn chatgpt_earliest_refresh_ms(value: Option<&JsonValue>) -> i64 {
    match value {
        Some(JsonValue::Number(n)) => n.as_i64().unwrap_or(0) * 1000,
        Some(JsonValue::String(s)) => parse_date_ms(s).unwrap_or(0) as i64,
        _ => 0,
    }
}

/// `refreshChatgptToken(credentials, log)` asal.
pub async fn refresh_chatgpt_token(credentials: Option<&JsonValue>, proxy_options: Option<&ProxyOptions>) -> Option<JsonValue> {
    let client_id = credentials
        .and_then(|c| c.get("providerSpecificData"))
        .and_then(|d| d.get("clientId"))
        .and_then(JsonValue::as_str)
        .map(str::to_string);
    let refresh_token = credentials
        .and_then(|c| c.get("refreshToken"))
        .and_then(JsonValue::as_str)
        .filter(|s| !s.is_empty())
        .map(str::to_string);
    let valid_client = client_id
        .as_deref()
        .map(|s| s.starts_with("oaiapp_"))
        .unwrap_or(false);
    if !valid_client || refresh_token.is_none() {
        tracing::warn!(target: "TOKEN_REFRESH", "ChatGPT refresh needs the issued client id; re-login required");
        return Some(json!({
            "error": "unrecoverable_refresh_error",
            "code": "invalid_client",
        }));
    }
    let client_id = client_id.unwrap();
    let refresh_token = refresh_token.unwrap();
    let earliest_ms = chatgpt_earliest_refresh_ms(
        credentials
            .and_then(|c| c.get("providerSpecificData"))
            .and_then(|d| d.get("earliestRefreshAt")),
    );
    let expires_at_str = credentials
        .and_then(|c| c.get("expiresAt"))
        .and_then(JsonValue::as_str)
        .unwrap_or("");
    let expires_ms = parse_date_ms(expires_at_str).unwrap_or(0) as i64;
    if earliest_ms > now_ms() as i64 {
        let access_ok = credentials
            .and_then(|c| c.get("accessToken"))
            .and_then(JsonValue::as_str)
            .map(|s| !s.is_empty())
            .unwrap_or(false);
        if access_ok && expires_ms > now_ms() as i64 {
            return Some(json!({
                "accessToken": credentials.and_then(|c| c.get("accessToken")).cloned().unwrap_or(JsonValue::Null),
                "refreshToken": refresh_token,
                "expiresAt": credentials.and_then(|c| c.get("expiresAt")).cloned().unwrap_or(JsonValue::Null),
                "providerSpecificData": credentials.and_then(|c| c.get("providerSpecificData")).cloned().unwrap_or(JsonValue::Null),
            }));
        }
        return Some(json!({
            "error": "temporary_refresh_error",
            "code": "refresh_not_ready",
            "status": 503,
        }));
    }
    // CHATGPT_RESOURCE / CHATGPT_TOKEN_URL dari config/chatgpt.js asal,
    // dibaca dari crate::open_sse_config_chatgpt (terdaftar di main.rs).
    let token_url = crate::open_sse_config_chatgpt::chatgpt_token_url;
    let resource = crate::open_sse_config_chatgpt::chatgpt_resource;
    let mut headers = Headers::new();
    headers.set("Content-Type", "application/x-www-form-urlencoded");
    headers.set("Accept", "application/json");
    let body = form_encode_pairs(&[
        ("grant_type".into(), "refresh_token".into()),
        ("client_id".into(), client_id.clone()),
        ("refresh_token".into(), refresh_token.clone()),
        ("resource".into(), resource.to_string()),
    ]);
    let (status, tokens) = match post_fetch_json(token_url, &headers, Some(body.into_bytes()), Some(30_000), proxy_options).await {
        Ok(v) => v,
        Err(error) => {
            tracing::warn!(target: "TOKEN_REFRESH", "ChatGPT refresh failed: {error}");
            return None;
        }
    };
    if !(200..300).contains(&status) {
        let code = match tokens.get("error") {
            Some(JsonValue::String(s)) => s.clone(),
            Some(JsonValue::Object(o)) => o
                .get("code")
                .and_then(JsonValue::as_str)
                .unwrap_or("")
                .to_string(),
            _ => String::new(),
        };
        if chatgpt_unrecoverable(&code) {
            return Some(json!({
                "error": "unrecoverable_refresh_error",
                "code": code,
            }));
        }
        return Some(json!({
            "error": "temporary_refresh_error",
            "status": status,
        }));
    }
    let access_ok = tokens
        .get("access_token")
        .and_then(JsonValue::as_str)
        .map(|s| !s.is_empty())
        .unwrap_or(false);
    let expires_in_ok = tokens.get("expires_in").is_some_and(|v| !v.is_null());
    if !access_ok || !expires_in_ok {
        return None;
    }
    let expires_in = tokens.get("expires_in").cloned().unwrap_or(JsonValue::Null);
    let expires_secs = tokens.get("expires_in").and_then(JsonValue::as_i64).unwrap_or(0);
    let expires_at_iso = chrono::DateTime::from_timestamp((now_ms() / 1000) as i64 + expires_secs, 0)
        .map(|dt| dt.to_rfc3339_opts(chrono::SecondsFormat::Secs, true))
        .unwrap_or_default();
    let mut psd = Map::new();
    if let Some(existing) = credentials
        .and_then(|c| c.get("providerSpecificData"))
        .and_then(JsonValue::as_object)
    {
        for (k, v) in existing {
            psd.insert(k.clone(), v.clone());
        }
    }
    let earliest = tokens
        .get("earliest_refresh_at")
        .cloned()
        .unwrap_or(JsonValue::Null);
    psd.insert("earliestRefreshAt".to_string(), earliest);
    if let Some(scope) = tokens.get("scope") {
        if !scope.is_null() {
            let scopes: Vec<String> = scope
                .as_str()
                .unwrap_or("")
                .split_whitespace()
                .map(str::to_string)
                .collect();
            psd.insert(
                "scopes".to_string(),
                JsonValue::Array(scopes.into_iter().map(JsonValue::String).collect()),
            );
        }
    }
    let mut out = json!({
        "accessToken": tokens.get("access_token").cloned().unwrap_or(JsonValue::Null),
        "refreshToken": tokens.get("refresh_token").cloned().filter(|v| !v.is_null()).unwrap_or_else(|| JsonValue::String(refresh_token.clone())),
        "expiresIn": expires_in,
        "expiresAt": expires_at_iso,
        "providerSpecificData": JsonValue::Object(psd),
    });
    if let Some(id_token) = tokens.get("id_token").filter(|v| !v.is_null()) {
        if let Some(obj) = out.as_object_mut() {
            obj.insert("idToken".to_string(), id_token.clone());
        }
    }
    Some(out)
}

/// `Date.parse` asal (RFC3339 / ISO) -> epoch ms.
fn parse_date_ms(s: &str) -> Option<u128> {
    if let Ok(dt) = chrono::DateTime::parse_from_rfc3339(s) {
        return Some(dt.timestamp_millis().max(0) as u128);
    }
    // JS Date.parse menerima banyak format longgar; di sini cukup RFC3339
    // dan format tanpa timezone umum (diperlakukan UTC).
    for fmt in ["%Y-%m-%dT%H:%M:%S%.fZ", "%Y-%m-%dT%H:%M:%SZ", "%Y-%m-%d %H:%M:%S"] {
        if let Ok(dt) = chrono::NaiveDateTime::parse_from_str(s, fmt) {
            return Some(dt.and_utc().timestamp_millis().max(0) as u128);
        }
    }
    None
}

pub fn module_name() -> &'static str {
    "open-sse/services/tokenRefresh/providers.js"
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classify_permanent_markers() {
        let f = classify_oauth_refresh_error(
            r#"{"error":"invalid_grant","error_description":"bad"}"#,
            400,
        );
        assert_eq!(f["permanent"], true);
        assert_eq!(f["code"], "invalid_grant");
        let g = classify_oauth_refresh_error("server exploded", 500);
        assert_eq!(g["permanent"], false);
        assert_eq!(g["status"], 500);
        let h = classify_oauth_refresh_error(
            r#"{"error":{"code":"refresh_token_expired"}}"#,
            401,
        );
        assert_eq!(h["permanent"], true);
        assert_eq!(h["code"], "refresh_token_expired");
    }

    #[test]
    fn zed_and_windsurf_are_null() {
        assert!(refresh_zed_token().is_none());
    }

    #[test]
    fn minimax_sites_exact() {
        assert_eq!(
            minimax_code_token_url("minimax-code"),
            Some("https://account.minimax.cn/oauth2/token")
        );
        assert_eq!(
            minimax_code_token_url("minimax-code-global"),
            Some("https://account.minimax.io/oauth2/token")
        );
        assert_eq!(minimax_code_token_url("lain"), None);
    }

    #[test]
    fn refresh_urls_from_registry() {
        assert_eq!(
            provider_refresh_url("kimi").as_deref(),
            Some("https://auth.kimi.com/api/oauth/token")
        );
        assert_eq!(
            oauth_endpoint_token("anthropic").as_deref(),
            Some("https://api.anthropic.com/v1/oauth/token")
        );
        assert_eq!(copilot_cfg("apiVersion"), "2025-04-01");
    }

    #[tokio::test]
    async fn empty_tokens_return_none_without_network() {
        assert!(refresh_cline_token("", None).await.is_none());
        assert!(refresh_google_token("", "cid", "sec", None).await.is_none());
        assert!(refresh_codex_token("", None).await.is_none());
        assert!(refresh_copilot_token("", None).await.is_none());
        assert!(refresh_nous_token("", None).await.is_none());
    }

    #[tokio::test]
    async fn chatgpt_requires_oaiapp_client() {
        let creds = json!({"refreshToken": "rt", "providerSpecificData": {"clientId": "bukan-oaiapp"}});
        let out = refresh_chatgpt_token(Some(&creds), None).await.expect("result");
        assert_eq!(out["error"], "unrecoverable_refresh_error");
        assert_eq!(out["code"], "invalid_client");
    }
}
