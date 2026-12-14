//! Tree root `/api/pricing` (kontrak REST di atas
//! `crate::db::repos::pricingRepo`; origin/main hanya punya stub
//! `src/app/api/pricing/route.vue`, jadi path reset mengikuti tugas:
//! `POST /api/pricing/reset` dan `POST /api/pricing/reset-all`).
//! Koordinator mendaftarkan SATU tree ini di `src/proxy.rs`, mis.
//! `#[path = "app/api/pricing/mod.rs"] pub mod pricing_api;` lalu route:
//! - `GET  /api/pricing`       → `pricing_api::route::get`
//! - `PUT  /api/pricing`       → `pricing_api::route::put`
//! - `POST /api/pricing/reset` → `pricing_api::reset::route::post`
//! - `POST /api/pricing/reset-all` → `pricing_api::reset_all::route::post`
//! State router: `DbSettingsStore(pool)` yang sama dengan auth/settings
//! (`crate::proxy::auth_api::DbSettingsStore`, akses pool lewat `.0`).

#[path = "route.rs"]
pub mod route;

#[path = "reset"]
pub mod reset {
    #[path = "route.rs"]
    pub mod route;
}

#[path = "reset-all"]
pub mod reset_all {
    #[path = "route.rs"]
    pub mod route;
}
