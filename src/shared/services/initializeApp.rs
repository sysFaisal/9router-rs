//! Port 1:1 dari 9router `src/shared/services/initializeApp.js` —
//! `initializeApp` + `configureTunnelMonitoring` + watchdog/network
//! monitor tunnel & tailscale.
//!
//! Urutan persis asal (JS):
//! 1. Register cleanup signal handler segera (SIGINT/SIGTERM/exit) bila
//!    belum pernah — cleanup = removeAllDNSEntriesSync + killAllBridges
//!    + killCloudflared + exit. Di Rust: satu task penunggu sinyal
//!    sekaligus (ctrl_c + SIGTERM unix) menjalankan cleanup yang sama,
//!    lalu `std::process::exit(0)`; "exit" Node tidak punya padanan
//!    terpisah karena cleanup sinyal sudah menutup semua jalur keluar
//!    normal proses ini.
//! 2. `setTunnelUnexpectedExitCallback` → safeRestartTunnel("unexpected-exit").
//! 3. Heavy startup ditunda `STARTUP_DEFER_MS` (3s) agar request pertama
//!    (login → dashboard) tidak kelaparan oleh cleanup DB / download
//!    cloudflared / probe DNS.
//!
//! Di Rust, buruh berat berjalan sebagai task tokio yang di-spawn DI
//! DALAM `initialize_app(db)` (deferred via `tokio::time::sleep(3s)`),
//! bukan di-block. `bootstrap.rs` memanggilnya sekali (singleton
//! `OnceLock`, padanan `global.__appBootstrapped` JS).
//!
//! Watchdog & network monitor: `setInterval` JS → task tokio periodik
//! dengan `CancellationToken`-by-generation (`AtomicU64`): start =
//! gen+1 & spawn loop baru; stop = gen+1 lagi. Loop lama melihat
//! generasi berubah lalu keluar. `unref()` JS tidak punya padanan —
//! task hidup selama proses (persis scheduler lain di repo ini).
//!
//! Fingerprint jaringan (`os.networkInterfaces()`): dibaca via
//! `getifaddrs` libc langsung di unix (tanpa crate baru); non-unix
//! memakai jalur tidak-tahu (string kosong) — JS tetap butuh platform
//! aslinya sendiri untuk itu.
//!
//! `hasQuotaAutoPingEnabled` + start scheduler: JS memulai dari sini.
//! Di Rust, `main.rs` memulai/mengonfigurasi scheduler sesudah DB siap
//! (`configure_quota_auto_ping`), dan route settings mengonfigurasi
//! ulang tiap perubahan `claudeAutoPing`/`codexAutoPing` — hasil akhir
//! identik, titik panggil berbeda karena di Rust DB pool eksplisit.
//! Background token refresh juga sudah autostart dari jalur sendiri;
//! `startBackgroundTokenRefresh` idempotent di kedua sisi.
//!
//! Security: password MITM tidak pernah di-log (hanya status/flag);
//! cleanup sinyal menjalankan removeAllDNSEntries persis asal — DNS
//! hosts yang dikelola MITM dibersihkan saat proses mati agar tidak
//! menyisakan redirect yatim.

#![allow(dead_code)]

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::Duration;

use serde_json::Value;

use crate::db::driver::DbPool;
use crate::stub_lib_tunnel_cloudflare_cloudflared::{ensure_cloudflared, is_cloudflared_running, kill_cloudflared};
use crate::stub_lib_tunnel_cloudflare_manager as tunnel_mgr;
use crate::stub_lib_tunnel_shared_internetCheck::check_internet_async;
use crate::stub_lib_tunnel_shared_watchdogConfig::{
    is_virtual_iface, NETWORK_CHECK_INTERVAL_MS, NETWORK_SETTLE_MS, RESTART_COOLDOWN_MS,
    WATCHDOG_INTERVAL_MS,
};
use crate::stub_lib_tunnel_tailscale_manager as tailscale_mgr;
use crate::stub_lib_tunnel_tailscale_tailscale::{
    is_daemon_alive, is_tailscale_running, is_tailscale_running_strict, start_funnel,
};

/// `STARTUP_DEFER_MS` asal.
pub const STARTUP_DEFER_MS: u64 = 3000;

/// `/^(startup|netchange|sleep|sleep\+netchange|online|unexpected-exit)$/` asal.
fn is_force_restart_reason(reason: &str) -> bool {
    matches!(reason, "startup" | "netchange" | "sleep" | "sleep+netchange" | "online" | "unexpected-exit")
}

/// Singleton `global.__appSingleton` asal.
struct AppSingleton {
    signal_handlers_registered: AtomicBool,
    watchdog_generation: AtomicU64,
    network_generation: AtomicU64,
    last_network_fingerprint: Mutex<Option<String>>,
    last_watchdog_tick: Mutex<Option<u64>>,
    last_online: Mutex<Option<bool>>,
    mitm_start_in_progress: AtomicBool,
    tunnel_auto_resumed: AtomicBool,
    tailscale_auto_resumed: AtomicBool,
}

fn singleton() -> &'static AppSingleton {
    static S: OnceLock<AppSingleton> = OnceLock::new();
    S.get_or_init(|| AppSingleton {
        signal_handlers_registered: AtomicBool::new(false),
        watchdog_generation: AtomicU64::new(0),
        network_generation: AtomicU64::new(0),
        last_network_fingerprint: Mutex::new(None),
        last_watchdog_tick: Mutex::new(None),
        last_online: Mutex::new(None),
        mitm_start_in_progress: AtomicBool::new(false),
        tunnel_auto_resumed: AtomicBool::new(false),
        tailscale_auto_resumed: AtomicBool::new(false),
    })
}

fn now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

/// Jembatan future non-Send ke konteks async multi-thread: future
/// dibuat dan dijalankan sampai selesai di thread `spawn_blocking`
/// dengan runtime lokal current-thread (future-nya sendiri tidak pernah
/// menyeberangi thread). Dipakai untuk `enable_tunnel`/
/// `ensure_cloudflared`/`kill_all_bridges` yang di hilir memegang
/// `std::sync::MutexGuard` lintas await — pola yang sama dengan route
/// `tunnel/enable` yang sudah ada.
async fn via_local_runtime<Fut>(make: impl FnOnce() -> Fut + Send + 'static) -> Option<Fut::Output>
where
    Fut: std::future::Future + 'static,
    Fut::Output: Send + 'static,
{
    tokio::task::spawn_blocking(move || {
        let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().ok()?;
        Some(rt.block_on(make()))
    })
    .await
    .ok()
    .flatten()
}

// ── settings helpers (JS: getSettings dari localDb) ─────────────────────────

async fn get_settings(db: &DbPool) -> Value {
    crate::db::repos::settingsRepo::get_settings(db)
        .await
        .unwrap_or(Value::Null)
}

fn setting_bool(settings: &Value, key: &str) -> bool {
    settings.get(key).and_then(Value::as_bool) == Some(true)
}

// ── signal cleanup (register sekali, segera) ────────────────────────────────

/// Padanan cabang cleanup `process.on("SIGINT"/"SIGTERM")` asal:
/// removeAllDNSEntriesSync (best effort) → killAllBridges (best effort)
/// → killCloudflared → exit. Di Rust cleanup berjalan async di task
/// sinyal yang sama agar tidak butuh `block_in_place`; setelah cleanup,
/// `std::process::exit(0)` menggantikan `process.exit()` JS.
async fn run_signal_cleanup() {
    // removeAllDNSEntries — best effort, jangan pernah throw keluar.
    // ponytail: entri DNS yang butuh sudo password tidak bisa dibersihkan
    // tanpa password di cache; cabang tanpa password dibuang apa adanya
    // (fail-open di sini sama seperti try/catch asal).
    let password = crate::stub_mitm_manager::get_cached_password().unwrap_or_default();
    if password.is_empty() {
        tracing::warn!("[InitApp] signal cleanup: no sudo password cached, DNS entries best-effort");
    }
    crate::stub_mitm_dns_dnsConfig::remove_all_dns_entries(&password).await;
    // killAllBridges — async di asal, best effort; non-Send di hilir
    // (guard lintas await) → jembatan local-runtime.
    via_local_runtime(crate::stub_lib_mcp_stdioSseBridge::kill_all_bridges).await;
    kill_cloudflared(None);
}

fn register_signal_handlers_once() {
    let g = singleton();
    if g.signal_handlers_registered.swap(true, Ordering::SeqCst) {
        return;
    }
    tokio::spawn(async {
        let ctrl_c = async {
            let _ = tokio::signal::ctrl_c().await;
        };
        #[cfg(unix)]
        let terminate = async {
            if let Ok(mut sig) =
                tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())
            {
                sig.recv().await;
            }
        };
        #[cfg(not(unix))]
        let terminate = std::future::pending::<()>();
        tokio::select! {
            _ = ctrl_c => {}
            _ = terminate => {}
        }
        run_signal_cleanup().await;
        std::process::exit(0);
    });
}

// ── safe restart (4 guards) ─────────────────────────────────────────────────

async fn safe_restart_tunnel(db: &DbPool, reason: &str) {
    let svc = tunnel_mgr::get_tunnel_service();
    if !setting_bool(&get_settings(db).await, "tunnelEnabled") {
        return;
    }
    if svc.cancelled.load(Ordering::SeqCst) {
        return;
    }
    if svc.spawn_in_progress.load(Ordering::SeqCst) {
        return;
    }
    let force = is_force_restart_reason(reason);
    // Process alive = trust cloudflared (self-reconnects via --retries 99).
    if is_cloudflared_running() {
        return;
    }
    if !force && now_ms().saturating_sub(svc.last_restart_at.load(Ordering::SeqCst)) < RESTART_COOLDOWN_MS {
        tracing::info!("[Tunnel] degraded but cooldown active, skip ({reason})");
        return;
    }
    if !check_internet_async().await {
        return;
    }
    tracing::info!("[Tunnel] safeRestart ({reason}) — tunnel unreachable{}",
        if force { " [force]" } else { "" });
    let settings = get_settings(db).await;
    let port = settings
        .get("port")
        .and_then(Value::as_u64)
        .map(|p| p as u16)
        .unwrap_or(20228);
    // enable_tunnel non-Send di hilir (guard lintas await) → local-runtime.
    match via_local_runtime(move || tunnel_mgr::enable_tunnel(port)).await {
        Some(Ok(_)) => {
            svc.last_restart_at.store(now_ms(), Ordering::SeqCst);
            tracing::info!("[Tunnel] restart success");
        }
        Some(Err(e)) => {
            if !(e.contains("cloudflared killed") || e.contains("tunnel cancelled")) {
                tracing::info!("[Tunnel] restart failed: {e}");
            }
        }
        None => tracing::info!("[Tunnel] restart failed: local runtime unavailable"),
    }
}

async fn safe_restart_tailscale(db: &DbPool, reason: &str) {
    let svc = tailscale_mgr::get_tailscale_service();
    if !setting_bool(&get_settings(db).await, "tailscaleEnabled") {
        return;
    }
    if svc.cancelled.load(Ordering::SeqCst) {
        return;
    }
    if svc.spawn_in_progress.load(Ordering::SeqCst) {
        return;
    }
    let running = if reason == "startup" {
        is_tailscale_running_strict().await
    } else {
        is_tailscale_running()
    };
    if running {
        return;
    }
    // Daemon alive but funnel dropped → recover funnel only.
    let active_port = svc.active_local_port.lock().ok().and_then(|p| *p);
    if is_daemon_alive() {
        if let Some(port) = active_port {
            match start_funnel(port).await {
                Ok(_) => {
                    tracing::info!("[Tailscale] funnel re-established (daemon alive)");
                    return;
                }
                Err(e) => {
                    tracing::info!("[Tailscale] funnel recovery failed: {e}");
                    return;
                }
            }
        }
        return;
    }
    let force = is_force_restart_reason(reason);
    if !force && now_ms().saturating_sub(svc.last_restart_at.load(Ordering::SeqCst)) < RESTART_COOLDOWN_MS {
        tracing::info!("[Tailscale] degraded but cooldown active, skip ({reason})");
        return;
    }
    if !check_internet_async().await {
        return;
    }
    tracing::info!("[Tailscale] safeRestart ({reason}) — daemon not running{}",
        if force { " [force]" } else { "" });
    let settings = get_settings(db).await;
    let port = settings
        .get("port")
        .and_then(Value::as_u64)
        .map(|p| p as u16)
        .unwrap_or(20228);
    match tailscale_mgr::enable_tailscale(port).await {
        Ok(_) => {
            svc.last_restart_at.store(now_ms(), Ordering::SeqCst);
            tracing::info!("[Tailscale] restart success");
        }
        Err(e) => {
            if !(e.contains("tailscale killed") || e.contains("tailscale cancelled")) {
                tracing::info!("[Tailscale] restart failed: {e}");
            }
        }
    }
}

// ── watchdog (60s) ──────────────────────────────────────────────────────────

fn start_watchdog(db: DbPool) {
    let g = singleton();
    let gen = g.watchdog_generation.fetch_add(1, Ordering::SeqCst) + 1;
    tokio::spawn(async move {
        let mut interval = tokio::time::interval(Duration::from_millis(WATCHDOG_INTERVAL_MS.max(1)));
        interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
        loop {
            interval.tick().await;
            if singleton().watchdog_generation.load(Ordering::SeqCst) != gen {
                return;
            }
            safe_restart_tunnel(&db, "watchdog").await;
            safe_restart_tailscale(&db, "watchdog").await;
        }
    });
}

fn stop_watchdog() {
    singleton().watchdog_generation.fetch_add(1, Ordering::SeqCst);
}

// ── network monitor ─────────────────────────────────────────────────────────

/// `os.networkInterfaces()` JS — daftar IPv4 non-internal per interface,
/// difilter virtual-iface, terurut, digabung "|" (persis asal).
fn get_network_fingerprint() -> String {
    let mut active: Vec<String> = enumerate_ipv4().into_iter().collect();
    active.sort();
    active.join("|")
}

#[cfg(unix)]
fn enumerate_ipv4() -> Vec<String> {
    use std::ffi::CStr;
    use std::os::raw::{c_char, c_void};
    #[repr(C)]
    struct Ifaddrs {
        ifa_next: *mut Ifaddrs,
        ifa_name: *mut c_char,
        ifa_flags: u32,
        ifa_addr: *mut Sockaddr,
        ifa_netmask: *mut Sockaddr,
        ifa_ifu: *mut c_void,
        ifa_data: *mut c_void,
    }
    #[repr(C)]
    struct Sockaddr {
        sa_family: u16,
        sa_data: [u8; 14],
    }
    extern "C" {
        fn getifaddrs(ifap: *mut *mut Ifaddrs) -> i32;
        fn freeifaddrs(ifa: *mut Ifaddrs);
    }
    const AF_INET: u16 = 2;
    const IFF_LOOPBACK: u32 = 0x8;
    const IFF_UP: u32 = 0x1;
    let mut out = Vec::new();
    unsafe {
        let mut head: *mut Ifaddrs = std::ptr::null_mut();
        if getifaddrs(&mut head) != 0 || head.is_null() {
            return out;
        }
        let mut cur = head;
        while !cur.is_null() {
            let entry = &*cur;
            let name = if entry.ifa_name.is_null() {
                String::new()
            } else {
                CStr::from_ptr(entry.ifa_name).to_string_lossy().into_owned()
            };
            let addr_ptr = entry.ifa_addr;
            if !addr_ptr.is_null() {
                let sa = &*addr_ptr;
                if sa.sa_family == AF_INET
                    && entry.ifa_flags & IFF_UP != 0
                    && entry.ifa_flags & IFF_LOOPBACK == 0
                    && !is_virtual_iface(&name)
                {
                    let b = &sa.sa_data;
                    let ip = format!("{}.{}.{}.{}", b[2], b[3], b[4], b[5]);
                    out.push(format!("{name}:{ip}"));
                }
            }
            cur = entry.ifa_next;
        }
        freeifaddrs(head);
    }
    out
}

#[cfg(not(unix))]
fn enumerate_ipv4() -> Vec<String> {
    // Jaringan non-unix tidak di-enumerasi di sini; fingerprint kosong
    // berarti monitor hanya bereaksi pada sleep/online-edge.
    Vec::new()
}

fn start_network_monitor(db: DbPool) {
    let g = singleton();
    let gen = g.network_generation.fetch_add(1, Ordering::SeqCst) + 1;
    {
        let mut fp = g.last_network_fingerprint.lock().unwrap_or_else(|e| e.into_inner());
        *fp = Some(get_network_fingerprint());
        let mut tick = g.last_watchdog_tick.lock().unwrap_or_else(|e| e.into_inner());
        *tick = Some(now_ms());
        let mut online = g.last_online.lock().unwrap_or_else(|e| e.into_inner());
        *online = None;
    }
    tokio::spawn(async move {
        let mut interval =
            tokio::time::interval(Duration::from_millis(NETWORK_CHECK_INTERVAL_MS.max(1)));
        interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
        loop {
            interval.tick().await;
            if singleton().network_generation.load(Ordering::SeqCst) != gen {
                return;
            }
            let now = now_ms();
            let elapsed = {
                let mut tick = singleton()
                    .last_watchdog_tick
                    .lock()
                    .unwrap_or_else(|e| e.into_inner());
                let prev = tick.unwrap_or(now);
                *tick = Some(now);
                now.saturating_sub(prev)
            };
            let fingerprint = get_network_fingerprint();
            let network_changed = {
                let mut fp = singleton()
                    .last_network_fingerprint
                    .lock()
                    .unwrap_or_else(|e| e.into_inner());
                let changed = fp.as_deref() != Some(fingerprint.as_str());
                if changed {
                    *fp = Some(fingerprint.clone());
                }
                changed
            };
            let online = check_internet_async().await;
            let was_offline = {
                let mut lo = singleton().last_online.lock().unwrap_or_else(|e| e.into_inner());
                let was = *lo == Some(false);
                *lo = Some(online);
                was
            };
            if !online {
                continue;
            }
            let online_edge = was_offline;
            let was_sleep = elapsed > NETWORK_CHECK_INTERVAL_MS * 6;
            if !network_changed && !was_sleep && !online_edge {
                continue;
            }
            tokio::time::sleep(Duration::from_millis(NETWORK_SETTLE_MS)).await;
            let reason = if online_edge {
                "online"
            } else if was_sleep && network_changed {
                "sleep+netchange"
            } else if was_sleep {
                "sleep"
            } else {
                "netchange"
            };
            safe_restart_tunnel(&db, reason).await;
            safe_restart_tailscale(&db, reason).await;
        }
    });
}

fn stop_network_monitor() {
    let g = singleton();
    g.network_generation.fetch_add(1, Ordering::SeqCst);
    if let Ok(mut fp) = g.last_network_fingerprint.lock() {
        *fp = None;
    }
    if let Ok(mut lo) = g.last_online.lock() {
        *lo = None;
    }
}

// ── configureTunnelMonitoring ───────────────────────────────────────────────

/// `configureTunnelMonitoring(settings)` asal.
pub fn configure_tunnel_monitoring(db: &DbPool, settings: &Value) {
    if setting_bool(settings, "tunnelEnabled") || setting_bool(settings, "tailscaleEnabled") {
        start_watchdog(db.clone());
        start_network_monitor(db.clone());
        return;
    }
    stop_watchdog();
    stop_network_monitor();
}

// ── heavy startup ───────────────────────────────────────────────────────────

pub fn settings_hooks(db: &DbPool) -> crate::stub_mitm_manager::SettingsHooks {
    let db_get = db.clone();
    let db_update = db.clone();
    crate::stub_mitm_manager::SettingsHooks {
        get: Box::new(move || {
            let db = db_get.clone();
            tokio::task::block_in_place(|| {
                let rt = tokio::runtime::Handle::current();
                rt.block_on(crate::db::repos::settingsRepo::get_settings(&db))
                    .unwrap_or(Value::Null)
            })
        }),
        update: Box::new(move |updates: Value| {
            let db = db_update.clone();
            tokio::task::block_in_place(|| {
                let rt = tokio::runtime::Handle::current();
                let _ = rt.block_on(crate::db::repos::settingsRepo::update_settings(&db, &updates));
            });
        }),
    }
}

async fn auto_start_mitm(db: &DbPool, settings: &Value) {
    let g = singleton();
    if g.mitm_start_in_progress.swap(true, Ordering::SeqCst) {
        return;
    }
    let result: Result<(), String> = async {
        if !setting_bool(settings, "mitmEnabled") {
            return Ok(());
        }
        let status = crate::stub_mitm_manager::get_mitm_status().await;
        if status.running {
            return Ok(());
        }
        let hooks = settings_hooks(db);
        let password = crate::stub_mitm_manager::load_encrypted_password(Some(&hooks));
        if password.is_none() && crate::stub_mitm_manager::get_cached_password().is_none() {
            if !cfg!(windows) {
                tracing::info!("[InitApp] MITM was enabled but no saved password found, skipping auto-start");
                return Ok(());
            }
        }
        let keys = crate::db::repos::apiKeysRepo::get_api_keys(db)
            .await
            .map_err(|e| e.to_string())?;
        let active_key = keys
            .iter()
            .find(|k| k.get("isActive").and_then(Value::as_bool) != Some(false))
            .and_then(|k| k.get("key").and_then(Value::as_str))
            .unwrap_or("sk_9router")
            .to_string();
        tracing::info!("[InitApp] MITM was enabled, auto-starting...");
        crate::stub_mitm_manager::start_server(
            Some(&hooks),
            Some(&active_key),
            password.as_deref(),
            false,
        )
        .await
        .map_err(|e| e.to_string())?;
        tracing::info!("[InitApp] MITM auto-started");
        // asal: try { await restoreToolDNS(password) } catch log — di Rust
        // restore_tool_dns fail-open per-tool (sudah log internal).
        crate::stub_mitm_manager::restore_tool_dns(Some(&hooks), password.as_deref()).await;
        tracing::info!("[InitApp] DNS restored from saved state");
        Ok(())
    }
    .await;
    if let Err(e) = result {
        tracing::info!("[InitApp] MITM auto-start failed: {e}");
    }
    g.mitm_start_in_progress.store(false, Ordering::SeqCst);
}

/// `runHeavyStartup()` asal.
async fn run_heavy_startup(db: &DbPool) {
    // cleanupProviderConnections (best effort-ish seperti asal: await
    // tanpa catch khusus — kegagalan dicatat lalu lanjut ke settings).
    if let Err(e) = crate::db::repos::connectionsRepo::cleanup_provider_connections(db).await {
        tracing::warn!("[InitApp] cleanupProviderConnections failed: {e}");
    }
    let settings = get_settings(db).await;
    let g = singleton();

    if setting_bool(&settings, "tunnelEnabled") && !g.tunnel_auto_resumed.swap(true, Ordering::SeqCst) {
        tracing::info!("[InitApp] Tunnel was enabled, auto-resuming...");
        let db2 = db.clone();
        tokio::spawn(async move {
            safe_restart_tunnel(&db2, "startup").await;
        });
    }

    if setting_bool(&settings, "tailscaleEnabled") && !g.tailscale_auto_resumed.swap(true, Ordering::SeqCst) {
        tracing::info!("[InitApp] Tailscale was enabled, auto-resuming...");
        let db2 = db.clone();
        tokio::spawn(async move {
            safe_restart_tailscale(&db2, "startup").await;
        });
    }

    if setting_bool(&settings, "tunnelEnabled") {
        tokio::spawn(async move {
            // ensure_cloudflared non-Send di hilir → local-runtime.
            match via_local_runtime(ensure_cloudflared).await {
                Some(Err(e)) => tracing::info!("[InitApp] ensureCloudflared failed: {e}"),
                Some(Ok(_)) => {}
                None => tracing::info!("[InitApp] ensureCloudflared failed: local runtime unavailable"),
            }
        });
    }

    if setting_bool(&settings, "mitmEnabled") {
        if let Err(e) = crate::stub_lib_mitmAliasCache::sync_to_json(db).await {
            tracing::info!("[InitApp] MITM alias cache sync failed: {e}");
        }
        auto_start_mitm(db, &settings).await;
    }

    configure_tunnel_monitoring(db, &settings);

    // Quota auto-ping + background token refresh: sudah distart dari
    // main.rs/route settings (lihat catatan header modul).
}

/// `initializeApp()` asal — register handler segera, heavy startup
/// ditunda. Di Rust db pool eksplisit; pemanggilan idempotent.
pub fn initialize_app(db: &DbPool) {
    register_signal_handlers_once();
    // process.setMaxListeners(20) asal — Node-only, tidak ada padanan di Rust.

    // setTunnelUnexpectedExitCallback — callback sinkron asal memicu
    // async restart; di Rust jembatan via spawn dari runtime aktif.
    let db_cb = db.clone();
    tunnel_mgr::set_tunnel_unexpected_exit_callback(Some(move || {
        let db = db_cb.clone();
        if let Ok(handle) = tokio::runtime::Handle::try_current() {
            handle.spawn(async move {
                safe_restart_tunnel(&db, "unexpected-exit").await;
            });
        }
    }));

    let db_deferred = db.clone();
    tokio::spawn(async move {
        tokio::time::sleep(Duration::from_millis(STARTUP_DEFER_MS)).await;
        // runHeavyStartup asal: `.catch(e => console.error(...))`.
        run_heavy_startup(&db_deferred).await;
    });
}

pub fn module_name() -> &'static str {
    "src/shared/services/initializeApp.js"
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn force_reasons_match_js_regex() {
        for r in ["startup", "netchange", "sleep", "sleep+netchange", "online", "unexpected-exit"] {
            assert!(is_force_restart_reason(r), "{r}");
        }
        for r in ["watchdog", "", "Startup", "netchanges"] {
            assert!(!is_force_restart_reason(r), "{r}");
        }
    }

    #[test]
    fn fingerprint_builds_sorted_active_list() {
        let fp = get_network_fingerprint();
        // Kontrak: string bergabung "|" (boleh kosong di sandbox tanpa iface cocok).
        let parts: Vec<&str> = if fp.is_empty() { Vec::new() } else { fp.split('|').collect() };
        let mut sorted = parts.clone();
        sorted.sort();
        assert_eq!(parts, sorted);
        for p in &parts {
            assert!(p.contains(':'), "bentuk name:ip — {p}");
        }
    }

    #[test]
    fn setting_bool_reads_only_true() {
        assert!(setting_bool(&serde_json::json!({"tunnelEnabled": true}), "tunnelEnabled"));
        assert!(!setting_bool(&serde_json::json!({"tunnelEnabled": false}), "tunnelEnabled"));
        assert!(!setting_bool(&serde_json::json!({}), "tunnelEnabled"));
    }

}
