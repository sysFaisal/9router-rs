//! Port dari 9router `cli/hooks/trayRuntime.js` v0.5.123.
//!
//! Adaptasi 9router-rs yang jujur: **tidak ada** download/install `systray2` dan
//! tidak ada download binary tray arm64. Di Linux/macOS tray tidak tersedia
//! di build Rust ini; di Windows tray memakai PowerShell (tidak butuh
//! runtime ini sama sekali, seperti upstream).
//!
//! ponytail: upstream mengunduh `systray2@2.1.4` via npm lalu menimpa
//! binary macOS x86_64 dengan build arm64 dari GitHub release. Kedua unduhan
//! itu dilewati di sini; tambahkan dependency systray native Rust bila tray
//! Linux/macOS diperlukan, bukan jalur download ini.

pub fn module_name() -> &'static str {
    "cli/hooks/trayRuntime.js"
}

pub const SYSTRAY_PKG: &str = "systray2";
pub const SYSTRAY_VERSION: &str = "2.1.4";

/// Status tray runtime (informatif).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TrayRuntimeStatus {
    /// `systray2/package.json` ada di runtime dir (jarang; tidak diinstall
    /// oleh kode ini). Keberadaan paket bukan berarti tray bisa jalan.
    pub systray: bool,
    /// Runtime ini dilewati (Windows: tray PowerShell tidak butuh runtime).
    pub skipped: bool,
}

pub fn has_systray() -> bool {
    crate::sqlite_runtime::get_runtime_node_modules()
        .join(SYSTRAY_PKG)
        .join("package.json")
        .is_file()
}

/// Buang paket legacy `systray@1.0.5` dari runtime dir bila ada
/// (binary rusak di macOS modern, false-positive antivirus di Windows).
fn cleanup_legacy_systray() {
    let dir = crate::sqlite_runtime::get_runtime_node_modules().join("systray");
    if dir.is_dir() {
        let _ = std::fs::remove_dir_all(&dir);
    }
}

/// Pastikan tray runtime siap. Windows: dilewati (PowerShell tray).
/// Linux/macOS: runtime dir dipastikan ada, lalu dilaporkan eksplisit
/// bahwa systray2 tidak tersedia di build Rust — tray nonaktif.
pub fn ensure_tray_runtime() -> Result<TrayRuntimeStatus, String> {
    cleanup_legacy_systray();

    #[cfg(windows)]
    {
        return Ok(TrayRuntimeStatus {
            systray: false,
            skipped: true,
        });
    }

    #[cfg(not(windows))]
    {
        crate::sqlite_runtime::ensure_runtime_dir()?;
        eprintln!(
            "[9router-rs] system tray runtime not available in the Rust build on {}; tray disabled (systray2 not downloaded/bundled)",
            std::env::consts::OS
        );
        Ok(TrayRuntimeStatus {
            systray: has_systray(),
            skipped: false,
        })
    }
}
