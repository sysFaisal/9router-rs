//! ponytail: port dari 9router `open-sse/services/virtualDisplay.js`
//!
//! Headed Chromium exits at launch on a host with no X server. When a headed
//! launch has no DISPLAY/WAYLAND_DISPLAY on Linux we start one private Xvfb
//! per process and hand its DISPLAY to Chromium.
//!
//! ponytail: Node `spawn(..., {stdio:[ignore,ignore,ignore,pipe]})` memberi
//! fd 3 sebagai pipe khusus untuk `-displayfd 3`. Rust `Command` tidak punya
//! padanan fd3 langsung, jadi seam [`VirtualDisplaySpawner`] menerima
//! `display_out: &Path` (file sementara) sebagai argumen tambahan yang
//! DITEMBAKKAN sebelum argumen asal: spawner sungguhan menjalankan proses
//! padanan lewat shell wrapper yang mengarahkan fd 3 ke file itu lalu
//! membaca display number-nya. Spawner default gagal fail-closed dengan
//! [`MissingDisplayError`] bila Xvfb tidak bisa dijalankan, sama seperti
//! cabang error asal. Upgrade path: ganti spawner default dengan proses
//! yang benar-benar mewariskan fd 3 bila runtime OS mendukungnya.

use std::collections::BTreeMap;
use std::fmt;
use std::future::Future;
use std::pin::Pin;
use std::sync::{Mutex, OnceLock};
use std::time::Duration;

pub const MISSING_DISPLAY_MESSAGE: &str = "Missing X server or $DISPLAY: a headed browser needs a display. Install Xvfb (apt-get install xvfb) or run with xvfb-run.";

/// `class MissingDisplayError extends Error` asal.
#[derive(Debug, Clone, PartialEq)]
pub struct MissingDisplayError {
    pub message: String,
}

impl MissingDisplayError {
    pub fn new(detail: Option<&str>) -> Self {
        match detail {
            Some(detail) if !detail.is_empty() => MissingDisplayError {
                message: format!("{MISSING_DISPLAY_MESSAGE} ({detail})"),
            },
            _ => MissingDisplayError {
                message: MISSING_DISPLAY_MESSAGE.to_string(),
            },
        }
    }

    pub const CODE: &'static str = "NINER_NO_DISPLAY";
}

impl fmt::Display for MissingDisplayError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.message)
    }
}

impl std::error::Error for MissingDisplayError {}

/// Handle proses Xvfb yang dimulai modul ini.
#[derive(Debug)]
pub struct VirtualDisplayProcess {
    pub child: std::process::Child,
    pub display: String,
}

type SpawnFuture = Pin<Box<dyn Future<Output = Result<VirtualDisplayProcess, MissingDisplayError>> + Send>>;

/// Seam spawn Xvfb (padanan `deps.spawn` asal).
pub trait VirtualDisplaySpawner: Send + Sync {
    fn spawn_xvfb(&self, args: &[&str], timeout: Duration) -> SpawnFuture;
}

/// Spawner default: menjalankan `Xvfb` sungguhan lewat shell wrapper yang
/// mengarahkan fd 3 (`-displayfd 3`) ke file sementara, lalu membaca display
/// number dari file itu. Kegagalan spawn membuahkan pesan persis asal
/// ("Xvfb not found" untuk ENOENT, pesan OS selainnya).
pub struct ShellXvfbSpawner;

static SHELL_XVFB_SPAWNER: ShellXvfbSpawner = ShellXvfbSpawner;

impl VirtualDisplaySpawner for ShellXvfbSpawner {
    fn spawn_xvfb(&self, args: &[&str], timeout: Duration) -> SpawnFuture {
        let args: Vec<String> = args.iter().map(|a| a.to_string()).collect();
        Box::pin(async move { spawn_xvfb_default(&args, timeout) })
    }
}

fn displayfd_path() -> std::path::PathBuf {
    std::env::temp_dir().join(format!("niner-xvfb-display-{}", std::process::id()))
}

fn spawn_xvfb_default(args: &[String], timeout: Duration) -> Result<VirtualDisplayProcess, MissingDisplayError> {
    let displayfd = displayfd_path();
    let _ = std::fs::remove_file(&displayfd);
    let script = format!(
        "exec Xvfb {} 3>\"{}\"",
        args.iter()
            .map(|a| shell_quote(a))
            .collect::<Vec<_>>()
            .join(" "),
        displayfd.display()
    );
    let mut child = std::process::Command::new("sh")
        .args(["-c", &script])
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn()
        .map_err(|err| {
            if err.kind() == std::io::ErrorKind::NotFound {
                MissingDisplayError::new(Some("Xvfb not found"))
            } else {
                MissingDisplayError::new(Some(&err.to_string()))
            }
        })?;

    let deadline = std::time::Instant::now() + timeout;
    loop {
        if let Some(code) = try_exit_code(&mut child) {
            let _ = code;
            let _ = child.kill();
            return Err(MissingDisplayError::new(Some("Xvfb exited")));
        }
        if let Ok(text) = std::fs::read_to_string(&displayfd) {
            if let Some(display) = parse_displayfd_output(&text) {
                return Ok(VirtualDisplayProcess {
                    child,
                    display,
                });
            }
        }
        if std::time::Instant::now() >= deadline {
            let _ = child.kill();
            return Err(MissingDisplayError::new(Some("Xvfb start timeout")));
        }
        std::thread::sleep(Duration::from_millis(10));
    }
}

fn shell_quote(value: &str) -> String {
    format!("'{}'", value.replace('\'', "'\\''"))
}

fn try_exit_code(child: &mut std::process::Child) -> Option<i32> {
    match child.try_wait() {
        Ok(Some(status)) => Some(status.code().unwrap_or(-1)),
        _ => None,
    }
}

/// Parse baris displayfd (`/^(\d+)\n/` asal).
pub fn parse_displayfd_output(text: &str) -> Option<String> {
    let mut digits = String::new();
    for ch in text.chars() {
        if ch.is_ascii_digit() {
            digits.push(ch);
        } else {
            break;
        }
    }
    if digits.is_empty() || !text[digits.len()..].starts_with('\n') {
        return None;
    }
    Some(format!(":{digits}"))
}

/// `hasDisplay(env)` asal.
pub fn has_display(env: &BTreeMap<String, String>) -> bool {
    env.get("DISPLAY").map(|v| !v.is_empty()).unwrap_or(false)
        || env.get("WAYLAND_DISPLAY").map(|v| !v.is_empty()).unwrap_or(false)
}

fn process_env_map() -> BTreeMap<String, String> {
    std::env::vars().collect()
}

#[derive(Default)]
struct DisplayState {
    current: Option<VirtualDisplayProcess>,
    starting: Option<std::sync::Arc<tokio::sync::OnceCell<Option<String>>>>,
}

fn state() -> &'static Mutex<DisplayState> {
    static STATE: OnceLock<Mutex<DisplayState>> = OnceLock::new();
    STATE.get_or_init(|| Mutex::new(DisplayState::default()))
}

/// Deps `ensureVirtualDisplay` asal: `{ env, platform, spawn, timeoutMs }`.
pub struct EnsureVirtualDisplayDeps<'a> {
    pub env: Option<&'a BTreeMap<String, String>>,
    pub platform: Option<&'a str>,
    pub spawner: Option<&'a dyn VirtualDisplaySpawner>,
    pub timeout_ms: Option<u64>,
}

impl<'a> EnsureVirtualDisplayDeps<'a> {
    pub fn new() -> Self {
        EnsureVirtualDisplayDeps {
            env: None,
            platform: None,
            spawner: None,
            timeout_ms: None,
        }
    }
}

/// Returns the DISPLAY value Chromium must be launched with, or `None` when
/// the host already has a display (or is not Linux). Throws
/// [`MissingDisplayError`] when Xvfb cannot be started.
pub async fn ensure_virtual_display(
    deps: &EnsureVirtualDisplayDeps<'_>,
) -> Result<Option<String>, MissingDisplayError> {
    let env_owned;
    let env = match deps.env {
        Some(env) => env,
        None => {
            env_owned = process_env_map();
            // ponytail: referensi lokal ke map proses; pemanggil yang butuh
            // env kustom meneruskannya lewat `deps.env`.
            return ensure_virtual_display_with_env(deps, &env_owned).await;
        }
    };
    ensure_virtual_display_with_env(deps, env).await
}

async fn ensure_virtual_display_with_env(
    deps: &EnsureVirtualDisplayDeps<'_>,
    env: &BTreeMap<String, String>,
) -> Result<Option<String>, MissingDisplayError> {
    let platform = deps.platform.unwrap_or(std::env::consts::OS);
    if platform != "linux" || has_display(env) {
        return Ok(None);
    }

    {
        let mut guard = state().lock().unwrap();
        if let Some(current) = guard.current.as_mut() {
            let alive = matches!(current.child.try_wait(), Ok(None));
            if alive {
                return Ok(Some(current.display.clone()));
            }
        }
        guard.current = None;
    }

    let cell = {
        let mut guard = state().lock().unwrap();
        if let Some(cell) = &guard.starting {
            cell.clone()
        } else {
            let cell = std::sync::Arc::new(tokio::sync::OnceCell::new());
            guard.starting = Some(cell.clone());
            cell
        }
    };
    if let Some(display) = cell.get() {
        return Ok(display.clone());
    }

    let spawner: &dyn VirtualDisplaySpawner = deps.spawner.unwrap_or(&SHELL_XVFB_SPAWNER);
    let timeout = Duration::from_millis(deps.timeout_ms.unwrap_or(5000));
    // `-displayfd 3` makes Xvfb pick a free display number and write it to fd 3.
    // Args array, no shell (asal); spawner default membungkusnya untuk fd 3.
    let args = ["-displayfd", "3", "-screen", "0", "1280x1024x24", "-nolisten", "tcp"];
    let result = spawner.spawn_xvfb(&args, timeout).await;

    let outcome = match result {
        Ok(process) => {
            let display = process.display.clone();
            let mut guard = state().lock().unwrap();
            guard.current = Some(process);
            guard.starting = None;
            Some(display)
        }
        Err(err) => {
            let mut guard = state().lock().unwrap();
            guard.starting = None;
            return Err(err);
        }
    };
    let _ = cell.set(outcome.clone());
    Ok(outcome)
}

/// `stopVirtualDisplay` asal: SIGTERM ke child Xvfb aktif.
pub fn stop_virtual_display() {
    let mut guard = state().lock().unwrap();
    if let Some(mut current) = guard.current.take() {
        let _ = current.child.kill();
    }
}

pub fn module_name() -> &'static str {
    "open-sse/services/virtualDisplay.js"
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn display_detection_and_parse() {
        let mut env = BTreeMap::new();
        assert!(!has_display(&env));
        env.insert("DISPLAY".to_string(), ":0".to_string());
        assert!(has_display(&env));
        env.clear();
        env.insert("WAYLAND_DISPLAY".to_string(), "wayland-1".to_string());
        assert!(has_display(&env));

        assert_eq!(parse_displayfd_output("99\n"), Some(":99".to_string()));
        assert_eq!(parse_displayfd_output("0\nrest"), Some(":0".to_string()));
        assert_eq!(parse_displayfd_output("x\n"), None);
        assert_eq!(parse_displayfd_output("12"), None);
        assert_eq!(
            MissingDisplayError::new(Some("Xvfb not found")).message,
            format!("{MISSING_DISPLAY_MESSAGE} (Xvfb not found)")
        );
        assert_eq!(MissingDisplayError::new(None).message, MISSING_DISPLAY_MESSAGE);
    }

    #[tokio::test]
    async fn ensure_short_circuits() {
        let mut env = BTreeMap::new();
        env.insert("DISPLAY".to_string(), ":0".to_string());
        let deps = EnsureVirtualDisplayDeps {
            env: Some(&env),
            ..EnsureVirtualDisplayDeps::new()
        };
        assert_eq!(ensure_virtual_display(&deps).await.unwrap(), None);

        let empty = BTreeMap::new();
        let deps2 = EnsureVirtualDisplayDeps {
            env: Some(&empty),
            platform: Some("darwin"),
            ..EnsureVirtualDisplayDeps::new()
        };
        assert_eq!(ensure_virtual_display(&deps2).await.unwrap(), None);
    }
}
