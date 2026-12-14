//! Tree root `/combos` (port dari 9router `src/app/api/combos/`).
//! Koordinator daftarkan SATU tree ini di `src/proxy.rs` / `src/main.rs` sesuai pola v1/models.

#[path = "route.rs"]
pub mod route;

#[path = "[id]"]
pub mod id {

    #[path = "route.rs"]
    pub mod route;

}

#[path = "presets"]
pub mod presets {

    #[path = "route.rs"]
    pub mod route;

}
