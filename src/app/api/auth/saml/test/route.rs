//! Handler Axum port dari 9router `src/app/api/auth/saml/test/route.js`.
//! POST /api/auth/saml/test — validasi bentuk konfigurasi SAML.
//! Auth: settings.requireLogin=false ATAU JWT valid (sama seperti asal).
//!
//! Coordinator wiring: daftarkan `post(...)` di `src/proxy.rs`.

use axum::extract::State;
use axum::http::{HeaderMap, StatusCode};
use axum::response::IntoResponse;
use axum::Json;
use serde::Deserialize;
use serde_json::json;

use crate::auth::dashboardSession;
use crate::auth::saml;

use super::super::{request_origin, SettingsStore};

#[derive(Deserialize, Default)]
pub struct SamlTestBody {
    #[serde(rename = "samlEntryPoint")]
    pub saml_entry_point: Option<String>,
    #[serde(rename = "samlIssuer")]
    pub saml_issuer: Option<String>,
    #[serde(rename = "samlCert")]
    pub saml_cert: Option<String>,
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

/// POST /api/auth/saml/test
pub async fn post<S: SettingsStore>(
    State(store): State<S>,
    headers: HeaderMap,
    Json(body): Json<SamlTestBody>,
) -> impl IntoResponse {
    let settings = match store.get_settings().await {
        Ok(s) => s,
        Err(e) => {
            return (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(json!({ "error": e })),
            )
                .into_response()
        }
    };
    let require_login = settings
        .get("requireLogin")
        .and_then(|v| v.as_bool())
        .unwrap_or(true);
    if require_login {
        let token = cookie_value(&headers, dashboardSession::AUTH_TOKEN_COOKIE);
        if !dashboardSession::verify_dashboard_auth_token(token.as_deref()) {
            return (
                StatusCode::UNAUTHORIZED,
                Json(json!({ "error": "Unauthorized" })),
            )
                .into_response();
        }
    }

    let saml_entry_point = body
        .saml_entry_point
        .clone()
        .filter(|s| !s.trim().is_empty())
        .or_else(|| {
            settings
                .get("samlEntryPoint")
                .and_then(|v| v.as_str())
                .map(|s| s.to_string())
        })
        .unwrap_or_default()
        .trim()
        .to_string();
    let saml_issuer = body
        .saml_issuer
        .clone()
        .filter(|s| !s.trim().is_empty())
        .or_else(|| {
            settings
                .get("samlIssuer")
                .and_then(|v| v.as_str())
                .map(|s| s.to_string())
        })
        .unwrap_or_else(|| "urn:9router:sp".to_string());
    let saml_issuer = if saml_issuer.trim().is_empty() {
        "urn:9router:sp".to_string()
    } else {
        saml_issuer.trim().to_string()
    };
    // JS: hasOwnProperty(samlCert) ? body.samlCert : settings.samlCert
    let saml_cert = match &body.saml_cert {
        Some(s) => s.trim().to_string(),
        None => settings
            .get("samlCert")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .trim()
            .to_string(),
    };

    if saml_entry_point.is_empty() {
        return (
            StatusCode::BAD_REQUEST,
            Json(json!({ "error": "Single Sign-On Service URL (samlEntryPoint) is required" })),
        )
            .into_response();
    }
    // new URL(samlEntryPoint) — harus URL valid (punya skema).
    let has_scheme = saml_entry_point.contains("://")
        && saml_entry_point
            .split("://")
            .next()
            .map(|s| !s.is_empty())
            .unwrap_or(false);
    if !has_scheme {
        return (
            StatusCode::BAD_REQUEST,
            Json(json!({ "error": "Single Sign-On Service URL must be a valid URL" })),
        )
            .into_response();
    }
    if saml_issuer.is_empty() {
        return (
            StatusCode::BAD_REQUEST,
            Json(json!({ "error": "SP Entity ID / Issuer (samlIssuer) is required" })),
        )
            .into_response();
    }
    if saml_cert.is_empty() {
        return (
            StatusCode::BAD_REQUEST,
            Json(json!({ "error": "IdP X.509 Certificate (samlCert) is required" })),
        )
            .into_response();
    }
    let formatted_cert = saml::format_x509_certificate(&saml_cert);
    if formatted_cert.is_empty() {
        return (
            StatusCode::BAD_REQUEST,
            Json(json!({ "error": "Invalid IdP X.509 Certificate format" })),
        )
            .into_response();
    }

    let origin = request_origin(&headers, "");
    let acs_url = format!("{origin}/api/auth/saml/acs");
    let metadata_url = format!("{origin}/api/auth/saml/metadata");

    (
        StatusCode::OK,
        Json(json!({
            "ok": true,
            "samlEntryPoint": saml_entry_point,
            "samlIssuer": saml_issuer,
            "certValid": true,
            "acsUrl": acs_url,
            "metadataUrl": metadata_url,
            "message": "SAML 2.0 configuration verified successfully.",
        })),
    )
        .into_response()
}
