//! Tree root `/version` (port dari 9router `src/app/api/version/`).
//! Koordinator daftarkan SATU tree ini di `src/proxy.rs` / `src/main.rs` sesuai pola v1/models.

#[path = "route.rs"]
pub mod route;

#[path = "shutdown"]
pub mod shutdown {

    #[path = "route.rs"]
    pub mod route;

}

#[path = "update"]
pub mod update {

    #[path = "route.rs"]
    pub mod route;

}
