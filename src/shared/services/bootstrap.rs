//! Port 1:1 dari 9router `src/shared/services/bootstrap.js`.
//!
//! Asal: skip saat build/prerender (`NEXT_PHASE`), singleton
//! `global.__appBootstrapped` agar HMR/re-import tidak double-init;
//! server-only side effect memanggil `initializeApp()` sekali.
//!
//! Di Rust: phase build tidak ada (binary standalone, bukan Next), jadi
//! cabang skip-nya tidak terpakai. Singleton = `OnceLock` di modul ini;
//! `bootstrap(db)` dipanggil `main.rs` sesudah DB siap. Kegagalan init
//! dicatat persis `console.error("[Bootstrap] init failed:", ...)` asal.

#![allow(dead_code)]

use std::sync::OnceLock;

use crate::db::driver::DbPool;

/// `global.__appBootstrapped` asal.
static BOOTSTRAPPED: OnceLock<()> = OnceLock::new();

/// `bootstrap.js` asal: jalankan `initializeApp()` sekali per proses.
pub fn bootstrap(db: &DbPool) {
    if BOOTSTRAPPED.set(()).is_err() {
        return;
    }
    crate::stub_shared_services_initializeApp::initialize_app(db);
}

pub fn module_name() -> &'static str {
    "src/shared/services/bootstrap.js"
}

#[cfg(test)]
mod tests {
    #[test]
    fn bootstrap_module_name_matches_upstream_path() {
        assert_eq!(super::module_name(), "src/shared/services/bootstrap.js");
    }
}
