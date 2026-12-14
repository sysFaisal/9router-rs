//! Tree root `/api/keys` (port dari 9router `src/app/api/keys/`).
//! Koordinator mendaftarkan SATU tree ini di `src/proxy.rs`, mis.
//! `#[path = "app/api/keys/mod.rs"] pub mod keys_api;` lalu route:
//! - `GET    /api/keys`      → `keys_api::route::get`
//! - `POST   /api/keys`      → `keys_api::route::post`
//! - `GET    /api/keys/{id}` → `keys_api::id::route::get`
//! - `PUT    /api/keys/{id}` → `keys_api::id::route::put`
//! - `DELETE /api/keys/{id}` → `keys_api::id::route::delete`
//! State router: `keys_api::DbSettingsStore` (alias `auth_api::DbSettingsStore`).

pub use crate::proxy::auth_api::DbSettingsStore;

/// Akses pool untuk handler keys/usage (generic seperti SettingsStore:
/// handler tidak bergantung tipe state konkret, cukup pool-nya).
pub trait KeysStore: Clone + Send + Sync + 'static {
    fn pool(&self) -> &crate::db::driver::DbPool;
}

impl KeysStore for DbSettingsStore {
    fn pool(&self) -> &crate::db::driver::DbPool {
        &self.0
    }
}

#[path = "route.rs"]
pub mod route;

#[path = "[id]"]
pub mod id {
    #[path = "route.rs"]
    pub mod route;
}
