//! Port dari 9router `src/lib/tunnel/shared/state.js` (1:1).
//!
//! ponytail: `DATA_DIR` dibaca via `crate::db::paths::data_dir()` (satu-satunya
//! resolver runtime di repo Rust) dan di-cache di OnceLock — panggilan pertama
//! sama seperti query module-level `const TUNNEL_DIR = path.join(DATA_DIR, …)`
//! di JS asal. Seam settings (localDb) ada di modul ini supaya manager
//! cloudflare/tailscale tidak bergantung ke stub di luar owner; koordinator
//! me-wire ke `crate::db::repos::settings` saat integrasi (fail-closed default
//! di bawah, bukan sukses palsu).

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{OnceLock, RwLock};

use getrandom::fill as getrandom_fill;
use serde_json::Value;

const SHORT_ID_LENGTH: usize = 6;
const SHORT_ID_CHARS: &[u8] = b"abcdefghijklmnpqrstuvwxyz23456789";

fn data_dir() -> PathBuf {
    crate::db::paths::data_dir()
}

pub fn tunnel_dir() -> PathBuf {
    data_dir().join("tunnel")
}

fn state_file() -> PathBuf {
    tunnel_dir().join("state.json")
}

pub fn ensure_tunnel_dir() {
    let dir = tunnel_dir();
    if !dir.exists() {
        let _ = std::fs::create_dir_all(&dir);
    }
}

pub fn load_state() -> Option<Value> {
    let file = state_file();
    if file.exists() {
        if let Ok(content) = std::fs::read_to_string(&file) {
            return serde_json::from_str(&content).ok();
        }
    }
    None
}

pub fn save_state(state: &Value) {
    ensure_tunnel_dir();
    if let Ok(text) = serde_json::to_string_pretty(state) {
        let _ = std::fs::write(state_file(), text);
    }
}

pub fn save_state_map(state: &HashMap<String, Value>) {
    let obj: serde_json::Map<String, Value> = state.clone().into_iter().collect();
    save_state(&Value::Object(obj));
}

pub fn clear_state() {
    let file = state_file();
    if file.exists() {
        let _ = std::fs::remove_file(&file);
    }
}

pub fn generate_short_id() -> String {
    let mut buf = [0u8; SHORT_ID_LENGTH];
    let mut id = String::with_capacity(SHORT_ID_LENGTH);
    if getrandom_fill(&mut buf).is_ok() {
        for &b in &buf {
            let idx = (b as usize * SHORT_ID_CHARS.len()) >> 8;
            id.push(SHORT_ID_CHARS[idx] as char);
        }
        return id;
    }
    // ponytail: getrandom gagal hampir mustahil; fallback deterministik dari
    // waktu sistem supaya tidak crash (JS memakai Math.random tanpa cek).
    let seed = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos() as u64)
        .unwrap_or(0);
    let mut x = seed ^ 0x9E3779B97F4A7C15;
    for _ in 0..SHORT_ID_LENGTH {
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        let idx = (x % SHORT_ID_CHARS.len() as u64) as usize;
        id.push(SHORT_ID_CHARS[idx] as char);
    }
    id
}

/// Seam ke `localDb.getSettings/updateSettings`.
///
/// `main.rs` memasang pool DB di `init_db` lewat `set_settings_db_pool`;
/// setelah itu semua jalur tunnel membaca/menulis settings nyata.
/// Sebelum pool terpasang, tetap fail-closed: getSettings mengembalikan
/// object kosong (semua flag `=== true` false, sama seperti settings
/// null/undefined di JS asal untuk jalur tunnel), updateSettings no-op —
/// TIDAK pernah mengaku sukses menyimpan.
static SETTINGS_DB_POOL: OnceLock<crate::db::driver::DbPool> = OnceLock::new();

pub fn set_settings_db_pool(pool: crate::db::driver::DbPool) {
    let _ = SETTINGS_DB_POOL.set(pool);
}

fn settings_pool() -> Option<crate::db::driver::DbPool> {
    SETTINGS_DB_POOL.get().cloned()
}

fn settings_runtime() -> Option<tokio::runtime::Runtime> {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .ok()
}

/// Jalankan future DB dari konteks sync yang bisa berada di dalam runtime tokio
/// (`get_tunnel_status`/`disable_tunnel` dipanggil handler axum async).
/// `Runtime::block_on` yang nested panic ("Cannot start a runtime from within a
/// runtime"), jadi: multi-thread → `block_in_place` + handle; current-thread
/// (spawn_blocking lokal) → runtime sendiri di thread terpisah. Fail-closed
/// `None` bila tidak bisa dijalankan (pemanggil memakai nilai kosong/ no-op).
fn block_on_settings<F, T>(fut: F) -> Option<T>
where
    F: std::future::Future<Output = T> + Send + 'static,
    T: Send + 'static,
{
    if let Ok(handle) = tokio::runtime::Handle::try_current() {
        if handle.runtime_flavor() == tokio::runtime::RuntimeFlavor::MultiThread {
            return Some(tokio::task::block_in_place(|| handle.block_on(fut)));
        }
    }
    let rt = settings_runtime()?;
    std::thread::spawn(move || rt.block_on(fut)).join().ok()
}

/// `getSettings()` — object settings (fail-closed kosong bila pool belum terpasang).
pub fn get_settings() -> HashMap<String, Value> {
    let Some(pool) = settings_pool() else {
        return HashMap::new();
    };
    block_on_settings(async move {
        crate::db::repos::settingsRepo::get_settings(&pool).await
    })
    .and_then(|v| v.ok())
    .and_then(|v| v.as_object().cloned())
    .unwrap_or_default()
    .into_iter()
    .collect()
}

/// `updateSettings(patch)` — merge patch ke settings nyata.
pub fn update_settings(patch: &HashMap<String, Value>) {
    let Some(pool) = settings_pool() else {
        return;
    };
    let updates = Value::Object(patch.clone().into_iter().collect());
    let _ = block_on_settings(async move {
        crate::db::repos::settingsRepo::update_settings(&pool, &updates).await
    });
}

pub fn setting_bool(settings: &HashMap<String, Value>, key: &str) -> bool {
    settings.get(key).and_then(|v| v.as_bool()).unwrap_or(false)
}

pub fn setting_str(settings: &HashMap<String, Value>, key: &str) -> String {
    settings
        .get(key)
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string()
}

/// Path helper untuk pid.rs (TUNNEL_DIR/cloudflared.pid).
pub fn tunnel_dir_path() -> PathBuf {
    tunnel_dir()
}

pub fn state_file_path() -> PathBuf {
    state_file()
}

pub fn data_dir_path() -> PathBuf {
    data_dir()
}

/// `ensureTunnelDir` untuk path arbitrer (dipakai pid.rs via TUNNEL_DIR).
pub fn ensure_dir(path: &Path) {
    if !path.exists() {
        let _ = std::fs::create_dir_all(path);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn generate_short_id_shape() {
        let id = generate_short_id();
        assert_eq!(id.len(), SHORT_ID_LENGTH);
        assert!(id.bytes().all(|b| SHORT_ID_CHARS.contains(&b)));
    }

    #[test]
    fn settings_fail_closed_without_pool() {
        // Pool belum terpasang di unit test: tidak ada sukses palsu.
        assert!(get_settings().is_empty());
        let mut patch = HashMap::new();
        patch.insert("tunnelEnabled".to_string(), Value::Bool(true));
        update_settings(&patch);
        assert!(get_settings().is_empty());
    }

    // Regresi panic "Cannot start a runtime from within a runtime": get_settings/
    // update_settings dipanggil dari handler async (status/disable tunnel).
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn block_on_settings_works_inside_multi_thread_runtime() {
        assert_eq!(block_on_settings(async { 7u8 }), Some(7));
        // Jalur produksi tidak boleh panic: pool kosong -> fail-closed, bukan crash.
        assert!(get_settings().is_empty());
    }

    #[tokio::test(flavor = "current_thread")]
    async fn block_on_settings_works_inside_current_thread_runtime() {
        assert_eq!(block_on_settings(async { 9u8 }), Some(9));
    }

    #[test]
    fn load_state_roundtrip_in_temp_dir() {
        // DATA_DIR env dibaca per panggilan data_dir(); test memakai dir tmp
        // lewat env (serial-safe untuk 1 test ini karena env global).
        let base = std::env::temp_dir().join(format!("9router-rs-state-test-{}", std::process::id()));
        let prev = std::env::var("DATA_DIR").ok();
        std::env::set_var("DATA_DIR", &base);
        // Sekali jalan: pastikan tidak ada state lama.
        clear_state();
        assert!(load_state().is_none());
        save_state(&json!({"shortId": "abc123", "tunnelUrl": null}));
        let loaded = load_state().expect("state saved");
        assert_eq!(loaded["shortId"], "abc123");
        clear_state();
        assert!(load_state().is_none());
        match prev {
            Some(v) => std::env::set_var("DATA_DIR", v),
            None => std::env::remove_var("DATA_DIR"),
        }
        let _ = std::fs::remove_dir_all(&base);
    }
}
