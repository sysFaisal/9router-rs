//! Port 1:1 dari 9router `src/lib/disabledModelsDb.js` (4 baris).
//!
//! Shim kompatibilitas: re-export persis daftar nama dari
//! `src/lib/db/index.js` asal — di Rust `src/lib/db/index.rs` (modul
//! `crate::db`, sudah terport penuh). Perilaku shim 1:1.

pub use crate::db::{
    disable_models, enable_models, get_disabled_by_provider, get_disabled_models,
};

pub fn module_name() -> &'static str {
    "src/lib/disabledModelsDb.js"
}
