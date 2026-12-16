//! Port dari 9router `src/lib/tunnel/tailscale/manager.js` (1:1).
//!
//! ponytail: seam `@/mitm/manager` (getCachedPassword/loadEncryptedPassword/
//! initDbHooks) di luar owner — di-wire koordinator ke `crate::stub_mitm_manager`
//! saat terport. Default fail-closed: password kosong (userspace fallback
//! seperti JS tanpa sudo password), hooks no-op.

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock};

use serde_json::{json, Value};

use crate::stub_lib_tunnel_shared_state::{
    generate_short_id, get_settings, load_state, update_settings,
};
use crate::stub_lib_tunnel_tailscale_config::HEALTH_CHECK_ENABLE_TIMEOUT_MS;
use crate::stub_lib_tunnel_tailscale_healthCheck::wait_for_health;
use crate::stub_lib_tunnel_tailscale_tailscale::{
    is_tailscale_logged_in, is_tailscale_logged_in_strict, is_tailscale_running,
    is_tailscale_running_strict, provision_cert, start_daemon_with_password, start_funnel,
    start_login, stop_funnel,
};

pub struct TailscaleService {
    pub cancelled: Arc<AtomicBool>,
    pub spawn_in_progress: Arc<AtomicBool>,
    pub last_restart_at: Arc<AtomicU64>,
    pub active_local_port: Arc<Mutex<Option<u16>>>,
}

static SERVICE: OnceLock<TailscaleService> = OnceLock::new();

pub fn get_tailscale_service() -> &'static TailscaleService {
    SERVICE.get_or_init(|| TailscaleService {
        cancelled: Arc::new(AtomicBool::new(false)),
        spawn_in_progress: Arc::new(AtomicBool::new(false)),
        last_restart_at: Arc::new(AtomicU64::new(0)),
        active_local_port: Arc::new(Mutex::new(None)),
    })
}

pub fn is_tailscale_reconnecting() -> bool {
    get_tailscale_service().spawn_in_progress.load(Ordering::SeqCst)
}

// ── Seam @/mitm/manager (di luar owner) ─────────────────────────────────────
static MITM_PASSWORD_HOOKS: OnceLock<RwLockMitm> = OnceLock::new();

struct RwLockMitm {
    inner: std::sync::RwLock<MitmHooks>,
}

#[derive(Clone)]
pub struct MitmHooks {
    pub get_cached_password: fn() -> String,
    pub load_encrypted_password: fn() -> Option<String>,
}

fn default_cached_password() -> String {
    String::new()
}

fn default_load_password() -> Option<String> {
    None
}

/// Koordinator me-wire ke `@/mitm/manager` asli saat integrasi.
pub fn set_mitm_password_hooks(hooks: MitmHooks) {
    let cell = MITM_PASSWORD_HOOKS.get_or_init(|| {
        RwLockMitm {
            inner: std::sync::RwLock::new(MitmHooks {
                get_cached_password: default_cached_password,
                load_encrypted_password: default_load_password,
            }),
        }
    });
    if let Ok(mut g) = cell.inner.write() {
        *g = hooks;
    }
}

/// Sudo password tersimpan: cache in-process dulu, lalu ciphertext settings.
pub fn cached_or_stored_password() -> String {
    let hooks = mitm_hooks();
    let cached = (hooks.get_cached_password)();
    if !cached.is_empty() {
        cached
    } else {
        (hooks.load_encrypted_password)().unwrap_or_default()
    }
}

/// `!!(getCachedPassword() || await loadEncryptedPassword())` asal.
pub fn has_mitm_password() -> bool {
    let hooks = mitm_hooks();
    !(hooks.get_cached_password)().is_empty() || (hooks.load_encrypted_password)().is_some()
}

fn mitm_hooks() -> MitmHooks {
    let cell = MITM_PASSWORD_HOOKS.get_or_init(|| {
        RwLockMitm {
            inner: std::sync::RwLock::new(MitmHooks {
                get_cached_password: default_cached_password,
                load_encrypted_password: default_load_password,
            }),
        }
    });
    cell.inner
        .read()
        .map(|g| g.clone())
        .unwrap_or(MitmHooks {
            get_cached_password: default_cached_password,
            load_encrypted_password: default_load_password,
        })
}

fn throw_if_cancelled(cancelled: &AtomicBool) -> Result<(), String> {
    if cancelled.load(Ordering::SeqCst) {
        return Err("tailscale cancelled".to_string());
    }
    Ok(())
}

/// `enableTailscale(localPort = 20228)`.
pub async fn enable_tailscale(local_port: u16) -> Result<Value, String> {
    tracing::info!("[Tailscale] enable start (port={})", local_port);
    let svc = get_tailscale_service();
    svc.cancelled.store(false, Ordering::SeqCst);
    if let Ok(mut p) = svc.active_local_port.lock() {
        *p = Some(local_port);
    }
    svc.spawn_in_progress.store(true, Ordering::SeqCst);
    let cancelled = svc.cancelled.clone();
    let hooks = mitm_hooks();

    let result: Result<Value, String> = async {
        let cached = (hooks.get_cached_password)();
        let sudo_pass = if !cached.is_empty() {
            cached
        } else {
            (hooks.load_encrypted_password)().unwrap_or_default()
        };
        start_daemon_with_password(&sudo_pass).await;
        tracing::info!("[Tailscale] daemon ready");
        throw_if_cancelled(&cancelled)?;

        let existing = load_state();
        let existing_short = existing
            .as_ref()
            .and_then(|s| s.get("shortId"))
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();
        let short_id = if existing_short.is_empty() {
            generate_short_id()
        } else {
            existing_short
        };
        let ts_hostname = short_id;

        let logged_in = is_tailscale_logged_in_strict().await;
        tracing::info!("[Tailscale] loggedIn={}", logged_in);
        if !logged_in {
            let login_result = start_login(&ts_hostname).await?;
            if let Some(auth_url) = login_result.get("authUrl").and_then(|v| v.as_str()) {
                tracing::info!("[Tailscale] needs login, authUrl={}", auth_url);
                return Ok(json!({
                    "success": false,
                    "needsLogin": true,
                    "authUrl": auth_url,
                }));
            }
            tracing::info!("[Tailscale] login resolved alreadyLoggedIn");
        }
        throw_if_cancelled(&cancelled)?;

        stop_funnel();
        let funnel_result: Value = match start_funnel(local_port).await {
            Ok(r) => r,
            Err(e) => {
                tracing::error!("[Tailscale] funnel error: {}", e);
                // Daemon not logged in / not ready → auto-trigger login flow so user stays in-app
                if regex_like_login_required(&e) {
                    tracing::info!("[Tailscale] retry via startLogin");
                    let login_result = start_login(&ts_hostname).await?;
                    if let Some(auth_url) = login_result.get("authUrl").and_then(|v| v.as_str()) {
                        return Ok(json!({
                            "success": false,
                            "needsLogin": true,
                            "authUrl": auth_url,
                        }));
                    }
                }
                return Err(e);
            }
        };
        throw_if_cancelled(&cancelled)?;

        if funnel_result.get("funnelNotEnabled").and_then(|v| v.as_bool()).unwrap_or(false) {
            let enable_url = funnel_result
                .get("enableUrl")
                .and_then(|v| v.as_str())
                .unwrap_or("");
            tracing::info!("[Tailscale] funnel not enabled, enableUrl={}", enable_url);
            return Ok(json!({
                "success": false,
                "funnelNotEnabled": true,
                "enableUrl": enable_url,
            }));
        }

        // Strict probe: bypass cache so we don't false-negative on first invocation
        if !is_tailscale_logged_in_strict().await || !is_tailscale_running_strict().await {
            tracing::error!("[Tailscale] strict probe failed (device removed?)");
            stop_funnel();
            return Ok(json!({
                "success": false,
                "error": "Tailscale not connected. Device may have been removed. Please re-login.",
            }));
        }

        let tunnel_url = funnel_result
            .get("tunnelUrl")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();
        let mut patch = HashMap::new();
        patch.insert("tailscaleEnabled".to_string(), Value::Bool(true));
        patch.insert("tailscaleUrl".to_string(), Value::String(tunnel_url.clone()));
        update_settings(&patch);
        tracing::info!("[Tailscale] funnel up: {}", tunnel_url);

        // Provision TLS cert so Funnel can serve HTTPS (non-fatal if fails)
        let hostname = match url::Url::parse(&tunnel_url) {
            Ok(u) => u.host_str().unwrap_or("").to_string(),
            Err(_) => String::new(),
        };
        provision_cert(&hostname).await;

        // Verify funnel serves /api/health — timeout is non-fatal (DNS may still be propagating)
        let mut reachable_now = false;
        match wait_for_health(&tunnel_url, &cancelled, HEALTH_CHECK_ENABLE_TIMEOUT_MS).await {
            Ok(_) => {
                reachable_now = true;
            }
            Err(he) => {
                if !he.starts_with("Health check timeout") {
                    return Err(he);
                }
                tracing::warn!("[Tailscale] health check timed out, will retry via watchdog");
            }
        }
        tracing::info!("[Tailscale] enable success (reachable={})", reachable_now);
        Ok(json!({ "success": true, "tunnelUrl": tunnel_url }))
    }
    .await;

    if let Err(e) = &result {
        tracing::error!("[Tailscale] enable error: {}", e);
    }
    svc.spawn_in_progress.store(false, Ordering::SeqCst);
    result
}

/// `/NoState|unexpected state|not logged in|Logged ?out|NeedsLogin/i` — tanpa
/// crate regex: cek substring case-insensitive yang setara untuk pesan asal.
fn regex_like_login_required(msg: &str) -> bool {
    let lower = msg.to_lowercase();
    msg.contains("NoState")
        || lower.contains("unexpected state")
        || lower.contains("not logged in")
        || lower.contains("logged out")
        || lower.contains("loggedout")
        || lower.contains("needslogin")
}

/// `disableTailscale()`.
pub async fn disable_tailscale() -> Value {
    tracing::info!("[Tailscale] disable");
    let svc = get_tailscale_service();
    svc.cancelled.store(true, Ordering::SeqCst);
    stop_funnel();
    let mut patch = HashMap::new();
    patch.insert("tailscaleEnabled".to_string(), Value::Bool(false));
    patch.insert("tailscaleUrl".to_string(), Value::String(String::new()));
    update_settings(&patch);
    json!({ "success": true })
}

/// `getTailscaleStatus()`.
pub async fn get_tailscale_status() -> Value {
    let settings = get_settings();
    let settings_enabled = settings
        .get("tailscaleEnabled")
        .and_then(|v| v.as_bool())
        .unwrap_or(false);
    let tunnel_url = settings
        .get("tailscaleUrl")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();
    // Skip probes entirely when disabled; check login before running (device removed = not logged in)
    let logged_in = if settings_enabled {
        is_tailscale_logged_in()
    } else {
        false
    };
    let running = if logged_in {
        is_tailscale_running()
    } else {
        false
    };
    json!({
        "enabled": settings_enabled && running,
        "settingsEnabled": settings_enabled,
        "tunnelUrl": tunnel_url,
        "running": running,
        "loggedIn": logged_in,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn status_with_default_settings_is_disabled() {
        let status = get_tailscale_status().await;
        assert_eq!(status["settingsEnabled"], false);
        assert_eq!(status["enabled"], false);
    }

    #[test]
    fn login_required_detection_matches_js_regex() {
        assert!(regex_like_login_required("BackendState NoState"));
        assert!(regex_like_login_required("unexpected state: x"));
        assert!(regex_like_login_required("device not logged in"));
        assert!(regex_like_login_required("Logged out"));
        assert!(regex_like_login_required("NeedsLogin"));
        assert!(!regex_like_login_required("some random error"));
    }
}
