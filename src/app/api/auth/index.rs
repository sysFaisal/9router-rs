//! Area tree pintu masuk API auth (pola modul tree koordinator).
//!
//! Coordinator wiring: daftarkan SATU tree ini di `src/proxy.rs`, mis.
//! `#[path = "app/api/auth/index.rs"] pub mod auth_api;` lalu route:
//! - `POST /api/auth/login`          → `auth_api::auth::login::post`
//! - `POST /api/auth/logout`         → `auth_api::auth::logout::post`
//! - `GET  /api/auth/status`         → `auth_api::auth::status::get`
//! - `POST /api/auth/reset-password` → `auth_api::auth::reset_password::post`
//! - `GET  /api/auth/oidc/start`     → `auth_api::auth::oidc_start::get`
//! - `GET  /api/auth/oidc/callback`  → `auth_api::auth::oidc_callback::get`
//! - `POST /api/auth/oidc/test`      → `auth_api::auth::oidc_test::post`
//! - `GET  /api/auth/saml/start`     → `auth_api::auth::saml_start::get`
//! - `POST /api/auth/saml/acs`       → `auth_api::auth::saml_acs::post`
//! - `GET  /api/auth/saml/metadata`  → `auth_api::auth::saml_metadata::get`
//! - `POST /api/auth/saml/test`      → `auth_api::auth::saml_test::post`
//! State router harus mengimplementasikan `SettingsStore` (lihat
//! `DbSettingsStore` di bawah — satu baris wiring ke pool Agent A).
//! File `route.vue` stub di tiap subfolder TIDAK diubah (area frontend).

use std::future::Future;

use axum::http::HeaderMap;
use serde_json::Value;

#[path = "login"]
pub mod login {
    #[path = "route.rs"]
    pub mod route;
    pub use route::post;
}
#[path = "logout"]
pub mod logout {
    #[path = "route.rs"]
    pub mod route;
    pub use route::post;
}
#[path = "status"]
pub mod status {
    #[path = "route.rs"]
    pub mod route;
    pub use route::get;
}
#[path = "reset-password"]
pub mod reset_password {
    #[path = "route.rs"]
    pub mod route;
    pub use route::post;
}
#[path = "oidc/start"]
pub mod oidc_start {
    #[path = "route.rs"]
    pub mod route;
    pub use route::get;
}
#[path = "oidc/callback"]
pub mod oidc_callback {
    #[path = "route.rs"]
    pub mod route;
    pub use route::get;
}
#[path = "oidc/test"]
pub mod oidc_test {
    #[path = "route.rs"]
    pub mod route;
    pub use route::post;
}
#[path = "saml/start"]
pub mod saml_start {
    #[path = "route.rs"]
    pub mod route;
    pub use route::get;
}
#[path = "saml/acs"]
pub mod saml_acs {
    #[path = "route.rs"]
    pub mod route;
    pub use route::post;
}
#[path = "saml/metadata"]
pub mod saml_metadata {
    #[path = "route.rs"]
    pub mod route;
    pub use route::get;
}
#[path = "saml/test"]
pub mod saml_test {
    #[path = "route.rs"]
    pub mod route;
    pub use route::post;
}

// ── Settings store (kontrak untuk handler) ─────────────────────────────────
//
// ponytail (Agent B): auth tidak menulis SQL sendiri. Handler membaca
// settings lewat trait ini; `DbSettingsStore` di bawah menghubungkannya ke
// `crate::db::repos::settingsRepo::{get_settings, update_settings}` (Agent A,
// sudah merged dengan DEFAULT_SETTINGS seperti getSettings JS). Bila
// koordinator lebih suka `AppState` yang mengimplementasikan trait ini
// langsung, `DbSettingsStore(pool)` bisa dijadikan state route auth saja.

pub trait SettingsStore: Clone + Send + Sync + 'static {
    fn get_settings(&self) -> impl Future<Output = Result<Value, String>> + Send;
    fn update_settings(
        &self,
        updates: Value,
    ) -> impl Future<Output = Result<Value, String>> + Send;
}

/// Jembatan ke pool Agent A.
#[derive(Clone)]
pub struct DbSettingsStore(pub crate::db::driver::DbPool);

impl SettingsStore for DbSettingsStore {
    async fn get_settings(&self) -> Result<Value, String> {
        crate::db::repos::settingsRepo::get_settings(&self.0)
            .await
            .map_err(|e| e.to_string())
    }

    async fn update_settings(&self, updates: Value) -> Result<Value, String> {
        crate::db::repos::settingsRepo::update_settings(&self.0, &updates)
            .await
            .map_err(|e| e.to_string())
    }
}

// ── Helpers bersama ─────────────────────────────────────────────────────────

/// Origin publik request (port `getPublicOrigin` dari oidc.js):
/// BASE_URL / NEXT_PUBLIC_BASE_URL env → forwarded proto/host → host header.
pub fn request_origin(headers: &HeaderMap, request_url: &str) -> String {
    crate::auth::oidc::get_public_origin(headers, request_url)
}

/// `isLoopbackHostname(h)` dari dashboardGuard.js asal — menerima hostname,
/// URL hostname, atau socket address mentah (IPv6 dalam kurung, ::ffff:).
pub fn is_loopback_hostname(value: &str) -> bool {
    if value.is_empty() {
        return false;
    }
    let mut name = value.trim().to_lowercase();
    if let Some(rest) = name.strip_prefix('[') {
        if let Some(end) = rest.find(']') {
            name = rest[..end].to_string();
        }
    } else if name.matches(':').count() == 1 {
        if let Some((host, _port)) = name.split_once(':') {
            name = host.to_string();
        }
    }
    if let Some(stripped) = name.strip_prefix("::ffff:") {
        name = stripped.to_string();
    }
    matches!(name.as_str(), "localhost" | "127.0.0.1" | "::1")
}

fn is_loopback_peer(headers: &HeaderMap) -> bool {
    if crate::auth::trustedPeer::has_trusted_peer_headers(headers) {
        let real_ip = crate::auth::trustedPeer::header_get(headers, "x-9r-real-ip")
            .unwrap_or("");
        return is_loopback_hostname(real_ip);
    }
    // Bare `next dev` forks its server, so the wrapper never loads and no peer address
    // reaches us. Host is spoofable, so this stays confined to development.
    if std::env::var("NODE_ENV").map(|v| v == "development").unwrap_or(false) {
        let host = headers
            .get("host")
            .and_then(|v| v.to_str().ok())
            .unwrap_or("");
        return is_loopback_hostname(host);
    }
    false
}

/// `isLocalRequest(request)` dari dashboardGuard.js asal (dipakai login untuk
/// keputusan mustChangePassword). Header `x-9r-via-proxy` berarti request
/// datang lewat reverse proxy → bukan lokal.
pub fn resolve_local_request(headers: &HeaderMap) -> bool {
    if headers.contains_key("x-9r-via-proxy") {
        return false;
    }
    if !is_loopback_peer(headers) {
        return false;
    }
    if let Some(origin) = headers.get("origin").and_then(|v| v.to_str().ok()) {
        // new URL(origin).hostname
        let hostname = origin
            .split("://")
            .nth(1)
            .unwrap_or(origin)
            .split('/')
            .next()
            .unwrap_or("");
        if !is_loopback_hostname(hostname) {
            return false;
        }
    }
    true
}
