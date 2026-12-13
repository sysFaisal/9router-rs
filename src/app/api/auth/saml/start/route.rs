//! Handler Axum port dari 9router `src/app/api/auth/saml/start/route.js`.
//! GET /api/auth/saml/start — TODO: AuthnRequest belum terporting
//! (`crate::auth::saml::build_saml_authorize_url` mengembalikan error),
//! handler ini meneruskannya ke redirect error seperti path catch JS.
//!
//! Coordinator wiring: daftarkan `get(...)` di `src/proxy.rs`.

use axum::extract::State;
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Redirect};

use crate::auth::dashboardSession;
use crate::auth::saml;

use super::super::SettingsStore;

/// GET /api/auth/saml/start
pub async fn get<S: SettingsStore>(
    State(store): State<S>,
    headers: HeaderMap,
) -> impl IntoResponse {
    let settings = match store.get_settings().await {
        Ok(s) => s,
        Err(_) => {
            return Redirect::to("/login?error=saml_not_configured").into_response()
        }
    };
    let origin = saml::get_saml_base_url(&headers, "", &settings);
    if !saml::is_saml_configured(&settings) {
        return Redirect::to(&format!("{origin}/login?error=saml_not_configured"))
            .into_response();
    }
    match saml::build_saml_authorize_url(&headers, "", &settings).await {
        Ok((authorize_url, request_id)) => {
            let secure = dashboardSession::should_use_secure_cookie(&headers);
            let cookie = dashboardSession::cookie_value(
                "saml_state",
                &request_id,
                10 * 60,
                secure,
            );
            let mut out = HeaderMap::new();
            if let Ok(hv) = axum::http::HeaderValue::from_str(&cookie) {
                out.insert(axum::http::header::SET_COOKIE, hv);
            }
            (StatusCode::FOUND, out, Redirect::to(&authorize_url)).into_response()
        }
        Err(e) => Redirect::to(&format!(
            "{origin}/login?error={}",
            urlencoding_minimal(&e)
        ))
        .into_response(),
    }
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
