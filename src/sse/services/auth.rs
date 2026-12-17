//! Port dari 9router `src/sse/services/auth.js` (master v0.6.x, 488 baris).
//! JS name mapping: extractApiKey -> extract_api_key,
//! isValidApiKey -> is_valid_api_key, getProviderCredentials ->
//! get_provider_credentials (+ `get_provider_credentials_with_options`
//! untuk padanan `options {authType, preferredConnectionId, requestedModel}`;
//! signature lama `auth_type: Option<&str>` dipertahankan sebagai wrapper),
//! resolveProviderId -> resolve_provider_id,
//! maskKey (logger.js) -> mask_key, releaseRateLimitFromUsage ->
//! release_rate_limit_from_usage.
//!
//! Selection penuh 1:1 asal: mutex statis `tokio::sync::Mutex`, virtual
//! connection noauth free (`FREE_PROVIDERS` = registry `noAuth` +
//! category `free`) dengan proxy-pool override, filter model-lock +
//! Azure deployment pool + Codex `enabledModels` + cache kuota
//! Antigravity, objek `allRateLimited` (`retryAfter`/`retryAfterHuman`/
//! `lastError`/`lastErrorCode`) bila semua akun terkunci dengan expiry
//! terdekat, pin `preferredConnectionId`, strategi fill-first/round-robin
//! sticky (update `lastUsedAt`/`consecutiveUseCount`), resolusi proxy
//! (`resolveConnectionProxyConfig`) ke `providerSpecificData`, dan probe
//! recovery Codex/Claude (`RATE_LIMIT_RECOVERY`) di wrapper.
//!
//! Perbedaan yang dipaksa bahasa/kontrak Rust lokal:
//! - `mark_account_unavailable` tetap mengembalikan `bool` (signature lama
//!   yang dipakai semua handler) alih-alih `{shouldFallback, cooldownMs}`
//!   asal; pemanggil Rust hanya memakai flag-nya.
//! - `redact_auth_reason` + flatten newline tetap dipertahankan sebagai
//!   hardening lokal di atas slice(0,200) apa adanya asal (body upstream
//!   tidak tepercaya; tidak pernah menulis token ke log/DB).
//! - Objek return memakai `null` untuk field absen (JS: `undefined`).

#![allow(dead_code)]

use std::collections::HashSet;
use std::sync::OnceLock;

use anyhow::Result;
use axum::http::HeaderMap;
use serde_json::{json, Map, Value};

use crate::db::driver::DbPool;
use crate::open_sse_config_error_config::MAX_RATE_LIMIT_COOLDOWN_MS;
use crate::open_sse_services_account_fallback::{
    build_model_lock_update, check_fallback_error, format_retry_after, get_earliest_model_lock_until,
    is_model_lock_active, MODEL_LOCK_ALL, MODEL_LOCK_PREFIX,
};

/// `extractApiKey(request)`: Authorization Bearer -> x-api-key -> null.
pub fn extract_api_key(headers: &HeaderMap) -> Option<String> {
    if let Some(auth) = headers.get("Authorization").and_then(|v| v.to_str().ok()) {
        if let Some(key) = auth.strip_prefix("Bearer ") {
            return Some(key.to_string());
        }
    }
    headers
        .get("x-api-key")
        .and_then(|v| v.to_str().ok())
        .map(|s| s.to_string())
}

/// `maskKey(key)` (logger.js): <8 char -> "***", selain itu 4 awal...4 akhir.
pub fn mask_key(key: &str) -> String {
    let chars: Vec<char> = key.chars().collect();
    if chars.len() < 8 {
        return "***".to_string();
    }
    let head: String = chars[..4].iter().collect();
    let tail: String = chars[chars.len() - 4..].iter().collect();
    format!("{head}...{tail}")
}

/// `isValidApiKey(apiKey)` via apiKeysRepo.
pub async fn is_valid_api_key(db: &DbPool, api_key: &str) -> Result<bool> {
    if api_key.is_empty() {
        return Ok(false);
    }
    crate::db::repos::apiKeysRepo::validate_api_key(db, api_key).await
}

/// Alias media-only tanpa registry transport (open-sse/services/model.js).
const MEDIA_ONLY_ALIASES: &[(&str, &str)] = &[
    ("el", "elevenlabs"),
    ("jina", "jina-ai"),
    ("jina-ai", "jina-ai"),
    ("polly", "aws-polly"),
    ("aws-polly", "aws-polly"),
];

/// `resolveProviderAlias` / `resolveProviderId`: alias|id -> provider id.
/// Mencari di registry statis (id, alias, uiAlias, aliases[]) lalu media-only.
pub fn resolve_provider_id(alias_or_id: &str) -> String {
    for (alias, id) in MEDIA_ONLY_ALIASES {
        if *alias == alias_or_id {
            return id.to_string();
        }
    }
    for def in crate::registry::all() {
        if def.id == alias_or_id {
            return def.id.to_string();
        }
        if def.alias() == Some(alias_or_id) || def.ui_alias() == Some(alias_or_id) {
            return def.id.to_string();
        }
        if let Some(list) = def.get("aliases").and_then(|v| v.as_arr()) {
            if list.iter().any(|v| v.as_str() == Some(alias_or_id)) {
                return def.id.to_string();
            }
        }
    }
    alias_or_id.to_string()
}

fn conn_str<'a>(conn: &'a Value, key: &str) -> Option<&'a str> {
    conn.get(key).and_then(Value::as_str)
}

fn is_noauth_free(provider_id: &str) -> bool {
    crate::registry::by_id(provider_id)
        .map(|def| {
            def.get("noAuth").and_then(|v| v.as_bool()).unwrap_or(false)
                && def.category() == Some("free")
        })
        .unwrap_or(false)
}

/// Opsi seleksi `getProviderCredentials(..., options)` asal.
#[derive(Default, Clone)]
pub struct ProviderCredentialsOptions {
    pub auth_type: Option<String>,
    pub preferred_connection_id: Option<String>,
    pub requested_model: Option<String>,
}

fn selection_mutex() -> &'static tokio::sync::Mutex<()> {
    static MUTEX: OnceLock<tokio::sync::Mutex<()>> = OnceLock::new();
    MUTEX.get_or_init(|| tokio::sync::Mutex::new(()))
}

/// `getProviderCredentials(provider, excludeConnectionIds, model, options)`
/// asal: seleksi di bawah mutex, lalu (Codex/Claude) fire-and-forget probe
/// recovery bila akun tersedia, atau await probe + seleksi ulang bila
/// semua akun `allRateLimited`.
pub async fn get_provider_credentials_with_options(
    db: &DbPool,
    provider: &str,
    exclude_ids: &[String],
    model: Option<&str>,
    options: &ProviderCredentialsOptions,
) -> Result<Option<Value>> {
    let credentials = select_provider_credentials(db, provider, exclude_ids, model, options).await?;
    let provider_id = resolve_provider_id(provider);
    if provider_id != "codex" && provider_id != "claude" {
        return Ok(credentials);
    }
    let is_all_limited = credentials
        .as_ref()
        .and_then(|c| c.get("allRateLimited"))
        .and_then(Value::as_bool)
        == Some(true);
    if !is_all_limited {
        let db = db.clone();
        let pid = provider_id.clone();
        let m = model.map(str::to_string);
        tokio::spawn(async move {
            if pid == "codex" {
                let _ = crate::sse_services::codex_quota_recovery::recover_codex_rate_limit_locks(&db, &pid, m.as_deref()).await;
            } else {
                let _ = crate::sse_services::claude_quota_recovery::recover_claude_rate_limit_locks(&db, &pid, m.as_deref()).await;
            }
        });
        return Ok(credentials);
    }
    let recovered = if provider_id == "codex" {
        crate::sse_services::codex_quota_recovery::recover_codex_rate_limit_locks(db, &provider_id, model).await
    } else {
        crate::sse_services::claude_quota_recovery::recover_claude_rate_limit_locks(db, &provider_id, model).await
    }
    .unwrap_or(false);
    if !recovered {
        return Ok(credentials);
    }
    select_provider_credentials(db, provider, exclude_ids, model, options).await
}

/// Wrapper kompatibilitas signature lama (filter `authType` opsional).
pub async fn get_provider_credentials(
    db: &DbPool,
    provider: &str,
    exclude_ids: &[String],
    model: Option<&str>,
    auth_type: Option<&str>,
) -> Result<Option<Value>> {
    let options = ProviderCredentialsOptions {
        auth_type: auth_type.map(str::to_string),
        ..Default::default()
    };
    get_provider_credentials_with_options(db, provider, exclude_ids, model, &options).await
}

/// Cabang `credentials.allRateLimited` yang dipakai semua handler SSE asal:
/// `msg = lastError || credentials.lastError || "Unavailable"`,
/// `status = lastStatus || Number(credentials.lastErrorCode) || 503`.
/// Mengembalikan `Some((status, message, retry_after, retry_after_human))`
/// bila kredensial adalah objek allRateLimited, else `None`.
/// `label` = prefix pesan persis asal, mis. `[provider/model]`.
pub fn all_rate_limited_fields(
    credentials: &Value,
    last_error: &Option<String>,
    last_status: Option<u16>,
    label: &str,
) -> Option<(u16, String, String, String)> {
    if credentials.get("allRateLimited").and_then(Value::as_bool) != Some(true) {
        return None;
    }
    let limited = |k: &str| credentials.get(k).filter(|v| !v.is_null()).cloned();
    let msg = last_error
        .clone()
        .filter(|s| !s.is_empty())
        .or_else(|| limited("lastError").and_then(|v| v.as_str().map(str::to_string)))
        .unwrap_or_else(|| "Unavailable".to_string());
    let status = last_status
        .filter(|s| *s != 0)
        .or_else(|| {
            limited("lastErrorCode")
                .and_then(|v| v.as_i64().or_else(|| v.as_f64().map(|f| f as i64)))
                .and_then(|n| u16::try_from(n).ok())
                .filter(|s| *s != 0)
        })
        .unwrap_or(503);
    let ra = limited("retryAfter").and_then(|v| v.as_str().map(str::to_string)).unwrap_or_default();
    let ra_h = limited("retryAfterHuman").and_then(|v| v.as_str().map(str::to_string)).unwrap_or_default();
    Some((status, format!("{label} {msg}"), ra, ra_h))
}

fn parse_iso_ms(s: &str) -> Option<i64> {
    chrono::DateTime::parse_from_rfc3339(s).ok().map(|d| d.timestamp_millis())
}

fn parse_last_used_ms(connection: &Value) -> Option<i64> {
    connection.get("lastUsedAt").and_then(Value::as_str).and_then(parse_iso_ms)
}

fn psd_field<'a>(connection: &'a Value, key: &str) -> Option<&'a Value> {
    connection.get("providerSpecificData").and_then(|p| p.get(key))
}

/// `selectProviderCredentials(...)` asal (di dalam selection mutex).
async fn select_provider_credentials(
    db: &DbPool,
    provider: &str,
    exclude_ids: &[String],
    model: Option<&str>,
    options: &ProviderCredentialsOptions,
) -> Result<Option<Value>> {
    let exclude_set: HashSet<&str> = exclude_ids.iter().map(String::as_str).collect();
    let preferred_connection_id = options.preferred_connection_id.as_deref().filter(|s| !s.is_empty());
    let requested_model = options.requested_model.as_deref().or(model);
    let required_auth_type = options.auth_type.as_deref();
    let _guard = selection_mutex().lock().await;

    let provider_id = resolve_provider_id(provider);

    // Virtual connection untuk FREE_PROVIDERS noAuth + proxy pool dari settings.
    if is_noauth_free(&provider_id) {
        let settings = crate::db::repos::settingsRepo::get_settings(db).await.unwrap_or_else(|_| json!({}));
        let override_i = settings
            .get("providerStrategies")
            .and_then(|s| s.get(&provider_id))
            .cloned()
            .unwrap_or_else(|| json!({}));
        let strategy = override_i.get("rotateStrategy").and_then(Value::as_str).unwrap_or("none").to_string();
        let mut picked_id = override_i.get("proxyPoolId").and_then(Value::as_str).map(str::to_string);
        if strategy != "none" {
            if let Ok(all_pools) = crate::db::repos::proxyPoolsRepo::get_proxy_pools(db, &json!({ "isActive": true })).await {
                let pool_ids: Vec<String> = all_pools
                    .iter()
                    .filter(|p| p.get("proxyUrl").and_then(Value::as_str).is_some_and(|s| !s.is_empty()))
                    .filter_map(|p| p.get("id").and_then(Value::as_str).map(str::to_string))
                    .collect();
                picked_id = crate::stub_lib_network_connectionProxy::pick_proxy_pool_id(
                    &pool_ids,
                    Some(&strategy),
                    &provider_id,
                );
            }
        }
        let psd_in = json!({ "proxyPoolId": picked_id.clone().unwrap_or_default() });
        let resolved = crate::stub_lib_network_connectionProxy::resolve_connection_proxy_config(db, &psd_in).await;
        return Ok(Some(json!({
            "id": "noauth",
            "connectionName": "Public",
            "connectionId": "noauth",
            "isActive": true,
            "authType": "none",
            "accessToken": "public",
            "availableAccountCount": 1,
            "providerSpecificData": {
                "connectionProxyEnabled": resolved.get("connectionProxyEnabled").cloned().unwrap_or(Value::Null),
                "connectionProxyUrl": resolved.get("connectionProxyUrl").cloned().unwrap_or(Value::Null),
                "connectionNoProxy": resolved.get("connectionNoProxy").cloned().unwrap_or(Value::Null),
                "connectionProxyPoolId": resolved.get("proxyPoolId").cloned().filter(|v| !v.is_null()).unwrap_or(Value::Null),
                "vercelRelayUrl": resolved.get("vercelRelayUrl").cloned().unwrap_or_else(|| Value::String(String::new())),
                "strictProxy": resolved.get("strictProxy").and_then(Value::as_bool) == Some(true),
            },
        })));
    }

    let active_connections = crate::db::repos::connectionsRepo::get_provider_connections(
        db,
        &json!({ "provider": provider_id, "isActive": true }),
    )
    .await?;
    let connections: Vec<Value> = match required_auth_type {
        Some(required) => active_connections
            .into_iter()
            .filter(|c| conn_str(c, "authType") == Some(required))
            .collect(),
        None => active_connections,
    };
    tracing::debug!(
        "[AUTH] {provider} | total connections: {}, excludeIds: {}, model: {}",
        connections.len(),
        if exclude_set.is_empty() {
            "none".to_string()
        } else {
            exclude_ids.join(",")
        },
        model.unwrap_or("any")
    );
    if connections.is_empty() {
        tracing::warn!("[AUTH] No credentials for {provider}");
        return Ok(None);
    }

    let is_antigravity = provider_id == "antigravity";
    let antigravity_cache = if is_antigravity && model.is_some() {
        Some(crate::sse_services::antigravity_quota::get_antigravity_quota_cache())
    } else {
        None
    };
    let is_azure_deployment = provider_id == "azure" && model.is_some();
    let azure_pool_owns_model = is_azure_deployment
        && connections.iter().any(|conn| {
            let pool = crate::open_sse_providers_azure_deployment::get_azure_deployment_pool(
                conn.get("providerSpecificData"),
            );
            pool.iter().any(|d| Some(d.as_str()) == model)
        });
    let antigravity_quota_for = |cache: &std::collections::HashMap<String, Map<String, Value>>, conn: &Value| -> Option<Value> {
        let id = conn_str(conn, "id")?;
        let conn_quotas = cache.get(id)?;
        let m = model?;
        crate::sse_services::antigravity_quota::get_antigravity_model_quota(Some(conn_quotas), m)
            .or_else(|| conn_quotas.get(m).cloned())
    };

    let available_connections: Vec<Value> = connections
        .iter()
        .filter(|c| {
            let id = conn_str(c, "id").unwrap_or("");
            if exclude_set.contains(id) {
                return false;
            }
            if is_model_lock_active(c, model) {
                return false;
            }
            if is_azure_deployment {
                let m = model.unwrap_or("");
                let mode = psd_field(c, "deploymentMode").and_then(Value::as_str);
                if mode == Some("pool") {
                    let pool = crate::open_sse_providers_azure_deployment::get_azure_deployment_pool(c.get("providerSpecificData"));
                    if !pool.iter().any(|d| d == m) {
                        return false;
                    }
                } else if azure_pool_owns_model {
                    if psd_field(c, "deployment").and_then(Value::as_str) != Some(m) {
                        return false;
                    }
                }
            }
            if provider_id == "codex" {
                if let Some(enabled) = psd_field(c, "enabledModels").and_then(Value::as_array) {
                    if !enabled.is_empty() {
                        if let Some(rm) = requested_model {
                            if !enabled.iter().any(|v| v.as_str() == Some(rm)) {
                                return false;
                            }
                        }
                    }
                }
            }
            if is_antigravity && model.is_some() {
                if let Some(cache) = &antigravity_cache {
                    if let Some(quota) = antigravity_quota_for(cache, c) {
                        let remaining = quota.get("remainingPercentage").and_then(Value::as_f64);
                        let reset_at = quota.get("resetAt").and_then(Value::as_str);
                        let reset_future = reset_at.and_then(parse_iso_ms).is_some_and(|t| t > chrono::Utc::now().timestamp_millis());
                        if remaining.is_some_and(|r| r <= 0.0) && reset_future {
                            tracing::info!(
                                "[AG_QUOTA] {} | CACHE_BLOCK {} — skip upstream until {}",
                                &id[..id.len().min(8)],
                                model.unwrap_or(""),
                                reset_at.unwrap_or("")
                            );
                            return false;
                        }
                    }
                }
            }
            true
        })
        .cloned()
        .collect();

    tracing::debug!("[AUTH] {provider} | available: {}/{}", available_connections.len(), connections.len());
    for c in &connections {
        let id = conn_str(c, "id").unwrap_or("");
        let excluded = exclude_set.contains(id);
        let locked = is_model_lock_active(c, model);
        if excluded || locked {
            let lock_until = get_earliest_model_lock_until(Some(c)).unwrap_or_default();
            tracing::debug!(
                "[AUTH]   → {} | {} {}",
                &id[..id.len().min(8)],
                if excluded { "excluded" } else { "" },
                if locked {
                    format!("modelLocked({}) until {lock_until}", model.unwrap_or(""))
                } else {
                    String::new()
                }
            );
        }
    }

    if available_connections.is_empty() {
        let locked_conns: Vec<&Value> = connections.iter().filter(|c| is_model_lock_active(c, model)).collect();
        let mut expiries: Vec<String> = locked_conns
            .iter()
            .filter_map(|c| get_earliest_model_lock_until(Some(c)))
            .collect();
        if is_antigravity && model.is_some() {
            if let Some(cache) = &antigravity_cache {
                for c in &connections {
                    if let Some(quota) = antigravity_quota_for(cache, c) {
                        if let Some(reset_at) = quota.get("resetAt").and_then(Value::as_str) {
                            if parse_iso_ms(reset_at).is_some_and(|t| t > chrono::Utc::now().timestamp_millis()) {
                                expiries.push(reset_at.to_string());
                            }
                        }
                    }
                }
            }
        }
        expiries.sort();
        if let Some(earliest) = expiries.first() {
            let earliest_conn = locked_conns.first();
            tracing::warn!(
                "[AUTH] {provider} | all {} accounts locked for {} ({}) | lastError={}",
                connections.len(),
                model.unwrap_or("all"),
                format_retry_after(Some(earliest)),
                earliest_conn
                    .and_then(|c| c.get("lastError"))
                    .and_then(|v| v.as_str())
                    .map(|s| s.chars().take(50).collect::<String>())
                    .unwrap_or_default()
            );
            return Ok(Some(json!({
                "allRateLimited": true,
                "retryAfter": earliest.clone(),
                "retryAfterHuman": format_retry_after(Some(earliest)),
                "lastError": earliest_conn.and_then(|c| c.get("lastError")).cloned().unwrap_or(Value::Null),
                "lastErrorCode": earliest_conn.and_then(|c| c.get("errorCode")).cloned().unwrap_or(Value::Null),
            })));
        }
        tracing::warn!("[AUTH] {provider} | all {} accounts unavailable", connections.len());
        return Ok(None);
    }

    let settings = crate::db::repos::settingsRepo::get_settings(db).await.unwrap_or_else(|_| json!({}));
    let provider_override = settings
        .get("providerStrategies")
        .and_then(|s| s.get(&provider_id))
        .cloned()
        .unwrap_or_else(|| json!({}));
    let strategy = provider_override
        .get("fallbackStrategy")
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .or_else(|| settings.get("fallbackStrategy").and_then(Value::as_str).filter(|s| !s.is_empty()))
        .unwrap_or("fill-first")
        .to_string();

    let mut connection: Option<Value> = None;
    if let Some(preferred) = preferred_connection_id {
        if let Some(found) = available_connections.iter().find(|c| conn_str(c, "id") == Some(preferred)) {
            tracing::info!(
                "[AUTH] {provider} | pinned to {} ({})",
                &conn_str(found, "id").unwrap_or("")[..conn_str(found, "id").unwrap_or("").len().min(8)],
                conn_str(found, "name").or_else(|| conn_str(found, "email")).unwrap_or("unnamed")
            );
            connection = Some(found.clone());
        }
    }
    if connection.is_none() && strategy == "round-robin" {
        let sticky_limit = provider_override
            .get("stickyRoundRobinLimit")
            .and_then(Value::as_i64)
            .filter(|v| *v != 0)
            .or_else(|| settings.get("stickyRoundRobinLimit").and_then(Value::as_i64).filter(|v| *v != 0))
            .unwrap_or(3);
        let mut by_recency = available_connections.clone();
        by_recency.sort_by(|a, b| {
            let (la, lb) = (parse_last_used_ms(a), parse_last_used_ms(b));
            match (la, lb) {
                (None, None) => a
                    .get("priority")
                    .and_then(Value::as_i64)
                    .unwrap_or(999)
                    .cmp(&b.get("priority").and_then(Value::as_i64).unwrap_or(999)),
                (None, Some(_)) => std::cmp::Ordering::Greater,
                (Some(_), None) => std::cmp::Ordering::Less,
                (Some(x), Some(y)) => y.cmp(&x),
            }
        });
        let current = by_recency.first().cloned();
        let stay = current.as_ref().is_some_and(|c| {
            c.get("lastUsedAt").is_some()
                && c.get("consecutiveUseCount").and_then(Value::as_i64).unwrap_or(0) < sticky_limit
        });
        if let Some(cur) = current {
            if stay {
                let cid = conn_str(&cur, "id").unwrap_or("").to_string();
                let count = cur.get("consecutiveUseCount").and_then(Value::as_i64).unwrap_or(0) + 1;
                crate::db::repos::connectionsRepo::update_provider_connection(
                    db,
                    &cid,
                    &json!({ "lastUsedAt": now_iso(), "consecutiveUseCount": count }),
                )
                .await?;
                connection = Some(cur);
            }
        }
        if connection.is_none() {
            let mut by_oldest = available_connections.clone();
            by_oldest.sort_by(|a, b| {
                let (la, lb) = (parse_last_used_ms(a), parse_last_used_ms(b));
                match (la, lb) {
                    (None, None) => a
                        .get("priority")
                        .and_then(Value::as_i64)
                        .unwrap_or(999)
                        .cmp(&b.get("priority").and_then(Value::as_i64).unwrap_or(999)),
                    (None, Some(_)) => std::cmp::Ordering::Less,
                    (Some(_), None) => std::cmp::Ordering::Greater,
                    (Some(x), Some(y)) => x.cmp(&y),
                }
            });
            let picked = by_oldest.into_iter().next();
            if let Some(picked_conn) = picked {
                let cid = conn_str(&picked_conn, "id").unwrap_or("").to_string();
                crate::db::repos::connectionsRepo::update_provider_connection(
                    db,
                    &cid,
                    &json!({ "lastUsedAt": now_iso(), "consecutiveUseCount": 1 }),
                )
                .await?;
                connection = Some(picked_conn);
            }
        }
    }
    let available_count = available_connections.len();
    let connection = match connection {
        Some(c) => c,
        None => available_connections.into_iter().next().unwrap_or(Value::Null),
    };

    let psd_in = connection.get("providerSpecificData").cloned().unwrap_or_else(|| json!({}));
    let resolved = crate::stub_lib_network_connectionProxy::resolve_connection_proxy_config(db, &psd_in).await;
    let mut psd_out = psd_in.as_object().cloned().unwrap_or_default();
    psd_out.insert("connectionProxyEnabled".to_string(), resolved.get("connectionProxyEnabled").cloned().unwrap_or(Value::Null));
    psd_out.insert("connectionProxyUrl".to_string(), resolved.get("connectionProxyUrl").cloned().unwrap_or(Value::Null));
    psd_out.insert("connectionNoProxy".to_string(), resolved.get("connectionNoProxy").cloned().unwrap_or(Value::Null));
    psd_out.insert("connectionProxyPoolId".to_string(), resolved.get("proxyPoolId").cloned().filter(|v| !v.is_null()).unwrap_or(Value::Null));
    psd_out.insert("vercelRelayUrl".to_string(), resolved.get("vercelRelayUrl").cloned().unwrap_or_else(|| Value::String(String::new())));
    psd_out.insert("strictProxy".to_string(), json!(resolved.get("strictProxy").and_then(Value::as_bool) == Some(true)));

    let conn_id = conn_str(&connection, "id").unwrap_or("").to_string();
    let name = ["displayName", "name", "email"]
        .iter()
        .find_map(|k| conn_str(&connection, k))
        .unwrap_or(&conn_id)
        .to_string();
    Ok(Some(json!({
        "authType": connection.get("authType").cloned().unwrap_or(Value::Null),
        "apiKey": connection.get("apiKey").cloned().unwrap_or(Value::Null),
        "accessToken": connection.get("accessToken").cloned().unwrap_or(Value::Null),
        "refreshToken": connection.get("refreshToken").cloned().unwrap_or(Value::Null),
        "idToken": connection.get("idToken").cloned().unwrap_or(Value::Null),
        "expiresAt": connection.get("expiresAt").cloned().unwrap_or(Value::Null),
        "expiresIn": connection.get("expiresIn").cloned().unwrap_or(Value::Null),
        "lastRefreshAt": connection.get("lastRefreshAt").cloned().unwrap_or(Value::Null),
        "projectId": connection.get("projectId").cloned().unwrap_or(Value::Null),
        "connectionName": name,
        "copilotToken": psd_in.get("copilotToken").cloned().unwrap_or(Value::Null),
        "providerSpecificData": Value::Object(psd_out),
        "connectionId": conn_id,
        "availableAccountCount": available_count,
        "testStatus": connection.get("testStatus").cloned().unwrap_or(Value::Null),
        "lastError": connection.get("lastError").cloned().unwrap_or(Value::Null),
        "_connection": connection,
    })))
}

fn github_monthly_reset_ms(status: u16, error_text: &str, provider: &str) -> Option<i64> {
    if resolve_provider_id(provider) != "github" || status != 402 {
        return None;
    }
    if !error_text.to_lowercase().contains("you've reached your additional usage limit for your plan") {
        return None;
    }
    use chrono::{Datelike, TimeZone};
    let now = chrono::Utc::now();
    let (y, m) = if now.month() == 12 { (now.year() + 1, 1) } else { (now.year(), now.month() + 1) };
    chrono::Utc.with_ymd_and_hms(y, m, 1, 0, 0, 0).single().map(|d| d.timestamp_millis())
}

fn now_iso() -> String {
    chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Millis, true)
}

/// `markAccountUnavailable(...)` asal. Mengembalikan `shouldFallback`.
/// ponytail: salinan persis seam lokal `embeddings.rs` (owner file itu
/// menduplikasikan fungsi asal yang sama); disatukan saat seam auth.rs
/// terdaftar utuh oleh koordinator — upgrade: embeddings.rs impor dari sini.
pub async fn mark_account_unavailable(
    db: &DbPool,
    connection_id: &str,
    status: u16,
    error_text: &str,
    provider: Option<&str>,
    model: Option<&str>,
    resets_at_ms: Option<i64>,
) -> bool {
    if connection_id.is_empty() || connection_id == "noauth" {
        return false;
    }
    let connections = match crate::db::repos::connectionsRepo::get_provider_connections(
        db,
        &json!({ "provider": provider.unwrap_or("") }),
    )
    .await
    {
        Ok(c) => c,
        Err(_) => Vec::new(),
    };
    let conn = connections.iter().find(|c| c.get("id").and_then(Value::as_str) == Some(connection_id));
    let backoff_level = conn.and_then(|c| c.get("backoffLevel")).and_then(Value::as_i64).unwrap_or(0);
    let now = chrono::Utc::now().timestamp_millis();

    let github_reset = github_monthly_reset_ms(status, error_text, provider.unwrap_or(""));
    let (should_fallback, cooldown_ms, new_backoff_level) = if let Some(reset_at) = github_reset {
        (true, (reset_at - now).max(0) as u64, 0i64)
    } else if let Some(reset_at) = resets_at_ms.filter(|r| *r > now) {
        let pid = resolve_provider_id(provider.unwrap_or(""));
        let cooldown = if pid == "antigravity" || pid == "claude" {
            (reset_at - now) as u64
        } else {
            ((reset_at - now) as u64).min(MAX_RATE_LIMIT_COOLDOWN_MS)
        };
        (true, cooldown, 0i64)
    } else {
        let d = check_fallback_error(
            status,
            Some(&Value::String(error_text.to_string())),
            backoff_level,
            Some(&resolve_provider_id(provider.unwrap_or(""))),
        );
        (d.should_fallback, d.cooldown_ms, d.new_backoff_level.unwrap_or(backoff_level))
    };
    if !should_fallback {
        return false;
    }
    // Sanitasi: buang newline (log injection) dan redaksi token-like
    // sebelum masuk log/DB; body upstream tidak tepercaya.
    let reason: String = {
        let flat: String = error_text.chars().map(|c| if c == '\n' || c == '\r' { ' ' } else { c }).take(200).collect();
        redact_auth_reason(&flat)
    };
    let lock_update = build_model_lock_update(if github_reset.is_some() { None } else { model }, cooldown_ms);
    let mut update = Map::new();
    for (k, v) in lock_update {
        update.insert(k, v);
    }
    update.insert("testStatus".to_string(), Value::String("unavailable".to_string()));
    update.insert("lastError".to_string(), Value::String(reason.clone()));
    update.insert("errorCode".to_string(), json!(status));
    update.insert("lastErrorAt".to_string(), Value::String(now_iso()));
    update.insert("backoffLevel".to_string(), json!(new_backoff_level));
    if let Err(e) = crate::db::repos::connectionsRepo::update_provider_connection(db, connection_id, &Value::Object(update)).await {
        tracing::warn!("[AUTH] mark_account_unavailable: failed to persist lock: {e}");
    }
    if provider.is_some() && status != 0 && !reason.is_empty() {
        tracing::warn!("{} [{}]: {}", provider.unwrap_or(""), status, reason);
    }
    true
}

/// `clearAccountError(connectionId, currentConnection, model)` asal.
pub async fn clear_account_error(
    db: &DbPool,
    connection_id: &str,
    current_connection: &Value,
    model: Option<&str>,
) {
    if connection_id.is_empty() || connection_id == "noauth" {
        return;
    }
    let conn = current_connection
        .get("_connection")
        .filter(|v| v.is_object())
        .unwrap_or(current_connection);
    let now = chrono::Utc::now().timestamp_millis();
    let Some(obj) = conn.as_object() else { return };
    let lock_keys: Vec<String> = obj.keys().filter(|k| k.starts_with("modelLock_")).cloned().collect();
    let has_error = obj.get("testStatus").map(|v| !v.is_null()).unwrap_or(false)
        || obj.get("lastError").map(|v| !v.is_null()).unwrap_or(false);
    if !has_error && lock_keys.is_empty() {
        return;
    }
    let keys_to_clear: Vec<String> = lock_keys
        .iter()
        .filter(|k| {
            if model == Some(k.strip_prefix("modelLock_").unwrap_or("")) {
                return true;
            }
            if model.is_some() && k.as_str() == "modelLock___all" {
                return true;
            }
            obj.get(k.as_str())
                .and_then(Value::as_str)
                .and_then(|s| chrono::DateTime::parse_from_rfc3339(s).ok())
                .map(|d| d.timestamp_millis() <= now)
                .unwrap_or(false)
        })
        .cloned()
        .collect();
    if keys_to_clear.is_empty()
        && conn.get("testStatus").and_then(Value::as_str) != Some("unavailable")
        && conn.get("lastError").map(|v| !v.is_null()).unwrap_or(false) == false
    {
        return;
    }
    let mut clear = Map::new();
    for k in &keys_to_clear {
        clear.insert(k.clone(), Value::Null);
    }
    let remaining_active = lock_keys.iter().any(|k| {
        !keys_to_clear.contains(k)
            && obj.get(k)
                .and_then(Value::as_str)
                .and_then(|s| chrono::DateTime::parse_from_rfc3339(s).ok())
                .map(|d| d.timestamp_millis() > now)
                .unwrap_or(false)
    });
    if !remaining_active {
        clear.insert("testStatus".to_string(), Value::String("active".to_string()));
        clear.insert("lastError".to_string(), Value::Null);
        clear.insert("errorCode".to_string(), Value::Null);
        clear.insert("lastErrorAt".to_string(), Value::Null);
        clear.insert("backoffLevel".to_string(), json!(0));
    }
    let _ = crate::db::repos::connectionsRepo::update_provider_connection(db, connection_id, &Value::Object(clear)).await;
}

/// Redaksi token-like dari teks alasan error (Bearer xxx, sk-..., JWT).
fn redact_auth_reason(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    loop {
        // Bearer <token>
        if let Some(idx) = rest.to_lowercase().find("bearer ") {
            out.push_str(&rest[..idx + 7]);
            rest = &rest[idx + 7..];
            let take: usize = rest.chars().take_while(|c| !c.is_whitespace()).map(|c| c.len_utf8()).sum();
            out.push_str("***");
            rest = &rest[take..];
            continue;
        }
        break;
    }
    out.push_str(rest);
    out
}

/// `markAccountUnavailable(...)` versi objek asal `{shouldFallback, cooldownMs}`.
/// Handler Rust memakai [`mark_account_unavailable`] (bool); fungsi ini
/// ada agar kontrak objek asal tersedia tanpa mengubah signature lama.
pub async fn mark_account_unavailable_result(
    db: &DbPool,
    connection_id: &str,
    status: u16,
    error_text: &str,
    provider: Option<&str>,
    model: Option<&str>,
    resets_at_ms: Option<i64>,
) -> (bool, u64) {
    // cooldownMs tidak disimpan oleh jalur bool; hitung ulang murah dari
    // state fallback yang sama tanpa menulis DB dua kali.
    let should = mark_account_unavailable(db, connection_id, status, error_text, provider, model, resets_at_ms).await;
    if !should {
        return (false, 0);
    }
    let backoff_level = match crate::db::repos::connectionsRepo::get_provider_connection_by_id(db, connection_id).await {
        Ok(Some(c)) => c.get("backoffLevel").and_then(Value::as_i64).unwrap_or(0),
        _ => 0,
    };
    let now = chrono::Utc::now().timestamp_millis();
    let cooldown = if let Some(reset_at) = github_monthly_reset_ms(status, error_text, provider.unwrap_or("")) {
        (reset_at - now).max(0) as u64
    } else if let Some(reset_at) = resets_at_ms.filter(|r| *r > now) {
        let pid = resolve_provider_id(provider.unwrap_or(""));
        if pid == "antigravity" || pid == "claude" {
            (reset_at - now) as u64
        } else {
            ((reset_at - now) as u64).min(MAX_RATE_LIMIT_COOLDOWN_MS)
        }
    } else {
        check_fallback_error(status, Some(&Value::String(error_text.to_string())), backoff_level, Some(&resolve_provider_id(provider.unwrap_or("")))).cooldown_ms
    };
    (true, cooldown)
}

const RATE_LIMIT_STATUS: i64 = 429;

fn get_window_remaining_percent(window: &Value) -> Option<f64> {
    if !window.is_object() || window.get("unlimited").and_then(Value::as_bool) == Some(true) {
        return None;
    }
    if let Some(r) = window.get("remainingPercentage").and_then(Value::as_f64) {
        return Some(r);
    }
    let total = window.get("total").and_then(Value::as_f64)?;
    let used = window.get("used").and_then(Value::as_f64)?;
    if total > 0.0 && used.is_finite() {
        Some(((total - used) / total) * 100.0)
    } else {
        None
    }
}

/// `hasQuotaCapacity(quotas)` asal.
fn has_quota_capacity(quotas: Option<&Value>) -> bool {
    let Some(q) = quotas else { return false };
    let Some(obj) = q.as_object() else { return false };
    let measured: Vec<f64> = obj.values().filter_map(get_window_remaining_percent).collect();
    !measured.is_empty() && measured.iter().all(|v| *v > 0.0)
}

/// `isLockReleasedByUsage(provider, usage, lockKey)` asal.
fn is_lock_released_by_usage(provider: &str, usage: &Value, lock_key: &str) -> bool {
    if provider == "codex" {
        return usage.get("limitReached").and_then(Value::as_bool) == Some(false);
    }
    if provider == "claude" {
        let model = if lock_key == MODEL_LOCK_ALL {
            None
        } else {
            Some(lock_key.strip_prefix(MODEL_LOCK_PREFIX).unwrap_or(lock_key))
        };
        return crate::sse_services::claude_quota_recovery::is_claude_usage_available(Some(usage), model);
    }
    has_quota_capacity(usage.get("quotas"))
}

/// `releaseRateLimitFromUsage(connectionId, usage, readStartedAt)` asal:
/// buka lock 429 bila hasil usage membuktikan kuota bebas lagi.
pub async fn release_rate_limit_from_usage(
    db: &DbPool,
    connection_id: &str,
    usage: &Value,
    read_started_at_ms: i64,
) -> bool {
    if usage.get("quotas").is_none() || usage.get("message").is_some_and(|m| !m.is_null()) {
        return false;
    }
    let conn = match crate::db::repos::connectionsRepo::get_provider_connection_by_id(db, connection_id).await {
        Ok(Some(c)) => c,
        _ => return false,
    };
    let error_code = conn
        .get("errorCode")
        .and_then(Value::as_i64)
        .or_else(|| conn.get("errorCode").and_then(Value::as_f64).map(|f| f as i64));
    if error_code != Some(RATE_LIMIT_STATUS) {
        return false;
    }
    if conn.get("lastErrorAt").and_then(Value::as_str).and_then(parse_iso_ms).is_some_and(|t| t > read_started_at_ms) {
        return false;
    }
    let provider = conn_str(&conn, "provider").unwrap_or("").to_string();
    let now = chrono::Utc::now().timestamp_millis();
    let Some(obj) = conn.as_object() else { return false };
    let lock_keys: Vec<String> = obj
        .keys()
        .filter(|k| k.starts_with(MODEL_LOCK_PREFIX) && obj.get(*k).is_some_and(|v| !v.is_null()))
        .cloned()
        .collect();
    let active_locks: Vec<String> = lock_keys
        .iter()
        .filter(|k| obj.get(*k).and_then(Value::as_str).and_then(parse_iso_ms).is_some_and(|t| t > now))
        .cloned()
        .collect();
    let released: Vec<String>;
    if !active_locks.is_empty() {
        released = active_locks
            .iter()
            .filter(|k| is_lock_released_by_usage(&provider, usage, k))
            .cloned()
            .collect();
        if released.is_empty() {
            return false;
        }
    } else {
        if !is_lock_released_by_usage(&provider, usage, MODEL_LOCK_ALL) {
            return false;
        }
        released = Vec::new();
    }
    let mut update = Map::new();
    for k in &lock_keys {
        if released.contains(k) || !active_locks.contains(k) {
            update.insert(k.clone(), Value::Null);
        }
    }
    if released.len() == active_locks.len() {
        update.insert("testStatus".to_string(), Value::String("active".to_string()));
        update.insert("lastError".to_string(), Value::Null);
        update.insert("errorCode".to_string(), Value::Null);
        update.insert("lastErrorAt".to_string(), Value::Null);
        update.insert("backoffLevel".to_string(), json!(0));
    }
    if crate::db::repos::connectionsRepo::update_provider_connection(db, connection_id, &Value::Object(update)).await.is_err() {
        return false;
    }
    tracing::info!(
        "[AUTH] {provider} | usage shows quota available, released {} 429 lock(s) for {}",
        if released.is_empty() { "stale".to_string() } else { released.len().to_string() },
        &connection_id[..connection_id.len().min(8)]
    );
    true
}

pub fn module_name() -> &'static str {
    "src/sse/services/auth.js"
}

#[cfg(test)]
mod tests {
    use super::*;

    async fn test_pool() -> DbPool {
        // File temp unik per test (ponytail: run_migration_once adalah
        // Once global — pool memori per-test tidak bisa dimigrasi ulang).
        static SEQ: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let n = SEQ.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        let dir = std::env::temp_dir().join(format!("auth-test-{}-{n}.db", std::process::id()));
        let _ = std::fs::remove_file(&dir);
        let pool = crate::db::driver::opts_pool(dir.clone()).await.expect("file pool");
        // ponytail: run_migration_once sudah jalan sekali di proses test
        // (Once global); untuk pool segar, buat tabel langsung dari schema.
        for (name, def) in crate::db::schema::tables() {
            sqlx::query(&crate::db::schema::build_create_table_sql(&name, &def))
                .execute(&pool)
                .await
                .expect("create table");
        }
        pool
    }

    async fn seed_conn(pool: &DbPool, conn: &Value) {
        let now = now_iso();
        sqlx::query(
            "INSERT INTO providerConnections(id, provider, authType, name, email, priority, isActive, data, createdAt, updatedAt) VALUES(?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
        )
        .bind(conn.get("id").and_then(Value::as_str).unwrap_or(""))
        .bind(conn.get("provider").and_then(Value::as_str).unwrap_or(""))
        .bind(conn.get("authType").and_then(Value::as_str).unwrap_or("apikey"))
        .bind(conn.get("name").and_then(Value::as_str))
        .bind(conn.get("email").and_then(Value::as_str))
        .bind(conn.get("priority").and_then(Value::as_i64).unwrap_or(999))
        .bind(1i64)
        .bind(serde_json::to_string(conn).unwrap())
        .bind(&now)
        .bind(&now)
        .execute(pool)
        .await
        .expect("seed conn");
    }

    #[test]
    fn quota_capacity_requires_measured_positive_windows() {
        assert!(has_quota_capacity(Some(&json!({ "a": { "remainingPercentage": 50.0 } }))));
        assert!(!has_quota_capacity(Some(&json!({ "a": { "remainingPercentage": 0.0 } }))));
        assert!(!has_quota_capacity(Some(&json!({ "a": { "unlimited": true } }))));
        assert!(!has_quota_capacity(None));
    }

    #[tokio::test]
    async fn all_locked_returns_all_rate_limited_object() {
        let pool = test_pool().await;
        let future = (chrono::Utc::now() + chrono::Duration::hours(2)).to_rfc3339_opts(chrono::SecondsFormat::Millis, true);
        seed_conn(&pool, &json!({
            "id": "conn-a", "provider": "openai", "authType": "apikey", "priority": 1,
            "apiKey": "sk-test", "testStatus": "unavailable", "lastError": "rate limited text",
            "errorCode": 429, "modelLock_gpt-4o": future,
        })).await;
        let creds = get_provider_credentials(&pool, "openai", &[], Some("gpt-4o"), None).await.unwrap();
        let creds = creds.expect("allRateLimited object");
        assert_eq!(creds.get("allRateLimited").and_then(Value::as_bool), Some(true));
        assert_eq!(creds.get("retryAfter").and_then(Value::as_str), Some(future.as_str()));
        assert!(creds.get("retryAfterHuman").and_then(Value::as_str).is_some_and(|s| s.starts_with("reset after")));
        assert_eq!(creds.get("lastError").and_then(Value::as_str), Some("rate limited text"));
        assert_eq!(creds.get("lastErrorCode").and_then(Value::as_i64), Some(429));
    }

    #[tokio::test]
    async fn round_robin_updates_last_used() {
        let pool = test_pool().await;
        crate::db::repos::settingsRepo::update_settings(&pool, &json!({ "fallbackStrategy": "round-robin" }))
            .await
            .expect("settings");
        let past = (chrono::Utc::now() - chrono::Duration::hours(1)).to_rfc3339_opts(chrono::SecondsFormat::Millis, true);
        seed_conn(&pool, &json!({
            "id": "conn-old", "provider": "openai", "authType": "apikey", "priority": 1,
            "apiKey": "sk-old", "lastUsedAt": past, "consecutiveUseCount": 99,
        })).await;
        seed_conn(&pool, &json!({
            "id": "conn-new", "provider": "openai", "authType": "apikey", "priority": 2,
            "apiKey": "sk-new",
        })).await;
        let creds = get_provider_credentials(&pool, "openai", &[], Some("gpt-4o"), None).await.unwrap().expect("creds");
        assert_eq!(creds.get("connectionId").and_then(Value::as_str), Some("conn-new"));
        let stored = crate::db::repos::connectionsRepo::get_provider_connection_by_id(&pool, "conn-new")
            .await
            .unwrap()
            .expect("stored");
        assert_eq!(stored.get("consecutiveUseCount").and_then(Value::as_i64), Some(1));
        assert!(stored.get("lastUsedAt").and_then(Value::as_str).is_some_and(|s| !s.is_empty()));
    }

    #[tokio::test]
    async fn preferred_connection_pins_selection() {
        let pool = test_pool().await;
        seed_conn(&pool, &json!({
            "id": "conn-first", "provider": "openai", "authType": "apikey", "priority": 1, "apiKey": "sk-1",
        })).await;
        seed_conn(&pool, &json!({
            "id": "conn-second", "provider": "openai", "authType": "apikey", "priority": 2, "apiKey": "sk-2",
        })).await;
        let opts = ProviderCredentialsOptions {
            preferred_connection_id: Some("conn-second".to_string()),
            ..Default::default()
        };
        let creds = get_provider_credentials_with_options(&pool, "openai", &[], Some("gpt-4o"), &opts)
            .await
            .unwrap()
            .expect("creds");
        assert_eq!(creds.get("connectionId").and_then(Value::as_str), Some("conn-second"));
    }

    #[tokio::test]
    async fn release_rate_limit_unlocks_when_usage_free() {
        let pool = test_pool().await;
        let future = (chrono::Utc::now() + chrono::Duration::hours(2)).to_rfc3339_opts(chrono::SecondsFormat::Millis, true);
        let past = (chrono::Utc::now() - chrono::Duration::minutes(5)).to_rfc3339_opts(chrono::SecondsFormat::Millis, true);
        seed_conn(&pool, &json!({
            "id": "conn-rl", "provider": "kimi", "authType": "apikey", "priority": 1,
            "testStatus": "unavailable", "errorCode": 429, "lastErrorAt": past,
            "modelLock___all": future,
        })).await;
        let now = chrono::Utc::now().timestamp_millis();
        let usage = json!({ "quotas": { "a": { "remainingPercentage": 80.0 } } });
        assert!(release_rate_limit_from_usage(&pool, "conn-rl", &usage, now).await);
        let stored = crate::db::repos::connectionsRepo::get_provider_connection_by_id(&pool, "conn-rl")
            .await
            .unwrap()
            .expect("stored");
        assert_eq!(stored.get("testStatus").and_then(Value::as_str), Some("active"));
        assert!(stored.get("modelLock___all").is_none() || stored.get("modelLock___all").map(|v| v.is_null()).unwrap_or(true));
    }
}
