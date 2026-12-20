//! Handler Axum port dari 9router `src/app/api/auth/status/route.js`.
//! GET /api/auth/status — shape JSON sama persis dengan asal (termasuk
//! fallback object pada error).

use axum::extract::State;
use axum::http::{HeaderMap, StatusCode};
use axum::response::IntoResponse;
use axum::Json;
use serde_json::json;

use crate::auth::dashboardSession;
use crate::auth::oidc;
use crate::auth::saml;

use super::super::SettingsStore;

fn fallback_body() -> serde_json::Value {
    json!({
        "requireLogin": true,
        "authMode": "password",
        "ssoType": "oidc",
        "oidcConfigured": false,
        "oidcLoginLabel": "Sign in with OIDC",
        "samlConfigured": false,
        "samlLoginLabel": "Sign in with SAML SSO",
        "hasPassword": false,
        "displayName": "Password user",
        "loginMethod": "Password",
        "authenticated": false,
        "oidcName": serde_json::Value::Null,
        "oidcEmail": serde_json::Value::Null,
        "oidcLogin": false,
        "samlName": serde_json::Value::Null,
        "samlEmail": serde_json::Value::Null,
        "samlLogin": false,
    })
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

/// GET /api/auth/status
pub async fn get<S: SettingsStore>(
    State(store): State<S>,
    headers: HeaderMap,
) -> impl IntoResponse {
    let settings = match store.get_settings().await {
        Ok(s) => s,
        Err(_) => return (StatusCode::OK, Json(fallback_body())).into_response(),
    };
    let token = cookie_value(&headers, dashboardSession::AUTH_TOKEN_COOKIE);
    let session = dashboardSession::get_dashboard_auth_session(token.as_deref());

    let require_login = settings
        .get("requireLogin")
        .and_then(|v| v.as_bool())
        .map(|b| b != false)
        .unwrap_or(true);
    let auth_mode = settings
        .get("authMode")
        .and_then(|v| v.as_str())
        .filter(|s| !s.is_empty())
        .unwrap_or("password")
        .to_string();
    let sso_type = settings
        .get("ssoType")
        .and_then(|v| v.as_str())
        .filter(|s| !s.is_empty())
        .unwrap_or("oidc")
        .to_string();

    let (oidc_name, oidc_email, saml_name, saml_email, is_oidc, is_saml) = match &session {
        Some(s) => (
            s.get_str("oidcName").unwrap_or("").trim().to_string(),
            s.get_str("oidcEmail").unwrap_or("").trim().to_string(),
            s.get_str("samlName").unwrap_or("").trim().to_string(),
            s.get_str("samlEmail").unwrap_or("").trim().to_string(),
            s.get_bool("oidc"),
            s.get_bool("saml"),
        ),
        None => (
            String::new(),
            String::new(),
            String::new(),
            String::new(),
            false,
            false,
        ),
    };

    let display_name = if !saml_name.is_empty() {
        saml_name.clone()
    } else if !saml_email.is_empty() {
        saml_email.clone()
    } else if !oidc_name.is_empty() {
        oidc_name.clone()
    } else if !oidc_email.is_empty() {
        oidc_email.clone()
    } else if is_saml {
        "SAML user".to_string()
    } else if is_oidc {
        "OIDC user".to_string()
    } else {
        "Password user".to_string()
    };

    let login_method = if is_saml {
        "SAML"
    } else if is_oidc {
        "OIDC"
    } else {
        "Password"
    };

    let oidc_label = settings
        .get("oidcLoginLabel")
        .and_then(|v| v.as_str())
        .map(|s| {
            let t = s.trim();
            if t.is_empty() {
                "Sign in with OIDC"
            } else {
                t
            }
        })
        .unwrap_or("Sign in with OIDC")
        .to_string();
    let saml_label = settings
        .get("samlLoginLabel")
        .and_then(|v| v.as_str())
        .map(|s| {
            let t = s.trim();
            if t.is_empty() {
                "Sign in with SAML SSO"
            } else {
                t
            }
        })
        .unwrap_or("Sign in with SAML SSO")
        .to_string();

    let body = json!({
        "requireLogin": require_login,
        "authMode": auth_mode,
        "ssoType": sso_type,
        "oidcConfigured": oidc::is_oidc_configured(&settings),
        "oidcLoginLabel": oidc_label,
        "samlConfigured": saml::is_saml_configured(&settings),
        "samlLoginLabel": saml_label,
        "hasPassword": settings.get("password").and_then(|v| v.as_str()).map(|s| !s.is_empty()).unwrap_or(false),
        "displayName": display_name,
        "loginMethod": login_method,
        "authenticated": session.is_some(),
        "oidcName": if oidc_name.is_empty() { serde_json::Value::Null } else { json!(oidc_name) },
        "oidcEmail": if oidc_email.is_empty() { serde_json::Value::Null } else { json!(oidc_email) },
        "oidcLogin": is_oidc,
        "samlName": if saml_name.is_empty() { serde_json::Value::Null } else { json!(saml_name) },
        "samlEmail": if saml_email.is_empty() { serde_json::Value::Null } else { json!(saml_email) },
        "samlLogin": is_saml,
    });
    (StatusCode::OK, Json(body)).into_response()
}
