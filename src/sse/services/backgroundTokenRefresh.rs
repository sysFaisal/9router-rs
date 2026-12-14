//! Port dari 9router `src/sse/services/backgroundTokenRefresh.js` — refresh
//! proaktif OAuth di background, fail-open di semua titik.
//! JS name mapping: selectConnectionsNeedingRefresh ->
//! select_connections_needing_refresh, runBackgroundTokenRefreshTick ->
//! run_background_token_refresh_tick, startBackgroundTokenRefresh ->
//! start_background_token_refresh, stopBackgroundTokenRefresh ->
//! stop_background_token_refresh.
//!
//! Seam DB: `loadActiveConnections`/`refreshOne` asal di-pass via
//! `BackgroundRefreshDeps`; `&DbPool` ditambahkan ke signature (pola repo).
//!
//! ponytail: scheduler memakai `tokio::spawn` + interval (JS `setInterval` +
//! `unref`); satu proses sama seperti asal. `isNonServerRuntime` Next.js
//! tidak punya padanan (binary bukan Next build) — selalu server runtime.

#![allow(dead_code)]

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;
use std::time::Duration;

use anyhow::Result;
use serde_json::Value;

use crate::db::driver::DbPool;
use crate::db::repos::connectionsRepo;
use crate::open_sse_services_oauth_credential_manager::{get_credential_expiry_ms, get_refresh_lead_ms};
use crate::sse_services::token_refresh::check_and_refresh_token;

/// Refresh bila expiry dalam 30 menit (atau lead on-request provider, mana
/// pun lebih besar).
pub const BACKGROUND_REFRESH_LEAD_MS: i64 = 30 * 60 * 1000;
const DEFAULT_INTERVAL_MS: u64 = 5 * 60 * 1000;
const INITIAL_DELAY_MS: u64 = 10 * 1000;
const SENSITIVE_PROVIDERS: [&str; 2] = ["antigravity", "gemini-cli"];

static STARTED: AtomicBool = AtomicBool::new(false);
static TICK_RUNNING: AtomicBool = AtomicBool::new(false);
static STOP: Mutex<Option<tokio::sync::watch::Sender<bool>>> = Mutex::new(None);

fn is_truthy_env(value: Option<&str>) -> bool {
    match value {
        None | Some("") => false,
        Some(v) => matches!(v.trim().to_lowercase().as_str(), "1" | "true" | "yes" | "on"),
    }
}

fn now_ms() -> i64 {
    chrono::Utc::now().timestamp_millis()
}

/// `selectConnectionsNeedingRefresh(connections, nowMs)` asal (murni).
pub fn select_connections_needing_refresh(connections: &[Value], now_ms: i64) -> Vec<Value> {
    let mut out = Vec::new();
    for conn in connections {
        let auth_type = conn
            .get("authType")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_lowercase()
            .replace('_', "");
        if auth_type != "oauth" {
            continue;
        }
        if conn.get("refreshToken").and_then(Value::as_str).map(|s| s.is_empty()).unwrap_or(true) {
            continue;
        }
        let Some(expires_at_ms) = get_credential_expiry_ms(Some(conn)) else {
            continue;
        };
        let provider = conn.get("provider").and_then(Value::as_str).unwrap_or("");
        let provider_lead = get_refresh_lead_ms(provider);
        let lead_ms = provider_lead.max(BACKGROUND_REFRESH_LEAD_MS);
        if expires_at_ms - now_ms < lead_ms {
            out.push(conn.clone());
        }
    }
    out
}

async fn load_active_connections(db: &DbPool) -> Result<Vec<Value>> {
    connectionsRepo::get_provider_connections(db, &serde_json::json!({ "isActive": true })).await
}

/// Deps tick asal (`deps.loadConnections` / `deps.refreshConnection`).
pub struct BackgroundRefreshDeps<'a> {
    pub load_connections: Option<&'a (dyn Fn() -> std::pin::Pin<Box<dyn std::future::Future<Output = Result<Vec<Value>>> + Send + 'a>> + Send + Sync)>,
    pub refresh_connection: Option<&'a (dyn Fn(Value) -> std::pin::Pin<Box<dyn std::future::Future<Output = ()> + Send + 'a>> + Send + Sync)>,
    pub sleep: Option<Duration>,
}

fn env_ms(name: &str, default: u64) -> u64 {
    std::env::var(name).ok().and_then(|v| v.parse::<u64>().ok()).filter(|n| *n > 0).unwrap_or(default)
}

/// `runBackgroundTokenRefreshTick(deps)` asal — fail-open total.
pub async fn run_background_token_refresh_tick(
    db: &DbPool,
    deps: Option<&BackgroundRefreshDeps<'_>>,
) {
    if TICK_RUNNING.swap(true, Ordering::SeqCst) {
        return;
    }
    // ponytail: deps hanya dibaca sebelum loop async; salin fn pointer-nya
    // agar future tick tidak menahan referensi non-Send lintas await.
    let deps = deps;
    let tick = async {
        let connections = match deps.and_then(|d| d.load_connections) {
            Some(load) => load().await?,
            None => load_active_connections(db).await?,
        };
        let due = select_connections_needing_refresh(&connections, now_ms());
        if due.is_empty() {
            return Ok(());
        }
        let base_sensitive_delay = Duration::from_millis(env_ms("BG_REFRESH_GOOGLE_DELAY_MS", 12_000));
        let base_normal_delay = Duration::from_millis(env_ms("BG_REFRESH_DELAY_MS", 1_500));
        let last = due.len() - 1;
        for (i, conn) in due.iter().enumerate() {
            let id = conn.get("id").and_then(Value::as_str).unwrap_or("");
            let email = conn.get("email").and_then(Value::as_str)
                .or_else(|| conn.get("name").and_then(Value::as_str))
                .unwrap_or(id);
            let provider = conn.get("provider").and_then(Value::as_str).unwrap_or("");
            let refresh_result: Result<()> = match deps.and_then(|d| d.refresh_connection) {
                Some(r) => {
                    r(conn.clone()).await;
                    Ok(())
                }
                None => {
                    check_and_refresh_token(db, provider, conn, true).await;
                    Ok(())
                }
            };
            match refresh_result {
                Ok(()) => {
                    tracing::info!(target: "BG_TOKEN_REFRESH", "Connection refresh finished [id={id} email={email} provider={provider}]");
                }
                Err(e) => {
                    tracing::warn!(target: "BG_TOKEN_REFRESH", "Connection refresh failed (swallowed) [id={id} email={email} provider={provider}]: {e}");
                }
            }
            if i < last {
                let is_sensitive = SENSITIVE_PROVIDERS.contains(&provider);
                let base = if is_sensitive { base_sensitive_delay } else { base_normal_delay };
                let jitter_ms = if is_sensitive {
                    (now_ms() as u64 % 4000)
                } else {
                    200
                };
                let delay = deps.and_then(|d| d.sleep).unwrap_or(base + Duration::from_millis(jitter_ms));
                tokio::time::sleep(delay).await;
            }
        }
        Ok::<(), anyhow::Error>(())
    };
    if let Err(e) = tick.await {
        tracing::warn!(target: "BG_TOKEN_REFRESH", "Tick failed (swallowed): {e}");
    }
    TICK_RUNNING.store(false, Ordering::SeqCst);
}

/// `startBackgroundTokenRefresh({ intervalMs })` asal. Mengembalikan true
/// bila mulai pada panggilan ini.
pub fn start_background_token_refresh(db: DbPool, interval_ms: Option<u64>) -> bool {
    if STARTED.swap(true, Ordering::SeqCst) {
        return false;
    }
    if is_truthy_env(std::env::var("DISABLE_BACKGROUND_TOKEN_REFRESH").ok().as_deref()) {
        STARTED.store(false, Ordering::SeqCst);
        return false;
    }
    let period = interval_ms.filter(|n| *n > 0).unwrap_or(DEFAULT_INTERVAL_MS);
    let (tx, mut rx) = tokio::sync::watch::channel(false);
    *STOP.lock().unwrap() = Some(tx);
    // ponytail: future tick non-Send (dedup tokenRefresh menahan
    // std MutexGuard lintas await); jalankan di blocking thread.
    tokio::spawn(async move {
        tokio::task::spawn_blocking(move || {
            let rt = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .expect("bg refresh runtime");
            rt.block_on(async move {
                tokio::time::sleep(Duration::from_millis(INITIAL_DELAY_MS)).await;
                let mut tick = tokio::time::interval(Duration::from_millis(period));
                tick.tick().await;
                loop {
                    tokio::select! {
                        _ = tick.tick() => {
                            run_background_token_refresh_tick(&db, None).await;
                        }
                        _ = rx.changed() => {
                            if *rx.borrow() { break; }
                        }
                    }
                }
            });
        })
        .await
        .ok();
    });
    true
}

/// `stopBackgroundTokenRefresh()` asal.
pub fn stop_background_token_refresh() {
    if let Some(tx) = STOP.lock().unwrap().take() {
        let _ = tx.send(true);
    }
    STARTED.store(false, Ordering::SeqCst);
}

pub fn module_name() -> &'static str {
    "src/sse/services/backgroundTokenRefresh.js"
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn selects_due_oauth() {
        let now = now_ms();
        let exp = chrono::DateTime::from_timestamp_millis(now + 60_000).unwrap().to_rfc3339();
        let conns = vec![
            json!({"provider":"claude","authType":"oauth","refreshToken":"r","expiresAt":exp}),
            json!({"provider":"claude","authType":"apikey","refreshToken":"r","expiresAt":exp}),
            json!({"provider":"claude","authType":"oauth","refreshToken":"","expiresAt":exp}),
        ];
        assert_eq!(select_connections_needing_refresh(&conns, now).len(), 1);
    }
}
