//! Handler Axum port dari 9router `src/app/api/auth/saml/acs/route.js`.
//! POST /api/auth/saml/acs — TODO: validasi respons SAML belum terporting
//! (`crate::auth::saml::validate_saml_response` mengembalikan error);
//! handler meneruskannya ke redirect error + recordFail seperti path catch JS.
//!
//! Coordinator wiring: daftarkan `post(...)` di `src/proxy.rs`. Body form
//! `SAMLResponse` dibaca dari `Form` extractor Axum.

use axum::extract::{Form, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Redirect};
use serde::Deserialize;

use crate::auth::loginLimiter;
use crate::auth::saml;

use super::super::SettingsStore;

#[derive(Deserialize, Default)]
pub struct AcsForm {
    #[serde(rename = "SAMLResponse")]
    pub saml_response: Option<String>,
}

fn cookie_value(headers: &HeaderMap, name: &str) -> Option<String> {
    let raw = headers.get("cookie")?.to_str().ok()?;
    for part in raw.split(';') {
        let part = part.trim();
        if let Some((k, v)) = part.split_once('=') {
            if k.trim() == name {
                return Some(v.trim().to_string());
            }
        }
    }
    None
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

fn redirect_with_clear(origin: &str, path: &str) -> impl IntoResponse {
    let mut out = HeaderMap::new();
    let clear = crate::auth::dashboardSession::clear_cookie_header_value("saml_state");
    if let Ok(hv) = axum::http::HeaderValue::from_str(&clear) {
        out.append(axum::http::header::SET_COOKIE, hv);
    }
    (
        StatusCode::FOUND,
        out,
        Redirect::to(&format!("{origin}{path}")),
    )
}

/// POST /api/auth/saml/acs
pub async fn post<S: SettingsStore>(
    State(store): State<S>,
    headers: HeaderMap,
    Form(form): Form<AcsForm>,
) -> impl IntoResponse {
    let settings = match store.get_settings().await {
        Ok(s) => s,
        Err(_) => {
            return Redirect::to("/login?error=saml_not_configured").into_response()
        }
    };
    let origin = saml::get_saml_base_url(&headers, "", &settings);
    let ip = loginLimiter::get_client_ip(&headers);

    let lock = loginLimiter::check_lock(&ip);
    if lock.locked {
        let msg = format!("Too many failed attempts. Try again in {}s.", lock.retry_after);
        return redirect_with_clear(
            &origin,
            &format!("/login?error={}", urlencoding_minimal(&msg)),
        )
        .into_response();
    }

    let stored_request_id = cookie_value(&headers, "saml_state").unwrap_or_default();
    // Cookie saml_state selalu dibersihkan setelah percobaan (seperti asal).

    let saml_response = form.saml_response.clone().unwrap_or_default();
    if saml_response.is_empty() {
        loginLimiter::record_fail(&ip);
        return redirect_with_clear(&origin, "/login?error=saml_missing_response")
            .into_response();
    }
    if !saml::is_saml_configured(&settings) {
        loginLimiter::record_fail(&ip);
        return redirect_with_clear(&origin, "/login?error=saml_not_configured")
            .into_response();
    }

    match saml::validate_saml_response(&headers, "", &saml_response, &stored_request_id, &settings)
        .await
    {
        Ok(_profile) => {
            // TODO (follow-up): pasang cookie sesi dengan klaim saml dari
            // profile tervalidasi (pickSamlEmail/pickSamlDisplayName sudah
            // terporting di crate::auth::saml). Sampai validasi terisi,
            // cabang ini tidak terjangkau karena validate selalu Err.
            loginLimiter::record_success(&ip);
            redirect_with_clear(&origin, "/dashboard").into_response()
        }
        Err(e) => {
            loginLimiter::record_fail(&ip);
            redirect_with_clear(
                &origin,
                &format!("/login?error={}", urlencoding_minimal(&e)),
            )
            .into_response()
        }
    }
}
