//! Port 1:1 dari 9router `src/lib/dataDir.js` (37 baris).
//!
//! Mapping nama: `getDataDir -> get_data_dir`, const `DATA_DIR -> DATA_DIR`
//! (di Rust: `data_dir()` + `data_dir_cached()` yang meniru `export const
//! DATA_DIR = getDataDir()` sekali-evaluasi). `defaultDir -> default_dir`.
//!
//! ponytail: JS mengevaluasi `DATA_DIR` sekali saat modul dimuat; jalur
//! Windows-only (abaikan path Unix dari `.env` Linux-targeted) dipertahankan
//! persis tetapi tidak pernah terpicu di Linux. `mkdirSync` gagal selain
//! EACCES/EPERM di JS melempar (`throw e`) — di Rust panic dengan pesan sama
//! `[DATA_DIR] cannot create ...` di depannya di catch-all paths.rs existing;
//! di sini error selain PermissionDenied juga panic (throw asal).

use std::path::{Path, PathBuf};
use std::sync::OnceLock;

const APP_NAME: &str = "9router-rs";

fn home_dir() -> PathBuf {
    if let Ok(h) = std::env::var("HOME") {
        if !h.is_empty() {
            return PathBuf::from(h);
        }
    }
    PathBuf::from(".")
}

fn default_dir() -> PathBuf {
    if cfg!(windows) {
        let base = match std::env::var("APPDATA") {
            Ok(v) if !v.is_empty() => PathBuf::from(v),
            _ => home_dir().join("AppData").join("Roaming"),
        };
        return base.join(APP_NAME);
    }
    home_dir().join(format!(".{APP_NAME}"))
}

fn default_dir_in(home: &Path) -> PathBuf {
    if cfg!(windows) {
        home.join("AppData").join("Roaming").join(APP_NAME)
    } else {
        home.join(format!(".{APP_NAME}"))
    }
}

/// `getDataDir()` asal.
pub fn get_data_dir() -> PathBuf {
    let configured = match std::env::var("DATA_DIR") {
        Ok(v) if !v.is_empty() => v,
        _ => return default_dir(),
    };

    // On Windows, ignore Unix-style absolute paths (e.g. /var/lib/...) that come
    // from a Linux-targeted .env or Docker config — they are not valid here.
    if cfg!(windows) && configured.starts_with('/') {
        eprintln!("[DATA_DIR] '{configured}' is a Unix path on Windows → fallback to default");
        return default_dir();
    }

    match std::fs::create_dir_all(&configured) {
        Ok(()) => PathBuf::from(configured),
        Err(e) if e.kind() == std::io::ErrorKind::PermissionDenied => {
            eprintln!("[DATA_DIR] '{configured}' not writable → fallback ~/.{APP_NAME}");
            default_dir()
        }
        Err(e) => panic!("[DATA_DIR] cannot create '{configured}': {e}"),
    }
}

/// Varian eksplisit (tanpa env) untuk test dan jalur dengan root terpilih.
pub fn get_data_dir_in(configured: Option<&str>, home: &Path) -> PathBuf {
    let configured = match configured {
        Some(v) if !v.is_empty() => v,
        _ => return default_dir_in(home),
    };
    if cfg!(windows) && configured.starts_with('/') {
        eprintln!("[DATA_DIR] '{configured}' is a Unix path on Windows → fallback to default");
        return default_dir_in(home);
    }
    match std::fs::create_dir_all(configured) {
        Ok(()) => PathBuf::from(configured),
        Err(e) if e.kind() == std::io::ErrorKind::PermissionDenied => {
            eprintln!("[DATA_DIR] '{configured}' not writable → fallback ~/.{APP_NAME}");
            default_dir_in(home)
        }
        Err(e) => panic!("[DATA_DIR] cannot create '{configured}': {e}"),
    }
}

/// `export const DATA_DIR = getDataDir()` — dievaluasi sekali (OnceLock).
pub fn data_dir() -> &'static PathBuf {
    static DIR: OnceLock<PathBuf> = OnceLock::new();
    DIR.get_or_init(get_data_dir)
}

pub fn module_name() -> &'static str {
    "src/lib/dataDir.js"
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn configured_dir_wins_and_is_created() {
        let dir = std::env::temp_dir().join(format!("9router-rs-datadir-test-{}", std::process::id()));
        let s = dir.to_string_lossy().to_string();
        let out = get_data_dir_in(Some(&s), Path::new("/nonexistent-home-xyz"));
        assert_eq!(out, dir);
        assert!(dir.exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn unset_falls_back_to_default() {
        let out = get_data_dir_in(None, Path::new("/home/tester"));
        assert_eq!(out, PathBuf::from("/home/tester/.9router-rs"));
        let out2 = get_data_dir_in(Some(""), Path::new("/home/tester"));
        assert_eq!(out2, PathBuf::from("/home/tester/.9router-rs"));
    }
}
