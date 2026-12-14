//! Tree root `/settings` (port dari 9router `src/app/api/settings/`).
//! Koordinator daftarkan SATU tree ini di `src/proxy.rs` / `src/main.rs` sesuai pola v1/models.

#[path = "route.rs"]
pub mod route;

#[path = "database"]
pub mod database {

    #[path = "route.rs"]
    pub mod route;

}

#[path = "proxy-test"]
pub mod proxy_test {

    #[path = "route.rs"]
    pub mod route;

}

#[path = "require-login"]
pub mod require_login {

    #[path = "route.rs"]
    pub mod route;

}
