//! Port dari 9router `cli/src/cli/tray/autostart.js` v0.5.123.
//!
//! Adaptasi 9router-rs: `APP_NAME = "9router-rs"`, label `com.9router-rs.autostart`, file
//! `9router-rs.desktop` / `9router-rs.vbs`, log `/tmp/9router-rs.log`.
//! ponytail: upstream menjalankan `node cli.js`; binary Rust menjalankan
//! executable 9router-rs itu sendiri (`--tray --skip-update`).

use std::fs;
use std::path::{Path, PathBuf};

#[cfg(target_os = "macos")]
use std::process::{Command, Stdio};

pub const APP_NAME: &str = "9router-rs";
pub const APP_LABEL: &str = "com.9router-rs.autostart";

pub fn module_name() -> &'static str {
    "cli/src/cli/tray/autostart.js"
}

fn home_dir() -> PathBuf {
    if let Ok(v) = std::env::var("HOME") {
        if !v.is_empty() {
            return PathBuf::from(v);
        }
    }
    if let Ok(v) = std::env::var("USERPROFILE") {
        if !v.is_empty() {
            return PathBuf::from(v);
        }
    }
    PathBuf::from(".")
}

/// Padanan `getCliJsPath`: path eksplisit menang, lalu executable saat ini.
/// Tidak pernah menulis entry yang menunjuk ke file yang tidak ada.
fn resolve_cli_path(cli_path: &Path) -> Result<PathBuf, String> {
    if cli_path.is_file() {
        return Ok(cli_path.to_path_buf());
    }
    if let Ok(exe) = std::env::current_exe() {
        if exe.is_file() {
            return Ok(exe);
        }
    }
    Err(format!(
        "9router-rs executable not found: {}",
        cli_path.display()
    ))
}

fn remove_if_exists(path: &Path) -> Result<(), String> {
    match fs::remove_file(path) {
        Ok(()) => Ok(()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(e) => Err(format!("remove {}: {e}", path.display())),
    }
}

/// Enable auto-start saat OS boot. Mengembalikan Err eksplisit (upstream:
/// false diam-diam) bila platform tidak didukung, tidak ada sesi grafis di
/// Linux (`DISPLAY` kosong), atau executable tidak ditemukan.
#[allow(unreachable_code)]
pub fn enable_auto_start(cli_path: &Path) -> Result<(), String> {
    #[cfg(target_os = "macos")]
    {
        let exe = resolve_cli_path(cli_path)?;
        return enable_macos(&exe);
    }
    #[cfg(windows)]
    {
        let exe = resolve_cli_path(cli_path)?;
        return enable_windows(&exe);
    }
    #[cfg(target_os = "linux")]
    {
        if std::env::var_os("DISPLAY").map(|v| v.is_empty()).unwrap_or(true) {
            return Err("DISPLAY not set (no graphical session)".to_string());
        }
        let exe = resolve_cli_path(cli_path)?;
        return enable_linux(&exe);
    }
    Err(format!(
        "auto-start not supported on this platform ({})",
        std::env::consts::OS
    ))
}

/// Disable auto-start. Idempoten: file yang sudah tidak ada tetap Ok
/// (upstream mengembalikan true pada jalur disable yang berhasil).
#[allow(unreachable_code)]
pub fn disable_auto_start() -> Result<(), String> {
    #[cfg(target_os = "macos")]
    {
        return disable_macos();
    }
    #[cfg(windows)]
    {
        return disable_windows();
    }
    #[cfg(target_os = "linux")]
    {
        return disable_linux();
    }
    Err(format!(
        "auto-start not supported on this platform ({})",
        std::env::consts::OS
    ))
}

/// Cek status autostart. Di macOS plist *dan* registrasi launchd harus ada,
/// sama seperti upstream, supaya menu tray tidak berbohong.
#[allow(unreachable_code)]
pub fn is_auto_start_enabled() -> bool {
    #[cfg(target_os = "macos")]
    {
        if !plist_path().is_file() {
            return false;
        }
        return Command::new("launchctl")
            .args(["list", APP_LABEL])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .map(|s| s.success())
            .unwrap_or(false);
    }
    #[cfg(windows)]
    {
        return startup_dir()
            .map(|d| d.join(format!("{APP_NAME}.vbs")).is_file())
            .unwrap_or(false);
    }
    #[cfg(target_os = "linux")]
    {
        return desktop_path().is_file();
    }
    false
}

// ============ macOS ============

#[cfg(target_os = "macos")]
fn plist_path() -> PathBuf {
    home_dir()
        .join("Library")
        .join("LaunchAgents")
        .join(format!("{APP_LABEL}.plist"))
}

#[cfg(target_os = "macos")]
fn xml_escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

#[cfg(target_os = "macos")]
fn launch_agent_pid() -> Option<u32> {
    let out = Command::new("launchctl")
        .args(["list", APP_LABEL])
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    String::from_utf8_lossy(&out.stdout).lines().find_map(|line| {
        let (key, value) = line.split_once('=')?;
        if key.trim().trim_matches('"') == "PID" {
            value.trim().parse().ok()
        } else {
            None
        }
    })
}

/// `launchctl unload` untuk agent sesi user mengirim SIGTERM ke proses yang
/// sedang berjalan. Bila proses ini sendiri agent 9router-rs, unload/load
/// dilewati supaya klik tray tidak membunuh diri sendiri (upstream:
/// `isAgentSelfMacOS`).
#[cfg(target_os = "macos")]
fn is_agent_self_macos() -> bool {
    launch_agent_pid() == Some(std::process::id())
}

#[cfg(target_os = "macos")]
fn run_launchctl(args: &[&str]) -> bool {
    Command::new("launchctl")
        .args(args)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .map(|s| s.success())
        .unwrap_or(false)
}

#[cfg(target_os = "macos")]
fn enable_macos(exe: &Path) -> Result<(), String> {
    let plist = plist_path();
    let dir = plist
        .parent()
        .ok_or_else(|| format!("bad plist path: {}", plist.display()))?;
    fs::create_dir_all(dir)
        .map_err(|e| format!("create {}: {e}", dir.display()))?;

    // Binary Rust dipanggil langsung dengan path absolut — tanpa wrapper
    // shell. PATH eksplisit menyertakan direktori binary agar child process
    // resolve dengan benar dari launchd.
    let exe_esc = xml_escape(&exe.display().to_string());
    let launch_path = xml_escape(&format!(
        "{}:/usr/local/bin:/usr/bin:/bin",
        exe.parent()
            .map(|p| p.display().to_string())
            .unwrap_or_else(|| ".".to_string())
    ));
    let plist_content = format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
    <key>Label</key>
    <string>{APP_LABEL}</string>
    <key>ProgramArguments</key>
    <array>
        <string>{exe_esc}</string>
        <string>--tray</string>
        <string>--skip-update</string>
    </array>
    <key>EnvironmentVariables</key>
    <dict>
        <key>PATH</key>
        <string>{launch_path}</string>
    </dict>
    <key>RunAtLoad</key>
    <true/>
    <key>KeepAlive</key>
    <false/>
    <key>StandardOutPath</key>
    <string>/tmp/9router-rs.log</string>
    <key>StandardErrorPath</key>
    <string>/tmp/9router-rs.error.log</string>
</dict>
</plist>"#
    );
    fs::write(&plist, plist_content)
        .map_err(|e| format!("write {}: {e}", plist.display()))?;

    // Jangan unload/load diri sendiri (lihat is_agent_self_macos).
    if is_agent_self_macos() {
        return Ok(());
    }
    let plist_str = plist.display().to_string();
    let _ = run_launchctl(&["unload", &plist_str]);
    // Gagal load tidak fatal: plist sudah di disk dan berlaku di login
    // berikutnya (perilaku upstream).
    let _ = run_launchctl(&["load", "-w", &plist_str]);
    Ok(())
}

#[cfg(target_os = "macos")]
fn disable_macos() -> Result<(), String> {
    let plist = plist_path();
    if !is_agent_self_macos() {
        let plist_str = plist.display().to_string();
        let _ = run_launchctl(&["unload", &plist_str]);
    }
    remove_if_exists(&plist)
}

// ============ Windows ============

#[cfg(windows)]
fn startup_dir() -> Result<PathBuf, String> {
    let appdata = std::env::var("APPDATA")
        .ok()
        .filter(|s| !s.is_empty())
        .ok_or_else(|| "APPDATA not set".to_string())?;
    Ok(PathBuf::from(appdata)
        .join("Microsoft")
        .join("Windows")
        .join("Start Menu")
        .join("Programs")
        .join("Startup"))
}

#[cfg(windows)]
fn enable_windows(exe: &Path) -> Result<(), String> {
    let dir = startup_dir()?;
    if !dir.is_dir() {
        return Err(format!(
            "Windows startup folder not found: {}",
            dir.display()
        ));
    }
    let vbs_path = dir.join(format!("{APP_NAME}.vbs"));
    let vbs_content = format!(
        "Set WshShell = CreateObject(\"WScript.Shell\")\nWshShell.Run \"\"\"{}\"\" --tray --skip-update\", 0, False\n",
        exe.display()
    );
    fs::write(&vbs_path, vbs_content)
        .map_err(|e| format!("write {}: {e}", vbs_path.display()))
}

#[cfg(windows)]
fn disable_windows() -> Result<(), String> {
    let vbs_path = startup_dir()?.join(format!("{APP_NAME}.vbs"));
    remove_if_exists(&vbs_path)
}

// ============ Linux ============

#[cfg(target_os = "linux")]
fn desktop_path() -> PathBuf {
    home_dir()
        .join(".config")
        .join("autostart")
        .join(format!("{APP_NAME}.desktop"))
}

#[cfg(target_os = "linux")]
fn enable_linux(exe: &Path) -> Result<(), String> {
    let desktop = desktop_path();
    if let Some(dir) = desktop.parent() {
        fs::create_dir_all(dir).map_err(|e| format!("create {}: {e}", dir.display()))?;
    }
    let desktop_content = format!(
        "[Desktop Entry]\nType=Application\nName=9router-rs\nComment=9router-rs API Proxy\nExec={} --tray --skip-update\nHidden=false\nNoDisplay=false\nX-GNOME-Autostart-enabled=true\n",
        exe.display()
    );
    fs::write(&desktop, desktop_content)
        .map_err(|e| format!("write {}: {e}", desktop.display()))
}

#[cfg(target_os = "linux")]
fn disable_linux() -> Result<(), String> {
    remove_if_exists(&desktop_path())
}
