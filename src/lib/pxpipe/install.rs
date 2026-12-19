//! Port 1:1 dari 9router `src/lib/pxpipe/install.js` (123 baris).
//!
//! Mapping nama: `packageRoot -> package_root`, `libraryEntry -> library_entry`,
//! `findNpm -> find_npm`, `getInstallInfo -> get_install_info`,
//! `isInstalling -> is_installing`, `installPxpipe -> install_pxpipe`,
//! `getInstallLogTail -> get_install_log_tail`, `runInstall -> run_install` (privat).
//! Konstanta: `PXPIPE_DIR`, `PXPIPE_PACKAGE` sama persis.
//! `PXPIPE_DIR` asal = `path.join(DATA_DIR, "pxpipe")` dengan DATA_DIR dari
//! `src/lib/dataDir.js` — di Rust `crate::stub_lib_dataDir` (lihat kk).
//! Serialisasi install: `installInFlight` asal (promise bersama) -> atomik
//! counter + Mutex; panggilan bersamaan menunggu run yang sama lewat
//! `tokio::sync::Mutex` statis. Timeout 5 menit + SIGKILL sama persis.

#![allow(dead_code)]

use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex as StdMutex;
use std::sync::OnceLock;

use tokio::process::Command as TokioCommand;

pub const PXPIPE_PACKAGE: &str = "pxpipe-proxy";
const INSTALL_TIMEOUT_MS: u64 = 5 * 60 * 1000;

fn pxpipe_dir() -> PathBuf {
    crate::stub_lib_dataDir::get_data_dir().join("pxpipe")
}

fn install_log_path() -> PathBuf {
    pxpipe_dir().join("install.log")
}

pub fn pxpipe_dir_pub() -> PathBuf {
    pxpipe_dir()
}

fn is_windows() -> bool {
    cfg!(windows)
}

fn extended_path() -> String {
    // Same PATH extension trick as headroom/detect.js
    let extra: Vec<String> = if is_windows() {
        vec![
            format!("{}\\nodejs", std::env::var("ProgramFiles").unwrap_or_default()),
            format!("{}\\npm", std::env::var("APPDATA").unwrap_or_default()),
        ]
    } else {
        vec![
            "/usr/local/bin".to_string(),
            "/opt/homebrew/bin".to_string(),
            format!("{}/.local/bin", std::env::var("HOME").unwrap_or_default()),
            "/usr/bin".to_string(),
            "/bin".to_string(),
        ]
    };
    let current = std::env::var("PATH").unwrap_or_default();
    let mut parts: Vec<String> = extra.into_iter().filter(|s| !s.is_empty() && s != "/.local/bin" || !s.is_empty()).collect();
    if !current.is_empty() {
        parts.push(current);
    }
    parts.join(if is_windows() { ";" } else { ":" })
}

fn ensure_dir() {
    let dir = pxpipe_dir();
    if !dir.exists() {
        let _ = std::fs::create_dir_all(&dir);
    }
}

pub fn package_root() -> PathBuf {
    pxpipe_dir().join("node_modules").join(PXPIPE_PACKAGE)
}

pub fn library_entry() -> PathBuf {
    package_root().join("dist").join("core").join("library.js")
}

pub fn find_npm() -> Option<String> {
    let which = if is_windows() { "where" } else { "which" };
    let out = std::process::Command::new(which)
        .arg("npm")
        .env("PATH", extended_path())
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    let text = String::from_utf8_lossy(&out.stdout);
    let first = text.lines().next().unwrap_or("").trim();
    if first.is_empty() {
        None
    } else {
        Some(first.to_string())
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct InstallInfo {
    pub installed: bool,
    pub version: Option<String>,
    pub path: Option<String>,
}

/// `{ installed, version, path }` — installed means the library entry exists on disk.
pub fn get_install_info() -> InstallInfo {
    get_install_info_in(&pxpipe_dir())
}

pub fn get_install_info_in(dir: &Path) -> InstallInfo {
    let not_installed = InstallInfo { installed: false, version: None, path: None };
    let root = dir.join("node_modules").join(PXPIPE_PACKAGE);
    let pkg_json = root.join("package.json");
    let entry = root.join("dist").join("core").join("library.js");
    if !pkg_json.exists() || !entry.exists() {
        return not_installed;
    }
    match std::fs::read_to_string(&pkg_json) {
        Ok(text) => match serde_json::from_str::<serde_json::Value>(&text) {
            Ok(pkg) => InstallInfo {
                installed: true,
                version: pkg.get("version").and_then(|v| v.as_str()).map(|s| s.to_string()),
                path: Some(root.to_string_lossy().to_string()),
            },
            Err(_) => InstallInfo { installed: false, version: None, path: None },
        },
        Err(_) => InstallInfo { installed: false, version: None, path: None },
    }
}

static INSTALL_IN_FLIGHT: AtomicBool = AtomicBool::new(false);

pub fn is_installing() -> bool {
    INSTALL_IN_FLIGHT.load(Ordering::SeqCst)
}

fn install_lock() -> &'static tokio::sync::Mutex<()> {
    static LOCK: OnceLock<tokio::sync::Mutex<()>> = OnceLock::new();
    LOCK.get_or_init(|| tokio::sync::Mutex::new(()))
}

/// Install (or repair by reinstalling) pxpipe-proxy into DATA_DIR/pxpipe.
/// Serialized: concurrent calls await the same run.
pub async fn install_pxpipe() -> Result<InstallInfo, String> {
    if is_installing() {
        // Panggilan bersamaan menunggu run yang sedang berjalan (promise asal).
        let _guard = install_lock().lock().await;
        return get_install_info_result();
    }
    let _guard = install_lock().lock().await;
    INSTALL_IN_FLIGHT.store(true, Ordering::SeqCst);
    let result = run_install().await;
    INSTALL_IN_FLIGHT.store(false, Ordering::SeqCst);
    result
}

fn get_install_info_result() -> Result<InstallInfo, String> {
    let info = get_install_info();
    if !info.installed {
        return Err("install finished but package is missing — see install.log".to_string());
    }
    Ok(info)
}

async fn run_install() -> Result<InstallInfo, String> {
    let npm = match find_npm() {
        Some(n) => n,
        None => {
            return Err("npm not found on PATH — Node.js/npm is required to install PXPIPE".to_string());
        }
    };

    ensure_dir();
    let dir = pxpipe_dir();
    let pkg_json = dir.join("package.json");
    if !pkg_json.exists() {
        let _ = std::fs::write(
            &pkg_json,
            serde_json::json!({"name": "9router-pxpipe-host", "private": true}).to_string(),
        );
    }

    let log_path = install_log_path();
    let mut log_file = match std::fs::OpenOptions::new().create(true).append(true).open(&log_path) {
        Ok(f) => f,
        Err(e) => return Err(e.to_string()),
    };
    let stamp = chrono_iso_now();
    use std::io::Write;
    let _ = writeln!(log_file, "\n[{stamp}] npm install {PXPIPE_PACKAGE}@latest");
    let stdio_out = match std::fs::File::try_clone(&log_file) {
        Ok(f) => f,
        Err(e) => return Err(e.to_string()),
    };
    let stdio_err = match std::fs::File::try_clone(&log_file) {
        Ok(f) => f,
        Err(e) => return Err(e.to_string()),
    };

    let mut cmd = TokioCommand::new(&npm);
    cmd.args(["install", &format!("{PXPIPE_PACKAGE}@latest"), "--no-audit", "--no-fund", "--omit=dev"])
        .current_dir(&dir)
        .env("PATH", extended_path())
        .stdin(Stdio::null())
        .stdout(Stdio::from(stdio_out))
        .stderr(Stdio::from(stdio_err));
    if is_windows() {
        // windowsHide: true asal — tidak ada padanan std; abaikan.
    }
    let mut child = match cmd.spawn() {
        Ok(c) => c,
        Err(e) => return Err(e.to_string()),
    };

    let waited = tokio::time::timeout(
        std::time::Duration::from_millis(INSTALL_TIMEOUT_MS),
        child.wait(),
    )
    .await;
    match waited {
        Ok(Ok(status)) => {
            if status.success() {
                // resolve()
            } else {
                let code = status.code().unwrap_or(-1);
                return Err(format!("npm install exited with code {code} — see install.log"));
            }
        }
        Ok(Err(e)) => return Err(e.to_string()),
        Err(_) => {
            let _ = child.kill().await;
            return Err("npm install timed out after 5 minutes — see install.log".to_string());
        }
    }

    let info = get_install_info();
    if !info.installed {
        return Err("install finished but package is missing — see install.log".to_string());
    }
    Ok(info)
}

fn chrono_iso_now() -> String {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0);
    format_iso_ms(now)
}

fn format_iso_ms(ms: i64) -> String {
    // Format ISO-8601 UTC dari epoch ms (tanpa crate chrono tambahan).
    let secs = ms.div_euclid(1000);
    let millis = ms.rem_euclid(1000);
    let days = secs.div_euclid(86400);
    let sod = secs.rem_euclid(86400);
    let (y, m, d) = civil_from_days(days);
    let hh = sod / 3600;
    let mm = (sod % 3600) / 60;
    let ss = sod % 60;
    format!("{y:04}-{m:02}-{d:02}T{hh:02}:{mm:02}:{ss:02}.{millis:03}Z")
}

fn civil_from_days(z_in: i64) -> (i64, u32, u32) {
    let z = z_in + 719468;
    let era = if z >= 0 { z } else { z - 146096 } / 146097;
    let doe = (z - era * 146097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let y = yoe as i64 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    (if m <= 2 { y + 1 } else { y }, m, d)
}

pub fn get_install_log_tail(max_lines: usize) -> String {
    get_install_log_tail_in(&install_log_path(), max_lines)
}

pub fn get_install_log_tail_in(log_path: &Path, max_lines: usize) -> String {
    match std::fs::read_to_string(log_path) {
        Ok(text) => {
            let lines: Vec<&str> = text.lines().filter(|l| !l.is_empty()).collect();
            let start = lines.len().saturating_sub(max_lines);
            lines[start..].join("\n")
        }
        Err(_) => String::new(),
    }
}

// Penahan import StdMutex (dipakai jalur lock sinkron di masa depan bila perlu).
#[allow(dead_code)]
fn _assert_std_mutex(_: &StdMutex<()>) {}

pub fn module_name() -> &'static str {
    "src/lib/pxpipe/install.js"
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn install_info_missing_and_present() {
        let dir = std::env::temp_dir().join(format!("9router-rs-pxpipe-test-{}", std::process::id()));
        let root = dir.join("node_modules").join(PXPIPE_PACKAGE);
        let missing = get_install_info_in(&dir);
        assert!(!missing.installed);
        std::fs::create_dir_all(root.join("dist").join("core")).unwrap();
        std::fs::write(root.join("dist").join("core").join("library.js"), "x").unwrap();
        std::fs::write(root.join("package.json"), "{\"version\":\"1.2.3\"}").unwrap();
        let info = get_install_info_in(&dir);
        assert!(info.installed);
        assert_eq!(info.version.as_deref(), Some("1.2.3"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn log_tail_trims() {
        let dir = std::env::temp_dir().join(format!("9router-rs-pxpipe-log-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let log = dir.join("install.log");
        std::fs::write(&log, "a\n\nb\nc\n").unwrap();
        assert_eq!(get_install_log_tail_in(&log, 2), "b\nc");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
