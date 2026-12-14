//! Port 1:1 dari 9router `open-sse/services/copilotModels.js` (155 baris).
//!
//! Mapping nama: `resolveCopilotModels -> resolve_copilot_models`,
//! `clearCopilotModelCache -> clear_copilot_model_cache`.
//!
//! Perbedaan yang dipaksa bahasa:
//! - `GITHUB_COPILOT.*` asal diturunkan dari `PROVIDERS.github.copilot`
//!   (registry); di sini dibaca dari `crate::registry["github"]`
//!   `transport.copilot` (sumber yang sama, pola `executors/github.rs`).
//! - `proxyAwareFetch` -> `crate::open_sse_utils_proxy_fetch::proxy_aware_fetch`.
//! - `refreshCopilotToken` (tokenRefresh/providers.js scope ini) dipanggil
//!   langsung di modul ini (fungsi yang sama, bukan stub tokenRefresh.js).
//!   Callback `onCredentialsRefreshed` tidak dibawa: pemanggil Rust yang
//!   butuh persistensi token hasil refresh harus memanggil
//!   `refresh_copilot_token` sendiri / membaca dari hasil — ponytail:
//!   upgrade path tambahkan callback `Option<...>` bila pemanggil pertama
//!   muncul. Cache per-kredensial dipertahankan (TTL 5 menit asal).
//! - `options.signal` (AbortSignal) tidak dibawa; timeout fetch 10s asal
//!   dipetakan ke timeout client reqwest.

#![allow(dead_code)]

use serde_json::{json, Value as JsonValue};
use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};
use std::time::{SystemTime, UNIX_EPOCH};

use crate::open_sse_executors::base::Headers;
use crate::open_sse_services_token_refresh_providers::refresh_copilot_token;

/// `MODELS_URL` asal.
const MODELS_URL: &str = "https://api.githubcopilot.com/models";
/// `FETCH_TIMEOUT_MS` asal.
const FETCH_TIMEOUT_MS: u64 = 10_000;
/// `CACHE_TTL_MS` asal (5 menit).
const CACHE_TTL_MS: u128 = 5 * 60 * 1000;

fn catalog_cache() -> &'static Mutex<HashMap<String, (u128, Vec<JsonValue>)>> {
    static CACHE: OnceLock<Mutex<HashMap<String, (u128, Vec<JsonValue>)>>> = OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(HashMap::new()))
}

fn now_ms() -> u128 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0)
}

/// `GITHUB_COPILOT.*` dari registry github `transport.copilot`.
fn copilot_field(key: &str) -> String {
    crate::registry::by_id("github")
        .and_then(|d| d.jget(&["transport", "copilot", key]))
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string()
}

/// `cacheKey(credentials)` asal.
fn cache_key(credentials: Option<&JsonValue>) -> String {
    let from = |k: &str| {
        credentials
            .and_then(|c| c.get("providerSpecificData"))
            .and_then(|d| d.get(k))
            .and_then(JsonValue::as_str)
            .filter(|s| !s.is_empty())
            .map(str::to_string)
    };
    from("copilotToken")
        .or_else(|| {
            credentials
                .and_then(|c| c.get("accessToken"))
                .and_then(JsonValue::as_str)
                .filter(|s| !s.is_empty())
                .map(str::to_string)
        })
        .unwrap_or_else(|| "copilot-anonymous".to_string())
}

/// `buildHeaders(token)` asal.
fn build_headers(token: &str) -> Headers {
    let mut headers = Headers::new();
    headers.set("Authorization", &format!("Bearer {token}"));
    headers.set("Content-Type", "application/json");
    headers.set("Copilot-Integration-Id", "vscode-chat");
    headers.set("editor-version", &format!("vscode/{}", copilot_field("vscodeVersion")));
    headers.set(
        "editor-plugin-version",
        &format!("copilot-chat/{}", copilot_field("chatVersion")),
    );
    headers.set("user-agent", &copilot_field("userAgent"));
    headers.set("x-github-api-version", &copilot_field("apiVersion"));
    headers
}

/// `fetchCatalogRaw(token, signal)` asal: daftar mentah `data.data` atau
/// error bertanda status (`Copilot /models returned N`).
async fn fetch_catalog_raw(token: &str) -> Result<Vec<JsonValue>, (String, u16)> {
    let mut opts = crate::open_sse_utils_proxy_fetch::ProxyAwareFetchOptions {
        method: Some("GET".to_string()),
        headers: build_headers(token),
        body: None,
        ..Default::default()
    };
    let _ = &mut opts;
    let client = reqwest::Client::builder()
        .timeout(std::time::Duration::from_millis(FETCH_TIMEOUT_MS))
        .build()
        .map_err(|e| (e.to_string(), 0))?;
    let response = match opts.headers.to_header_map() {
        Ok(map) => client.get(MODELS_URL).headers(map).send().await,
        Err(e) => return Err((e, 0)),
    }
    .map_err(|e| (e.to_string(), 0))?;
    let status = response.status().as_u16();
    if !(200..300).contains(&status) {
        return Err((format!("Copilot /models returned {status}"), status));
    }
    let data: JsonValue = response.json().await.map_err(|e| (e.to_string(), 0))?;
    Ok(data
        .get("data")
        .and_then(JsonValue::as_array)
        .cloned()
        .unwrap_or_default())
}

/// Pakai jalur proxy-aware untuk fetch katalog (override `fetch_catalog_raw`
/// bila proxy diperlukan pemanggil — fungsi asal selalu proxyAware).
async fn fetch_catalog_raw_proxy(
    token: &str,
    proxy_options: Option<&JsonValue>,
) -> Result<Vec<JsonValue>, (String, u16)> {
    if proxy_options.is_none() {
        return fetch_catalog_raw(token).await;
    }
    let opts = crate::open_sse_utils_proxy_fetch::ProxyAwareFetchOptions {
        method: Some("GET".to_string()),
        headers: build_headers(token),
        body: None,
        ..Default::default()
    };
    let resolved = proxy_options
        .map(|v| crate::open_sse_utils_proxy_fetch::ProxyOptions::from_json(Some(v)));
    let response = crate::open_sse_utils_proxy_fetch::proxy_aware_fetch(
        MODELS_URL,
        &opts,
        resolved.as_ref(),
    )
    .await
    .map_err(|e| (e, 0u16))?;
    let status = response.status().as_u16();
    if !(200..300).contains(&status) {
        return Err((format!("Copilot /models returned {status}"), status));
    }
    let data: JsonValue = response.json().await.map_err(|e| (e.to_string(), 0))?;
    Ok(data
        .get("data")
        .and_then(JsonValue::as_array)
        .cloned()
        .unwrap_or_default())
}

/// `expandCatalog(raw)` asal: hanya chat + policy enabled, dedup id.
fn expand_catalog(raw: &[JsonValue]) -> Vec<JsonValue> {
    let mut seen: Vec<String> = Vec::new();
    let mut models = Vec::new();
    for m in raw {
        if !m.is_object() {
            continue;
        }
        if m.get("capabilities")
            .and_then(|c| c.get("type"))
            .and_then(JsonValue::as_str)
            != Some("chat")
        {
            continue;
        }
        if let Some(policy) = m.get("policy") {
            if policy.get("state").and_then(JsonValue::as_str) != Some("enabled") {
                continue;
            }
        }
        let Some(id) = m.get("id").and_then(JsonValue::as_str) else {
            continue;
        };
        if id.is_empty() || seen.iter().any(|s| s == id) {
            continue;
        }
        seen.push(id.to_string());
        let name = m
            .get("name")
            .and_then(JsonValue::as_str)
            .filter(|s| !s.is_empty())
            .unwrap_or(id);
        models.push(json!({ "id": id, "name": name }));
    }
    models
}

/// `resolveCopilotModels(credentials, options)` asal.
/// `force_refresh` = `options.forceRefresh` asal. Retry 401/403 lewat
/// `refresh_copilot_token` persis asal (tanpa callback persistensi).
pub async fn resolve_copilot_models(
    credentials: Option<&JsonValue>,
    force_refresh: bool,
    proxy_options: Option<&JsonValue>,
) -> Option<JsonValue> {
    let token = credentials
        .and_then(|c| c.get("providerSpecificData"))
        .and_then(|d| d.get("copilotToken"))
        .and_then(JsonValue::as_str)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .or_else(|| {
            credentials
                .and_then(|c| c.get("accessToken"))
                .and_then(JsonValue::as_str)
                .filter(|s| !s.is_empty())
                .map(str::to_string)
        })?;
    let key = cache_key(credentials);
    let now = now_ms();
    if !force_refresh {
        let guard = catalog_cache().lock().unwrap_or_else(|e| e.into_inner());
        if let Some((expires_at, models)) = guard.get(&key) {
            if *expires_at > now {
                return Some(json!({ "models": models }));
            }
        }
    }
    let raw = match fetch_catalog_raw_proxy(&token, proxy_options).await {
        Ok(r) => r,
        Err((msg, status)) => {
            let github_token = credentials
                .and_then(|c| c.get("accessToken"))
                .and_then(JsonValue::as_str)
                .filter(|s| !s.is_empty())
                .map(str::to_string);
            if (status == 401 || status == 403) && github_token.is_some() {
                tracing::info!(target: "COPILOT_MODELS", "Got {status}; refreshing Copilot token");
                match refresh_copilot_token(&github_token.unwrap(), proxy_options).await {
                    Some(refreshed) => {
                        let new_token = refreshed
                            .get("token")
                            .and_then(JsonValue::as_str)
                            .unwrap_or("");
                        if new_token.is_empty() {
                            tracing::warn!(target: "COPILOT_MODELS", "Token refresh did not return a token");
                            return None;
                        }
                        match fetch_catalog_raw_proxy(new_token, proxy_options).await {
                            Ok(r) => r,
                            Err((msg2, _)) => {
                                tracing::warn!(target: "COPILOT_MODELS", "Retry after refresh failed: {msg2}");
                                return None;
                            }
                        }
                    }
                    None => {
                        tracing::warn!(target: "COPILOT_MODELS", "Token refresh did not return a token");
                        return None;
                    }
                }
            } else {
                tracing::warn!(target: "COPILOT_MODELS", "Live model fetch failed: {msg}");
                return None;
            }
        }
    };
    let models = expand_catalog(&raw);
    if models.is_empty() {
        return None;
    }
    catalog_cache()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .insert(key, (now + CACHE_TTL_MS, models.clone()));
    Some(json!({ "models": models }))
}

/// `clearCopilotModelCache()` asal.
pub fn clear_copilot_model_cache() {
    catalog_cache().lock().unwrap_or_else(|e| e.into_inner()).clear();
}

pub fn module_name() -> &'static str {
    "open-sse/services/copilotModels.js"
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn expand_catalog_filters_chat_policy_and_dedups() {
        let raw = vec![
            json!({"id": "gpt-5.5", "name": "GPT-5.5", "capabilities": {"type": "chat"}, "policy": {"state": "enabled"}}),
            json!({"id": "embed", "capabilities": {"type": "embedding"}}),
            json!({"id": "off", "capabilities": {"type": "chat"}, "policy": {"state": "disabled"}}),
            json!({"id": "gpt-5.5", "capabilities": {"type": "chat"}}),
            json!({"capabilities": {"type": "chat"}}),
        ];
        let models = expand_catalog(&raw);
        assert_eq!(models.len(), 1);
        assert_eq!(models[0]["id"], "gpt-5.5");
    }

    #[test]
    fn headers_use_registry_copilot_versions() {
        let h = build_headers("tok");
        assert_eq!(h.get("editor-version"), Some("vscode/1.110.0"));
        assert_eq!(h.get("x-github-api-version"), Some("2025-04-01"));
    }

    #[test]
    fn cache_key_priority() {
        let creds = json!({"accessToken": "at", "providerSpecificData": {"copilotToken": "ct"}});
        assert_eq!(cache_key(Some(&creds)), "ct");
        assert_eq!(cache_key(None), "copilot-anonymous");
    }
}
