//! Tree root `/api/usage` (port dari 9router `src/app/api/usage/`).
//! Koordinator mendaftarkan SATU tree ini di `src/proxy.rs`, mis.
//! `#[path = "app/api/usage/mod.rs"] pub mod usage_api;` lalu route:
//! - `GET /api/usage/history`   → `usage_api::route::history`
//! - `GET /api/usage/stats`     → `usage_api::route::stats`
//! - `GET /api/usage/providers` → `usage_api::route::providers`
//! State router: `usage_api::DbSettingsStore` (alias `auth_api::DbSettingsStore`).

pub use crate::proxy::auth_api::DbSettingsStore;
pub use crate::proxy::keys_api::KeysStore;

#[path = "route.rs"]
pub mod route;

#[path = "request-details/route.rs"]
pub mod request_details;

#[path = "logs/route.rs"]
pub mod logs;

#[path = "chart/route.rs"]
pub mod chart;
