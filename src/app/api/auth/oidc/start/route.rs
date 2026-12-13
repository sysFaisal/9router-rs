//! Handler Axum port dari 9router `src/app/api/auth/oidc/start/route.js`.
//! GET /api/auth/oidc/start — redirect ke authorization endpoint IdP.
//!
//! Coordinator wiring: daftarkan `get(...)` di `src/proxy.rs` dengan state
//! `SettingsStore` (lihat `super::super::SettingsStore`).

use axum::extract::{Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Redirect};

use crate::auth::dashboardSession;
use crate::auth::oidc;

use super::super::{SettingsStore, request_origin};

/// GET /api/auth/oidc/start
pub async fn get<S: SettingsStore>(
    State(store): State<S>,
    headers: HeaderMap,
    Query(_query): Query<std::collections::HashMap<String, String>>,
) -> impl IntoResponse {
    let origin = request_origin(&headers, "");
    let settings = match store.get_settings().await {
        Ok(s) => s,
        Err(_) => {
            return Redirect::to(&format!("{origin}/login?error=oidc_not_configured"))
                .into_response()
        }
    };
    let Some(config) = oidc::get_oidc_runtime_config(&settings) else {
        return Redirect::to(&format!("{origin}/login?error=oidc_not_configured"))
            .into_response();
    };

    let discovery = match oidc::fetch_oidc_discovery(&config.issuer_url).await {
        Ok(d) => d,
        Err(e) => {
            return Redirect::to(&format!(
                "{origin}/login?error={}",
                urlencoding_minimal(&e)
            ))
            .into_response()
        }
    };
    let authorization_endpoint = discovery
        .get("authorization_endpoint")
        .and_then(|v| v.as_str())
        .unwrap_or("");
    let state = oidc::create_oidc_state();
    let nonce = oidc::create_oidc_nonce();
    let (verifier, challenge) = oidc::create_pkce_pair();
    let redirect_uri = format!("{origin}/api/auth/oidc/callback");
    let auth_url = oidc::build_oidc_authorization_url(
        authorization_endpoint,
        &config.client_id,
        &redirect_uri,
        &config.scopes,
        &state,
        &nonce,
        &challenge,
    );

    let secure = dashboardSession::should_use_secure_cookie(&headers);
    let mut headers_out = HeaderMap::new();
    for (name, value) in [
        (oidc::OIDC_COOKIE_STATE, state.as_str()),
        (oidc::OIDC_COOKIE_NONCE, nonce.as_str()),
        (oidc::OIDC_COOKIE_VERIFIER, verifier.as_str()),
    ] {
        let cookie = dashboardSession::cookie_value(name, value, 10 * 60, secure);
        if let Ok(hv) = axum::http::HeaderValue::from_str(&cookie) {
            headers_out.append(axum::http::header::SET_COOKIE, hv);
        }
    }
    (
        StatusCode::FOUND,
        headers_out,
        Redirect::to(&auth_url),
    )
        .into_response()
}

fn urlencoding_minimal(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for &b in s.as_bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(b as char)
            }
            _ => out.push_str(&format!("%{:02X}", b)),
        }
    }
    out
}
