//! Port dari 9router `src/mitm/paths.js` (`DATA_DIR`, `MITM_DIR`).

use std::path::PathBuf;

pub const APP_NAME: &str = "9router";

fn home_dir() -> PathBuf {
    #[cfg(windows)]
    {
        if let Ok(appdata) = std::env::var("APPDATA") {
            if !appdata.trim().is_empty() {
                let p = PathBuf::from(appdata).join(APP_NAME);
                return p;
            }
        }
    }
    let home = std::env::var("HOME")
        .ok()
        .filter(|v| !v.trim().is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."));
    home.join(format!(".{APP_NAME}"))
}

fn default_dir() -> PathBuf {
    home_dir()
}

/// `getDataDir()`: env `DATA_DIR` else default; dir tidak bisa ditulis
/// (EACCES/EPERM) → fallback default.
pub fn data_dir() -> PathBuf {
    let configured = match std::env::var("DATA_DIR") {
        Ok(v) if !v.trim().is_empty() => v,
        _ => return default_dir(),
    };
    match std::fs::create_dir_all(&configured) {
        Ok(()) => PathBuf::from(configured),
        Err(e) if e.kind() == std::io::ErrorKind::PermissionDenied => {
            eprintln!("[DATA_DIR] '{configured}' not writable → fallback ~/.{APP_NAME}");
            default_dir()
        }
        Err(e) => panic!("[DATA_DIR] cannot create '{configured}': {e}"),
    }
}

pub fn mitm_dir() -> PathBuf {
    let dir = data_dir().join("mitm");
    let _ = std::fs::create_dir_all(&dir);
    dir
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mitm_dir_under_data_dir() {
        assert!(mitm_dir().ends_with("mitm"));
        assert!(APP_NAME == "9router");
    }
}
