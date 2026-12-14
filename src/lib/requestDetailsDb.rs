//! Port 1:1 dari 9router `src/lib/requestDetailsDb.js` (4 baris).
//!
//! Shim kompatibilitas: re-export persis daftar nama dari
//! `src/lib/db/index.js` asal — di Rust `src/lib/db/index.rs` (modul
//! `crate::db`, sudah terport penuh). Perilaku shim 1:1.
//! Catatan: `get_request_details` di modul db menerima `&RequestDetailsFilter`
//! (bukan argumen bebas JS) — pemanggil Rust meneruskan filter ter-typed.

pub use crate::db::{
    get_distinct_providers, get_request_detail_by_id, get_request_details, save_request_detail,
};

pub fn module_name() -> &'static str {
    "src/lib/requestDetailsDb.js"
}
