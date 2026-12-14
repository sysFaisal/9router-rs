//! Tree root `/init` (port dari 9router `src/app/api/init/`).
//! Koordinator daftarkan SATU tree ini di `src/proxy.rs` / `src/main.rs` sesuai pola v1/models.

#[path = "route.rs"]
pub mod route;
