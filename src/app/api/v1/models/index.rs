//! Tree root `/v1/models` (port dari 9router `src/app/api/v1/models/`).
//! Koordinator mendaftarkan SATU tree ini di `src/proxy.rs`, mis.
//! `#[path = "app/api/v1/models/index.rs"] pub mod v1_models;` lalu route:
//! - `GET /v1/models`                → `v1_models::route::get`
//! - `GET /v1/models/info`           → `v1_models::info::route::get`
//! - `GET /v1/models/{rest}`         → `v1_models::catchall::route::get`

#[path = "route.rs"]
pub mod route;

#[path = "info"]
pub mod info {
    #[path = "route.rs"]
    pub mod route;
}

#[path = "[...model]"]
pub mod catchall {
    #[path = "route.rs"]
    pub mod route;
}
