//! Port dari 9router `src/lib/tunnel/cloudflare/manager.js` (1:1).

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock};

use serde_json::{json, Value};

use crate::stub_lib_tunnel_cloudflare_cloudflared::{
    is_cloudflared_running, kill_cloudflared, set_unexpected_exit_handler,
    spawn_quick_tunnel,
};
use crate::stub_lib_tunnel_cloudflare_config::worker_url;
use crate::stub_lib_tunnel_cloudflare_healthCheck::{probe_url_alive, wait_for_health};
use crate::stub_lib_tunnel_cloudflare_pid::clear_pid;
use crate::stub_lib_tunnel_shared_state::{
    generate_short_id, get_settings, load_state, save_state, update_settings,
};

pub struct TunnelService {
    pub cancelled: Arc<AtomicBool>,
    pub spawn_in_progress: Arc<AtomicBool>,
    pub last_restart_at: Arc<AtomicU64>,
    pub active_local_port: Arc<Mutex<Option<u16>>>,
}

static SERVICE: OnceLock<TunnelService> = OnceLock::new();

pub fn get_tunnel_service() -> &'static TunnelService {
    SERVICE.get_or_init(|| TunnelService {
        cancelled: Arc::new(AtomicBool::new(false)),
        spawn_in_progress: Arc::new(AtomicBool::new(false)),
        last_restart_at: Arc::new(AtomicU64::new(0)),
        active_local_port: Arc::new(Mutex::new(None)),
    })
}

pub fn is_tunnel_manually_disabled() -> bool {
    get_tunnel_service().cancelled.load(Ordering::SeqCst)
}

pub fn is_tunnel_reconnecting() -> bool {
    get_tunnel_service().spawn_in_progress.load(Ordering::SeqCst)
}

static ON_UNEXPECTED_EXIT: OnceLock<Mutex<Option<Arc<dyn Fn() + Send + Sync>>>> = OnceLock::new();

fn unexpected_exit_slot() -> &'static Mutex<Option<Arc<dyn Fn() + Send + Sync>>> {
    ON_UNEXPECTED_EXIT.get_or_init(|| Mutex::new(None))
}

pub fn set_tunnel_unexpected_exit_callback<F>(cb: Option<F>)
where
    F: Fn() + Send + Sync + 'static,
{
    if let Ok(mut g) = unexpected_exit_slot().lock() {
        *g = cb.map(|f| Arc::new(f) as Arc<dyn Fn() + Send + Sync>);
    }
}

fn invoke_on_unexpected_exit() {
    let cb = unexpected_exit_slot().lock().ok().and_then(|g| g.clone());
    if let Some(cb) = cb {
        cb();
    }
}

async fn register_tunnel_url(short_id: &str, tunnel_url: &str) -> Result<(), String> {
    let client = reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(15))
        .build()
        .map_err(|e| e.to_string())?;
    client
        .post(format!("{}/api/tunnel/register", worker_url()))
        .header("Content-Type", "application/json")
        .json(&json!({ "shortId": short_id, "tunnelUrl": tunnel_url }))
        .send()
        .await
        .map(|_| ())
        .map_err(|e| e.to_string())
}

fn throw_if_cancelled(cancelled: &AtomicBool) -> Result<(), String> {
    if cancelled.load(Ordering::SeqCst) {
        return Err("tunnel cancelled".to_string());
    }
    Ok(())
}

fn public_url_for(short_id: &str) -> String {
    format!("https://r{}.abc-tunnel.us", short_id)
}

fn state_short_id(state: &Option<Value>) -> String {
    state
        .as_ref()
        .and_then(|s| s.get("shortId"))
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string()
}

fn state_tunnel_url(state: &Option<Value>) -> String {
    state
        .as_ref()
        .and_then(|s| s.get("tunnelUrl"))
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string()
}

/// `enableTunnel(localPort = 20228)`.
pub async fn enable_tunnel(local_port: u16) -> Result<Value, String> {
    tracing::info!("[Tunnel] enable start (port={})", local_port);
    let svc = get_tunnel_service();
    svc.cancelled.store(false, Ordering::SeqCst);
    if let Ok(mut p) = svc.active_local_port.lock() {
        *p = Some(local_port);
    }
    svc.spawn_in_progress.store(true, Ordering::SeqCst);
    let cancelled = svc.cancelled.clone();

    let result: Result<Value, String> = async {
        if is_cloudflared_running() {
            let existing = load_state();
            let existing_url = state_tunnel_url(&existing);
            let existing_short = state_short_id(&existing);
            if !existing_url.is_empty() && !existing_short.is_empty() {
                let public_url = public_url_for(&existing_short);
                // Reuse only if BOTH direct + public URL alive (avoid stale socket after network change)
                let (direct_ok, public_ok) = tokio::join!(
                    probe_url_alive(&existing_url),
                    probe_url_alive(&public_url)
                );
                if direct_ok && public_ok {
                    tracing::info!("[Tunnel] already running, reuse: {}", existing_url);
                    return Ok(json!({
                        "success": true,
                        "tunnelUrl": existing_url,
                        "shortId": existing_short,
                        "publicUrl": public_url,
                        "alreadyRunning": true,
                    }));
                }
                tracing::info!(
                    "[Tunnel] stale (direct={} public={}), respawn",
                    direct_ok,
                    public_ok
                );
            }
        }

        kill_cloudflared(Some(local_port));
        tracing::info!("[Tunnel] killed existing cloudflared");
        throw_if_cancelled(&cancelled)?;

        let existing = load_state();
        let existing_short = state_short_id(&existing);
        let short_id = if existing_short.is_empty() {
            generate_short_id()
        } else {
            existing_short
        };

        let short_id_for_cb = short_id.clone();
        let cancelled_for_cb = cancelled.clone();
        let on_url_update = move |url: String| {
            if cancelled_for_cb.load(Ordering::SeqCst) {
                return;
            }
            tracing::info!("[Tunnel] url updated: {}", url);
            let sid = short_id_for_cb.clone();
            tokio::spawn(async move {
                let _ = register_tunnel_url(&sid, &url).await;
                save_state(&json!({ "shortId": sid, "tunnelUrl": url }));
                let mut patch = HashMap::new();
                patch.insert("tunnelEnabled".to_string(), Value::Bool(true));
                patch.insert("tunnelUrl".to_string(), Value::String(url));
                update_settings(&patch);
            });
        };

        // Register exit handler BEFORE spawn so it fires even on early exit
        set_unexpected_exit_handler(Some(|| {
            tracing::warn!("[Tunnel] cloudflared exited unexpectedly, scheduling respawn");
            invoke_on_unexpected_exit();
        }));

        let (_pid, tunnel_url) = spawn_quick_tunnel(local_port, on_url_update).await?;
        tracing::info!("[Tunnel] spawned: {}", tunnel_url);
        throw_if_cancelled(&cancelled)?;

        let public_url = public_url_for(&short_id);
        register_tunnel_url(&short_id, &tunnel_url).await.ok();
        save_state(&json!({ "shortId": short_id, "tunnelUrl": tunnel_url }));
        let mut patch = HashMap::new();
        patch.insert("tunnelEnabled".to_string(), Value::Bool(true));
        patch.insert("tunnelUrl".to_string(), Value::String(tunnel_url.clone()));
        update_settings(&patch);
        tracing::info!(
            "[Tunnel] registered shortId={} publicUrl={}",
            short_id,
            public_url
        );

        // Verify publicUrl first (worker route is reliable; direct *.trycloudflare.com DNS may lag)
        wait_for_health(&public_url, &cancelled).await?;
        tracing::info!("[Tunnel] public URL healthy");
        // Direct tunnel probe is best-effort: DNS for *.trycloudflare.com can be slow/blocked
        if !probe_url_alive(&tunnel_url).await {
            tracing::warn!("[Tunnel] direct URL not reachable yet, continuing via publicUrl");
        } else {
            tracing::info!("[Tunnel] direct URL healthy");
        }

        tracing::info!("[Tunnel] enable success");
        Ok(json!({
            "success": true,
            "tunnelUrl": tunnel_url,
            "shortId": short_id,
            "publicUrl": public_url,
        }))
    }
    .await;

    match &result {
        Err(e) => {
            // Suppress noise when spawn was deliberately killed (restart/disable superseded it)
            if !(e.contains("cloudflared killed") || e.contains("tunnel cancelled")) {
                tracing::error!("[Tunnel] enable error: {}", e);
            }
        }
        Ok(_) => {}
    }
    svc.spawn_in_progress.store(false, Ordering::SeqCst);
    result
}

/// `disableTunnel()`.
pub async fn disable_tunnel() -> Value {
    tracing::info!("[Tunnel] disable");
    let svc = get_tunnel_service();
    // Abort any in-flight enable so it cannot resurrect state after we clear it
    svc.cancelled.store(true, Ordering::SeqCst);
    set_unexpected_exit_handler(None::<fn()>);

    let port = svc.active_local_port.lock().ok().and_then(|g| *g);
    kill_cloudflared(port);
    clear_pid(None);

    if let Some(state) = load_state() {
        let short_id = state_short_id(&Some(state));
        save_state(&json!({ "shortId": short_id, "tunnelUrl": Value::Null }));
    }

    let mut patch = HashMap::new();
    patch.insert("tunnelEnabled".to_string(), Value::Bool(false));
    patch.insert("tunnelUrl".to_string(), Value::String(String::new()));
    update_settings(&patch);
    // Force-clear flags so a subsequent enable is not blocked by a stuck spawnInProgress
    svc.spawn_in_progress.store(false, Ordering::SeqCst);
    if let Ok(mut p) = svc.active_local_port.lock() {
        *p = None;
    }
    json!({ "success": true })
}

/// `getTunnelStatus()`.
pub async fn get_tunnel_status() -> Value {
    let settings = get_settings();
    let settings_enabled = settings
        .get("tunnelEnabled")
        .and_then(|v| v.as_bool())
        .unwrap_or(false);
    let state = load_state();
    let short_id = state_short_id(&state);
    let public_url = if short_id.is_empty() {
        String::new()
    } else {
        public_url_for(&short_id)
    };
    let tunnel_url = state_tunnel_url(&state);

    // Lazy: skip PID probe entirely when user disabled tunnel
    let running = if settings_enabled {
        is_cloudflared_running()
    } else {
        false
    };

    json!({
        "enabled": settings_enabled && running,
        "settingsEnabled": settings_enabled,
        "tunnelUrl": tunnel_url,
        "shortId": short_id,
        "publicUrl": public_url,
        "running": running,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn status_with_default_settings_is_disabled() {
        // Default seam fail-closed: settings kosong → enabled false,
        // running tidak di-probe (persis JS saat tunnelEnabled bukan true).
        let status = get_tunnel_status().await;
        assert_eq!(status["settingsEnabled"], false);
        assert_eq!(status["enabled"], false);
        assert_eq!(status["running"], false);
    }

    #[test]
    fn public_url_shape_matches_js() {
        assert_eq!(public_url_for("abc123"), "https://rabc123.abc-tunnel.us");
    }
}
