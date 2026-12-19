//! Port 1:1 dari 9router `src/shared/utils/machineId.js`.
//!
//! Raw machine id dimuat dari file `$DATA_DIR/machine-id` (resolusi DATA_DIR
//! lewat `crate::db::paths::data_dir()`, sama seperti modul lain) bila ada;
//! bila tidak, dari OS machine id bila tersedia (Linux `/etc/machine-id`,
//! macOS `ioreg` IOPlatformUUID, Windows registry MachineGuid — padanan
//! `node-machine-id` asal); bila itu pun gagal, fallback UUID acak
//! (`crypto.randomUUID` asal) lalu dipersist dengan mode 0600 (unix).
//! CLI secret khusus salt `9r-cli-auth`: file `$DATA_DIR/auth/cli-secret`,
//! acak 32 byte hex mode 0600 (unix). Raw id + CLI secret di-cache sekali
//! per proses (padanan `cachedRawId`/`cachedCliSecret` asal, `OnceLock`).
//!
//! ponytail: spawn `ioreg`/`reg` hanya di first-load macOS/Windows karena std
//! tidak punya API machine-id di platform itu. Upgrade path: crate
//! `machine-uid` bila Fase 0 menambahkannya — jangan sekarang (YAGNI).
//!
//! Security: secret tidak pernah di-log; file secret ditulis mode 0600.

use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use sha2::{Digest, Sha256};

const CLI_AUTH_SALT: &str = "9r-cli-auth";
const DEFAULT_SALT: &str = "endpoint-proxy-salt";

static CACHED_RAW_ID: OnceLock<String> = OnceLock::new();
static CACHED_CLI_SECRET: OnceLock<String> = OnceLock::new();

fn data_dir() -> PathBuf {
    crate::db::paths::data_dir()
}

fn read_trimmed(path: &Path) -> Option<String> {
    let content = std::fs::read_to_string(path).ok()?;
    let trimmed = content.trim();
    (!trimmed.is_empty()).then(|| trimmed.to_string())
}

#[cfg(unix)]
fn write_secret_file(path: &Path, content: &str) {
    use std::io::Write;
    use std::os::unix::fs::OpenOptionsExt;
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let mut file = match std::fs::OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(true)
        .mode(0o600)
        .open(path)
    {
        Ok(f) => f,
        Err(_) => return,
    };
    let _ = file.write_all(content.as_bytes());
}

#[cfg(not(unix))]
fn write_secret_file(path: &Path, content: &str) {
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let _ = std::fs::write(path, content);
}

/// Padanan `machineIdSync()` dari `node-machine-id`: OS machine id bila
/// tersedia tanpa dependency baru, `None` bila tidak.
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

/// `loadRawMachineId()` asal, dengan root eksplisit (tanpa cache proses).
fn load_raw_machine_id_in(root: &Path) -> String {
    let file = root.join("machine-id");
    if let Some(value) = read_trimmed(&file) {
        return value;
    }
    let value = os_machine_id().unwrap_or_else(|| uuid::Uuid::new_v4().to_string());
    write_secret_file(&file, &value);
    value
}

/// `loadCliSecret()` asal, dengan root eksplisit (tanpa cache proses).
fn load_cli_secret_in(root: &Path) -> String {
    let file = root.join("auth").join("cli-secret");
    if let Some(value) = read_trimmed(&file) {
        return value;
    }
    let value = random_hex_32();
    write_secret_file(&file, &value);
    value
}

fn random_hex_32() -> String {
    let mut buf = [0u8; 32];
    if getrandom::fill(&mut buf).is_err() {
        // ponytail: getrandom gagal praktis mustahil; fallback UUID v4
        // (sumber entropi OS yang sama) cukup untuk secret persisten ini.
        buf[..16].copy_from_slice(uuid::Uuid::new_v4().as_bytes());
        buf[16..].copy_from_slice(uuid::Uuid::new_v4().as_bytes());
    }
    buf.iter().map(|b| format!("{b:02x}")).collect()
}

fn resolve_salt(salt: Option<&str>) -> String {
    if let Some(value) = salt.filter(|s| !s.is_empty()) {
        return value.to_string();
    }
    match std::env::var("MACHINE_ID_SALT") {
        Ok(value) if !value.is_empty() => value,
        _ => DEFAULT_SALT.to_string(),
    }
}

fn sha256_hex16(raw: &str, salt: &str, extra: &str) -> String {
    let digest = Sha256::digest(format!("{raw}{salt}{extra}").as_bytes());
    digest[..8].iter().map(|b| format!("{b:02x}")).collect()
}

/// `getRawMachineId()` asal — raw machine id ter-cache (sekali per proses).
pub fn get_raw_machine_id() -> String {
    CACHED_RAW_ID
        .get_or_init(|| load_raw_machine_id_in(&data_dir()))
        .clone()
}

/// Varian root eksplisit dari `getRawMachineId()` (tanpa cache proses) —
/// untuk test dengan dir temp dan pemanggil yang punya root sendiri.
pub fn get_raw_machine_id_in(root: &Path) -> String {
    load_raw_machine_id_in(root)
}

fn cli_secret_cached() -> String {
    CACHED_CLI_SECRET
        .get_or_init(|| load_cli_secret_in(&data_dir()))
        .clone()
}

/// `getConsistentMachineId(salt)` asal (versi sinkron): sha256(raw + salt +
/// extra) hex, 16 char pertama. Salt default: env `MACHINE_ID_SALT` atau
/// `endpoint-proxy-salt`; salt `9r-cli-auth` mencampur CLI secret persisten.
pub fn get_consistent_machine_id(salt: Option<&str>) -> String {
    let salt = resolve_salt(salt);
    let extra = if salt == CLI_AUTH_SALT {
        cli_secret_cached()
    } else {
        String::new()
    };
    sha256_hex16(&get_raw_machine_id(), &salt, &extra)
}

/// Varian root eksplisit dari `get_consistent_machine_id` (tanpa cache
/// proses) — untuk test dengan dir temp.
pub fn get_consistent_machine_id_in(root: &Path, salt: Option<&str>) -> String {
    let salt = resolve_salt(salt);
    let extra = if salt == CLI_AUTH_SALT {
        load_cli_secret_in(root)
    } else {
        String::new()
    };
    sha256_hex16(&load_raw_machine_id_in(root), &salt, &extra)
}

/// `isBrowser()` asal — selalu `false` di Rust server.
pub fn is_browser() -> bool {
    false
}

pub fn module_name() -> &'static str {
    "src/shared/utils/machineId.js"
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU64, Ordering};

    fn temp_root(tag: &str) -> PathBuf {
        static COUNTER: AtomicU64 = AtomicU64::new(0);
        let n = COUNTER.fetch_add(1, Ordering::Relaxed);
        let root = std::env::temp_dir().join(format!(
            "9router-rs-machineid-{}-{tag}-{n}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).expect("create temp root");
        root
    }

    fn cleanup(root: &Path) {
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn consistent_id_same_across_calls_and_persisted() {
        let root = temp_root("consistent");
        let first = get_consistent_machine_id_in(&root, Some("salt-a"));
        let second = get_consistent_machine_id_in(&root, Some("salt-a"));
        assert_eq!(first, second);
        assert_eq!(first.len(), 16);
        assert!(first.chars().all(|c| c.is_ascii_hexdigit()));
        // Raw id yang dipersist adalah yang dipakai panggilan berikutnya.
        let persisted = read_trimmed(&root.join("machine-id")).expect("machine-id persisted");
        assert!(!persisted.is_empty());
        assert_eq!(get_raw_machine_id_in(&root), persisted);
        assert!(!is_browser());
        cleanup(&root);
    }

    #[test]
    fn different_salts_give_different_ids() {
        let root = temp_root("salts");
        let a = get_consistent_machine_id_in(&root, Some("salt-a"));
        let b = get_consistent_machine_id_in(&root, Some("salt-b"));
        assert_ne!(a, b);
        let described = get_consistent_machine_id_in(&root, Some("salt-a"));
        assert_eq!(a, described);
        // Salt CLI khusus ikut mencampur cli-secret persisten, tetap stabil.
        let c1 = get_consistent_machine_id_in(&root, Some(CLI_AUTH_SALT));
        let c2 = get_consistent_machine_id_in(&root, Some(CLI_AUTH_SALT));
        assert_eq!(c1, c2);
        assert_ne!(c1, a);
        assert_eq!(c1.len(), 16);
        cleanup(&root);
    }

    #[test]
    fn default_salt_is_stable_without_env() {
        std::env::remove_var("MACHINE_ID_SALT");
        let root = temp_root("default-salt");
        let implicit = get_consistent_machine_id_in(&root, None);
        let explicit = get_consistent_machine_id_in(&root, Some(DEFAULT_SALT));
        assert_eq!(implicit, explicit);
        // Salt kosong string diperlakukan seperti None, sama seperti asal.
        let empty = get_consistent_machine_id_in(&root, Some(""));
        assert_eq!(implicit, empty);
        cleanup(&root);
    }

    #[test]
    fn public_cached_path_is_stable() {
        // Jalur publik ter-cache (OnceLock): dua panggilan sama, raw stabil.
        // ponytail: test env-override DATA_DIR sengaja tidak di sini — cache
        // proses membuatkannya racy di binary test paralel; persistensi di
        // dir temp dibuktikan *_in variants di atas. Override env DATA_DIR
        // bekerja via paths::data_dir() pada first-load proses.
        let first = get_consistent_machine_id(Some("salt-env"));
        let second = get_consistent_machine_id(Some("salt-env"));
        assert_eq!(first, second);
        assert_eq!(first.len(), 16);
        assert!(first.chars().all(|c| c.is_ascii_hexdigit()));
        assert_eq!(get_raw_machine_id(), get_raw_machine_id());
        assert!(!get_raw_machine_id().is_empty());
    }

    #[cfg(unix)]
    #[test]
    fn persisted_files_have_mode_0600() {
        use std::os::unix::fs::PermissionsExt;
        let root = temp_root("modes");
        let _ = get_consistent_machine_id_in(&root, Some(CLI_AUTH_SALT));
        for file in [
            root.join("machine-id"),
            root.join("auth").join("cli-secret"),
        ] {
            let mode = std::fs::metadata(&file)
                .expect("persisted file exists")
                .permissions()
                .mode();
            assert_eq!(mode & 0o777, 0o600, "mode of {}", file.display());
        }
        let secret = read_trimmed(&root.join("auth").join("cli-secret")).expect("cli secret");
        assert_eq!(secret.len(), 64);
        assert!(secret.chars().all(|c| c.is_ascii_hexdigit()));
        cleanup(&root);
    }
}
