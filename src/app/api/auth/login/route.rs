//! Handler Axum port dari 9router `src/app/api/auth/login/route.js`.
//! POST /api/auth/login — kredensial awal INITIAL_PASSWORD (atau hash
//! settings.password). JSON response sama persis dengan asal.
//!
//! Coordinator wiring: daftarkan route ini di `src/proxy.rs` (area koordinator):
//! `post(crate::auth_api::auth::login::post)` dengan state yang mengimplementasikan
//! `SettingsStore` (lihat `super::super::SettingsStore`).

use axum::extract::State;
use axum::http::{HeaderMap, StatusCode};
use axum::response::IntoResponse;
use axum::Json;
use serde::Deserialize;
use serde_json::json;

use crate::auth::dashboardSession;
use crate::auth::loginLimiter;
use crate::auth::oidc;
use crate::auth::saml;

use super::super::{resolve_local_request, SettingsStore};

const RESET_HINT: &str =
    "Forgot password? Reset to default via 9Router CLI → Settings → Reset Password to Default.";
const NO_STORE: &str = "no-store";

#[derive(Deserialize, Default)]
pub struct LoginBody {
    pub password: Option<String>,
}

fn extract_host(url: &str) -> String {
    // new URL(settings.tunnelUrl).hostname — hostname tanpa port, lowercase.
    let without_proto = url.split("://").nth(1).unwrap_or(url);
    let host = without_proto.split('/').next().unwrap_or("");
    let host_no_port = if let Some(stripped) = host.strip_prefix('[') {
        // IPv6 literal: sampai ']'
        match stripped.find(']') {
            Some(end) => &stripped[..end],
            None => host,
        }
    } else {
        host.split(':').next().unwrap_or(host)
    };
    host_no_port.to_lowercase()
}

fn is_tunnel_request(headers: &HeaderMap, settings: &serde_json::Value) -> bool {
    let host = headers
        .get("host")
        .and_then(|v| v.to_str().ok())
        .unwrap_or("")
        .split(':')
        .next()
        .unwrap_or("")
        .to_lowercase();
    let tunnel_host = settings
        .get("tunnelUrl")
        .and_then(|v| v.as_str())
        .filter(|s| !s.is_empty())
        .map(extract_host)
        .unwrap_or_default();
    let tailscale_host = settings
        .get("tailscaleUrl")
        .and_then(|v| v.as_str())
        .filter(|s| !s.is_empty())
        .map(extract_host)
        .unwrap_or_default();
    (!tunnel_host.is_empty() && host == tunnel_host)
        || (!tailscale_host.is_empty() && host == tailscale_host)
}

fn json_resp(status: StatusCode, body: serde_json::Value) -> impl IntoResponse {
    (
        status,
        [(axum::http::header::CACHE_CONTROL, NO_STORE)],
        Json(body),
    )
}

fn locked_resp(retry_after: i64) -> impl IntoResponse {
    (
        StatusCode::TOO_MANY_REQUESTS,
        [
            (axum::http::header::CACHE_CONTROL, NO_STORE.to_string()),
            (axum::http::header::RETRY_AFTER, retry_after.to_string()),
        ],
        Json(json!({
            "error": format!("Too many failed attempts. Try again in {retry_after}s. {RESET_HINT}"),
            "retryAfter": retry_after,
            "resetHint": RESET_HINT,
        })),
    )
}

/// POST /api/auth/login
pub async fn post<S: SettingsStore>(
    State(store): State<S>,
    headers: HeaderMap,
    Json(body): Json<LoginBody>,
) -> impl IntoResponse {
    let ip = loginLimiter::get_client_ip(&headers);
    let lock = loginLimiter::check_lock(&ip);
    if lock.locked {
        return locked_resp(lock.retry_after).into_response();
    }

    let settings = match store.get_settings().await {
        Ok(s) => s,
        Err(e) => {
            return (
                StatusCode::INTERNAL_SERVER_ERROR,
                [(axum::http::header::CACHE_CONTROL, NO_STORE)],
                Json(json!({ "error": e })),
            )
                .into_response()
        }
    };

    // Block login via tunnel/tailscale if dashboard access is disabled
    if is_tunnel_request(&headers, &settings)
        && settings
            .get("tunnelDashboardAccess")
            .and_then(|v| v.as_bool())
            != Some(true)
    {
        return (
            StatusCode::FORBIDDEN,
            [(axum::http::header::CACHE_CONTROL, NO_STORE)],
            Json(json!({ "error": "Dashboard access via tunnel is disabled" })),
        )
            .into_response();
    }

    let stored_hash = settings
        .get("password")
        .and_then(|v| v.as_str())
        .filter(|s| !s.is_empty());

    let auth_mode = settings
        .get("authMode")
        .and_then(|v| v.as_str())
        .unwrap_or("");
    if auth_mode == "sso" || auth_mode == "saml" || auth_mode == "oidc" {
        let sso_type = settings
            .get("ssoType")
            .and_then(|v| v.as_str())
            .filter(|s| !s.is_empty())
            .map(|s| s.to_string())
            .unwrap_or_else(|| {
                if auth_mode == "saml" {
                    "saml".to_string()
                } else {
                    "oidc".to_string()
                }
            });
        if sso_type == "saml" && saml::is_saml_configured(&settings) {
            return (
                StatusCode::FORBIDDEN,
                [(axum::http::header::CACHE_CONTROL, NO_STORE)],
                Json(json!({ "error": "Password login is disabled. Use SAML SSO sign in." })),
            )
                .into_response();
        }
        if sso_type == "oidc" && oidc::is_oidc_configured(&settings) {
            return (
                StatusCode::FORBIDDEN,
                [(axum::http::header::CACHE_CONTROL, NO_STORE)],
                Json(json!({ "error": "Password login is disabled. Use OIDC sign in." })),
            )
                .into_response();
        }
    }

    let password = body.password.clone().unwrap_or_default();
    let is_valid = if let Some(hash) = stored_hash {
        // bcrypt.cost 10 bisa ~100ms; jalan di blocking thread pool.
        let pw = password.clone();
        let hash_owned = hash.to_string();
        tokio::task::spawn_blocking(move || dashboardSession::bcrypt_compare(&pw, &hash_owned))
            .await
            .unwrap_or(false)
    } else {
        let initial = std::env::var("INITIAL_PASSWORD")
            .unwrap_or_else(|_| dashboardSession::DEFAULT_PASSWORD.to_string());
        let initial_ref = if initial.is_empty() {
            dashboardSession::DEFAULT_PASSWORD
        } else {
            initial.as_str()
        };
        password == initial_ref
    };

    if is_valid {
        loginLimiter::record_success(&ip);

        // Default password still in use on a remote client → force a password
        // change before the dashboard is exposed remotely (keeps local UX intact).
        let env_initial_set = std::env::var("INITIAL_PASSWORD")
            .map(|v| !v.is_empty())
            .unwrap_or(false);
        let must_change_password =
            stored_hash.is_none() && !env_initial_set && !resolve_local_request(&headers);

        if must_change_password {
            // Do NOT issue a session token — alasan CVE di file asal.
            return (
                StatusCode::FORBIDDEN,
                [(axum::http::header::CACHE_CONTROL, NO_STORE)],
                Json(json!({
                    "success": false,
                    "error": "Default password must be changed before remote access. Change it from the local machine (or set INITIAL_PASSWORD).",
                    "mustChangePassword": true,
                })),
            )
                .into_response();
        }

        let token = dashboardSession::create_dashboard_auth_token(&serde_json::Map::new());
        let cookie = dashboardSession::auth_cookie_header_value(&token, &headers);
        return (
            StatusCode::OK,
            [
                (axum::http::header::CACHE_CONTROL, NO_STORE.to_string()),
                (axum::http::header::SET_COOKIE, cookie),
            ],
            Json(json!({ "success": true, "mustChangePassword": false })),
        )
            .into_response();
    }

    let fail = loginLimiter::record_fail(&ip);
    let post_lock = loginLimiter::check_lock(&ip);
    if post_lock.locked {
        return locked_resp(post_lock.retry_after).into_response();
    }
    (
        StatusCode::UNAUTHORIZED,
        [(axum::http::header::CACHE_CONTROL, NO_STORE)],
        Json(json!({
            "error": format!("Invalid password. {} attempt(s) left before lockout.", fail.remaining_before_lock),
            "remainingBeforeLock": fail.remaining_before_lock,
        })),
    )
        .into_response()
}
