//! Port 1:1 dari 9router `src/lib/appUpdater.js` (200 baris).
//!
//! Mapping nama: `killAppProcesses -> kill_app_processes`,
//! `spawnUpdaterAndExit -> spawn_updater_and_exit`.
//! Privat asal: `killMitmByPidFile`, `collectAppPids`, `getDataDir`,
//! `resolveBundledUpdaterPath`, `ensureRuntimeUpdater`,
//! `resolveRelaunchCommand` — fn privat dengan nama snake_case sama.
//! `UPDATER_CONFIG` asal (`src/shared/constants/config.js`) kini terport di
//! `stub_shared_constants_config` — konstanta lokal di bawah adalah re-export
//! tipis agar pemanggil lama tidak berubah.
//! ponytail: seluruh modul ini memanipulasi proses OS (taskkill/kill -9,
//! spawn updater). Port mempertahankan perintah & urutan persis; tidak ada
//! penambahan guard baru. `process.exit(0)` asal sesudah spawn menjadi
//! `std::process::exit(0)` dalam thread terpisah — pemanggil async
//! harus menyadari proses akan berakhir (sama seperti JS).

#![allow(dead_code)]

use std::path::{Path, PathBuf};
use std::process::Command;

// UPDATER_CONFIG (config.js asal) — re-export dari modul kanoniknya
// `stub_shared_constants_config` (appPort 20228 = port runtime 9router-rs).
pub use crate::stub_shared_constants_config::UPDATER_CONFIG;
pub const NPM_PACKAGE_NAME: &str = UPDATER_CONFIG.npm_package_name;
pub const EXIT_DELAY_MS: u64 = UPDATER_CONFIG.exit_delay_ms;
pub const STATUS_PORT: u16 = UPDATER_CONFIG.status_port;
pub const STATUS_LOG_TAIL_LINES: usize = UPDATER_CONFIG.status_log_tail_lines;
pub const INSTALL_RETRIES: u32 = UPDATER_CONFIG.install_retries;
pub const INSTALL_RETRY_DELAY_MS: u64 = UPDATER_CONFIG.install_retry_delay_ms;
pub const LINGER_AFTER_DONE_MS: u64 = UPDATER_CONFIG.linger_after_done_ms;
pub const WAIT_FOR_EXIT_MIN_MS: u64 = UPDATER_CONFIG.wait_for_exit_min_ms;
pub const WAIT_FOR_EXIT_MAX_MS: u64 = UPDATER_CONFIG.wait_for_exit_max_ms;
pub const WAIT_FOR_EXIT_CHECK_MS: u64 = UPDATER_CONFIG.wait_for_exit_check_ms;
pub const APP_PORT: u16 = UPDATER_CONFIG.app_port;

const KILL_TIMEOUT_MS: u64 = 5000;
const PROCESS_WAIT_MS: u64 = 1500;

fn is_windows() -> bool {
    cfg!(windows)
}

fn env_var(name: &str) -> Option<String> {
    std::env::var(name).ok().filter(|v| !v.is_empty())
}

// Kill MITM server by PID file (MITM may run as admin/sudo)
fn kill_mitm_by_pid_file() {
    let mitm_dir = if is_windows() {
        match env_var("APPDATA") {
            Some(a) => PathBuf::from(a).join("9router"),
            None => PathBuf::new(),
        }
    } else {
        home_dir().join(".9router-rs")
    };
    let mitm_pid_file = mitm_dir.join("mitm").join(".mitm.pid");
    if !mitm_pid_file.exists() {
        return;
    }
    let pid_text = match std::fs::read_to_string(&mitm_pid_file) {
        Ok(t) => t,
        Err(_) => return,
    };
    // JS parseInt(..., 10): digit awal (dengan whitespace + tanda opsional).
    let pid: Option<i64> = parse_int_prefix(pid_text.trim());
    let Some(pid) = pid.filter(|p| *p != 0) else { return };

    if is_windows() {
        // taskkill first (works if same user); fallback PowerShell Stop-Process
        let ok = run_cmd("taskkill", &["/F", "/T", "/PID", &pid.to_string()], 3000);
        if !ok {
            let _ = run_cmd(
                "powershell",
                &[
                    "-NonInteractive",
                    "-WindowStyle",
                    "Hidden",
                    "-Command",
                    &format!("Stop-Process -Id {pid} -Force"),
                ],
                3000,
            );
        }
    } else {
        // sudo -n kill -9 <pid> 2>/dev/null; fallback process.kill(SIGKILL)
        let out = Command::new("sudo")
            .args(["-n", "kill", "-9", &pid.to_string()])
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .output();
        let ok = matches!(out, Ok(o) if o.status.success());
        if !ok {
            kill_pid(pid, 9);
        }
    }
    let _ = std::fs::remove_file(&mitm_pid_file);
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

fn kill_pid(pid: i64, signal: i32) {
    let _ = signal;
    if is_windows() {
        let _ = Command::new("taskkill")
            .args(["/F", "/PID", &pid.to_string()])
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .output();
    } else {
        let _ = Command::new("kill")
            .args([&format!("-{signal}"), &pid.to_string()])
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .output();
    }
}

fn run_cmd(program: &str, args: &[&str], _timeout_ms: u64) -> bool {
    matches!(Command::new(program)
        .args(args)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .output(), Ok(o) if o.status.success())
}

fn run_cmd_output(program: &str, args: &[&str]) -> Option<String> {
    let out = Command::new(program)
        .args(args)
        .stdin(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    Some(String::from_utf8_lossy(&out.stdout).to_string())
}

fn home_dir() -> PathBuf {
    if let Ok(h) = std::env::var("HOME") {
        if !h.is_empty() {
            return PathBuf::from(h);
        }
    }
    PathBuf::from(".")
}

// Collect PIDs of all 9router-related processes (excluding current)
fn collect_app_pids() -> Vec<String> {
    let mut pids: Vec<String> = Vec::new();
    let current = std::process::id().to_string();

    if is_windows() {
        let ps_cmd = "Get-WmiObject Win32_Process -Filter 'Name=\"node.exe\"' | Select-Object ProcessId,CommandLine | ConvertTo-Csv -NoTypeInformation";
        if let Some(output) = run_cmd_output(
            "powershell",
            &["-NonInteractive", "-WindowStyle", "Hidden", "-Command", ps_cmd],
        ) {
            for line in output.lines().skip(1).filter(|l| !l.trim().is_empty()) {
                let lower = line.to_lowercase();
                // Match anything running from 9router install dir or wrapper cli.js
                let is_app = lower.contains("9router")
                    || lower.contains("next-server")
                    || lower.contains("\\bin\\app\\")
                    || lower.contains("/bin/app/")
                    || lower.contains("cli.js");
                if is_app {
                    if let Some(pid) = pid_from_csv_line(line) {
                        if pid != current {
                            pids.push(pid);
                        }
                    }
                }
            }
        }

        // Kill cloudflared + tray binaries (hold app dir lock)
        for proc_name in ["cloudflared", "tray_windows_release"] {
            let cmd = format!(
                "Get-Process {proc_name} -ErrorAction SilentlyContinue | Select-Object -ExpandProperty Id"
            );
            if let Some(out) = run_cmd_output(
                "powershell",
                &["-NonInteractive", "-WindowStyle", "Hidden", "-Command", &cmd],
            ) {
                for l in out.lines() {
                    let pid = l.trim();
                    if !pid.is_empty() && pid.parse::<i64>().is_ok() {
                        pids.push(pid.to_string());
                    }
                }
            }
        }
    } else {
        if let Some(output) = run_cmd_output("ps", &["aux"]) {
            for line in output.lines() {
                let is_app = line.contains("9router")
                    || line.contains("next-server")
                    || line.contains("cloudflared")
                    || line.contains("/bin/app/")
                    || line.contains("tray_darwin")
                    || line.contains("tray_linux");
                if is_app {
                    let parts: Vec<&str> = line.trim().split_whitespace().collect();
                    if let Some(pid) = parts.get(1) {
                        if pid.parse::<i64>().is_ok() && *pid != current {
                            pids.push(pid.to_string());
                        }
                    }
                }
            }
        }
    }

    pids
}

fn pid_from_csv_line(line: &str) -> Option<String> {
    // /^"(\d+)"/
    let t = line.strip_prefix('"')?;
    let end = t.find(|c: char| !c.is_ascii_digit())?;
    if end == 0 {
        return None;
    }
    let digits = &t[..end];
    if t[end..].starts_with('"') {
        Some(digits.to_string())
    } else {
        None
    }
}

// Copy updater.js into DATA_DIR so npm -g can overwrite node_modules safely
fn get_data_dir() -> PathBuf {
    if let Some(d) = env_var("DATA_DIR") {
        return PathBuf::from(d);
    }
    if is_windows() {
        let base = match env_var("APPDATA") {
            Some(a) => PathBuf::from(a),
            None => home_dir().join("AppData").join("Roaming"),
        };
        return base.join("9router");
    }
    home_dir().join(".9router-rs")
}

fn resolve_bundled_updater_path() -> PathBuf {
    if let Some(p) = env_var("UPDATER_SCRIPT_PATH") {
        let pb = PathBuf::from(&p);
        if pb.exists() {
            return pb;
        }
    }
    // Production standalone: cwd is binAppDir (see bin/cli.js)
    // Dev: cwd is app/
    let cwd = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
    let from_cwd = cwd.join("src").join("lib").join("updater").join("updater.js");
    if from_cwd.exists() {
        return from_cwd;
    }
    let from_parent = cwd.join("..").join("src").join("lib").join("updater").join("updater.js");
    if from_parent.exists() {
        return from_parent;
    }
    from_cwd
}

fn bundled_updater_bytes() -> Vec<u8> {
    include_bytes!("updater/updater.rs").to_vec()
}

fn ensure_runtime_updater(_bundled_path: &Path) -> PathBuf {
    // Mode bin terpadu: updater berjalan sebagai `<exe> __updater`, bukan file JS.
    // Jalur runtime copy dipertahankan sebagai seam bila binary JS hadir eksternal;
    // jalur utama memakai argumen mode proses — lihat spawn_updater_and_exit.
    let runtime_dir = get_data_dir().join("runtime").join("updater");
    let runtime_path = runtime_dir.join("updater.js");
    // Bila file JS ter-bundle ada (deploy lama), salin; bila tidak, mode bin dipakai.
    if _bundled_path.exists() {
        if runtime_path.exists() {
            if let (Ok(a), Ok(b)) = (std::fs::metadata(_bundled_path), std::fs::metadata(&runtime_path)) {
                if a.len() == b.len() {
                    return runtime_path;
                }
            }
        }
        let _ = std::fs::create_dir_all(&runtime_dir);
        match std::fs::copy(_bundled_path, &runtime_path) {
            Ok(_) => return runtime_path,
            Err(_) => return _bundled_path.to_path_buf(),
        }
    }
    let _ = bundled_updater_bytes();
    std::env::current_exe().unwrap_or_else(|_| PathBuf::from("9router-rs"))
}

// Kill all app-related processes to release file locks (esp. on Windows)
pub async fn kill_app_processes() {
    kill_mitm_by_pid_file();
    let pids = collect_app_pids();

    for pid in &pids {
        if let Ok(n) = pid.parse::<i64>() {
            kill_pid(n, 9);
        }
    }

    if !pids.is_empty() {
        tokio::time::sleep(std::time::Duration::from_millis(PROCESS_WAIT_MS)).await;
    }
}

// Resolve npx/9router binary to relaunch after update (cross-platform)
fn resolve_relaunch_command() -> (String, Vec<String>) {
    // Prefer `npx 9router` — works regardless of global bin path changes after npm i -g
    let npx = if is_windows() { "npx.cmd" } else { "npx" };
    (npx.to_string(), vec![NPM_PACKAGE_NAME.to_string()])
}

/// Spawn detached headless updater then exit current server.
pub fn spawn_updater_and_exit(package_name: &str) {
    let package_name = if package_name.is_empty() {
        NPM_PACKAGE_NAME
    } else {
        package_name
    };
    let updater_path = ensure_runtime_updater(&resolve_bundled_updater_path());
    let is_tray = env_var("TRAY_MODE").as_deref() == Some("1");
    let (relaunch_cmd, relaunch_base) = resolve_relaunch_command();
    // Relaunch matching original env: tray stays tray, foreground stays foreground
    let mut relaunch_args = relaunch_base;
    if is_tray {
        relaunch_args.push("--tray".to_string());
    }
    relaunch_args.push("--skip-update".to_string());

    let exe = std::env::current_exe().unwrap_or_else(|_| PathBuf::from("9router-rs"));
    let mut cmd = Command::new(&exe);
    // Bila jalur JS eksternal ada, proses anak adalah node? Di port Rust terpadu
    // selalu mode __updater pada binary yang sama; updater_path hanya seam file.
    let _ = updater_path;
    cmd.arg("__updater")
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null());
    // env persis asal (UPDATER_*), termasuk UPDATER_RELAUNCH="1".
    cmd.env("UPDATER_PKG_NAME", package_name);
    cmd.env("UPDATER_PORT", STATUS_PORT.to_string());
    cmd.env("UPDATER_TAIL_LINES", STATUS_LOG_TAIL_LINES.to_string());
    cmd.env("UPDATER_RETRIES", INSTALL_RETRIES.to_string());
    cmd.env("UPDATER_RETRY_DELAY_MS", INSTALL_RETRY_DELAY_MS.to_string());
    cmd.env("UPDATER_LINGER_MS", LINGER_AFTER_DONE_MS.to_string());
    cmd.env("UPDATER_WAIT_MIN_MS", WAIT_FOR_EXIT_MIN_MS.to_string());
    cmd.env("UPDATER_WAIT_MAX_MS", WAIT_FOR_EXIT_MAX_MS.to_string());
    cmd.env("UPDATER_WAIT_CHECK_MS", WAIT_FOR_EXIT_CHECK_MS.to_string());
    cmd.env("UPDATER_APP_PORT", APP_PORT.to_string());
    cmd.env("UPDATER_RELAUNCH", "1");
    cmd.env("UPDATER_RELAUNCH_CMD", &relaunch_cmd);
    cmd.env(
        "UPDATER_RELAUNCH_ARGS",
        serde_json::to_string(&relaunch_args).unwrap_or_else(|_| "[]".to_string()),
    );
    if is_windows() {
        // windowsHide: true asal — crate std tidak punya flag ini; abaikan.
    }
    let _spawned = cmd.spawn();
    // detached+unref JS: child proses independen; di Rust spawn sudah
    // detached dari parent handle kecuali wait() dipanggil (tidak).

    let delay = EXIT_DELAY_MS;
    std::thread::spawn(move || {
        std::thread::sleep(std::time::Duration::from_millis(delay));
        std::process::exit(0);
    });
}

pub fn module_name() -> &'static str {
    "src/lib/appUpdater.js"
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_int_and_csv_pid() {
        assert_eq!(parse_int_prefix("123"), Some(123));
        assert_eq!(parse_int_prefix("  42x"), Some(42));
        assert_eq!(parse_int_prefix("abc"), None);
        assert_eq!(pid_from_csv_line("\"4521\",\"node.exe\"").as_deref(), Some("4521"));
        assert_eq!(pid_from_csv_line("nope"), None);
    }

    #[test]
    fn relaunch_command_args() {
        let (cmd, args) = resolve_relaunch_command();
        assert!(cmd == "npx" || cmd == "npx.cmd");
        assert_eq!(args, vec!["9router"]);
    }
}
