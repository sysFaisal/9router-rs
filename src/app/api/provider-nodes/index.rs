//! Tree root `/api/provider-nodes` (port dari 9router `src/app/api/provider-nodes/`).
//! Koordinator mendaftarkan di `src/proxy.rs` (path persis):
//! - `GET    /api/provider-nodes`          → `provider_nodes_api::root::get`
//! - `POST   /api/provider-nodes`          → `provider_nodes_api::root::post`
//! - `PUT    /api/provider-nodes/{id}`     → `provider_nodes_api::id::put`
//! - `DELETE /api/provider-nodes/{id}`     → `provider_nodes_api::id::delete`
//! - `POST   /api/provider-nodes/validate` → `provider_nodes_api::validate::post`

#[path = "route.rs"]
pub mod root;

#[path = "[id]"]
pub mod id {
    #[path = "route.rs"]
    pub mod route;
}

#[path = "validate"]
pub mod validate {
    #[path = "route.rs"]
    pub mod route;
}
