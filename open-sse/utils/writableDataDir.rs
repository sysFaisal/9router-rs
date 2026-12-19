//! port dari 9router `open-sse/utils/writableDataDir.js` — 1:1.

#![allow(dead_code)]

use std::path::PathBuf;
use std::sync::Mutex;

static CACHED: Mutex<Option<PathBuf>> = Mutex::new(None);

fn home_dir() -> Option<PathBuf> {
    std::env::home_dir()
}

fn candidates() -> Vec<PathBuf> {
    let mut out = Vec::new();
    if let Ok(raw) = std::env::var("DATA_DIR") {
        if !raw.is_empty() {
            out.push(PathBuf::from(raw));
        }
    }
    if let Some(home) = home_dir() {
        out.push(home.join(".9router"));
    }
    out.push(std::env::temp_dir().join("9router"));
    out
}

/// `getWritableDataDir()` asal: `DATA_DIR`, lalu `~/.9router`, lalu
/// tmpdir `9router`; kandidat pertama yang bisa dibuat dan ditulis dipakai
/// dan di-cache. Bila semua gagal, `process.cwd()` asal.
pub fn get_writable_data_dir() -> String {
    {
        let cache = CACHED.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(cached) = cache.as_ref() {
            return cached.to_string_lossy().into_owned();
        }
    }
    for base in candidates() {
        if std::fs::create_dir_all(&base).is_ok() && is_writable_dir(&base) {
            let value = base.to_string_lossy().into_owned();
            let mut cache = CACHED.lock().unwrap_or_else(|e| e.into_inner());
            *cache = Some(base);
            return value;
        }
    }
    std::env::current_dir()
        .map(|p| p.to_string_lossy().into_owned())
        .unwrap_or_else(|_| ".".to_string())
}

fn is_writable_dir(path: &std::path::Path) -> bool {
    // Padanan `fs.accessSync(base, W_OK)`: metadata direktori saja tidak
    // membuktikan write; percobaan tulis file temp kecil adalah pemeriksaan
    // yang setara di Rust tanpa crate akses mode.
    let probe = path.join(".9router-write-probe");
    match std::fs::OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(true)
        .open(&probe)
    {
        Ok(_) => {
            let _ = std::fs::remove_file(&probe);
            true
        }
        Err(_) => false,
    }
}

/// Hanya untuk test.
pub fn reset_cached_for_tests() {
    let mut cache = CACHED.lock().unwrap_or_else(|e| e.into_inner());
    *cache = None;
}

pub fn module_name() -> &'static str {
    "open-sse/utils/writableDataDir.js"
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn returns_data_dir_env_when_set() {
        reset_cached_for_tests();
        let dir = std::env::temp_dir().join("9router-rs-writable-dir-test");
        std::env::set_var("DATA_DIR", &dir);
        let out = get_writable_data_dir();
        std::env::remove_var("DATA_DIR");
        reset_cached_for_tests();
        assert_eq!(out, dir.to_string_lossy());
        assert!(std::path::Path::new(&out).is_dir());
    }
}
