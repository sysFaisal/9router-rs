//! Tree root `/api/combos` (kontrak REST di atas `crate::db::repos::combosRepo`).
//! Koordinator mendaftarkan SATU tree ini di `src/proxy.rs`, mis.
//! `#[path = "app/api/combos/mod.rs"] pub mod combos_api;` lalu route:
//! - `GET    /api/combos`      → `combos_api::route::get`
//! - `POST   /api/combos`      → `combos_api::route::post`
//! - `GET    /api/combos/{id}` → `combos_api::id::route::get`
//! - `PUT    /api/combos/{id}` → `combos_api::id::route::put`
//! - `DELETE /api/combos/{id}` → `combos_api::id::route::delete`
//! State router: `DbSettingsStore(pool)` yang sama dengan auth/settings
//! (`crate::proxy::auth_api::DbSettingsStore`, akses pool lewat `.0`).

#[path = "route.rs"]
pub mod route;

#[path = "[id]"]
pub mod id {
    #[path = "route.rs"]
    pub mod route;
}
