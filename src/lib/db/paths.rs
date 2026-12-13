//! Port dari 9router `src/lib/db/paths.js` + `src/lib/dataDir.js`.
//! Kontrak PLAN.md: DATA_DIR default `~/.9router` — DB file yang sama bisa
//! dipakai bergantian oleh 9router (port 20128) dan 9road (port 20228).
//! Perbaikan review DB e6ca109 (FAIL poin 3): default lama `~/.9road`
//! menyalahi kontrak tersebut; diselaraskan ke `~/.9router`.
#![allow(dead_code)]

use std::path::{Path, PathBuf};

const APP_NAME: &str = "9router";

fn default_dir() -> PathBuf {
    if cfg!(windows) {
        if let Ok(appdata) = std::env::var("APPDATA") {
            if !appdata.is_empty() {
                return PathBuf::from(appdata).join(APP_NAME);
            }
        }
        return home_dir().join("AppData").join("Roaming").join(APP_NAME);
    }
    home_dir().join(format!(".{APP_NAME}"))
}

fn home_dir() -> PathBuf {
    std::env::var("HOME")
        .ok()
        .filter(|s| !s.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."))
}

/// `getDataDir()` + `DATA_DIR` dari dataDir.js asal, digabung paths.js:
/// env DATA_DIR else default; pada Windows path Unix diabaikan; dir yang
/// tidak bisa ditulis (EACCES/EPERM) fallback ke default.
pub fn data_dir() -> PathBuf {
    let configured = match std::env::var("DATA_DIR") {
        Ok(v) if !v.trim().is_empty() => v,
        _ => return default_dir(),
    };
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

pub fn db_dir() -> PathBuf {
    data_dir().join("db")
}

pub fn data_file() -> PathBuf {
    db_dir().join("data.sqlite")
}

/// Variant eksplisit untuk test/bin dengan DATA_DIR root tertentu.
pub fn data_file_in(root: &Path) -> PathBuf {
    root.join("db").join("data.sqlite")
}

pub fn backups_dir() -> PathBuf {
    db_dir().join("backups")
}

pub struct LegacyFiles {
    pub main: PathBuf,
    pub usage: PathBuf,
    pub disabled: PathBuf,
    pub details: PathBuf,
}

pub fn legacy_files() -> LegacyFiles {
    let d = data_dir();
    LegacyFiles {
        main: d.join("db.json"),
        usage: d.join("usage.json"),
        disabled: d.join("disabledModels.json"),
        details: d.join("request-details.json"),
    }
}

pub fn legacy_files_in(root: &Path) -> LegacyFiles {
    LegacyFiles {
        main: root.join("db.json"),
        usage: root.join("usage.json"),
        disabled: root.join("disabledModels.json"),
        details: root.join("request-details.json"),
    }
}

/// `ensureDirs()` dari paths.js: buat DATA_DIR, DB_DIR, BACKUPS_DIR.
pub fn ensure_dirs() {
    ensure_dirs_in(&data_dir());
}

pub fn ensure_dirs_in(root: &Path) {
    for dir in [root.to_path_buf(), root.join("db"), root.join("db").join("backups")] {
        if !dir.exists() {
            std::fs::create_dir_all(&dir).expect("create db dir");
        }
    }
}

pub fn module_name() -> &'static str {
    "src/lib/db/paths.js"
}
