//! Tree root `/pricing` (port dari 9router `src/app/api/pricing/`).
//! Koordinator daftarkan SATU tree ini di `src/proxy.rs` / `src/main.rs` sesuai pola v1/models.

#[path = "route.rs"]
pub mod route;

#[path = "reset"]
pub mod reset {
    #[path = "route.rs"]
    pub mod route;
}

#[path = "reset-all"]
pub mod reset_all {
    #[path = "route.rs"]
    pub mod route;
}
