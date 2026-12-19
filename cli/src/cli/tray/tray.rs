//! Port dari 9router `cli/src/cli/tray/tray.js` v0.5.123.
//!
//! Seam jujur untuk build Rust 9router-rs:
//! - Windows: tray asli via PowerShell NotifyIcon (`trayWin` + `tray.ps1`)
//!   bila `tray.ps1` dan `icon.ico` ditemukan.
//! - Linux/macOS: systray2 (binary Go yang diunduh runtime oleh upstream)
//!   **tidak** dibundel/diunduh di build Rust ini. `init_tray` menulis
//!   status attempt ke `~/.9router-rs/runtime/tray-status.txt`, mencetak alasan
//!   secara eksplisit, dan mengembalikan `Err` — bukan sukses palsu.
//!
//! ponytail: tambah dependency systray native (bukan systray2 via node)
//! bila tray Linux/macOS dibutuhkan; upgrade path-nya di titik `init_tray`
//! non-Windows di bawah ini.

use std::sync::Mutex;

pub fn module_name() -> &'static str {
    "cli/src/cli/tray/tray.js"
}

static TRAY: Mutex<Option<crate::tray_win::WinTrayHandle>> = Mutex::new(None);

/// Menu indexes (upstream `MENU_INDEX`).
#[cfg(windows)]
const MENU_DASHBOARD: usize = 1;
#[cfg(windows)]
const MENU_AUTOSTART: usize = 2;
#[cfg(windows)]
const MENU_QUIT: usize = 3;

fn is_tray_supported() -> bool {
    #[cfg(windows)]
    {
        return true;
    }
    #[cfg(target_os = "macos")]
    {
        return true;
    }
    #[cfg(target_os = "linux")]
    {
        return std::env::var_os("DISPLAY").map(|v| !v.is_empty()).unwrap_or(false);
    }
    #[cfg(not(any(windows, target_os = "macos", target_os = "linux")))]
    {
        return false;
    }
}

/// Tulis attempt/status tray terakhir (best-effort, untuk diagnosa).
#[cfg(not(windows))]
fn write_tray_status(port: u16, reason: &str) {
    use std::time::{SystemTime, UNIX_EPOCH};
    let dir = crate::app_data_dir().join("runtime");
    if std::fs::create_dir_all(&dir).is_err() {
        return;
    }
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let content = format!(
        "port={port}\nplatform={}\nstatus=unavailable\nreason={reason}\nattempted_unix={secs}\n",
        std::env::consts::OS
    );
    let _ = std::fs::write(dir.join("tray-status.txt"), content);
}

/// Initialize system tray untuk `port`.
///
/// Windows menjalankan tray PowerShell bila asetnya ada; platform lain
/// mengembalikan `Err` eksplisit "not available" (systray2 tidak tersedia
/// di build Rust) setelah mencatat attempt.
pub fn init_tray(port: u16) -> Result<(), String> {
    #[cfg(windows)]
    {
        return init_windows_tray(port);
    }
    #[cfg(not(windows))]
    {
        let _ = is_tray_supported;
        let reason = format!(
            "system tray not available in the Rust build on {} (systray2 is not bundled or downloaded); tray disabled, dashboard still at http://localhost:{port}/dashboard",
            std::env::consts::OS
        );
        write_tray_status(port, &reason);
        eprintln!("[9router-rs] {reason}");
        Err(reason)
    }
}

/// Matikan tray yang sedang jalan (no-op bila tidak pernah init).
pub fn kill_tray() {
    if let Ok(mut guard) = TRAY.lock() {
        if let Some(mut handle) = guard.take() {
            handle.kill();
        }
    }
}

#[cfg(windows)]
fn build_menu_items(port: u16, autostart_enabled: bool) -> Vec<crate::tray_win::TrayItem> {
    vec![
        crate::tray_win::TrayItem::new(format!("9router-rs (Port {port})"), false),
        crate::tray_win::TrayItem::new("Open Dashboard", true),
        crate::tray_win::TrayItem::new(
            if autostart_enabled {
                "✓ Auto-start Enabled"
            } else {
                "Enable Auto-start"
            },
            true,
        ),
        crate::tray_win::TrayItem::new("Quit", true),
    ]
}

#[cfg(windows)]
fn windows_icon_path() -> Option<std::path::PathBuf> {
    let mut candidates: Vec<std::path::PathBuf> = Vec::new();
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            candidates.push(dir.join("icon.ico"));
            candidates.push(dir.join("app").join("icon.ico"));
            candidates.push(
                dir.join("../..")
                    .join("cli")
                    .join("src")
                    .join("cli")
                    .join("tray")
                    .join("icon.ico"),
            );
            candidates.push(
                dir.join("..")
                    .join("src")
                    .join("cli")
                    .join("tray")
                    .join("icon.ico"),
            );
        }
    }
    if let Ok(cwd) = std::env::current_dir() {
        candidates.push(
            cwd.join("src").join("cli").join("tray").join("icon.ico"),
        );
        candidates.push(
            cwd.join("cli")
                .join("src")
                .join("cli")
                .join("tray")
                .join("icon.ico"),
        );
    }
    candidates.into_iter().find(|p| p.is_file())
}

#[cfg(windows)]
fn init_windows_tray(port: u16) -> Result<(), String> {
    let Some(icon) = windows_icon_path() else {
        return Err(
            "icon.ico not found next to the 9router-rs binary or in cli/src/cli/tray; Windows tray not started"
                .to_string(),
        );
    };
    let items = build_menu_items(port, crate::autostart::is_auto_start_enabled());
    let tooltip = format!("9router-rs - Port {port}");
    let handle = crate::tray_win::init_win_tray(&icon, &tooltip, &items, move |index| {
        handle_click(index, port);
    })?;
    let mut guard = TRAY.lock().map_err(|e| format!("tray lock poisoned: {e}"))?;
    if let Some(mut old) = guard.take() {
        old.kill();
    }
    *guard = Some(handle);
    Ok(())
}

#[cfg(windows)]
fn handle_click(index: usize, port: u16) {
    if index == MENU_DASHBOARD {
        open_browser(&format!("http://localhost:{port}/dashboard"));
    } else if index == MENU_AUTOSTART {
        toggle_autostart();
    } else if index == MENU_QUIT {
        println!("\nShutting down...");
        kill_tray();
        std::thread::sleep(std::time::Duration::from_millis(500));
        std::process::exit(0);
    }
}

#[cfg(windows)]
fn toggle_autostart() {
    let enabled = crate::autostart::is_auto_start_enabled();
    let result = if enabled {
        crate::autostart::disable_auto_start()
    } else {
        let exe = std::env::current_exe().unwrap_or_default();
        crate::autostart::enable_auto_start(&exe)
    };
    match result {
        Ok(()) => {
            let new_title = if enabled {
                "Enable Auto-start"
            } else {
                "✓ Auto-start Enabled"
            };
            if let Ok(mut guard) = TRAY.lock() {
                if let Some(handle) = guard.as_mut() {
                    let _ = handle.update_item(MENU_AUTOSTART, new_title, true);
                }
            }
        }
        Err(e) => eprintln!("[9router-rs] auto-start toggle failed: {e}"),
    }
}

#[cfg(windows)]
fn open_browser(url: &str) {
    let spawned = std::process::Command::new("cmd")
        .args(["/C", "start", "", url])
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn();
    if spawned.is_err() {
        println!("Open browser manually: {url}");
    }
}
