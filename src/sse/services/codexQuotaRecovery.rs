//! Port dari 9router `src/sse/services/codexQuotaRecovery.js` — membuka
//! model-lock Codex yang sudah di-reset di luar 9router.
//! JS name mapping: recoverCodexRateLimitLocks -> recover_codex_rate_limit_locks.
//!
//! Seam DB: `&DbPool` ditambahkan ke signature (pola repo).
//!
//! ponytail: `refreshAndUpdateCredentials` (route `api/usage/[connectionId]`)
//! Token segar via `check_and_refresh_token` lokal sebelum probe.
//! Proxy: `resolveConnectionProxyConfig` nyata — `build_proxy_options` lokal
//! membaca field legacy `providerSpecificData` apa adanya.

#![allow(dead_code)]

use std::collections::HashMap;
use std::sync::Mutex;

use anyhow::Result;
use serde_json::{json, Value};

use crate::db::driver::DbPool;
use crate::db::repos::connectionsRepo;
use crate::open_sse_services_account_fallback::{build_clear_model_locks_update, is_model_lock_active};
use crate::open_sse_services_usage_codex::get_codex_usage;
use crate::open_sse_utils_proxy_fetch::ProxyOptions;
use crate::sse_services::token_refresh::check_and_refresh_token;

/// Probe maksimal satu kali per koneksi per 3 menit.
const PROBE_TTL_MS: i64 = 180_000;

static PROBE_TIMES: Mutex<Option<HashMap<String, i64>>> = Mutex::new(None);

fn now_ms() -> i64 {
    chrono::Utc::now().timestamp_millis()
}

fn probe_times() -> HashMap<String, i64> {
    PROBE_TIMES.lock().unwrap().clone().unwrap_or_default()
}

fn set_probe_time(id: &str, at: i64) {
    let mut guard = PROBE_TIMES.lock().unwrap();
    guard.get_or_insert_with(HashMap::new).insert(id.to_string(), at);
}

fn prune_probe_times(now: i64) {
    let mut guard = PROBE_TIMES.lock().unwrap();
    if let Some(map) = guard.as_mut() {
        map.retain(|_, probed_at| now - *probed_at < PROBE_TTL_MS);
    }
}

/// `buildProxyOptions(config)` asal.
fn build_proxy_options(config: &Value) -> ProxyOptions {
    let enabled = config.get("connectionProxyEnabled").and_then(Value::as_bool) == Some(true);
    let mut opts = ProxyOptions::from_json(Some(
        &json!({
            "connectionProxyEnabled": enabled,
            "connectionProxyUrl": config.get("connectionProxyUrl").cloned().unwrap_or(Value::Null),
            "connectionNoProxy": config.get("connectionNoProxy").cloned().unwrap_or(Value::Null),
            "vercelRelayUrl": config.get("vercelRelayUrl").cloned().unwrap_or(Value::Null),
            "strictProxy": false,
        }),
    ));
    opts.strict_proxy = false;
    opts
}

async fn probe_connection(db: &DbPool, conn: &Value) -> bool {
    let mut connection = conn.clone();
    let psd = connection.get("providerSpecificData").cloned().unwrap_or(json!({}));
    let effective = crate::stub_lib_network_connectionProxy::resolve_connection_proxy_config(db, &psd).await;
    let proxy_options = build_proxy_options(&effective);

    let refreshed = check_and_refresh_token(db, "codex", &connection, false).await;
    if refreshed.get("accessToken").and_then(Value::as_str).map(|s| !s.is_empty()).unwrap_or(false) {
        connection = refreshed;
    }
    let Some(access_token) = connection.get("accessToken").and_then(Value::as_str).map(str::to_string) else {
        return false;
    };
    if access_token.is_empty() {
        return false;
    }

    let usage = match get_codex_usage(&access_token, Some(&proxy_options)).await {
        Ok(u) => u,
        Err(_) => return false,
    };
    // Respons non-OK membawa pesan, bukan limitReached — hanya jawaban
    // eksplisit "tidak terbatas" yang membuka lock.
    if usage.get("limitReached").and_then(Value::as_bool) != Some(false) {
        return false;
    }

    let id = connection.get("id").and_then(Value::as_str).unwrap_or("");
    let mut update = build_clear_model_locks_update(&connection);
    update.insert("testStatus".to_string(), Value::String("active".to_string()));
    if connectionsRepo::update_provider_connection(db, id, &Value::Object(update)).await.is_err() {
        return false;
    }
    tracing::info!("[AUTH] codex | upstream usage reset detected, cleared locks for {}", &id[..id.len().min(8)]);
    true
}

/// `recoverCodexRateLimitLocks(providerId, model)` asal.
pub async fn recover_codex_rate_limit_locks(
    db: &DbPool,
    provider_id: &str,
    model: Option<&str>,
) -> Result<bool> {
    if provider_id != "codex" {
        return Ok(false);
    }
    let connections = connectionsRepo::get_provider_connections(
        db,
        &json!({ "provider": provider_id, "isActive": true }),
    )
    .await?;
    let now = now_ms();
    prune_probe_times(now);
    let locked: Vec<Value> = connections
        .into_iter()
        .filter(|conn| {
            is_model_lock_active(conn, model)
                && conn.get("errorCode").and_then(Value::as_i64).or_else(|| conn.get("errorCode").and_then(Value::as_f64).map(|f| f as i64)) == Some(429)
        })
        .collect();
    if locked.is_empty() {
        return Ok(false);
    }
    let times = probe_times();
    let mut recovered = false;
    for conn in &locked {
        let id = conn.get("id").and_then(Value::as_str).unwrap_or("").to_string();
        if now - times.get(&id).copied().unwrap_or(0) < PROBE_TTL_MS {
            continue;
        }
        set_probe_time(&id, now);
        if probe_connection(db, conn).await {
            recovered = true;
        }
    }
    Ok(recovered)
}

pub fn module_name() -> &'static str {
    "src/sse/services/codexQuotaRecovery.js"
}
