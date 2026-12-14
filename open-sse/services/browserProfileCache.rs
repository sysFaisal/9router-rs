//! ponytail: port dari 9router `open-sse/services/browserProfileCache.js`
//!
//! Cache pruning untuk shared browser profiles. Hanya direktori yang bisa
//! dibangun ulang Chrome sendiri yang dihapus; direktori berisi session state
//! (Cookies, Local Storage, IndexedDB, Login Data, Preferences) sengaja tidak
//! ada di daftar.

use std::path::Path;

/// Directories Chrome can rebuild on its own (`CACHE_DIRS` asal, urutan sama).
pub const CACHE_DIRS: &[&str] = &[
    "Default/Cache",
    "Default/Code Cache",
    "Default/GPUCache",
    "Default/DawnWebGPUCache",
    "Default/DawnGraphiteCache",
    "Default/GrShaderCache",
    "Default/ShaderCache",
    "Default/Service Worker/CacheStorage",
    "Default/Service Worker/ScriptCache",
    "GraphiteDawnCache",
];

fn directory_size(dir: &Path) -> u64 {
    let mut total = 0u64;
    let Ok(entries) = std::fs::read_dir(dir) else {
        return 0;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if let Ok(file_type) = entry.file_type() {
            if file_type.is_dir() {
                let _ = entry.file_type();
                total += directory_size(&path);
            } else if let Ok(meta) = std::fs::symlink_metadata(&path) {
                total += meta.len();
            }
        }
    }
    total
}

/// Hasil `pruneProfileCaches` asal.
#[derive(Debug, Clone, PartialEq)]
pub struct PruneResult {
    pub freed_bytes: u64,
    pub removed: Vec<String>,
}

/// Delete the rebuildable caches inside one profile directory. Safe only
/// while the browser is closed; callers prune from their `finally`.
pub fn prune_profile_caches(profile_dir: &Path) -> PruneResult {
    let mut removed = Vec::new();
    let mut freed_bytes = 0u64;
    for relative in CACHE_DIRS {
        let target = profile_dir.join(relative);
        if !target.exists() {
            continue;
        }
        let before = directory_size(&target);
        let result = if target.is_dir() {
            std::fs::remove_dir_all(&target)
        } else {
            std::fs::remove_file(&target)
        };
        if result.is_ok() {
            removed.push(relative.to_string());
            freed_bytes += before;
        }
        // Locked file (antivirus, another Chrome) — leave it for next time.
    }
    PruneResult {
        freed_bytes,
        removed,
    }
}

/// Human-readable size for logs. `formatBytes` asal: `!bytes` → "0 B";
/// nilai <10 pada unit bukan-byte memakai satu digit desimal.
pub fn format_bytes(bytes: u64) -> String {
    if bytes == 0 {
        return "0 B".to_string();
    }
    const UNITS: [&str; 4] = ["B", "KB", "MB", "GB"];
    let mut value = bytes as f64;
    let mut unit = 0usize;
    while value >= 1024.0 && unit < UNITS.len() - 1 {
        value /= 1024.0;
        unit += 1;
    }
    if unit == 0 || value >= 10.0 {
        // JS: toFixed(value >= 10 || unit === 0 ? 0 : 1) — nilai 1.0 -> "1".
        format!("{} {}", js_to_fixed0(value), UNITS[unit])
    } else {
        format!("{value:.1} {}", UNITS[unit])
    }
}

/// JS `Number.prototype.toFixed(0)`: bulatkan, tanpa ".0" (1 -> "1").
fn js_to_fixed0(value: f64) -> String {
    if value == value.trunc() && value.abs() < 1e15 {
        format!("{}", value as i64)
    } else {
        format!("{value:.0}")
    }
}

pub fn module_name() -> &'static str {
    "open-sse/services/browserProfileCache.js"
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prune_and_format() {
        let dir = std::env::temp_dir().join(format!("niner-profile-cache-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let cache = dir.join("Default").join("Cache");
        std::fs::create_dir_all(&cache).unwrap();
        std::fs::write(cache.join("asset.bin"), b"12345").unwrap();
        // Session state must never be pruned.
        let cookies = dir.join("Default").join("Cookies");
        std::fs::create_dir_all(cookies.parent().unwrap()).unwrap();
        std::fs::write(&cookies, b"session").unwrap();

        let result = prune_profile_caches(&dir);
        assert_eq!(result.freed_bytes, 5);
        assert_eq!(result.removed, vec!["Default/Cache"]);
        assert!(cookies.exists());
        let _ = std::fs::remove_dir_all(&dir);

        assert_eq!(format_bytes(0), "0 B");
        assert_eq!(format_bytes(512), "512 B");
        assert_eq!(format_bytes(1024), "1.0 KB"); // JS toFixed(1)
        assert_eq!(format_bytes(1536), "1.5 KB");
        assert_eq!(format_bytes(10 * 1024), "10 KB");
        assert_eq!(format_bytes(1024 * 1024), "1.0 MB"); // JS toFixed(1)
    }
}
