//! Tree root `/api/connections` (kontrak REST di atas
//! `crate::db::repos::connectionsRepo`).
//! Koordinator mendaftarkan SATU tree ini di `src/proxy.rs`, mis.
//! `#[path = "app/api/connections/mod.rs"] pub mod connections_api;` lalu route:
//! - `GET    /api/connections`      → `connections_api::route::get`
//! - `POST   /api/connections`      → `connections_api::route::post`
//! - `GET    /api/connections/{id}` → `connections_api::id::route::get`
//! - `PUT    /api/connections/{id}` → `connections_api::id::route::put`
//! - `DELETE /api/connections/{id}` → `connections_api::id::route::delete`
//! State router: `DbSettingsStore(pool)` yang sama dengan auth/settings
//! (`crate::proxy::auth_api::DbSettingsStore`, akses pool lewat `.0`).

#[path = "route.rs"]
pub mod route;

#[path = "[id]"]
pub mod id {
    #[path = "route.rs"]
    pub mod route;
}
