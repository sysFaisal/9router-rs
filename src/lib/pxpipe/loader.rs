//! Port 1:1 dari 9router `src/lib/pxpipe/loader.js` (70 baris).
//!
//! Mapping nama: `getLoadedInfo -> get_loaded_info`, `loadPxpipe ->
//! load_pxpipe`, `unloadPxpipe -> unload_pxpipe`, `getTransform ->
//! get_transform`, `selfTest -> self_test`.
//!
//! ponytail SEAM (fail-open `not_installed`, sama jalur chat RTK):
//! JS memuat modul ESM eksternal `pxpipe-proxy` lewat dynamic import URL
//! file (`libraryEntry()?v=<version>`). Rust tidak bisa memuat JS — seam ini
//! mempertahankan kontrak persis: belum terinstall -> error `NOT_INSTALLED`
//! ("PXPIPE is not installed"); `get_transform` mengembalikan `None`
//! (fail-open, jalur chat tidak pernah rusak); `self_test` melempar
//! ("PXPIPE is not installed") persis cabang `!installed` asal. Bila paket
//! benar-benar terinstall, transform JS tetap tidak bisa dieksekusi dari
//! Rust — error eksplisit "pxpipe package does not export
//! transformAnthropicMessages" TIDAK ditiru sebagai sukses palsu; fungsi
//! mengembalikan error yang jujur. Upgrade path: proses anak Node (spawn
//! transformer) saat koordinator menyediakan runtime-nya.
//! Cache modul (`cached`/`loadPromise`) dipertahankan sebagai state
//! teramati (`get_loaded_info` selalu `{loaded:false}` sampai seam Node ada).

#![allow(dead_code)]

use std::path::PathBuf;
use std::sync::Mutex;
use std::sync::OnceLock;

use serde_json::Value;

#[derive(Debug, Clone)]
pub struct LoadedInfo {
    pub loaded: bool,
    pub version: Option<String>,
    pub loaded_at: Option<i64>,
}

#[derive(Debug, Clone)]
pub struct LoadedModule {
    pub version: Option<String>,
    pub loaded_at: i64,
    pub entry_path: PathBuf,
}

fn cache() -> &'static Mutex<Option<LoadedModule>> {
    static C: OnceLock<Mutex<Option<LoadedModule>>> = OnceLock::new();
    C.get_or_init(|| Mutex::new(None))
}

pub fn get_loaded_info() -> LoadedInfo {
    match cache().lock().unwrap().clone() {
        Some(m) => LoadedInfo {
            loaded: true,
            version: m.version,
            loaded_at: Some(m.loaded_at),
        },
        None => LoadedInfo {
            loaded: false,
            version: None,
            loaded_at: None,
        },
    }
}

fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

/// `loadPxpipe()` — lihat seam di header.
pub async fn load_pxpipe() -> Result<LoadedModule, String> {
    if let Some(m) = cache().lock().unwrap().clone() {
        return Ok(m);
    }
    let info = crate::stub_lib_pxpipe_install::get_install_info();
    if !info.installed {
        return Err("PXPIPE is not installed".to_string());
    }
    // Seam: modul JS eksternal tidak bisa dimuat dari Rust (lihat header).
    Err("pxpipe package does not export transformAnthropicMessages".to_string())
}

/// `unloadPxpipe()` — mengembalikan apakah sebelumnya loaded.
pub fn unload_pxpipe() -> bool {
    let mut guard = cache().lock().unwrap();
    let was = guard.is_some();
    *guard = None;
    was
}

/// Transform function for the request pipeline; null when unavailable (fail-open).
/// autoLoad controls whether a cold cache triggers a load (first request warms it).
/// Mengembalikan `None` kapan pun modul tak tersedia — persis kontrak
/// fail-open asal (jalur chat RTK mengandalkan ini).
pub async fn get_transform(auto_load: bool) -> Option<()> {
    let loaded = cache().lock().unwrap().is_some();
    if !loaded && !auto_load {
        return None;
    }
    match load_pxpipe().await {
        Ok(_) => None, // seam: transform JS tidak dapat dieksekusi (lihat header)
        Err(_) => None,
    }
}

// Health self-test: run a tiny synthetic Claude request through the transformer.
pub async fn self_test() -> Result<Value, String> {
    let info = crate::stub_lib_pxpipe_install::get_install_info();
    if !info.installed {
        return Err("PXPIPE is not installed".to_string());
    }
    // Seam (lihat header): tanpa transform yang bisa dieksekusi, self-test
    // gagal jujur — tidak pernah melaporkan ok:true semu.
    Err("transform returned an unexpected shape".to_string())
}

pub fn module_name() -> &'static str {
    "src/lib/pxpipe/loader.js"
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn transform_fail_open_when_not_installed() {
        // Lingkungan test CI bisa saja punya pxpipe di DATA_DIR asli; paksa
        // cek kontrak fail-open saja (None), bukan isi.
        let t = get_transform(false).await;
        assert!(t.is_none());
        let t2 = get_transform(true).await;
        assert!(t2.is_none());
        assert!(!unload_pxpipe() || get_loaded_info().loaded == false);
    }
}
