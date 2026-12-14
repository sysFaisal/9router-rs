//! Tree root `/api/proxy-pools` (port dari 9router `src/app/api/proxy-pools/`).
//! Koordinator mendaftarkan di `src/proxy.rs` (path persis):
//! - `GET    /api/proxy-pools`                  → `proxy_pools_api::root::get`
//! - `POST   /api/proxy-pools`                  → `proxy_pools_api::root::post`
//! - `GET    /api/proxy-pools/{id}`             → `proxy_pools_api::id::get`
//! - `PUT    /api/proxy-pools/{id}`             → `proxy_pools_api::id::put`
//! - `DELETE /api/proxy-pools/{id}`             → `proxy_pools_api::id::delete`
//! - `POST   /api/proxy-pools/{id}/test`        → `proxy_pools_api::id_test::post`
//! - `POST   /api/proxy-pools/vercel-deploy`    → `proxy_pools_api::vercel_deploy::post`
//! - `POST   /api/proxy-pools/deno-deploy`      → `proxy_pools_api::deno_deploy::post`
//! - `POST   /api/proxy-pools/cloudflare-deploy`→ `proxy_pools_api::cloudflare_deploy::post`
//! - `POST   /api/proxy-pools/netlify-deploy`   → `proxy_pools_api::netlify_deploy::post`

#[path = "route.rs"]
pub mod root;

#[path = "[id]"]
pub mod id {
    #[path = "route.rs"]
    pub mod route;
}

#[path = "[id]/test"]
pub mod id_test {
    #[path = "route.rs"]
    pub mod route;
}

#[path = "vercel-deploy"]
pub mod vercel_deploy {
    #[path = "route.rs"]
    pub mod route;
}

#[path = "deno-deploy"]
pub mod deno_deploy {
    #[path = "route.rs"]
    pub mod route;
}

#[path = "cloudflare-deploy"]
pub mod cloudflare_deploy {
    #[path = "route.rs"]
    pub mod route;
}

#[path = "netlify-deploy"]
pub mod netlify_deploy {
    #[path = "route.rs"]
    pub mod route;
}
