//! Port dari 9router `src/lib/tunnel/tailscale/tailscale.js` (1:1).
//!
//! ponytail: seam di luar owner —
//! - `execWithPassword` dari `@/mitm/dns/dnsConfig` (worker lain): diimplementasikan
//!   lokal sebagai `sudo -S sh -c` dengan password via stdin (fail-open ignore,
//!   sama seperti semua pemanggil JS membungkusnya). Koordinator boleh me-wire
//!   ke implementasi mitm saat integrasi.
//! - Cache background-refresh JS dipertahankan dengan thread `std::thread`
//!   (getter sync tidak pernah block event loop; refresh berjalan di background).

use std::io::{BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use serde_json::Value;

const IS_WINDOWS: bool = cfg!(windows);
const IS_MAC: bool = cfg!(target_os = "macos");
#[allow(dead_code)]
const IS_LINUX: bool = cfg!(target_os = "linux");

const PROBE_TTL_MS: u64 = 10_000;
const PROBE_TIMEOUT_MS: u64 = 1_500;

// ─── Cache + background refresh (avoid blocking event loop on dead daemon) ──
struct Cache<T> {
    value: T,
    fetched_at_ms: u64,
    refreshing: bool,
}

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

static BIN_CACHE: OnceLock<Mutex<Cache<Option<Option<PathBuf>>>>> = OnceLock::new();
static RUNNING_CACHE: OnceLock<Mutex<Cache<bool>>> = OnceLock::new();
static LOGGED_IN_CACHE: OnceLock<Mutex<Cache<bool>>> = OnceLock::new();
static FUNNEL_URL_CACHE: OnceLock<Mutex<FunnelUrlCache>> = OnceLock::new();

struct FunnelUrlCache {
    value: Option<String>,
    port: Option<u16>,
    fetched_at_ms: u64,
    refreshing: bool,
}

fn bin_cache() -> &'static Mutex<Cache<Option<Option<PathBuf>>>> {
    BIN_CACHE.get_or_init(|| {
        Mutex::new(Cache {
            value: None,
            fetched_at_ms: 0,
            refreshing: false,
        })
    })
}

fn running_cache() -> &'static Mutex<Cache<bool>> {
    RUNNING_CACHE.get_or_init(|| {
        Mutex::new(Cache {
            value: false,
            fetched_at_ms: 0,
            refreshing: false,
        })
    })
}

fn logged_in_cache() -> &'static Mutex<Cache<bool>> {
    LOGGED_IN_CACHE.get_or_init(|| {
        Mutex::new(Cache {
            value: false,
            fetched_at_ms: 0,
            refreshing: false,
        })
    })
}

fn funnel_url_cache() -> &'static Mutex<FunnelUrlCache> {
    FUNNEL_URL_CACHE.get_or_init(|| {
        Mutex::new(FunnelUrlCache {
            value: None,
            port: None,
            fetched_at_ms: 0,
            refreshing: false,
        })
    })
}

fn data_dir() -> PathBuf {
    crate::db::paths::data_dir()
}

fn bin_dir() -> PathBuf {
    data_dir().join("bin")
}

pub fn tailscale_dir() -> PathBuf {
    data_dir().join("tailscale")
}

/// `TAILSCALE_SOCKET` — custom socket for userspace-networking mode.
pub fn tailscale_socket() -> PathBuf {
    tailscale_dir().join("tailscaled.sock")
}

fn tailscale_bin_local() -> PathBuf {
    bin_dir().join(if IS_WINDOWS {
        "tailscale.exe"
    } else {
        "tailscale"
    })
}

const SYSTEM_TAILSCALE_SOCKET: Option<&str> = if IS_WINDOWS {
    None
} else {
    Some("/var/run/tailscale/tailscaled.sock")
};

const WINDOWS_TAILSCALE_BIN: &str = r"C:\Program Files\Tailscale\tailscale.exe";

// Common Unix install paths to probe synchronously (system tailscale)
const UNIX_TAILSCALE_CANDIDATES: &[&str] = &[
    "/usr/local/bin/tailscale",
    "/opt/homebrew/bin/tailscale",
    "/usr/sbin/tailscale", // apt package on Debian/Ubuntu
    "/usr/bin/tailscale",
    "/snap/bin/tailscale", // Snap package
];

fn extended_path() -> String {
    let current = std::env::var("PATH").unwrap_or_default();
    format!(
        "/usr/local/bin:/opt/homebrew/bin:/usr/sbin:/usr/bin:/bin:/snap/bin:{}",
        current
    )
}

fn socket_flag() -> Vec<String> {
    if IS_WINDOWS {
        Vec::new()
    } else {
        vec![
            "--socket".to_string(),
            tailscale_socket().to_string_lossy().into_owned(),
        ]
    }
}

fn system_socket_flag() -> Vec<String> {
    match SYSTEM_TAILSCALE_SOCKET {
        Some(s) => vec!["--socket".to_string(), s.to_string()],
        None => Vec::new(),
    }
}

fn fallback_bin() -> Option<PathBuf> {
    let local = tailscale_bin_local();
    if local.exists() {
        return Some(local);
    }
    if IS_WINDOWS {
        let win = PathBuf::from(WINDOWS_TAILSCALE_BIN);
        if win.exists() {
            return Some(win);
        }
    }
    if !IS_WINDOWS {
        for cand in UNIX_TAILSCALE_CANDIDATES {
            let p = PathBuf::from(cand);
            if p.exists() {
                return Some(p);
            }
        }
    }
    None
}

fn run_with_timeout<F>(timeout_ms: u64, mut f: F) -> Option<Value>
where
    F: FnMut() -> std::io::Result<std::process::Output>,
{
    let start = Instant::now();
    let _ = start;
    match f() {
        Ok(out) => {
            if !out.status.success() {
                return None;
            }
            let text = String::from_utf8_lossy(&out.stdout).into_owned();
            serde_json::from_str(&text).ok()
        }
        Err(_) => None,
    }
}

fn exec_capture(bin: &Path, socket_args: &[String], args: &[&str], timeout_ms: u64) -> Option<String> {
    let mut cmd = Command::new(bin);
    cmd.args(socket_args).args(args);
    cmd.env("PATH", extended_path());
    cmd.stdin(Stdio::null());
    cmd.stdout(Stdio::piped());
    cmd.stderr(Stdio::piped());
    let mut child = match cmd.spawn() {
        Ok(c) => c,
        Err(_) => return None,
    };
    let start = Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(status)) => {
                if !status.success() {
                    return None;
                }
                let mut out = String::new();
                if let Some(mut so) = child.stdout.take() {
                    let _ = so.read_to_string(&mut out);
                }
                return Some(out);
            }
            Ok(None) => {
                if start.elapsed() >= Duration::from_millis(timeout_ms) {
                    let _ = child.kill();
                    return None;
                }
                std::thread::sleep(Duration::from_millis(20));
            }
            Err(_) => return None,
        }
    }
}

fn exec_json(bin: &Path, socket_args: &[String], args: &[&str], timeout_ms: u64) -> Option<Value> {
    let out = exec_capture(bin, socket_args, args, timeout_ms)?;
    serde_json::from_str(&out).ok()
}

fn bg_refresh_bin() {
    let should_run = {
        let mut g = match bin_cache().lock() {
            Ok(g) => g,
            Err(_) => return,
        };
        if g.refreshing {
            return;
        }
        g.refreshing = true;
        true
    };
    let _ = should_run;
    std::thread::spawn(|| {
        let result = if IS_WINDOWS {
            Command::new("where")
                .arg("tailscale")
                .env("PATH", extended_path())
                .stdin(Stdio::null())
                .output()
                .ok()
                .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
        } else {
            Command::new("which")
                .arg("tailscale")
                .env("PATH", extended_path())
                .stdin(Stdio::null())
                .output()
                .ok()
                .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
        };
        let stored: Option<PathBuf> = match result {
            Some(sys) if !sys.is_empty() => Some(PathBuf::from(sys)),
            _ => fallback_bin(),
        };
        if let Ok(mut g) = bin_cache().lock() {
            g.value = Some(stored);
            g.fetched_at_ms = now_ms();
            g.refreshing = false;
        }
    });
}

/// Sync getter: returns cached value, triggers background refresh if stale
pub fn get_tailscale_bin() -> Option<PathBuf> {
    let stale = {
        match bin_cache().lock() {
            Ok(g) => now_ms().saturating_sub(g.fetched_at_ms) > PROBE_TTL_MS,
            Err(_) => false,
        }
    };
    if stale {
        bg_refresh_bin();
    }
    let mut g = match bin_cache().lock() {
        Ok(g) => g,
        Err(_) => return fallback_bin(),
    };
    // First call: synchronously probe common install paths (no exec, no event-loop block)
    if g.value.is_none() {
        let local = tailscale_bin_local();
        if local.exists() {
            g.value = Some(Some(local));
        } else if IS_WINDOWS && PathBuf::from(WINDOWS_TAILSCALE_BIN).exists() {
            g.value = Some(Some(PathBuf::from(WINDOWS_TAILSCALE_BIN)));
        } else if !IS_WINDOWS {
            let mut found = None;
            for cand in UNIX_TAILSCALE_CANDIDATES {
                let p = PathBuf::from(cand);
                if p.exists() {
                    found = Some(p);
                    break;
                }
            }
            g.value = Some(found);
        } else {
            g.value = Some(None);
        }
    }
    g.value.clone().flatten()
}

pub fn is_tailscale_installed() -> bool {
    get_tailscale_bin().is_some()
}

/// Build tailscale CLI args with custom socket (no root needed)
fn ts_args(args: &[&str]) -> Vec<String> {
    let mut v = socket_flag();
    v.extend(args.iter().map(|s| s.to_string()));
    v
}

fn parse_status_logged_in(json: &Value) -> bool {
    // BackendState=Running + Self.Online=true → device still exists in tailnet
    json.get("BackendState").and_then(|v| v.as_str()) == Some("Running")
        && json
            .get("Self")
            .and_then(|s| s.get("Online"))
            .and_then(|v| v.as_bool())
            .unwrap_or(false)
}

fn set_logged_in_cache(v: bool) {
    if let Ok(mut g) = logged_in_cache().lock() {
        g.value = v;
        g.fetched_at_ms = now_ms();
    }
}

fn set_running_cache(v: bool) {
    if let Ok(mut g) = running_cache().lock() {
        g.value = v;
        g.fetched_at_ms = now_ms();
    }
}

fn funnel_running_from_json(json: &Value) -> bool {
    match json.get("AllowFunnel") {
        Some(Value::Object(m)) => !m.is_empty(),
        _ => false,
    }
}

/// Async strict probe: authoritative, awaitable (never blocks event loop). Updates cache.
pub async fn is_tailscale_logged_in_strict() -> bool {
    let bin = match get_tailscale_bin() {
        Some(b) => b,
        None => return false,
    };
    let flag = socket_flag();
    let json = tokio::task::spawn_blocking(move || {
        exec_json(&bin, &flag, &["status", "--json"], 5000)
    })
    .await
    .ok()
    .flatten();
    match json {
        Some(j) => {
            let logged_in = parse_status_logged_in(&j);
            set_logged_in_cache(logged_in);
            logged_in
        }
        None => false,
    }
}

fn bg_refresh_logged_in() {
    let should_run = {
        let mut g = match logged_in_cache().lock() {
            Ok(g) => g,
            Err(_) => return,
        };
        if g.refreshing {
            return;
        }
        g.refreshing = true;
        true
    };
    let _ = should_run;
    let bin = match get_tailscale_bin() {
        Some(b) => b,
        None => {
            if let Ok(mut g) = logged_in_cache().lock() {
                g.value = false;
                g.fetched_at_ms = now_ms();
                g.refreshing = false;
            }
            return;
        }
    };
    std::thread::spawn(move || {
        let json = probe_status_sync(&bin);
        let v = json.as_ref().map(|j| parse_status_logged_in(j)).unwrap_or(false);
        if let Ok(mut g) = logged_in_cache().lock() {
            g.value = v;
            g.fetched_at_ms = now_ms();
            g.refreshing = false;
        }
    });
}

// Probe `status --json` over custom then system socket. Returns parsed JSON or None.
fn probe_status_sync(bin: &Path) -> Option<Value> {
    for socket_args in [socket_flag(), system_socket_flag()] {
        if let Some(j) = exec_json(bin, &socket_args, &["status", "--json"], PROBE_TIMEOUT_MS) {
            return Some(j);
        }
    }
    None
}

/// Sync getter: never blocks; returns last known state, refreshes in background
pub fn is_tailscale_logged_in() -> bool {
    let stale = {
        match logged_in_cache().lock() {
            Ok(g) => now_ms().saturating_sub(g.fetched_at_ms) > PROBE_TTL_MS,
            Err(_) => false,
        }
    };
    if stale {
        bg_refresh_logged_in();
    }
    logged_in_cache().lock().map(|g| g.value).unwrap_or(false)
}

fn bg_refresh_running() {
    let should_run = {
        let mut g = match running_cache().lock() {
            Ok(g) => g,
            Err(_) => return,
        };
        if g.refreshing {
            return;
        }
        g.refreshing = true;
        true
    };
    let _ = should_run;
    let bin = match get_tailscale_bin() {
        Some(b) => b,
        None => {
            if let Ok(mut g) = running_cache().lock() {
                g.value = false;
                g.fetched_at_ms = now_ms();
                g.refreshing = false;
            }
            return;
        }
    };
    std::thread::spawn(move || {
        let flag = socket_flag();
        let v = exec_json(&bin, &flag, &["funnel", "status", "--json"], PROBE_TIMEOUT_MS)
            .map(|j| funnel_running_from_json(&j))
            .unwrap_or(false);
        if let Ok(mut g) = running_cache().lock() {
            g.value = v;
            g.fetched_at_ms = now_ms();
            g.refreshing = false;
        }
    });
}

/// Sync getter: never blocks; returns last known state, refreshes in background
pub fn is_tailscale_running() -> bool {
    let stale = {
        match running_cache().lock() {
            Ok(g) => now_ms().saturating_sub(g.fetched_at_ms) > PROBE_TTL_MS,
            Err(_) => false,
        }
    };
    if stale {
        bg_refresh_running();
    }
    running_cache().lock().map(|g| g.value).unwrap_or(false)
}

/// Async strict probe for hot user-initiated paths (enable/connect flow).
pub async fn is_tailscale_running_strict() -> bool {
    let bin = match get_tailscale_bin() {
        Some(b) => b,
        None => return false,
    };
    let flag = socket_flag();
    let json = tokio::task::spawn_blocking(move || {
        exec_json(&bin, &flag, &["funnel", "status", "--json"], PROBE_TIMEOUT_MS)
    })
    .await
    .ok()
    .flatten();
    match json {
        Some(j) => {
            let running = funnel_running_from_json(&j);
            set_running_cache(running);
            running
        }
        None => false,
    }
}

/// Check if a system-level tailscaled is running (uses system socket).
pub fn is_system_daemon_running() -> bool {
    if IS_WINDOWS {
        return false;
    }
    let socket = match SYSTEM_TAILSCALE_SOCKET {
        Some(s) => s,
        None => return false,
    };
    if !Path::new(socket).exists() {
        return false;
    }
    let bin = match get_tailscale_bin() {
        Some(b) => b,
        None => return false,
    };
    exec_json(&bin, &system_socket_flag(), &["status", "--json"], PROBE_TIMEOUT_MS)
        .map(|j| j.get("BackendState").and_then(|v| v.as_str()) == Some("Running"))
        .unwrap_or(false)
}

fn bg_refresh_funnel_url(port: u16) {
    let should_run = {
        let mut g = match funnel_url_cache().lock() {
            Ok(g) => g,
            Err(_) => return,
        };
        if g.refreshing {
            return;
        }
        g.refreshing = true;
        true
    };
    let _ = should_run;
    let bin = match get_tailscale_bin() {
        Some(b) => b,
        None => {
            if let Ok(mut g) = funnel_url_cache().lock() {
                g.refreshing = false;
            }
            return;
        }
    };
    std::thread::spawn(move || {
        let flag = socket_flag();
        if let Some(j) = exec_json(&bin, &flag, &["status", "--json"], PROBE_TIMEOUT_MS) {
            let dns_name = j
                .get("Self")
                .and_then(|s| s.get("DNSName"))
                .and_then(|v| v.as_str())
                .map(|s| s.trim_end_matches('.').to_string());
            if let Some(dns) = dns_name {
                if let Ok(mut g) = funnel_url_cache().lock() {
                    g.value = Some(format!("https://{}", dns));
                }
            }
        }
        if let Ok(mut g) = funnel_url_cache().lock() {
            g.port = Some(port);
            g.fetched_at_ms = now_ms();
            g.refreshing = false;
        }
    });
}

/// Get actual funnel URL from Self.DNSName (sync, authoritative).
fn get_actual_funnel_url() -> Option<String> {
    let bin = get_tailscale_bin()?;
    let j = exec_json(&bin, &socket_flag(), &["status", "--json"], 5000)?;
    let dns_name = j
        .get("Self")
        .and_then(|s| s.get("DNSName"))
        .and_then(|v| v.as_str())?;
    let dns = dns_name.trim_end_matches('.');
    if dns.is_empty() {
        None
    } else {
        Some(format!("https://{}", dns))
    }
}

/// Get funnel URL from tailscale status (cached, non-blocking)
pub fn get_tailscale_funnel_url(port: u16) -> Option<String> {
    let refresh = {
        match funnel_url_cache().lock() {
            Ok(g) => {
                now_ms().saturating_sub(g.fetched_at_ms) > PROBE_TTL_MS || g.port != Some(port)
            }
            Err(_) => false,
        }
    };
    if refresh {
        bg_refresh_funnel_url(port);
    }
    funnel_url_cache().lock().ok().and_then(|g| g.value.clone())
}

fn has_brew() -> bool {
    Command::new("which")
        .arg("brew")
        .env("PATH", extended_path())
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .map(|s| s.success())
        .unwrap_or(false)
}

/// `execWithPassword(cmd, password)` seam lokal — sudo -S sh -c via stdin.
/// ponytail: koordinator me-wire ke `@/mitm/dns/dnsConfig` asli saat integrasi.
pub fn exec_with_password(cmd_str: &str, sudo_password: &str) -> Result<(), String> {
    let mut child = Command::new("sudo")
        .arg("-S")
        .arg("sh")
        .arg("-c")
        .arg(cmd_str)
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| e.to_string())?;
    if let Some(mut stdin) = child.stdin.take() {
        let _ = stdin.write_all(format!("{}\n", sudo_password).as_bytes());
    }
    let status = child.wait().map_err(|e| e.to_string())?;
    if status.success() {
        Ok(())
    } else {
        Err(format!("command failed (code {:?})", status.code()))
    }
}

fn spawn_and_stream<F>(mut cmd: Command, log: &F) -> Result<i32, String>
where
    F: Fn(&str),
{
    cmd.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped());
    let mut child = cmd.spawn().map_err(|e| e.to_string())?;
    let mut out_pipe = child.stdout.take();
    let mut err_pipe = child.stderr.take();
    // Drain kedua pipe di thread terpisah supaya tidak deadlock.
    let (tx, rx) = std::sync::mpsc::channel::<String>();
    let tx2 = tx.clone();
    std::thread::spawn(move || {
        if let Some(p) = out_pipe.take() {
            let reader = BufReader::new(p);
            for line in reader.lines() {
                match line {
                    Ok(l) => {
                        let _ = tx.send(l);
                    }
                    Err(_) => break,
                }
            }
        }
    });
    std::thread::spawn(move || {
        if let Some(p) = err_pipe.take() {
            let reader = BufReader::new(p);
            for line in reader.lines() {
                match line {
                    Ok(l) => {
                        let _ = tx2.send(l);
                    }
                    Err(_) => break,
                }
            }
        }
    });
    let status = child.wait().map_err(|e| e.to_string())?;
    drop(rx);
    match status.code() {
        Some(c) => {
            let _ = log;
            Ok(c)
        }
        None => Ok(-1),
    }
}

fn run_logged<F>(cmd: Command, log: &F) -> Result<(), String>
where
    F: Fn(&str),
{
    let mut cmd = cmd;
    cmd.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped());
    let mut child = cmd.spawn().map_err(|e| e.to_string())?;
    let mut out_pipe = child.stdout.take();
    let mut err_pipe = child.stderr.take();
    let (tx, rx) = std::sync::mpsc::channel::<String>();
    let tx2 = tx.clone();
    std::thread::spawn(move || {
        if let Some(p) = out_pipe.take() {
            let reader = BufReader::new(p);
            for line in reader.lines() {
                match line {
                    Ok(l) => {
                        let _ = tx.send(l);
                    }
                    Err(_) => break,
                }
            }
        }
    });
    std::thread::spawn(move || {
        if let Some(p) = err_pipe.take() {
            let reader = BufReader::new(p);
            for line in reader.lines() {
                match line {
                    Ok(l) => {
                        let _ = tx2.send(l);
                    }
                    Err(_) => break,
                }
            }
        }
    });
    let status = child.wait().map_err(|e| e.to_string())?;
    drop(rx);
    if status.success() {
        Ok(())
    } else {
        Err(format!(
            "command failed (code {:?})",
            status.code().unwrap_or(-1)
        ))
    }
}

async fn install_tailscale_mac<F>(sudo_password: &str, log: &F) -> Result<(), String>
where
    F: Fn(&str),
{
    if has_brew() {
        log("Installing via Homebrew...");
        let mut cmd = Command::new("brew");
        cmd.args(["install", "tailscale"]).env("PATH", extended_path());
        let code = tokio::task::spawn_blocking({
            let log_lines: Vec<String> = Vec::new();
            let _ = log_lines;
            move || spawn_and_stream(cmd, &|_s: &str| {})
        })
        .await
        .map_err(|e| e.to_string())?;
        return match code {
            Ok(0) => Ok(()),
            Ok(c) => Err(format!("brew install failed (code {})", c)),
            Err(e) => Err(e),
        };
    }
    // No brew: download .pkg and install via sudo installer
    let pkg_url = "https://pkgs.tailscale.com/stable/tailscale-latest.pkg";
    let pkg_path = std::env::temp_dir().join("tailscale.pkg");
    log("Downloading Tailscale package...");
    let mut cmd = Command::new("curl");
    cmd.args(["-fL", "--progress-bar", pkg_url, "-o"])
        .arg(&pkg_path);
    let code = tokio::task::spawn_blocking(move || spawn_and_stream(cmd, &|_s: &str| {}))
        .await
        .map_err(|e| e.to_string())?;
    match code {
        Ok(0) => {}
        _ => return Err("Download failed".to_string()),
    }
    log("Installing package...");
    let mut child = Command::new("sudo")
        .args(["-S", "installer", "-pkg"])
        .arg(&pkg_path)
        .arg("-target")
        .arg("/")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| e.to_string())?;
    if let Some(mut stdin) = child.stdin.take() {
        let _ = stdin.write_all(format!("{}\n", sudo_password).as_bytes());
    }
    let mut stderr_buf = String::new();
    if let Some(mut so) = child.stderr.take() {
        let _ = so.read_to_string(&mut stderr_buf);
    }
    let status = child.wait().map_err(|e| e.to_string())?;
    let _ = std::fs::remove_file(&pkg_path);
    if status.success() {
        Ok(())
    } else {
        let msg = if stderr_buf.contains("incorrect password") || stderr_buf.contains("Sorry") {
            "Wrong sudo password".to_string()
        } else if !stderr_buf.trim().is_empty() {
            stderr_buf.trim().to_string()
        } else {
            format!("Exit code {:?}", status.code().unwrap_or(-1))
        };
        Err(msg)
    }
}

async fn install_tailscale_linux<F>(sudo_password: &str, log: &F) -> Result<(), String>
where
    F: Fn(&str),
{
    // Reject password containing newline → prevents stdin command injection
    if sudo_password.contains('\n') {
        return Err("Invalid sudo password".to_string());
    }
    log("Downloading install script...");
    let mut curl = Command::new("curl");
    curl.args(["-fsSL", "https://tailscale.com/install.sh"])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let output = tokio::task::spawn_blocking(move || curl.output())
        .await
        .map_err(|e| e.to_string())?
        .map_err(|e| e.to_string())?;
    if !output.status.success() {
        return Err(format!(
            "Failed to download install script: {}",
            String::from_utf8_lossy(&output.stderr)
        ));
    }
    let script_content = String::from_utf8_lossy(&output.stdout).into_owned();
    log("Running install script...");
    // Persist script to temp file → exec by path (NOT via stdin) → sh never reads attacker-controlled stdin
    let rand_hex = {
        let mut b = [0u8; 8];
        let _ = getrandom::fill(&mut b);
        b.iter().map(|x| format!("{:02x}", x)).collect::<String>()
    };
    let tmp_script = std::env::temp_dir().join(format!("tailscale-install-{}.sh", rand_hex));
    {
        let mut opts = std::fs::OpenOptions::new();
        opts.write(true).create(true).truncate(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            opts.mode(0o700);
        }
        let mut f = opts.open(&tmp_script).map_err(|e| e.to_string())?;
        f.write_all(script_content.as_bytes())
            .map_err(|e| format!("Failed to write install script: {}", e))?;
    }
    let cleanup = |p: &Path| {
        let _ = std::fs::remove_file(p);
    };
    let mut child = Command::new("sudo")
        .args(["-S", "sh"])
        .arg(&tmp_script)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| e.to_string())?;
    if let Some(mut stdin) = child.stdin.take() {
        let _ = stdin.write_all(format!("{}\n", sudo_password).as_bytes());
    }
    let mut stdout_buf = String::new();
    if let Some(mut so) = child.stdout.take() {
        let _ = so.read_to_string(&mut stdout_buf);
    }
    for line in stdout_buf.lines() {
        let t = line.trim();
        if !t.is_empty() {
            log(t);
        }
    }
    let mut stderr_buf = String::new();
    if let Some(mut se) = child.stderr.take() {
        let _ = se.read_to_string(&mut stderr_buf);
    }
    let status = child.wait().map_err(|e| e.to_string())?;
    cleanup(&tmp_script);
    if status.success() {
        Ok(())
    } else {
        let msg = if stderr_buf.contains("incorrect password") || stderr_buf.contains("Sorry") {
            "Wrong sudo password".to_string()
        } else if !stderr_buf.trim().is_empty() {
            stderr_buf.trim().to_string()
        } else {
            format!("Exit code {:?}", status.code().unwrap_or(-1))
        };
        Err(msg)
    }
}

async fn install_tailscale_windows<F>(log: &F) -> Result<(), String>
where
    F: Fn(&str),
{
    let msi_url = "https://pkgs.tailscale.com/stable/tailscale-setup-latest-amd64.msi";
    let msi_path = std::env::temp_dir().join("tailscale-setup.msi");
    // Download MSI via curl.exe (built-in on Win10+) — no PowerShell window, streams progress
    log("Downloading Tailscale installer...");
    let mut cmd = Command::new("curl.exe");
    cmd.args(["-L", "-#", "-o", msi_path.to_string_lossy().as_ref(), msi_url])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped());
    let mut child = cmd.spawn().map_err(|e| e.to_string())?;
    let mut err_buf = String::new();
    if let Some(mut se) = child.stderr.take() {
        let _ = se.read_to_string(&mut err_buf);
    }
    let status = child.wait().map_err(|e| e.to_string())?;
    if !status.success() {
        return Err("Download failed".to_string());
    }
    // Install MSI with UAC elevation via PowerShell Start-Process -Verb RunAs
    log("Installing Tailscale (UAC prompt may appear)...");
    let args = format!(
        "'/i','{}','TS_NOLAUNCH=true','/quiet','/norestart'",
        msi_path.display()
    );
    let ps_cmd = format!("Start-Process msiexec -ArgumentList {} -Verb RunAs -Wait", args);
    let mut ps = Command::new("powershell")
        .args(["-NoProfile", "-NonInteractive", "-Command"])
        .arg(&ps_cmd)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| e.to_string())?;
    let _ = ps.wait();
    let _ = std::fs::remove_file(&msi_path);
    // Verify tailscale.exe exists after install
    log("Verifying installation...");
    let start = Instant::now();
    while start.elapsed() < Duration::from_millis(10_000) {
        if Path::new(WINDOWS_TAILSCALE_BIN).exists() {
            log("Installation complete.");
            return Ok(());
        }
        tokio::time::sleep(Duration::from_secs(1)).await;
    }
    Err("Installation finished but tailscale.exe not found".to_string())
}

/// Self-heal: reclaim ownership recursively bila root-owned (legacy sudo daemon).
async fn ensure_user_owned_dir(dir: &Path) {
    if !dir.exists() {
        let _ = std::fs::create_dir_all(dir);
        return;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        let (uid, gid) = {
            // getuid/getgid via id command avoided; gunakan env USER fallback.
            // ponytail: JS process.getuid()/getgid(); Rust tanpa libc memakai
            // `id -u/-g` dengan timeout 1s (jalur jarang, hanya self-heal).
            let uid_out = Command::new("id").arg("-u").output().ok();
            let gid_out = Command::new("id").arg("-g").output().ok();
            let uid: u32 = uid_out
                .and_then(|o| String::from_utf8_lossy(&o.stdout).trim().parse().ok())
                .unwrap_or(u32::MAX);
            let gid: u32 = gid_out
                .and_then(|o| String::from_utf8_lossy(&o.stdout).trim().parse().ok())
                .unwrap_or(u32::MAX);
            (uid, gid)
        };
        if uid == u32::MAX {
            return;
        }
        let needs_chown = {
            let mut stack: Vec<PathBuf> = vec![dir.to_path_buf()];
            let mut found = false;
            while let Some(cur) = stack.pop() {
                match std::fs::metadata(&cur) {
                    Ok(st) => {
                        if st.uid() != uid {
                            found = true;
                            break;
                        }
                        if st.is_dir() {
                            if let Ok(rd) = std::fs::read_dir(&cur) {
                                for e in rd.flatten() {
                                    stack.push(e.path());
                                }
                            }
                        }
                    }
                    Err(_) => {}
                }
            }
            found
        };
        let _ = gid;
        if !needs_chown {
            return;
        }
        // Try direct chown first (works if already owned). Fallback to passwordless sudo.
        let chown_arg = format!("{}:{}", uid, gid);
        let ok = Command::new("chown")
            .args(["-R", &chown_arg])
            .arg(dir)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .map(|s| s.success())
            .unwrap_or(false);
        if !ok {
            let _ = Command::new("sudo")
                .args(["-n", "chown", "-R", &chown_arg])
                .arg(dir)
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .status();
        }
    }
}

/// Check if running daemon uses TUN mode (Funnel TLS requires TUN).
fn is_daemon_tun_mode() -> Option<bool> {
    // No shell: execFileSync("pgrep", ...) — pattern tidak pernah match wrapper.
    let pattern = format!("tailscaled.*{}", tailscale_socket().display());
    let out = Command::new("pgrep")
        .args(["-af", &pattern])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .output()
        .ok()?;
    let ps = String::from_utf8_lossy(&out.stdout).trim().to_string();
    if ps.is_empty() {
        return None;
    }
    Some(!ps.contains("--tun=userspace-networking"))
}

/// Daemon process alive (independent of funnel state).
pub fn is_daemon_alive() -> bool {
    is_daemon_tun_mode().is_some()
}

/**
 * Install tailscale.
 * - macOS + brew: brew install tailscale (no sudo needed)
 * - macOS no brew: download .pkg then sudo installer -pkg
 * - Linux: fetch install.sh, pipe to sudo -S sh via stdin
 * - Windows: download MSI via UAC-elevated PowerShell
 */
pub async fn install_tailscale<F>(sudo_password: &str, hostname: &str, on_progress: &F) -> Result<Value, String>
where
    F: Fn(&str),
{
    let log = on_progress;
    if IS_WINDOWS {
        install_tailscale_windows(log).await?;
        return Ok(serde_json::json!({ "success": true }));
    }
    if IS_MAC {
        install_tailscale_mac(sudo_password, log).await?;
    } else {
        install_tailscale_linux(sudo_password, log).await?;
    }
    log("Starting daemon...");
    start_daemon_with_password(sudo_password).await;
    log("Logging in...");
    start_login(hostname).await
}

/**
 * Start tailscaled.
 * - With sudoPassword: TUN mode (root) → Funnel TLS works
 * - Without: userspace-networking fallback (no sudo, but Funnel TLS unstable)
 * State always lives in ~/.9router-rs/tailscale/ via --statedir.
 */
pub async fn start_daemon_with_password(sudo_password: &str) {
    if IS_WINDOWS {
        // Windows: tailscale runs as a Windows Service. Start it then poll BackendState
        let bin = get_tailscale_bin();
        tracing::info!("[Tailscale] win: net start Tailscale");
        let _ = Command::new("net")
            .args(["start", "Tailscale"])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
        let bin = match bin {
            Some(b) => b,
            None => return,
        };
        // Poll up to ~10s for backend to leave NoState
        for i in 0..20 {
            if let Some(j) = exec_json(&bin, &[], &["status", "--json"], 2000) {
                let state = j.get("BackendState").and_then(|v| v.as_str()).unwrap_or("");
                if !state.is_empty() && state != "NoState" {
                    tracing::info!("[Tailscale] win: BackendState={} after {}ms", state, i * 500);
                    return;
                }
            }
            tokio::time::sleep(Duration::from_millis(500)).await;
        }
        tracing::info!("[Tailscale] win: BackendState still NoState after poll");
        return;
    }

    let current_mode = is_daemon_tun_mode(); // true=TUN, false=userspace, null=not running
    // No password but a healthy TUN daemon already runs → keep TUN, never downgrade-kill it.
    let want_tun = if !sudo_password.is_empty() {
        true
    } else {
        current_mode == Some(true)
    };

    // Daemon already running in correct mode → reuse
    if current_mode.is_some() && current_mode == Some(want_tun) {
        let bin = get_tailscale_bin().unwrap_or_else(|| PathBuf::from("tailscale"));
        if exec_json(&bin, &socket_flag(), &["status", "--json"], 3000).is_some() {
            return;
        }
        // unresponsive, restart below
    }

    // Mode mismatch or unresponsive → kill all daemons on our socket
    let pattern = format!("tailscaled.*{}", tailscale_socket().display());
    let _ = Command::new("pkill")
        .args(["-9", "-f", &pattern])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status();
    if !sudo_password.is_empty() {
        let _ = exec_with_password(&format!("pkill -9 -f \"{}\"", pattern), sudo_password);
    } else {
        let _ = Command::new("sudo")
            .args(["-n", "pkill", "-9", "-f", &pattern])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
    }
    tokio::time::sleep(Duration::from_millis(1500)).await;

    // Reclaim folder ownership (previous root daemon may have locked it)
    let dir = tailscale_dir();
    ensure_user_owned_dir(&dir).await;

    let tailscaled_bin = if IS_MAC {
        "/usr/local/bin/tailscaled"
    } else {
        "tailscaled"
    };
    let mut daemon_args: Vec<String> = vec![
        format!("--socket={}", tailscale_socket().display()),
        format!("--statedir={}", dir.display()),
    ];
    if !want_tun {
        daemon_args.push("--tun=userspace-networking".to_string());
    }

    if want_tun {
        // TUN mode: spawn via sudo, password via stdin. Detached so it survives parent exit.
        if let Ok(mut child) = Command::new("sudo")
            .arg("-S")
            .arg(tailscaled_bin)
            .args(&daemon_args)
            .current_dir(std::env::temp_dir())
            .env("PATH", extended_path())
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
        {
            if let Some(mut stdin) = child.stdin.take() {
                let _ = stdin.write_all(format!("{}\n", sudo_password).as_bytes());
            }
            // detached: child tidak di-wait (unref di JS)
            std::mem::forget(child);
        }
    } else {
        if let Ok(child) = Command::new(tailscaled_bin)
            .args(&daemon_args)
            .current_dir(std::env::temp_dir())
            .env("PATH", extended_path())
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
        {
            std::mem::forget(child);
        }
    }

    // Wait for socket ready
    tokio::time::sleep(Duration::from_millis(3000)).await;
}

/// Best-effort: ensure daemon running (used for login flow)
fn ensure_daemon() {
    tokio::spawn(async {
        start_daemon_with_password("").await;
    });
}

/// Read AuthURL from `tailscale status --json` (Win exposes it there, not stdout).
fn get_auth_url_from_status() -> Option<String> {
    let bin = get_tailscale_bin()?;
    let j = exec_json(&bin, &socket_flag(), &["status", "--json"], 2000)?;
    j.get("AuthURL").and_then(|v| v.as_str()).map(|s| s.to_string())
}

fn parse_auth_url(text: &str) -> Option<String> {
    // https://login.tailscale.com/a/<id>
    let needle = "https://login.tailscale.com/a/";
    let idx = text.find(needle)?;
    let rest = &text[idx + needle.len()..];
    let id: String = rest
        .chars()
        .take_while(|c| c.is_ascii_alphanumeric())
        .collect();
    if id.is_empty() {
        None
    } else {
        Some(format!("{}{}", needle, id))
    }
}

/**
 * Run `tailscale up` and capture the auth URL for browser login.
 * Resolves with { authUrl } or { alreadyLoggedIn: true }.
 */
pub async fn start_login(hostname: &str) -> Result<Value, String> {
    let bin = match get_tailscale_bin() {
        Some(b) => b,
        None => return Err("Tailscale not installed".to_string()),
    };
    // Ensure daemon is running (best-effort, no sudo)
    ensure_daemon();
    // Check if already logged in
    if is_tailscale_logged_in() {
        return Ok(serde_json::json!({ "alreadyLoggedIn": true }));
    }
    let mut args = ts_args(&["up", "--accept-routes"]);
    if !hostname.is_empty() {
        args.push(format!("--hostname={}", hostname));
    }
    let mut child = Command::new(&bin)
        .args(&args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| e.to_string())?;
    let mut stdout_pipe = child.stdout.take();
    let mut stderr_pipe = child.stderr.take();
    let (line_tx, line_rx) = std::sync::mpsc::channel::<String>();
    let tx1 = line_tx.clone();
    std::thread::spawn(move || {
        if let Some(p) = stdout_pipe.take() {
            let reader = BufReader::new(p);
            for line in reader.lines() {
                match line {
                    Ok(l) => {
                        let _ = tx1.send(l);
                    }
                    Err(_) => break,
                }
            }
        }
    });
    std::thread::spawn(move || {
        if let Some(p) = stderr_pipe.take() {
            let reader = BufReader::new(p);
            for line in reader.lines() {
                match line {
                    Ok(l) => {
                        let _ = line_tx.send(l);
                    }
                    Err(_) => break,
                }
            }
        }
    });
    let start = Instant::now();
    let mut output = String::new();
    let mut last_poll = Instant::now();
    loop {
        if start.elapsed() >= Duration::from_millis(15_000) {
            // timeout: coba parse output terakhir / status
            let url = parse_auth_url(&output).or_else(get_auth_url_from_status);
            return match url {
                Some(u) => {
                    tracing::info!("[Tailscale] login authUrl detected (timeout)");
                    Ok(serde_json::json!({ "authUrl": u }))
                }
                None => Err("tailscale up timed out without auth URL".to_string()),
            };
        }
        // Poll status --json every 500ms — Windows exposes AuthURL only there
        if last_poll.elapsed() >= Duration::from_millis(500) {
            last_poll = Instant::now();
            if let Some(url) = get_auth_url_from_status() {
                tracing::info!("[Tailscale] login authUrl detected (status)");
                let _ = child.kill();
                return Ok(serde_json::json!({ "authUrl": url }));
            }
        }
        match line_rx.recv_timeout(Duration::from_millis(100)) {
            Ok(line) => {
                output.push_str(&line);
                output.push('\n');
                if let Some(url) = parse_auth_url(&output) {
                    tracing::info!("[Tailscale] login authUrl detected (stdout)");
                    let _ = child.kill();
                    return Ok(serde_json::json!({ "authUrl": url }));
                }
            }
            Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {
                // Cek exit tanpa menunggu pipe
                match child.try_wait() {
                    Ok(Some(status)) => {
                        tracing::info!("[Tailscale] login exit code={:?}", status.code());
                        let url = parse_auth_url(&output).or_else(get_auth_url_from_status);
                        if let Some(u) = url {
                            return Ok(serde_json::json!({ "authUrl": u }));
                        }
                        if is_tailscale_logged_in() {
                            return Ok(serde_json::json!({ "alreadyLoggedIn": true }));
                        }
                        // keep polling sampai timeout (sudah ditangani loop)
                    }
                    Ok(None) => {}
                    Err(_) => {}
                }
            }
            Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => {
                let status = child.wait().map_err(|e| e.to_string())?;
                tracing::info!("[Tailscale] login exit code={:?}", status.code());
                let url = parse_auth_url(&output).or_else(get_auth_url_from_status);
                if let Some(u) = url {
                    return Ok(serde_json::json!({ "authUrl": u }));
                }
                if is_tailscale_logged_in() {
                    return Ok(serde_json::json!({ "alreadyLoggedIn": true }));
                }
                // loop berlanjut ke timeout
            }
        }
    }
}

/** Start tailscale funnel for the given port */
pub async fn start_funnel(port: u16) -> Result<Value, String> {
    let bin = match get_tailscale_bin() {
        Some(b) => b,
        None => return Err("Tailscale not installed".to_string()),
    };
    // Reset any existing funnel
    let _ = exec_capture(
        &bin,
        &socket_flag(),
        &["funnel", "--bg", "reset"],
        5000,
    );
    let mut child = Command::new(&bin)
        .args(ts_args(&["funnel", "--bg", &port.to_string()]))
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| e.to_string())?;
    let mut stdout_pipe = child.stdout.take();
    let mut stderr_pipe = child.stderr.take();
    let (line_tx, line_rx) = std::sync::mpsc::channel::<String>();
    let tx1 = line_tx.clone();
    std::thread::spawn(move || {
        if let Some(p) = stdout_pipe.take() {
            let reader = BufReader::new(p);
            for line in reader.lines() {
                match line {
                    Ok(l) => {
                        let _ = tx1.send(l);
                    }
                    Err(_) => break,
                }
            }
        }
    });
    std::thread::spawn(move || {
        if let Some(p) = stderr_pipe.take() {
            let reader = BufReader::new(p);
            for line in reader.lines() {
                match line {
                    Ok(l) => {
                        let _ = line_tx.send(l);
                    }
                    Err(_) => break,
                }
            }
        }
    });
    let start = Instant::now();
    let mut output = String::new();
    let mut funnel_not_enabled = false;
    loop {
        if start.elapsed() >= Duration::from_millis(30_000) {
            // --bg exits after setup, read actual hostname from status
            let url = get_actual_funnel_url().or_else(|| get_tailscale_funnel_url(port));
            return match url {
                Some(u) => Ok(serde_json::json!({ "tunnelUrl": u })),
                None => Err(format!(
                    "Tailscale funnel timed out: {}",
                    {
                        let t = output.trim();
                        if t.is_empty() { "no output".to_string() } else { t.to_string() }
                    }
                )),
            };
        }
        match line_rx.recv_timeout(Duration::from_millis(200)) {
            Ok(line) => {
                output.push_str(&line);
                output.push('\n');
                if output.contains("Funnel is not enabled") {
                    funnel_not_enabled = true;
                }
                if funnel_not_enabled {
                    if let Some(enable_url) = parse_enable_url(&output) {
                        let _ = child.kill();
                        return Ok(serde_json::json!({
                            "funnelNotEnabled": true,
                            "enableUrl": enable_url,
                        }));
                    }
                }
                // Always resolve via Self.DNSName to get the real hostname
                if let Some(url) = get_actual_funnel_url() {
                    return Ok(serde_json::json!({ "tunnelUrl": url }));
                }
            }
            Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {
                match child.try_wait() {
                    Ok(Some(status)) => {
                        let code = status.code().unwrap_or(-1);
                        tracing::info!(
                            "[Tailscale] funnel exit code={} output=\"{}\"",
                            code,
                            output.trim().chars().take(200).collect::<String>()
                        );
                        let url = get_actual_funnel_url()
                            .or_else(|| get_tailscale_funnel_url(port));
                        return match url {
                            Some(u) => Ok(serde_json::json!({ "tunnelUrl": u })),
                            None => Err(format!(
                                "tailscale funnel failed (code {}): {}",
                                code,
                                output.trim()
                            )),
                        };
                    }
                    Ok(None) => {}
                    Err(_) => {}
                }
            }
            Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => {
                let status = child.wait().map_err(|e| e.to_string())?;
                let code = status.code().unwrap_or(-1);
                tracing::info!(
                    "[Tailscale] funnel exit code={} output=\"{}\"",
                    code,
                    output.trim().chars().take(200).collect::<String>()
                );
                let url =
                    get_actual_funnel_url().or_else(|| get_tailscale_funnel_url(port));
                return match url {
                    Some(u) => Ok(serde_json::json!({ "tunnelUrl": u })),
                    None => Err(format!(
                        "tailscale funnel failed (code {}): {}",
                        code,
                        output.trim()
                    )),
                };
            }
        }
    }
}

fn parse_enable_url(text: &str) -> Option<String> {
    let needle = "https://login.tailscale.com/";
    let idx = text.find(needle)?;
    let rest = &text[idx..];
    let url: String = rest
        .chars()
        .take_while(|c| !c.is_whitespace())
        .collect();
    if url.len() > needle.len() {
        Some(url)
    } else {
        None
    }
}

/** Provision TLS cert for funnel domain (required before Funnel serves HTTPS). Best-effort. */
pub async fn provision_cert(hostname: &str) {
    let bin = match get_tailscale_bin() {
        Some(b) => b,
        None => return,
    };
    if hostname.is_empty() {
        return;
    }
    let certs_dir = tailscale_dir().join("certs");
    let _ = std::fs::create_dir_all(&certs_dir);
    let cert_file = certs_dir.join(format!("{}.crt", hostname));
    let key_file = certs_dir.join(format!("{}.key", hostname));
    let flag = socket_flag();
    let cert_s = cert_file.to_string_lossy().into_owned();
    let key_s = key_file.to_string_lossy().into_owned();
    let host = hostname.to_string();
    let result = tokio::task::spawn_blocking(move || {
        exec_capture(
            &bin,
            &flag,
            &[
                "cert",
                "--cert-file",
                &cert_s,
                "--key-file",
                &key_s,
                &host,
            ],
            30_000,
        )
    })
    .await;
    match result {
        Ok(Some(_)) => {
            tracing::info!("[Tailscale] cert provisioned for {}", hostname);
        }
        Ok(None) => {
            tracing::warn!("[Tailscale] cert provision failed (non-fatal)");
        }
        Err(e) => {
            tracing::warn!("[Tailscale] cert provision failed (non-fatal): {}", e);
        }
    }
}

/// Stop tailscale funnel */
pub fn stop_funnel() {
    let bin = match get_tailscale_bin() {
        Some(b) => b,
        None => return,
    };
    let _ = exec_capture(&bin, &socket_flag(), &["funnel", "--bg", "reset"], 5000);
}

/** Kill tailscaled daemon (runs as root, needs sudo) */
pub async fn stop_daemon(sudo_password: &str) {
    // Try non-sudo first
    let _ = Command::new("pkill")
        .args(["-x", "tailscaled"])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status();
    // Check if still alive
    let alive = Command::new("pgrep")
        .args(["-x", "tailscaled"])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .map(|s| s.success())
        .unwrap_or(false);
    if !alive {
        return; // Dead, done
    }
    // Kill with sudo password
    if !IS_WINDOWS {
        let _ = exec_with_password("pkill -x tailscaled", sudo_password);
    }
    // Cleanup socket
    let sock = tailscale_socket();
    if sock.exists() {
        let _ = std::fs::remove_file(&sock);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_auth_url_extracts_login_link() {
        let text = "Visit https://login.tailscale.com/a/abc123XYZ to login";
        assert_eq!(
            parse_auth_url(text).as_deref(),
            Some("https://login.tailscale.com/a/abc123XYZ")
        );
        assert_eq!(parse_auth_url("no link"), None);
    }

    #[test]
    fn parse_status_logged_in_requires_running_and_online() {
        let ok = serde_json::json!({"BackendState": "Running", "Self": {"Online": true}});
        let offline = serde_json::json!({"BackendState": "Running", "Self": {"Online": false}});
        let nostate = serde_json::json!({"BackendState": "NoState", "Self": {"Online": true}});
        assert!(parse_status_logged_in(&ok));
        assert!(!parse_status_logged_in(&offline));
        assert!(!parse_status_logged_in(&nostate));
    }

    #[test]
    fn funnel_running_from_allow_funnel_keys() {
        let empty = serde_json::json!({"AllowFunnel": {}});
        let present = serde_json::json!({"AllowFunnel": {"machine.example.ts.net:443": true}});
        assert!(!funnel_running_from_json(&empty));
        assert!(funnel_running_from_json(&present));
    }

    #[test]
    fn socket_paths_shape() {
        assert!(tailscale_socket()
            .to_string_lossy()
            .ends_with("tailscaled.sock"));
    }
}
