//! Tree root `/api/models/*` (kontrak REST di atas `aliasRepo` dan
//! `disabledModelsRepo`; route availability/catalog-sync di origin/main
//! tidak termasuk slice ini).
//! Koordinator mendaftarkan SATU tree ini di `src/proxy.rs`, mis.
//! `#[path = "app/api/models/mod.rs"] pub mod models_api;` lalu route:
//! - `GET    /api/models/alias`    → `models_api::alias::route::get`
//! - `POST   /api/models/alias`    → `models_api::alias::route::post`
//! - `DELETE /api/models/alias`    → `models_api::alias::route::delete`
//! - `GET    /api/models/custom`   → `models_api::custom::route::get`
//! - `POST   /api/models/custom`   → `models_api::custom::route::post`
//! - `DELETE /api/models/custom`   → `models_api::custom::route::delete`
//! - `GET    /api/models/disabled` → `models_api::disabled::route::get`
//! - `POST   /api/models/disabled` → `models_api::disabled::route::post`
//! - `DELETE /api/models/disabled` → `models_api::disabled::route::delete`
//! State router: `DbSettingsStore(pool)` yang sama dengan auth/settings
//! (`crate::proxy::auth_api::DbSettingsStore`, akses pool lewat `.0`).

#[path = "alias"]
pub mod alias {
    #[path = "route.rs"]
    pub mod route;
}

#[path = "custom"]
pub mod custom {
    #[path = "route.rs"]
    pub mod route;
}

#[path = "disabled"]
pub mod disabled {
    #[path = "route.rs"]
    pub mod route;
}
