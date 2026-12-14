//! Tree root `/api/providers` (kontrak REST di atas
//! `crate::db::repos::nodesRepo`; endpoint detail lain di origin/main
//! tidak termasuk slice ini).
//! Koordinator mendaftarkan SATU tree ini di `src/proxy.rs`, mis.
//! `#[path = "app/api/providers/mod.rs"] pub mod providers_api;` lalu route:
//! - `GET    /api/providers`      → `providers_api::route::get`
//! - `POST   /api/providers`      → `providers_api::route::post`
//! - `GET    /api/providers/{id}` → `providers_api::id::route::get`
//! - `PUT    /api/providers/{id}` → `providers_api::id::route::put`
//! - `DELETE /api/providers/{id}` → `providers_api::id::route::delete`
//! State router: `DbSettingsStore(pool)` yang sama dengan auth/settings
//! (`crate::proxy::auth_api::DbSettingsStore`, akses pool lewat `.0`).

#[path = "route.rs"]
pub mod route;

#[path = "[id]"]
pub mod id {
    #[path = "route.rs"]
    pub mod route;
}
