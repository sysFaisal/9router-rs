//! Port dari 9router `open-sse/executors/browserExecutableCheck.js` (slice util).
//!
//! Klasifikasi error browser-backed executor: bedakan binary Chromium
//! Playwright yang hilang / display yang tidak ada dari fault upstream
//! transient. Keduanya masalah host/config, bukan yang bisa diperbaiki
//! retry loop — executor TIDAK boleh menampilkannya sebagai 5xx retryable
//! biasa (menandai akun unavailable / memicu circuit breaker provider).
//!
//! File ini modul util klasifikasi murni, BUKAN executor provider: tidak
//! terdaftar di `SPECIALIZED_PROVIDERS` / varian `Executor`.
//!
//! ponytail: `launchChromiumWithFallback(chromium, options)` TIDAK diport.
//! Playwright tidak punya padanan Rust; launch Chromium akan datang
//! bersama port browserPool (slice lain). Upgrade path: saat browserPool
//! diport, implementasikan di sana sebagai `launch_chromium_with_fallback`
//! generik atas trait launcher-nya (coba dengan `executablePath`, bila gagal
//! retry tanpa `executablePath`), jangan tambah trait/abstraksi kosong di
//! sini sekarang.
//!
//! Nama fungsi mengikuti mapping JS: `isMissingBrowserExecutable ->
//! is_missing_browser_executable`, `resolveSystemChromeExecutable ->
//! resolve_system_chrome_executable`, `isMissingDisplay -> is_missing_display`.

#![allow(dead_code)]

use std::env;
use std::path::{Path, PathBuf};

/// `isMissingBrowserExecutable(message)` — JS `if (!message) return false`,
/// jadi `None` dan `""` sama-sama false.
pub fn is_missing_browser_executable(message: Option<&str>) -> bool {
    let Some(message) = message.filter(|m| !m.is_empty()) else {
        return false;
    };
    let lower = message.to_lowercase();
    lower.contains("executable doesn't exist")
        || lower.contains("executablenotfound")
        || lower.contains("playwright install")
        || (lower.contains("chromium") && lower.contains("download"))
}

/// `isMissingDisplay(message)` — JS `if (!message) return false`,
/// jadi `None` dan `""` sama-sama false.
pub fn is_missing_display(message: Option<&str>) -> bool {
    let Some(message) = message.filter(|m| !m.is_empty()) else {
        return false;
    };
    let lower = message.to_lowercase();
    lower.contains("xserver")
        || lower.contains("x server")
        || lower.contains("headed browser without")
        || lower.contains("$display")
}

/// `resolveSystemChromeExecutable()` — kandidat berurutan persis asal;
/// kembalikan kandidat pertama yang non-blank setelah trim DAN ada di disk,
/// selain itu `None` (biarkan Playwright pakai Chromium bawaannya).
pub fn resolve_system_chrome_executable() -> Option<PathBuf> {
    let candidates: Vec<Option<PathBuf>> = vec![
        env::var_os("NINEROUTER_BROWSER_BIN").map(PathBuf::from),
        env::var_os("CHROME_PATH").map(PathBuf::from),
        Some(PathBuf::from(
            "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome",
        )),
        Some(PathBuf::from("/usr/bin/google-chrome")),
        Some(PathBuf::from("/usr/bin/google-chrome-stable")),
        Some(PathBuf::from("/usr/bin/chromium")),
        Some(PathBuf::from("/usr/bin/chromium-browser")),
        env::var_os("PROGRAMFILES").map(|base| {
            PathBuf::from(base)
                .join("Google")
                .join("Chrome")
                .join("Application")
                .join("chrome.exe")
        }),
        env::var_os("PROGRAMFILES(X86)").map(|base| {
            PathBuf::from(base)
                .join("Google")
                .join("Chrome")
                .join("Application")
                .join("chrome.exe")
        }),
        env::var_os("LOCALAPPDATA").map(|base| {
            PathBuf::from(base)
                .join("Google")
                .join("Chrome")
                .join("Application")
                .join("chrome.exe")
        }),
    ];

    // `candidates.find(c => Boolean(c?.trim() && existsSync(c.trim()))) || null`:
    // trim hanya gerbang non-blank; exists/return memakai candidate apa adanya.
    candidates.into_iter().flatten().find(|candidate| {
        candidate
            .to_str()
            .map(|s| !s.trim().is_empty())
            .unwrap_or(false)
            && Path::new(candidate).exists()
    })
}

pub fn module_name() -> &'static str {
    "open-sse/executors/browserExecutableCheck.js"
}
