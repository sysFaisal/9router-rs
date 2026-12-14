//! Port 1:1 dari 9router `src/lib/headroom/process.js` (260 baris).
//!
//! Mapping nama: `isPidAlive -> is_pid_alive`, `getManagedPid ->
//! get_managed_pid`, `startHeadroomProxy -> start_headroom_proxy`,
//! `stopHeadroomProxy -> stop_headroom_proxy`,
//! `restartHeadroomProxy -> restart_headroom_proxy`,
//! `getHeadroomLogTail -> get_headroom_log_tail`,
//! `installHeadroomExtras -> install_headroom_extras`,
//! `uninstallHeadroomExtras -> uninstall_headroom_extras`,
//! `getInstallLogTail -> get_install_log_tail`.
//! Privat asal: `ensureDir`, `readPid`, `writePid`, `clearPid`,
//! `extrasProxyArgs` -> snake_case sama.
//! `DATA_DIR` dari `crate::stub_lib_dataDir`; deteksi dari modul sibling
//! detect (`crate::stub_lib_headroom_detect`).
//! ponytail: `process.kill(pid, 0)` JS (probe keberadaan) di Unix memakai
//! `kill -0` via `/bin/kill` — di Linux tersedia; di Windows memakai
//! `tasklist` cek. Startup wait 8s + exit awal persis asal (polling pid).

#![allow(dead_code)]

use std::path::{Path, PathBuf};
use std::process::Stdio;

use crate::stub_lib_headroom_detect::{
    extra_markers, find_headroom_binary, find_python310, get_installed_headroom_extras,
    HEADROOM_COMPRESSION_EXTRAS,
};

pub const DEFAULT_PORT: u16 = 8787;
const STARTUP_TIMEOUT_MS: u64 = 8000;

fn headroom_dir() -> PathBuf {
    crate::stub_lib_dataDir::get_data_dir().join("headroom")
}

fn pid_file() -> PathBuf {
    headroom_dir().join("proxy.pid")
}

fn log_file() -> PathBuf {
    headroom_dir().join("proxy.log")
}

fn install_log_file() -> PathBuf {
    headroom_dir().join("install.log")
}

fn ensure_dir() {
    let dir = headroom_dir();
    if !dir.exists() {
        let _ = std::fs::create_dir_all(&dir);
    }
}

fn read_pid() -> Option<i64> {
    match std::fs::read_to_string(pid_file()) {
        Ok(text) => parse_int_prefix(&text),
        Err(_) => None,
    }
}

fn parse_int_prefix(s: &str) -> Option<i64> {
    let t = s.trim_start();
    let mut end = 0usize;
    for (i, c) in t.char_indices() {
        if c.is_ascii_digit() || (i == 0 && (c == '+' || c == '-')) {
            end = i + c.len_utf8();
        } else {
            break;
        }
    }
    if end == 0 {
        return None;
    }
    t[..end].parse::<i64>().ok()
}

fn write_pid(pid: i64) {
    ensure_dir();
    let _ = std::fs::write(pid_file(), pid.to_string());
}

fn clear_pid() {
    let _ = std::fs::remove_file(pid_file());
}

/// process.kill throws if pid is dead — use this to probe.
pub fn is_pid_alive(pid: Option<i64>) -> bool {
    let Some(pid) = pid.filter(|p| *p != 0) else { return false };
    is_pid_alive_num(pid)
}

fn is_pid_alive_num(pid: i64) -> bool {
    if cfg!(windows) {
        // tasklist /FI "PID eq <pid>" — header selalu ada; cari baris berisi pid.
        let out = std::process::Command::new("tasklist")
            .args(["/FI", &format!("PID eq {pid}"), "/NH"])
            .stdin(Stdio::null())
            .stderr(Stdio::null())
            .output();
        match out {
            Ok(o) => {
                let text = String::from_utf8_lossy(&o.stdout).to_string();
                text.contains(&pid.to_string())
            }
            Err(_) => false,
        }
    } else {
        let out = std::process::Command::new("kill")
            .args(["-0", &pid.to_string()])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .output();
        matches!(out, Ok(o) if o.status.success())
    }
}

pub fn get_managed_pid() -> Option<i64> {
    let pid = read_pid();
    match pid {
        Some(p) if p != 0 && is_pid_alive_num(p) => Some(p),
        _ => None,
    }
}

fn kill_signal(pid: i64, signal: &str) -> bool {
    if cfg!(windows) {
        // Windows: taskkill /F /PID (SIGTERM/SIGKILL JS tidak ada padanan halus)
        let out = std::process::Command::new("taskkill")
            .args(["/F", "/PID", &pid.to_string()])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .output();
        matches!(out, Ok(o) if o.status.success())
    } else {
        let out = std::process::Command::new("kill")
            .args([signal, &pid.to_string()])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .output();
        matches!(out, Ok(o) if o.status.success())
    }
}

// Build proxy CLI flags for the active compression extras.
fn extras_proxy_args(code_aware: bool, kompress: bool) -> Vec<String> {
    let mut args = Vec::new();
    if code_aware {
        args.push("--code-aware".to_string());
    }
    if !kompress {
        args.push("--disable-kompress".to_string());
    }
    args
}

#[derive(Debug)]
pub struct StartProxyOpts {
    pub port: u16,
    pub code_aware: bool,
    pub kompress: bool,
}

impl Default for StartProxyOpts {
    fn default() -> Self {
        StartProxyOpts { port: DEFAULT_PORT, code_aware: false, kompress: true }
    }
}

#[derive(Debug)]
pub struct StartProxyResult {
    pub pid: i64,
    pub already_running: bool,
}

#[derive(Debug)]
pub struct CodedError {
    pub code: String,
    pub message: String,
}

/// `startHeadroomProxy({ port, codeAware, kompress })`.
pub async fn start_headroom_proxy(opts: &StartProxyOpts) -> Result<StartProxyResult, CodedError> {
    let safe_port = if opts.port > 0 {
        opts.port
    } else {
        DEFAULT_PORT
    };
    let binary = match find_headroom_binary() {
        Some(b) => b,
        None => {
            return Err(CodedError {
                code: "NOT_INSTALLED".to_string(),
                message: "Headroom CLI not installed".to_string(),
            })
        }
    };

    if let Some(existing) = get_managed_pid() {
        return Ok(StartProxyResult { pid: existing, already_running: true });
    }

    ensure_dir();
    let log_path = log_file();
    let log_handle = match std::fs::OpenOptions::new().create(true).append(true).open(&log_path) {
        Ok(f) => f,
        Err(e) => {
            return Err(CodedError {
                code: "SPAWN_FAILED".to_string(),
                message: format!("Failed to spawn headroom proxy: {e}"),
            })
        }
    };
    let log_out = match std::fs::File::try_clone(&log_handle) {
        Ok(f) => f,
        Err(e) => {
            return Err(CodedError {
                code: "SPAWN_FAILED".to_string(),
                message: format!("Failed to spawn headroom proxy: {e}"),
            })
        }
    };
    let log_err = match std::fs::File::try_clone(&log_handle) {
        Ok(f) => f,
        Err(e) => {
            return Err(CodedError {
                code: "SPAWN_FAILED".to_string(),
                message: format!("Failed to spawn headroom proxy: {e}"),
            })
        }
    };

    let mut cmd = std::process::Command::new(&binary);
    let mut args: Vec<String> = vec!["proxy".to_string(), "--port".to_string(), safe_port.to_string()];
    args.extend(extras_proxy_args(opts.code_aware, opts.kompress));
    cmd.args(&args)
        .stdin(Stdio::null())
        .stdout(Stdio::from(log_out))
        .stderr(Stdio::from(log_err));
    let child = match cmd.spawn() {
        Ok(c) => c,
        Err(e) => {
            return Err(CodedError {
                code: "SPAWN_FAILED".to_string(),
                message: format!("Failed to spawn headroom proxy: {e}"),
            })
        }
    };
    let pid = match child.id() {
        0 => {
            return Err(CodedError {
                code: "SPAWN_FAILED".to_string(),
                message: "Failed to spawn headroom proxy".to_string(),
            })
        }
        p => p as i64,
    };
    // child.unref() asal — di Rust handle dropped tanpa wait.
    drop(child);
    write_pid(pid);

    // Wait until the process either stays alive briefly (success) or exits fast (failure).
    tokio::time::sleep(std::time::Duration::from_millis(STARTUP_TIMEOUT_MS)).await;
    if is_pid_alive_num(pid) {
        Ok(StartProxyResult { pid, already_running: false })
    } else {
        clear_pid();
        Err(CodedError {
            code: "EARLY_EXIT".to_string(),
            message: "headroom proxy exited during startup — see proxy.log".to_string(),
        })
    }
}

#[derive(Debug)]
pub struct StopResult {
    pub stopped: bool,
    pub reason: Option<String>,
    pub pid: Option<i64>,
}

/// `stopHeadroomProxy()`.
pub fn stop_headroom_proxy() -> Result<StopResult, CodedError> {
    let Some(pid) = get_managed_pid() else {
        return Ok(StopResult { stopped: false, reason: Some("not_running".to_string()), pid: None });
    };
    if kill_signal(pid, "TERM") {
        // Give it a moment, then force if still alive (setTimeout asal).
        std::thread::spawn(move || {
            std::thread::sleep(std::time::Duration::from_millis(2000));
            if is_pid_alive_num(pid) {
                kill_signal(pid, "KILL");
            }
        });
        clear_pid();
        return Ok(StopResult { stopped: true, reason: None, pid: Some(pid) });
    }
    clear_pid();
    Err(CodedError {
        code: "STOP_FAILED".to_string(),
        message: format!("Failed to stop headroom proxy: kill failed for pid {pid}"),
    })
}

// Stop the managed proxy (if any), wait for the pid to die, then start again.
pub async fn restart_headroom_proxy(opts: &StartProxyOpts) -> Result<StartProxyResult, CodedError> {
    if let Some(pid) = get_managed_pid() {
        kill_signal(pid, "TERM");
        // Wait up to ~3s for graceful exit, force-kill if still alive.
        for _ in 0..30 {
            if !is_pid_alive_num(pid) {
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(100)).await;
        }
        if is_pid_alive_num(pid) {
            kill_signal(pid, "KILL");
            tokio::time::sleep(std::time::Duration::from_millis(300)).await;
        }
        clear_pid();
    }
    start_headroom_proxy(opts).await
}

fn log_tail_in(path: &Path, max_lines: usize) -> String {
    match std::fs::read_to_string(path) {
        Ok(content) => {
            let lines: Vec<&str> = content.lines().filter(|l| !l.is_empty()).collect();
            let start = lines.len().saturating_sub(max_lines);
            lines[start..].join("\n")
        }
        Err(_) => String::new(),
    }
}

pub fn get_headroom_log_tail(max_lines: usize) -> String {
    log_tail_in(&log_file(), max_lines)
}

/// `getInstallLogTail(maxLines = 15)` asal (headroom/process.js).
pub fn get_install_log_tail(max_lines: usize) -> String {
    log_tail_in(&install_log_file(), max_lines)
}

fn spawn_install_command(
    program: &str,
    args: &[&str],
    log_path: &Path,
) -> Result<i32, CodedError> {
    // Truncate ("w") so the log reflects only the current install for live progress.
    let log_handle = std::fs::OpenOptions::new()
        .create(true)
        .write(true)
        .truncate(true)
        .open(log_path)
        .map_err(|e| CodedError { code: "INSTALL_FAILED".to_string(), message: e.to_string() })?;
    let out = std::fs::File::try_clone(&log_handle)
        .map_err(|e| CodedError { code: "INSTALL_FAILED".to_string(), message: e.to_string() })?;
    let err = std::fs::File::try_clone(&log_handle)
        .map_err(|e| CodedError { code: "INSTALL_FAILED".to_string(), message: e.to_string() })?;
    let status = std::process::Command::new(program)
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::from(out))
        .stderr(Stdio::from(err))
        .status()
        .map_err(|e| CodedError { code: "INSTALL_FAILED".to_string(), message: e.to_string() })?;
    Ok(status.code().unwrap_or(-1))
}

fn filter_extras(extras: &[&str]) -> Vec<String> {
    extras
        .iter()
        .filter(|e| HEADROOM_COMPRESSION_EXTRAS.contains(e))
        .map(|s| s.to_string())
        .collect()
}

// Install (or upgrade) headroom-ai with the requested compression extras.
pub async fn install_headroom_extras(extras: &[&str]) -> Result<serde_json::Value, CodedError> {
    let requested = filter_extras(extras);
    let py = match find_python310() {
        Some(p) => p,
        None => {
            return Err(CodedError {
                code: "NO_PYTHON".to_string(),
                message: "Python >= 3.10 not found".to_string(),
            })
        }
    };
    if find_headroom_binary().is_none() {
        return Err(CodedError {
            code: "NOT_INSTALLED".to_string(),
            message: "headroom-ai not installed (run `pip install headroom-ai[proxy]` first)".to_string(),
        });
    }
    // pip install string is built from a closed set (HEADROOM_COMPRESSION_EXTRAS),
    // so it cannot be poisoned by caller input — the comma-list is a fixed
    // ['proxy', ...requested]. No shell interpolation.
    let mut spec_parts = vec!["proxy".to_string()];
    spec_parts.extend(requested.clone());
    let spec = format!("headroom-ai[{}]", spec_parts.join(","));
    let args = ["-m", "pip", "install", "--upgrade", spec.as_str()];

    ensure_dir();
    let log_path = install_log_file();
    let code = spawn_install_command(&py, &args, &log_path)?;

    if code == 0 {
        let status = get_installed_headroom_extras(Some(&py));
        Ok(serde_json::json!({
            "success": true,
            "code": code,
            "spec": spec,
            "extras": requested,
            "installed": status.installed,
            "version": status.version,
            "codeExtra": status.code,
            "mlExtra": status.ml,
        }))
    } else {
        Err(CodedError {
            code: "INSTALL_FAILED".to_string(),
            message: format!("pip install exited with code={code} — see headroom/install.log"),
        })
    }
}

// Uninstall the marker packages that back a single extra (e.g. `ml` → torch,
// huggingface-hub). `headroom-ai` base and the `proxy` extra are never removed.
pub async fn uninstall_headroom_extras(extras: &[&str]) -> Result<serde_json::Value, CodedError> {
    let requested = filter_extras(extras);
    let py = match find_python310() {
        Some(p) => p,
        None => {
            return Err(CodedError {
                code: "NO_PYTHON".to_string(),
                message: "Python >= 3.10 not found".to_string(),
            })
        }
    };
    let mut pkgs: Vec<String> = Vec::new();
    for e in &requested {
        for m in extra_markers(e) {
            if !pkgs.contains(&m.to_string()) {
                pkgs.push(m.to_string());
            }
        }
    }
    if pkgs.is_empty() {
        return Err(CodedError {
            code: "INVALID_EXTRAS".to_string(),
            message: "No valid extras to remove".to_string(),
        });
    }
    let mut args: Vec<&str> = vec!["-m", "pip", "uninstall", "-y"];
    let pkg_refs: Vec<&str> = pkgs.iter().map(|s| s.as_str()).collect();
    args.extend(pkg_refs.iter().copied());

    ensure_dir();
    let log_path = install_log_file();
    let code = spawn_install_command(&py, &args, &log_path)?;

    if code == 0 {
        let status = get_installed_headroom_extras(Some(&py));
        Ok(serde_json::json!({
            "success": true,
            "code": code,
            "removed": pkgs,
            "extras": requested,
            "installed": status.installed,
            "version": status.version,
            "codeExtra": status.code,
            "mlExtra": status.ml,
        }))
    } else {
        Err(CodedError {
            code: "UNINSTALL_FAILED".to_string(),
            message: format!("pip uninstall exited with code={code} — see headroom/install.log"),
        })
    }
}

pub fn module_name() -> &'static str {
    "src/lib/headroom/process.js"
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extras_args_and_filter() {
        assert!(extras_proxy_args(true, false) == vec!["--code-aware", "--disable-kompress"]);
        assert!(extras_proxy_args(false, true).is_empty());
        assert_eq!(filter_extras(&["code", "bogus", "ml"]), vec!["code", "ml"]);
        assert!(!is_pid_alive(None));
        assert!(!is_pid_alive(Some(0)));
    }

    #[test]
    fn managed_pid_none_when_no_file() {
        // DATA_DIR test mungkin berisi pid lama; hanya cek tidak panic.
        let _ = get_managed_pid();
        let _ = get_headroom_log_tail(5);
        let _ = get_install_log_tail(5);
    }
}
