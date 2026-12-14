//! Port 1:1 dari 9router `open-sse/shared/machineId.js` (19 baris).
//!
//! Mapping nama: `getConsistentMachineId -> get_consistent_machine_id`.
//! Fungsi asal `async` tapi sinkron di dalamnya; di Rust sinkron.
//!
//! DUPLIKASI (dilaporkan, tidak dihapus): implementasi ekuivalen sudah ada di
//! `src/shared/utils/machineId.rs` (`get_consistent_machine_id`, dipakai
//! `src/proxy.rs` untuk CLI token). Perbedaan yang disengaja di sana dari asal
//! `src/shared/utils/machineId.js` (bukan file ini): persistensi ke
//! `$DATA_DIR/machine-id` + pencampuran CLI secret untuk salt `9r-cli-auth` +
//! fallback env `MACHINE_ID_SALT`, semua di luar asal file ini.
//!
//! File ini memport asal `open-sse/shared/machineId.js` apa adanya: raw id =
//! OS machine id (`node-machine-id`) atau UUID acak bila gagal, di-cache per
//! proses, TIDAK dipersist; hasil = sha256hex(raw + salt)[..16] dengan salt
//! default `"endpoint-proxy-salt"` (tanpa env override — env adalah milik
//! versi `src/shared/utils/machineId.js`).
//!
//! ponytail: `node-machine-id` tidak punya padanan std; OS id dibaca dari
//! `/etc/machine-id` (Linux), `ioreg` (macOS), registry `MachineGuid`
//! (Windows) — mekanisme yang sama dengan `src/shared/utils/machineId.rs`
//! yang sudah ada, diduplikasi di sini agar port 1:1 file ini tidak bergantung
//! pada modul di luar scope edit. Bila koordinator mengkonsolidasikan, kedua
//! file boleh sama-sama delegasi ke satu `os_machine_id`.

#![allow(dead_code)]

use std::path::Path;
use std::sync::OnceLock;

use sha2::{Digest, Sha256};

static CACHED_RAW_ID: OnceLock<String> = OnceLock::new();

fn read_trimmed(path: &Path) -> Option<String> {
    let content = std::fs::read_to_string(path).ok()?;
    let trimmed = content.trim();
    (!trimmed.is_empty()).then(|| trimmed.to_string())
}

/// Padanan `machineIdSync()` dari `node-machine-id`.
fn os_machine_id() -> Option<String> {
    #[cfg(target_os = "linux")]
    {
        for candidate in ["/etc/machine-id", "/var/lib/dbus/machine-id"] {
            if let Some(value) = read_trimmed(Path::new(candidate)) {
                return Some(value);
            }
        }
        None
    }
    #[cfg(target_os = "macos")]
    {
        let output = std::process::Command::new("ioreg")
            .args(["-rd1", "-c", "IOPlatformUUID"])
            .output()
            .ok()?;
        let text = String::from_utf8_lossy(&output.stdout);
        text.lines()
            .filter_map(|line| line.split('"').nth(3))
            .map(str::trim)
            .find(|value| !value.is_empty())
            .map(str::to_string)
    }
    #[cfg(target_os = "windows")]
    {
        let output = std::process::Command::new("reg")
            .args([
                "query",
                r"HKLM\SOFTWARE\Microsoft\Cryptography",
                "/v",
                "MachineGuid",
            ])
            .output()
            .ok()?;
        let text = String::from_utf8_lossy(&output.stdout);
        text.lines().find_map(|line| {
            let parts: Vec<&str> = line.split_whitespace().collect();
            (parts.len() >= 3 && parts[0] == "MachineGuid").then(|| parts[2].to_string())
        })
    }
    #[cfg(not(any(
        target_os = "linux",
        target_os = "macos",
        target_os = "windows"
    )))]
    {
        None
    }
}

/// `loadRawMachineId()` asal: OS id, fallback `crypto.randomUUID()`; ter-cache.
fn load_raw_machine_id() -> &'static str {
    CACHED_RAW_ID.get_or_init(|| os_machine_id().unwrap_or_else(|| uuid::Uuid::new_v4().to_string()))
}

/// `getConsistentMachineId(salt = "endpoint-proxy-salt")` asal (sinkron):
/// sha256hex(rawId + salt)[..16]. Salt kosong/None memakai default asal
/// (default parameter JS hanya berlaku untuk `undefined`; env tidak dibaca).
pub fn get_consistent_machine_id(salt: Option<&str>) -> String {
    let salt = salt.filter(|s| !s.is_empty()).unwrap_or("endpoint-proxy-salt");
    let digest = Sha256::digest(format!("{}{}", load_raw_machine_id(), salt).as_bytes());
    digest[..8].iter().map(|b| format!("{b:02x}")).collect()
}

pub fn module_name() -> &'static str {
    "open-sse/shared/machineId.js"
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn consistent_id_stable_and_16_hex() {
        let a = get_consistent_machine_id(Some("salt-a"));
        let b = get_consistent_machine_id(Some("salt-a"));
        assert_eq!(a, b);
        assert_eq!(a.len(), 16);
        assert!(a.chars().all(|c| c.is_ascii_hexdigit()));
        assert_ne!(a, get_consistent_machine_id(Some("salt-b")));
        // Default asal.
        assert_eq!(
            get_consistent_machine_id(None),
            get_consistent_machine_id(Some("endpoint-proxy-salt"))
        );
        assert_eq!(
            get_consistent_machine_id(Some("")),
            get_consistent_machine_id(None)
        );
        // Raw id ter-cache per proses.
        assert_eq!(load_raw_machine_id(), load_raw_machine_id());
        assert!(!load_raw_machine_id().is_empty());
    }
}
