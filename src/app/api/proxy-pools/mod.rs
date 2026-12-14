//! Tree root `/api/proxy-pools` (kontrak REST di atas
//! `crate::db::repos::proxyPoolsRepo`; sub-route deploy
//! cloudflare/deno/netlify/vercel dan `[id]/test` tidak termasuk slice ini).
//! Koordinator mendaftarkan SATU tree ini di `src/proxy.rs`, mis.
//! `#[path = "app/api/proxy-pools/mod.rs"] pub mod proxy_pools_api;` lalu route:
//! - `GET    /api/proxy-pools`      → `proxy_pools_api::route::get`
//! - `POST   /api/proxy-pools`      → `proxy_pools_api::route::post`
//! - `GET    /api/proxy-pools/{id}` → `proxy_pools_api::id::route::get`
//! - `PUT    /api/proxy-pools/{id}` → `proxy_pools_api::id::route::put`
//! - `DELETE /api/proxy-pools/{id}` → `proxy_pools_api::id::route::delete`
//! State router: `DbSettingsStore(pool)` yang sama dengan auth/settings
//! (`crate::proxy::auth_api::DbSettingsStore`, akses pool lewat `.0`).

#[path = "route.rs"]
pub mod route;

#[path = "[id]"]
pub mod id {
    #[path = "route.rs"]
    pub mod route;
}
