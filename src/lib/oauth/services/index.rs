//! Port dari 9router `src/lib/oauth/services/index.js` — export semua service.
//! File ini adalah modul `services::index` di tree oauth; deklarasinya ada di
//! `src/lib/oauth/providers.rs` bersama modul services lain.
//!
//! Koordinator: daftar modul services lain dan re-export tidak dinyatakan di
//! sini karena Rust tidak memakai barrel-file per folder; semua re-export
//! dideklarasikan oleh tree root `providers.rs` dengan #[path].

pub fn module_name() -> &'static str {
    "src/lib/oauth/services/index.js"
}
