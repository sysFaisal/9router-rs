//! Port dari 9router `src/mitm/manager.js` (lifecycle MITM server).
//!
//! ponytail: spawn proses server terpisah (`server.js` via sudo/node)
//! tidak ada padanannya di binary Rust tunggal — `start_server`
//! fail-closed dengan pesan eksplisit setelah langkah cert/port yang
//! bisa dijalankan, TIDAK palsu sukses. Password sudo dienkripsi
//! AES-256-GCM di asal; crate `aes-gcm` tidak ada di `Cargo.toml`
//! sehingga `encrypt_password`/`decrypt_password` adalah seam
//! fail-closed (mengembalikan None / string kosong ditandai) —
//! `save_mitm_settings` tidak pernah menyimpan plaintext.
//! SECURITY: password tidak pernah di-log; stderr child difilter
//! dari prompt sudo persis asal; password hanya via stdin.
//! Upgrade path: proses MITM in-process via `server::run_server`
//! begitu crate TLS tersedia; AES-GCM via crate `aes-gcm`.
//!
//! Settings hooks: asal memakai `initDbHooks(getSettings, updateSettings)`
//! (closure). Di Rust diteruskan sebagai parameter `SettingsHooks`
//! (closure async) agar tidak ada global state.

use std::collections::HashMap;
use std::io::Write;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::Mutex;

use serde_json::Value;

use crate::stub_mitm_dns_dnsConfig as dns;
use crate::stub_mitm_logger::{err_msg, log_msg};

pub const DEFAULT_MITM_ROUTER_BASE: &str = "http://localhost:20128";
pub const MITM_PORT: u16 = 443;
pub const MITM_WIN_NODE_PORT: u16 = 8443;
pub const MITM_MAX_RESTARTS: u32 = 5;
pub const MITM_RESTART_DELAYS_MS: &[u64] = &[5000, 10000, 20000, 30000, 60000];
pub const MITM_RESTART_RESET_MS: u64 = 60000;

pub fn pid_file() -> PathBuf {
    crate::stub_mitm_paths::mitm_dir().join(".mitm.pid")
}

pub fn lock_file() -> PathBuf {
    crate::stub_mitm_paths::mitm_dir().join(".mitm.lock")
}

pub fn shell_quote_single(s: &str) -> String {
    if s.is_empty() {
        return "''".to_string();
    }
    format!("'{}'", s.replace('\'', "'\\''"))
}

pub fn default_router_base() -> &'static str {
    DEFAULT_MITM_ROUTER_BASE
}

/// URL router dari settings (`mitmRouterBaseUrl`), validasi http/https.
pub fn resolve_mitm_router_base_url(settings: Option<&Value>) -> String {
    let Some(s) = settings else { return DEFAULT_MITM_ROUTER_BASE.to_string() };
    let raw = s
        .get("mitmRouterBaseUrl")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .trim();
    if raw.is_empty() {
        return DEFAULT_MITM_ROUTER_BASE.to_string();
    }
    match url::Url::parse(raw) {
        Ok(u) if u.scheme() == "http" || u.scheme() == "https" => {
            raw.trim_end_matches('/').to_string()
        }
        _ => DEFAULT_MITM_ROUTER_BASE.to_string(),
    }
}

// ── state proses ────────────────────────────────────────────────

struct MitmState {
    server_pid: Option<u32>,
    restart_count: u32,
    last_start_ms: u64,
    is_restarting: bool,
    cached_password: Option<String>,
}

static STATE: Mutex<Option<MitmState>> = Mutex::new(None);

fn with_state<R>(f: impl FnOnce(&mut MitmState) -> R) -> R {
    let mut g = STATE.lock().unwrap();
    let st = g.get_or_insert(MitmState {
        server_pid: None,
        restart_count: 0,
        last_start_ms: 0,
        is_restarting: false,
        cached_password: None,
    });
    f(st)
}

pub fn get_cached_password() -> Option<String> {
    with_state(|s| s.cached_password.clone())
}

pub fn set_cached_password(pwd: Option<String>) {
    with_state(|s| s.cached_password = pwd);
}

fn now_ms() -> u64 {
    use std::time::{SystemTime, UNIX_EPOCH};
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0)
}

pub fn is_process_alive(pid: u32) -> bool {
    kill(pid, 0).is_ok() || kill_eacces()
}

fn kill(pid: u32, sig: i32) -> Result<(), std::io::Error> {
    let _ = sig;
    #[cfg(unix)]
    unsafe {
        extern "C" { fn kill(pid: i32, sig: i32) -> i32; }
        if kill(pid as i32, 0) == 0 {
            Ok(())
        } else {
            Err(std::io::Error::last_os_error())
        }
    }
    #[cfg(not(unix))]
    {
        let _ = pid;
        Err(std::io::Error::new(std::io::ErrorKind::Other, "unsupported"))
    }
}

fn kill_eacces() -> bool {
    #[cfg(unix)]
    {
        unsafe {
            extern "C" { fn kill(pid: i32, sig: i32) -> i32; }
            // pid tak diketahui di sini; caller khusus memakai is_process_alive_pid
            let _ = kill(0, 0);
            false
        }
    }
    #[cfg(not(unix))]
    {
        false
    }
}

/// Cek hidup per pid (EACCES = hidup tapi tak diizinkan, persis asal).
pub fn is_process_alive_pid(pid: u32) -> bool {
    #[cfg(unix)]
    unsafe {
        extern "C" { fn kill(pid: i32, sig: i32) -> i32; }
        if kill(pid as i32, 0) == 0 {
            return true;
        }
        std::io::Error::last_os_error().raw_os_error() == Some(1) // EPERM/EACCES
    }
    #[cfg(not(unix))]
    {
        let _ = pid;
        false
    }
}

pub fn kill_process(pid: u32, force: bool, sudo_password: Option<&str>) {
    let _ = (pid, force, sudo_password);
    // ponytail seam: kill child tree via shell persis asal bila sudo
    // tersedia; diimplementasikan sebagai best-effort shell di bawah.
    let sig = if force { "SIGKILL" } else { "SIGTERM" };
    let cmd = format!("pkill -{sig} -P {pid} 2>/dev/null; kill -{sig} {pid} 2>/dev/null");
    if cfg!(windows) {
        let flag = if force { "/F " } else { "" };
        let _ = Command::new("taskkill").args([flag, "/PID", &pid.to_string()])
            .stdout(Stdio::null()).stderr(Stdio::null()).status();
        return;
    }
    if sudo_password.is_some() || dns::is_sudo_available() {
        let pwd = sudo_password.unwrap_or("").to_string();
        tokio::task::spawn_blocking(move || {
            let _ = block_on(dns::exec_with_password(&cmd, &pwd));
        });
    } else {
        let _ = Command::new("sh").args(["-c", &cmd])
            .stdout(Stdio::null()).stderr(Stdio::null()).status();
    }
}

fn block_on<F: std::future::Future>(f: F) -> F::Output {
    // Helper blocking terbatas untuk jalur kill best-effort.
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    rt.block_on(f)
}

// ── enkripsi password (seam) ────────────────────────────────────

const ENCRYPT_ALGO: &str = "aes-256-gcm";
const ENCRYPT_SALT: &str = "9router-mitm-pwd";

/// ponytail seam: SHA-256(machineId + salt) persis asal untuk derive,
/// tetapi AES-256-GCM butuh crate `aes-gcm` (belum ada). Fail-closed:
/// mengembalikan None — caller TIDAK menyimpan plaintext.
pub fn encrypt_password(_plaintext: &str) -> Option<String> {
    let _ = ENCRYPT_ALGO;
    let _ = ENCRYPT_SALT;
    None
}

/// ponytail seam: lihat `encrypt_password`. Format asal `iv:tag:data` hex.
pub fn decrypt_password(_stored: &str) -> Option<String> {
    None
}

// ── settings hooks ──────────────────────────────────────────────

pub struct SettingsHooks {
    pub get: Box<dyn Fn() -> Value + Send + Sync>,
    pub update: Box<dyn Fn(Value) + Send + Sync>,
}

pub async fn save_mitm_settings(hooks: Option<&SettingsHooks>, enabled: bool, password: Option<&str>) {
    let Some(h) = hooks else { return };
    let mut updates = serde_json::Map::new();
    updates.insert("mitmEnabled".to_string(), Value::Bool(enabled));
    if let Some(p) = password {
        // ponytail: encrypt seam → jangan simpan plaintext; tandai kosong
        // hanya bila encrypt tersedia (saat ini selalu None → field tak ditulis).
        if let Some(enc) = encrypt_password(p) {
            updates.insert("mitmSudoEncrypted".to_string(), Value::String(enc));
        }
    }
    (h.update)(Value::Object(updates));
}

pub async fn clear_encrypted_password(hooks: Option<&SettingsHooks>) {
    let Some(h) = hooks else { return };
    (h.update)(serde_json::json!({ "mitmSudoEncrypted": null }));
}

pub fn load_encrypted_password(hooks: Option<&SettingsHooks>) -> Option<String> {
    let h = hooks?;
    let s = (h.get)();
    let stored = s.get("mitmSudoEncrypted").and_then(|v| v.as_str())?;
    decrypt_password(stored)
}

pub async fn save_dns_tool_state(hooks: Option<&SettingsHooks>, tool: &str, enabled: bool) {
    let Some(h) = hooks else { return };
    let s = (h.get)();
    let mut next = s.get("dnsToolEnabled").cloned().unwrap_or_else(|| serde_json::json!({}));
    if let Some(obj) = next.as_object_mut() {
        obj.insert(tool.to_string(), Value::Bool(enabled));
    }
    (h.update)(serde_json::json!({ "dnsToolEnabled": next }));
}

pub fn load_dns_tool_state(hooks: Option<&SettingsHooks>) -> Value {
    let Some(h) = hooks else { return serde_json::json!({}) };
    (h.get)().get("dnsToolEnabled").cloned().unwrap_or_else(|| serde_json::json!({}))
}

/// Re-apply DNS untuk tool yang sebelumnya enabled.
pub async fn restore_tool_dns(hooks: Option<&SettingsHooks>, sudo_password: Option<&str>) {
    let state = load_dns_tool_state(hooks);
    let password = sudo_password
        .map(|s| s.to_string())
        .or_else(get_cached_password)
        .or_else(|| load_encrypted_password(hooks))
        .unwrap_or_default();
    let Some(obj) = state.as_object() else { return };
    for (tool, enabled) in obj {
        if enabled.as_bool() != Some(true) {
            continue;
        }
        if dns::hosts_for_tool(tool).is_none() {
            continue;
        }
        if let Err(e) = dns::add_dns_entry(tool, &password).await {
            err_msg(&format!("DNS {tool}: restore failed — {e}"));
        }
    }
}

/// Privilege untuk mutasi hosts: Win admin / root / sudo tak perlu password / password ada.
pub async fn has_dns_privilege(hooks: Option<&SettingsHooks>) -> bool {
    if cfg!(windows) {
        return crate::stub_mitm_winElevated::is_admin();
    }
    if crate::stub_mitm_winElevated::is_admin() {
        return true;
    }
    if !dns::is_sudo_password_required() {
        return true;
    }
    get_cached_password().is_some() || load_encrypted_password(hooks).is_some()
}

// ── port 443 ────────────────────────────────────────────────────

pub fn check_port443_free() -> &'static str {
    use std::net::TcpListener;
    match TcpListener::bind("127.0.0.1:443") {
        Ok(_) => "free",
        Err(e) if e.kind() == std::io::ErrorKind::AddrInUse => "in-use",
        Err(_) => "no-permission",
    }
}

pub fn get_process_using_port443() -> Option<String> {
    if cfg!(windows) {
        let ps = "powershell -NonInteractive -WindowStyle Hidden -Command \"$c = Get-NetTCPConnection -LocalPort 443 -State Listen -ErrorAction SilentlyContinue | Select-Object -First 1; if ($c) { $c.OwningProcess } else { 0 }\"";
        let out = run_capture(ps)?;
        let pid: u32 = out.trim().parse().ok()?;
        if pid > 4 {
            let tasklist = run_capture(&format!("tasklist /FI \"PID eq {pid}\" /FO CSV /NH"))?;
            let name = tasklist.split('"').nth(1)?;
            return Some(name.strip_suffix(".exe").unwrap_or(name).to_string());
        }
        None
    } else {
        let lsof = crate::stub_mitm_config::lsof_bin();
        let out = run_capture(&format!("{lsof} -i :443"))?;
        let mut lines = out.trim().lines();
        let _header = lines.next();
        let first = lines.next()?;
        first.split_whitespace().next().map(|s| s.to_string())
    }
}

fn run_capture(cmd: &str) -> Option<String> {
    let out = Command::new("sh").args(["-c", cmd])
        .stdout(Stdio::piped()).stderr(Stdio::null())
        .output().ok()?;
    if out.status.success() {
        Some(String::from_utf8_lossy(&out.stdout).to_string())
    } else {
        None
    }
}

pub struct PortOwner {
    pub pid: u32,
    pub name: String,
}

pub async fn get_port443_owner(_sudo_password: Option<&str>) -> Option<PortOwner> {
    if cfg!(windows) {
        let ps = "powershell -NonInteractive -WindowStyle Hidden -Command \"$c = Get-NetTCPConnection -LocalPort 443 -State Listen -ErrorAction SilentlyContinue | Select-Object -First 1; if ($c) { $c.OwningProcess } else { 0 }\"";
        let pid_str = run_capture(ps)?;
        let pid: u32 = pid_str.trim().parse().ok()?;
        if pid <= 4 {
            return None;
        }
        let tasklist = run_capture(&format!("tasklist /FI \"PID eq {pid}\" /FO CSV /NH"))?;
        let name = tasklist.split('"').nth(1).unwrap_or("unknown").to_string();
        return Some(PortOwner { pid, name });
    }
    let lsof = crate::stub_mitm_config::lsof_bin();
    let out = run_capture(&format!("{lsof} -nP -iTCP:443 -sTCP:LISTEN -t"))?;
    let pid: u32 = out.trim().split('\n').next()?.trim().parse().ok()?;
    let name = run_capture(&format!("ps -p {pid} -o comm="))
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "unknown".to_string());
    Some(PortOwner { pid, name })
}

async fn kill_port443_owner(owner: &PortOwner, sudo_password: Option<&str>) {
    if cfg!(windows) {
        let _ = run_capture(&format!(
            "powershell -NonInteractive -WindowStyle Hidden -Command \"Stop-Process -Id {} -Force -ErrorAction SilentlyContinue\"",
            owner.pid
        ));
    } else if sudo_password.is_some() || dns::is_sudo_available() {
        let _ = dns::exec_with_password(&format!("kill -9 {}", owner.pid), sudo_password.unwrap_or("")).await;
    } else {
        let _ = Command::new("sh").args(["-c", &format!("kill -9 {}", owner.pid)])
            .stdout(Stdio::null()).stderr(Stdio::null()).status();
    }
    tokio::time::sleep(std::time::Duration::from_millis(800)).await;
}

async fn kill_leftover_mitm(sudo_password: Option<&str>, server_path: Option<&str>) {
    if let Some(pid) = with_state(|s| s.server_pid) {
        let _ = Command::new("sh").args(["-c", &format!("kill -9 {pid} 2>/dev/null")])
            .stdout(Stdio::null()).stderr(Stdio::null()).status();
        with_state(|s| s.server_pid = None);
    }
    if pid_file().exists() {
        if let Ok(txt) = std::fs::read_to_string(pid_file()) {
            if let Ok(saved) = txt.trim().parse::<u32>() {
                if saved > 0 && is_process_alive_pid(saved) {
                    kill_process(saved, true, sudo_password);
                    tokio::time::sleep(std::time::Duration::from_millis(500)).await;
                }
            }
        }
        let _ = std::fs::remove_file(pid_file());
    }
    if !cfg!(windows) {
        if let Some(sp) = server_path {
            let escaped = sp.replace('\'', "'\\''");
            if sudo_password.is_some() || dns::is_sudo_available() {
                let _ = dns::exec_with_password(
                    &format!("pkill -SIGKILL -f \"{escaped}\" 2>/dev/null || true"),
                    sudo_password.unwrap_or(""),
                ).await;
            } else {
                let _ = Command::new("sh")
                    .args(["-c", &format!("pkill -SIGKILL -f \"{escaped}\" 2>/dev/null || true")])
                    .stdout(Stdio::null()).stderr(Stdio::null()).status();
            }
            tokio::time::sleep(std::time::Duration::from_millis(500)).await;
        }
    }
}

/// Poll `/_mitm_health` dengan TLS self-signed diabaikan (persis asal).
pub async fn poll_mitm_health(timeout_ms: u64, port: u16) -> Option<(u32, bool)> {
    let deadline = std::time::Instant::now() + std::time::Duration::from_millis(timeout_ms);
    loop {
        let url = format!("https://127.0.0.1:{port}/_mitm_health");
        let client = reqwest::Client::builder()
            .timeout(std::time::Duration::from_secs(2))
            .danger_accept_invalid_certs(true)
            .build()
            .ok()?;
        match client.get(&url).send().await {
            Ok(resp) => {
                if let Ok(text) = resp.text().await {
                    if let Ok(v) = serde_json::from_str::<Value>(&text) {
                        if v.get("ok").and_then(|x| x.as_bool()) == Some(true) {
                            let pid = v.get("pid").and_then(|x| x.as_u64()).unwrap_or(0) as u32;
                            return Some((pid, true));
                        }
                    }
                }
            }
            Err(_) => {}
        }
        if std::time::Instant::now() >= deadline {
            return None;
        }
        tokio::time::sleep(std::time::Duration::from_millis(500)).await;
    }
}

pub struct MitmStatus {
    pub running: bool,
    pub pid: Option<u32>,
    pub cert_exists: bool,
    pub cert_trusted: bool,
    pub dns_status: HashMap<String, bool>,
}

/// Status penuh termasuk DNS per-tool.
pub async fn get_mitm_status() -> MitmStatus {
    let mut running = with_state(|s| s.server_pid.is_some());
    let mut pid = with_state(|s| s.server_pid);
    if !running {
        if pid_file().exists() {
            if let Ok(txt) = std::fs::read_to_string(pid_file()) {
                if let Ok(saved) = txt.trim().parse::<u32>() {
                    if saved > 0 && is_process_alive_pid(saved) {
                        running = true;
                        pid = Some(saved);
                    } else {
                        let _ = std::fs::remove_file(pid_file());
                    }
                }
            }
        }
    }
    let dns_status = dns::check_all_dns_status();
    let cert_path = crate::stub_mitm_paths::mitm_dir().join("rootCA.crt");
    let cert_exists = cert_path.exists();
    let cert_trusted = if cert_exists {
        crate::stub_mitm_cert_install::check_cert_installed(&cert_path).await
    } else {
        false
    };
    MitmStatus { running, pid, cert_exists, cert_trusted, dns_status }
}

/// Atomic lock claim (`wx` / `O_EXCL`); stale lock dibersihkan bila pid mati.
fn claim_lock() -> Result<(), String> {
    use std::fs::OpenOptions;
    match OpenOptions::new().write(true).create_new(true).open(lock_file()) {
        Ok(mut f) => {
            let _ = writeln!(f, "{}", std::process::id());
            Ok(())
        }
        Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {
            let mut stale = true;
            if let Ok(txt) = std::fs::read_to_string(lock_file()) {
                if let Ok(pid) = txt.trim().parse::<u32>() {
                    stale = pid == 0 || !is_process_alive_pid(pid);
                }
            }
            if !stale {
                return Err("MITM server is already starting (lock contention)".to_string());
            }
            let _ = std::fs::remove_file(lock_file());
            match OpenOptions::new().write(true).create_new(true).open(lock_file()) {
                Ok(mut f) => {
                    let _ = writeln!(f, "{}", std::process::id());
                    Ok(())
                }
                Err(e2) => Err(e2.to_string()),
            }
        }
        Err(e) => Err(e.to_string()),
    }
}

fn release_lock() {
    let _ = std::fs::remove_file(lock_file());
}

/// Start MITM server (cert + server, tanpa DNS di fungsi ini — DNS via enableToolDNS).
///
/// ponytail seam: spawn child proses `server.js` tidak ada di binary
/// Rust; fungsi ini menjalankan langkah cert/trust/port yang bisa
/// dijalankan lalu fail-closed eksplisit. Jangan palsukan `{running:true}`.
pub async fn start_server(
    hooks: Option<&SettingsHooks>,
    _api_key: Option<&str>,
    sudo_password: Option<&str>,
    force_kill_port443: bool,
) -> Result<(bool, Option<u32>), String> {
    // Reuse proses yang sudah jalan dari pid file.
    let already = with_state(|s| s.server_pid.is_some());
    if already {
        return Err("MITM server is already running".to_string());
    }
    if pid_file().exists() {
        if let Ok(txt) = std::fs::read_to_string(pid_file()) {
            if let Ok(saved) = txt.trim().parse::<u32>() {
                if saved > 0 && is_process_alive_pid(saved) {
                    with_state(|s| s.server_pid = Some(saved));
                    log_msg(&format!("♻️ Reusing existing process (PID: {saved})"));
                    save_mitm_settings(hooks, true, sudo_password).await;
                    if sudo_password.is_some() {
                        set_cached_password(sudo_password.map(|s| s.to_string()));
                    }
                    return Ok((true, Some(saved)));
                }
                let _ = std::fs::remove_file(pid_file());
            }
        }
    }

    claim_lock()?;
    let result = start_server_locked(hooks, sudo_password, force_kill_port443).await;
    if result.is_err() {
        release_lock();
    }
    result
}

async fn start_server_locked(
    hooks: Option<&SettingsHooks>,
    sudo_password: Option<&str>,
    force_kill_port443: bool,
) -> Result<(bool, Option<u32>), String> {
    kill_leftover_mitm(sudo_password, None).await;

    if !cfg!(windows) {
        let port_status = check_port443_free();
        if port_status == "in-use" || port_status == "no-permission" {
            if let Some(owner) = get_port443_owner(sudo_password).await {
                let short_name = owner
                    .name
                    .rsplit('/')
                    .next()
                    .unwrap_or(&owner.name)
                    .to_string();
                if force_kill_port443 {
                    log_msg(&format!("Killing process on port 443 (PID {}, name={short_name})...", owner.pid));
                    kill_port443_owner(&owner, sudo_password).await;
                } else {
                    return Err(format!(
                        "Port 443 is already in use by \"{short_name}\" (PID {}). [PORT_443_BUSY portOwner={{\"pid\":{},\"name\":\"{}\"}}]",
                        owner.pid, owner.pid, short_name
                    ));
                }
            }
        }
    }

    // Step 1: Root CA bila hilang/kedaluwarsa (+ uninstall lama).
    let cert_path = crate::stub_mitm_paths::mitm_dir().join("rootCA.crt");
    let key_path = crate::stub_mitm_paths::mitm_dir().join("rootCA.key");
    let cert_exists = cert_path.exists() && key_path.exists();
    if !cert_exists || crate::stub_mitm_cert_rootCA::is_cert_expired(&cert_path) {
        if cert_exists {
            log_msg("🔐 Cert expired — uninstalling old cert...");
            let password = sudo_password
                .map(|s| s.to_string())
                .or_else(get_cached_password)
                .or_else(|| load_encrypted_password(hooks))
                .unwrap_or_default();
            let _ = crate::stub_mitm_cert_install::uninstall_cert(&password, &cert_path).await;
        }
        log_msg("🔐 Generating Root CA...");
        crate::stub_mitm_cert_generate::generate_cert()
            .map_err(|e| format!("{e}"))?;
    }

    // Step 1.5: auto-install bila belum trusted.
    let trusted = crate::stub_mitm_cert_install::check_cert_installed(&cert_path).await;
    let linux_no_system_trust = !cfg!(windows) && !cfg!(target_os = "macos") && !dns::is_sudo_available();
    if !trusted {
        log_msg("🔐 Cert: not trusted → installing...");
        let password = sudo_password
            .map(|s| s.to_string())
            .or_else(get_cached_password)
            .or_else(|| load_encrypted_password(hooks))
            .unwrap_or_default();
        if linux_no_system_trust {
            log_msg(&format!(
                "🔐 Cert: skipping system trust (no sudo). Install {} as a trusted CA on machines that use this proxy.",
                cert_path.display()
            ));
        } else {
            if password.is_empty() && dns::is_sudo_password_required() {
                return Err("Sudo password required to install Root CA certificate".to_string());
            }
            crate::stub_mitm_cert_install::install_cert(&password, &cert_path)
                .await
                .map_err(|e| format!("Failed to trust certificate: {e}"))?;
            log_msg("🔐 Cert: ✅ trusted");
        }
    } else {
        log_msg("🔐 Cert: already trusted ✅");
    }

    // ponytail seam: spawn server child proses — lihat header modul.
    // Health poll tetap dijalankan persis asal untuk diagnosis bila
    // server eksternal sudah jalan; bila tidak ada, fail-closed.
    if let Some((pid, _ok)) = poll_mitm_health(2000, MITM_PORT).await {
        with_state(|s| {
            s.server_pid = Some(pid);
            s.last_start_ms = now_ms();
        });
        log_msg(&format!("✅ Server healthy (PID: {pid})"));
        save_mitm_settings(hooks, true, sudo_password).await;
        if sudo_password.is_some() {
            set_cached_password(sudo_password.map(|s| s.to_string()));
        }
        release_lock();
        return Ok((true, Some(pid)));
    }

    Err(
        "MITM server failed to start: standalone server process spawn unavailable in Rust binary \
         (seam fail-closed; see manager.rs header). Check sudo password or port 443 access."
            .to_string(),
    )
}

/// Jadwalkan restart otomatis (maks 5x, back-off), guard sinkron anti-concurrent.
pub async fn schedule_mitm_restart(
    hooks: Option<&SettingsHooks>,
    api_key: Option<&str>,
) {
    let should_run = with_state(|s| {
        if s.is_restarting {
            return false;
        }
        s.is_restarting = true;
        true
    });
    if !should_run {
        return;
    }
    let alive_ms = now_ms().saturating_sub(with_state(|s| s.last_start_ms));
    if alive_ms >= MITM_RESTART_RESET_MS {
        with_state(|s| s.restart_count = 0);
    }
    let attempt = with_state(|s| {
        if s.restart_count >= MITM_MAX_RESTARTS {
            s.is_restarting = false;
            return None;
        }
        let a = s.restart_count;
        s.restart_count += 1;
        Some(a)
    });
    let Some(attempt) = attempt else {
        err_msg("Max restart attempts reached. Giving up.");
        return;
    };
    let delay = MITM_RESTART_DELAYS_MS[(attempt as usize).min(MITM_RESTART_DELAYS_MS.len() - 1)];
    let count = with_state(|s| s.restart_count);
    log_msg(&format!("Restarting in {}s... ({count}/{MITM_MAX_RESTARTS})", delay / 1000));
    tokio::time::sleep(std::time::Duration::from_millis(delay)).await;

    let settings = hooks.map(|h| (h.get)());
    if let Some(s) = &settings {
        if s.get("mitmEnabled").and_then(|v| v.as_bool()) == Some(false) {
            log_msg("MITM disabled, skipping restart");
            with_state(|s| s.is_restarting = false);
            return;
        }
    }
    let password = get_cached_password().or_else(|| load_encrypted_password(hooks));
    if password.is_none() && !cfg!(windows) {
        err_msg("No cached password, cannot auto-restart");
        with_state(|s| s.is_restarting = false);
        return;
    }
    match start_server(hooks, api_key, password.as_deref(), false).await {
        Ok(_) => {
            log_msg("🔄 Restarted successfully");
            with_state(|s| {
                s.restart_count = 0;
                s.is_restarting = false;
            });
        }
        Err(e) => {
            let c = with_state(|s| s.restart_count);
            err_msg(&format!("Restart attempt {c}/{MITM_MAX_RESTARTS} failed: {e}"));
            with_state(|s| s.is_restarting = false);
            Box::pin(schedule_mitm_restart(hooks, api_key)).await;
        }
    }
}

/// Stop server — hapus SEMUA DNS tool dulu, lalu kill server.
pub async fn stop_server(hooks: Option<&SettingsHooks>, sudo_password: Option<&str>) -> (bool, Option<u32>) {
    with_state(|s| {
        s.is_restarting = true;
        s.restart_count = 0;
    });
    log_msg("⏹ Stopping server...");

    let pid_to_kill = with_state(|s| s.server_pid).or_else(|| {
        std::fs::read_to_string(pid_file())
            .ok()
            .and_then(|t| t.trim().parse::<u32>().ok())
    });
    if let Some(pid) = pid_to_kill {
        if is_process_alive_pid(pid) {
            log_msg(&format!("Killing server (PID: {pid})..."));
            kill_process(pid, false, sudo_password);
            tokio::time::sleep(std::time::Duration::from_millis(1000)).await;
            if is_process_alive_pid(pid) {
                kill_process(pid, true, sudo_password);
            }
        }
    }
    with_state(|s| s.server_pid = None);

    if cfg!(windows) {
        // Jalur hosts Windows di dnsConfig (atomic write) — sama hasil akhir.
        dns::remove_all_dns_entries(sudo_password.unwrap_or("")).await;
    } else {
        dns::remove_all_dns_entries(sudo_password.unwrap_or("")).await;
    }

    if cfg!(target_os = "macos") {
        let _ = Command::new("launchctl").args(["unsetenv", "NODE_EXTRA_CA_CERTS"])
            .stdout(Stdio::null()).stderr(Stdio::null()).status();
    } else if cfg!(windows) {
        let _ = Command::new("reg").args(["delete", r"HKCU\Environment", "/F", "/V", "NODE_EXTRA_CA_CERTS"])
            .stdout(Stdio::null()).stderr(Stdio::null()).status();
    }

    let _ = std::fs::remove_file(pid_file());
    release_lock();
    save_mitm_settings(hooks, false, None).await;
    with_state(|s| s.is_restarting = false);
    (false, None)
}

/// Enable DNS tool (butuh server jalan).
pub async fn enable_tool_dns(
    hooks: Option<&SettingsHooks>,
    tool: &str,
    sudo_password: Option<&str>,
) -> Result<(), String> {
    let status = get_mitm_status().await;
    if !status.running {
        return Err("MITM server is not running. Start the server first.".to_string());
    }
    let password = sudo_password
        .map(|s| s.to_string())
        .or_else(get_cached_password)
        .or_else(|| load_encrypted_password(hooks))
        .unwrap_or_default();
    dns::add_dns_entry(tool, &password).await?;
    save_dns_tool_state(hooks, tool, true).await;
    Ok(())
}

/// Disable DNS tool.
pub async fn disable_tool_dns(
    hooks: Option<&SettingsHooks>,
    tool: &str,
    sudo_password: Option<&str>,
) -> Result<(), String> {
    let password = sudo_password
        .map(|s| s.to_string())
        .or_else(get_cached_password)
        .or_else(|| load_encrypted_password(hooks))
        .unwrap_or_default();
    dns::remove_dns_entry(tool, &password).await?;
    save_dns_tool_state(hooks, tool, false).await;
    Ok(())
}

/// Install Root CA ke system store (standalone, tanpa start server).
pub async fn trust_cert(hooks: Option<&SettingsHooks>, sudo_password: Option<&str>) -> Result<(), String> {
    let cert_path = crate::stub_mitm_paths::mitm_dir().join("rootCA.crt");
    if !cert_path.exists() {
        return Err("Root CA not found. Start server first to generate it.".to_string());
    }
    if !cfg!(windows) && !cfg!(target_os = "macos") && !dns::is_sudo_available() {
        log_msg(&format!("🔐 Cert: system trust unavailable (no sudo). Use file: {}", cert_path.display()));
        return Ok(());
    }
    let password = sudo_password
        .map(|s| s.to_string())
        .or_else(get_cached_password)
        .or_else(|| load_encrypted_password(hooks))
        .unwrap_or_default();
    if password.is_empty() && dns::is_sudo_password_required() {
        return Err("Sudo password required to trust certificate".to_string());
    }
    crate::stub_mitm_cert_install::install_cert(&password, &cert_path).await?;
    if !password.is_empty() {
        set_cached_password(Some(password));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn router_base_validation() {
        assert_eq!(resolve_mitm_router_base_url(None), DEFAULT_MITM_ROUTER_BASE);
        let s = serde_json::json!({ "mitmRouterBaseUrl": "https://example.com///" });
        assert_eq!(resolve_mitm_router_base_url(Some(&s)), "https://example.com");
        let bad = serde_json::json!({ "mitmRouterBaseUrl": "ftp://x" });
        assert_eq!(resolve_mitm_router_base_url(Some(&bad)), DEFAULT_MITM_ROUTER_BASE);
    }

    #[test]
    fn shell_quote() {
        assert_eq!(shell_quote_single(""), "''");
        assert_eq!(shell_quote_single("a'b"), "'a'\\''b'");
    }

    #[test]
    fn encrypt_seam_fail_closed() {
        // ponytail seam: tidak pernah plaintext, tidak berpura sukses.
        assert!(encrypt_password("secret").is_none());
        assert!(decrypt_password("00:11:22").is_none());
    }
}
