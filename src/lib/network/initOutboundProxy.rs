//! Port 1:1 dari 9router `src/lib/network/initOutboundProxy.js` (25 baris).
//!
//! Mapping nama: `ensureOutboundProxyInitialized ->
//! ensure_outbound_proxy_initialized`. Flag `initialized` modul-level sama.
//! JS memakai `setImmediate(...)` saat modul dimuat — di Rust pemanggil
//! memanggil `ensure_outbound_proxy_initialized` secara eksplisit setelah
//! server menerima koneksi (ponytail: tidak ada side-effect modul saat impor).

use std::sync::atomic::{AtomicBool, Ordering};

use crate::db::driver::DbPool;
use crate::stub_lib_network_outboundProxy::apply_outbound_proxy_env;

static INITIALIZED: AtomicBool = AtomicBool::new(false);

/// `ensureOutboundProxyInitialized()` — baca settings dari DB, terapkan env
/// proxy. Mengembalikan status initialized (persis asal: `return initialized`).
pub async fn ensure_outbound_proxy_initialized(db: &DbPool) -> bool {
    if INITIALIZED.load(Ordering::SeqCst) {
        return true;
    }
    match crate::db::repos::settingsRepo::get_settings(db).await {
        Ok(settings) => {
            let enabled = settings
                .get("outboundProxyEnabled")
                .and_then(|v| v.as_bool());
            let url = settings.get("outboundProxyUrl").and_then(|v| v.as_str());
            let no_proxy = settings.get("outboundNoProxy").and_then(|v| v.as_str());
            apply_outbound_proxy_env(enabled, url, no_proxy);
            INITIALIZED.store(true, Ordering::SeqCst);
        }
        Err(error) => {
            eprintln!("[ServerInit] Error initializing outbound proxy: {error}");
        }
    }
    INITIALIZED.load(Ordering::SeqCst)
}

pub fn module_name() -> &'static str {
    "src/lib/network/initOutboundProxy.js"
}
