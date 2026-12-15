//! Port dari 9router `src/sse/services/claudeQuotaRecovery.js` — membuka
//! model-lock Claude yang sudah di-reset di luar 9router.
//! JS name mapping: isClaudeUsageAvailable -> is_claude_usage_available,
//! recoverClaudeRateLimitLocks -> recover_claude_rate_limit_locks.
//!
//! Seam DB: `&DbPool` ditambahkan ke signature (pola repo).
//!
//! `refreshAndUpdateCredentials` diganti `check_and_refresh_token` lokal
//! sebelum probe (efek sama: token segar sebelum usage probe).
//! Proxy: `resolveConnectionProxyConfig` nyata (`stub_lib_network_connectionProxy`)
//! me-resolve pool + legacy field; `build_proxy_options` membaca hasilnya apa
//! adanya persis asal.

#![allow(dead_code)]

use std::collections::HashMap;
use std::sync::Mutex;

use anyhow::Result;
use serde_json::{json, Value};

use crate::db::driver::DbPool;
use crate::db::repos::connectionsRepo;
use crate::open_sse_services_account_fallback::{build_clear_model_locks_update, is_model_lock_active};
use crate::open_sse_services_usage_claude::get_claude_usage;
use crate::open_sse_utils_proxy_fetch::ProxyOptions;
use crate::sse_services::token_refresh::check_and_refresh_token;

/// Probe maksimal satu kali per koneksi per 5 menit.
const PROBE_TTL_MS: i64 = 300_000;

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

fn is_window_exhausted(window: Option<&Value>) -> bool {
    let Some(window) = window.filter(|w| w.is_object()) else {
        return false;
    };
    if let Some(used) = window.get("used").and_then(Value::as_f64) {
        return used >= 100.0;
    }
    if let Some(remaining) = window.get("remainingPercentage").and_then(Value::as_f64) {
        return remaining <= 0.0;
    }
    false
}

/// `isClaudeUsageAvailable(usage, model)` asal: hanya true bila payload live
/// secara eksplisit menunjukkan kapasitas untuk model tersebut.
pub fn is_claude_usage_available(usage: Option<&Value>, model: Option<&str>) -> bool {
    let Some(usage) = usage else { return false };
    if usage.get("plan").and_then(Value::as_str) != Some("Claude Code") {
        return false;
    }
    let Some(quotas) = usage.get("quotas").filter(|q| q.is_object()) else {
        return false;
    };
    let entries: Vec<(&String, &Value)> = quotas
        .as_object()
        .unwrap()
        .iter()
        .filter(|(_, w)| {
            w.is_object()
                && (w.get("used").and_then(Value::as_f64).is_some()
                    || w.get("remainingPercentage").and_then(Value::as_f64).is_some())
        })
        .collect();
    if entries.is_empty() {
        return false;
    }
    if is_window_exhausted(quotas.get("session (5h)")) {
        return false;
    }
    if is_window_exhausted(quotas.get("weekly (7d)")) {
        return false;
    }
    let lower_model = model.map(|m| m.to_lowercase());
    for (key, window) in &entries {
        let Some(family) = parse_weekly_family(key) else {
            continue;
        };
        let blocked = match &lower_model {
            None => true,
            Some(lm) => lm.contains(&family),
        };
        if blocked && is_window_exhausted(Some(window)) {
            return false;
        }
    }
    true
}

/// `^weekly (.+) \(7d\)$` asal.
fn parse_weekly_family(key: &str) -> Option<String> {
    let rest = key.strip_prefix("weekly ")?.strip_suffix(" (7d)")?;
    Some(rest.trim().to_lowercase())
}

async fn probe_connection(db: &DbPool, conn: &Value, model: Option<&str>) -> bool {
    let mut connection = conn.clone();
    let psd = connection.get("providerSpecificData").cloned().unwrap_or(json!({}));
    let effective = crate::stub_lib_network_connectionProxy::resolve_connection_proxy_config(db, &psd).await;
    let proxy_options = build_proxy_options(&effective);

    let refreshed = check_and_refresh_token(db, "claude", &connection, false).await;
    if refreshed.get("accessToken").and_then(Value::as_str).map(|s| !s.is_empty()).unwrap_or(false) {
        connection = refreshed;
    }
    let Some(access_token) = connection.get("accessToken").and_then(Value::as_str).map(str::to_string) else {
        return false;
    };
    if access_token.is_empty() {
        return false;
    }

    let usage = get_claude_usage(Some(&access_token), Some(&proxy_options), true).await;
    if !is_claude_usage_available(Some(&usage), model) {
        return false;
    }

    let id = connection.get("id").and_then(Value::as_str).unwrap_or("");
    let mut update = build_clear_model_locks_update(&connection);
    update.insert("testStatus".to_string(), Value::String("active".to_string()));
    if connectionsRepo::update_provider_connection(db, id, &Value::Object(update)).await.is_err() {
        return false;
    }
    tracing::info!("[AUTH] claude | upstream usage reset detected, cleared locks for {}", &id[..id.len().min(8)]);
    true
}

/// `recoverClaudeRateLimitLocks(providerId, model)` asal.
pub async fn recover_claude_rate_limit_locks(
    db: &DbPool,
    provider_id: &str,
    model: Option<&str>,
) -> Result<bool> {
    if provider_id != "claude" {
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
            conn.get("authType").and_then(Value::as_str) == Some("oauth")
                && is_model_lock_active(conn, model)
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
        if probe_connection(db, conn, model).await {
            recovered = true;
        }
    }
    Ok(recovered)
}

pub fn module_name() -> &'static str {
    "src/sse/services/claudeQuotaRecovery.js"
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn availability_rules() {
        let ok = json!({
            "plan": "Claude Code",
            "quotas": {
                "session (5h)": {"used": 10},
                "weekly (7d)": {"remainingPercentage": 50},
                "weekly Opus (7d)": {"used": 100}
            }
        });
        assert!(is_claude_usage_available(Some(&ok), Some("claude-sonnet-4")));
        assert!(!is_claude_usage_available(Some(&ok), Some("opus-4")));
        assert!(!is_claude_usage_available(Some(&ok), None));
        assert!(!is_claude_usage_available(None, None));
    }
}
