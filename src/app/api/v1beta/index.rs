//! Tree root `/v1beta` (port dari 9router `src/app/api/v1beta/`).
//! Koordinator mendaftarkan di `src/proxy.rs` (path persis):
//! - `GET  /v1beta/models`            → `v1beta_api::models::route::get` (+`options`)
//! - `POST /v1beta/models/{*path}`    → `v1beta_api::models_path::route::post` (+`options`)
//!   (Axum catch-all; handler memecah `provider/model:action` | `model:action`)

#[path = "models"]
pub mod models {
    #[path = "route.rs"]
    pub mod route;
}

#[path = "models/[path]"]
pub mod models_path {
    #[path = "route.rs"]
    pub mod route;
}
