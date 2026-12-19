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
//! Padanan `launchChromiumWithFallback(chromium, options)` asal: spawning
//! nyata ditangani browserPool (CDP); di sini hanya keputusan fallback —
//! `chromium_launch_options` mengisi `executable_path` dari
//! `resolve_system_chrome_executable` + args default, dan
//! `launch_chromium_with_fallback` memvalidasi binary hasil resolve ada di
//! disk (`Path::is_file`); absen -> `Err` berisi frasa
//! "Executable doesn't exist" agar `is_missing_browser_executable`
//! mengklasifikasinya (retry tanpa `executablePath` asal berarti: tanpa
//! binary sistem build Rust tidak punya Chromium bundled, jadi absen
//! adalah error host/config, bukan fallback ke mana pun).
//! Env eksplisit (`NINEROUTER_BROWSER_BIN`/`CHROME_PATH`) bersifat
//! autoritatif pada jalur validasi: ter-set non-blank tetapi tidak ada di
//! disk -> `Err`, bukan diam-diam jatuh ke kandidat lain.

//!
//! Nama fungsi mengikuti mapping JS: `isMissingBrowserExecutable ->
//! is_missing_browser_executable`, `resolveSystemChromeExecutable ->
//! resolve_system_chrome_executable`, `isMissingDisplay -> is_missing_display`.

#![allow(dead_code)]

use std::env;
use std::path::{Path, PathBuf};

use crate::open_sse_services_browser_pool::BrowserLaunchOptions;

/// Pesan binary absen — mengandung frasa Playwright `Executable doesn't
/// exist` persis agar `is_missing_browser_executable` mengklasifikasinya.
pub const MISSING_BROWSER_EXECUTABLE_MESSAGE: &str =
    "chromium.launch: Executable doesn't exist — no Chrome/Chromium binary found. \
     Install Google Chrome, set NINEROUTER_BROWSER_BIN or CHROME_PATH to an existing \
     Chrome, or run `npx playwright-core install chromium`.";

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

/// Opsi launch dengan `executable_path` sistem (bila ada) + args default
/// persis `resolvePlainBrowserLaunchOptions` browserPool.
pub fn chromium_launch_options(headless: bool) -> BrowserLaunchOptions {
    let executable_path =
        resolve_system_chrome_executable().map(|p| p.to_string_lossy().into_owned());
    crate::open_sse_services_browser_pool::resolve_plain_browser_launch_options(
        &crate::open_sse_services_browser_pool::BrowserContextOptions {
            headless: Some(headless),
            executable_path,
            ..Default::default()
        },
    )
}

fn explicit_env_executable() -> Option<String> {
    ["NINEROUTER_BROWSER_BIN", "CHROME_PATH"]
        .iter()
        .find_map(|key| env::var(key).ok().filter(|v| !v.trim().is_empty()))
}

/// Validasi satu set opsi: `executable_path` terisi wajib ada di disk
/// sebagai file (selain itu `Err` missing-binary); kosong/`None` lolos
/// apa adanya (fallback asal: tanpa path eksplisit).
pub fn validate_chromium_launch_options(
    options: &BrowserLaunchOptions,
) -> Result<BrowserLaunchOptions, String> {
    match options.executable_path.as_deref() {
        Some(path) if !path.trim().is_empty() && Path::new(path).is_file() => Ok(options.clone()),
        Some(path) if !path.trim().is_empty() => {
            Err(MISSING_BROWSER_EXECUTABLE_MESSAGE.to_string())
        }
        _ => Ok(options.clone()),
    }
}

/// `launchChromiumWithFallback` asal versi Rust (tanpa spawn — spawning di
/// browserPool): resolve binary sistem, lalu validasi ada di disk. Bila
/// binary tidak ditemukan/tidak ada di disk -> `Err` yang mengandung
/// "Executable doesn't exist". Env eksplisit menimpa hasil resolve.
pub fn launch_chromium_with_fallback(headless: bool) -> Result<BrowserLaunchOptions, String> {
    let mut options = chromium_launch_options(headless);
    if let Some(explicit) = explicit_env_executable() {
        options.executable_path = Some(explicit);
    }
    let validated = validate_chromium_launch_options(&options)?;
    if validated.executable_path.is_some() {
        Ok(validated)
    } else {
        Err(MISSING_BROWSER_EXECUTABLE_MESSAGE.to_string())
    }
}

pub fn module_name() -> &'static str {
    "open-sse/executors/browserExecutableCheck.js"
}

#[cfg(test)]
mod tests {
    use super::*;

    fn options_with(path: Option<String>) -> BrowserLaunchOptions {
        BrowserLaunchOptions {
            headless: true,
            executable_path: path,
            args: vec!["--no-sandbox".to_string()],
        }
    }

    #[test]
    fn validate_missing_binary_is_classified() {
        let err = validate_chromium_launch_options(&options_with(Some(
            "/nonexistent-9router-rs/no-chrome-here".to_string(),
        )))
        .unwrap_err();
        assert!(err.contains("Executable doesn't exist"), "{err}");
        assert!(is_missing_browser_executable(Some(&err)), "{err}");
    }

    #[test]
    fn validate_existing_binary_and_absent_path_ok() {
        let exe = env::current_exe().expect("current exe");
        let out = validate_chromium_launch_options(&options_with(Some(
            exe.to_string_lossy().into_owned(),
        )))
        .expect("existing file validates");
        assert_eq!(
            out.executable_path,
            Some(exe.to_string_lossy().into_owned())
        );

        let out = validate_chromium_launch_options(&options_with(None))
            .expect("no explicit path validates (fallback)");
        assert_eq!(out.executable_path, None);
    }

    #[test]
    fn chromium_launch_options_defaults() {
        let opts = chromium_launch_options(true);
        assert!(opts.headless);
        assert!(opts.args.iter().any(|a| a == "--no-sandbox"));
        assert!(opts
            .args
            .iter()
            .any(|a| a.starts_with("--disk-cache-size=")));
        let resolved = resolve_system_chrome_executable().map(|p| p.to_string_lossy().into_owned());
        assert_eq!(opts.executable_path, resolved);

        let headed = chromium_launch_options(false);
        assert!(!headed.headless);
        assert!(headed
            .args
            .iter()
            .any(|a| a == "--window-position=-32000,-32000"));
    }

    // Env proses-global: test yang menyentuh env/binary resolve diserialisasi.
    static ENV_GUARD: std::sync::Mutex<()> = std::sync::Mutex::new(());

    #[test]
    fn launch_fallback_explicit_env_missing_binary() {
        let _guard = ENV_GUARD.lock().unwrap_or_else(|e| e.into_inner());
        let previous = env::var_os("NINEROUTER_BROWSER_BIN");
        env::set_var(
            "NINEROUTER_BROWSER_BIN",
            "/nonexistent-9router-rs/no-chrome-here",
        );
        let result = launch_chromium_with_fallback(true);
        match previous {
            Some(v) => env::set_var("NINEROUTER_BROWSER_BIN", v),
            None => env::remove_var("NINEROUTER_BROWSER_BIN"),
        }
        let err = result.unwrap_err();
        assert!(err.contains("Executable doesn't exist"), "{err}");
        assert!(is_missing_browser_executable(Some(&err)), "{err}");
    }

    #[test]
    fn launch_fallback_matches_resolved_binary() {
        let _guard = ENV_GUARD.lock().unwrap_or_else(|e| e.into_inner());
        match launch_chromium_with_fallback(true) {
            Ok(opts) => {
                let resolved = resolve_system_chrome_executable()
                    .expect("Ok only when a system binary resolved");
                assert_eq!(
                    opts.executable_path,
                    Some(resolved.to_string_lossy().into_owned())
                );
            }
            Err(err) => {
                assert!(err.contains("Executable doesn't exist"), "{err}");
                assert!(resolve_system_chrome_executable().is_none(), "{err}");
            }
        }
    }
}
