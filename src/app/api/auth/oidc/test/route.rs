//! Handler Axum port dari 9router `src/app/api/auth/oidc/test/route.js`.
//! POST /api/auth/oidc/test — uji discovery + probe client secret.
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
use crate::auth::oidc;

use super::super::{request_origin, SettingsStore};

#[derive(Deserialize, Default)]
pub struct OidcTestBody {
    #[serde(rename = "issuerUrl")]
    pub issuer_url: Option<String>,
    #[serde(rename = "clientId")]
    pub client_id: Option<String>,
    pub scopes: Option<String>,
    #[serde(rename = "clientSecret")]
    pub client_secret: Option<String>,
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

/// POST /api/auth/oidc/test
pub async fn post<S: SettingsStore>(
    State(store): State<S>,
    headers: HeaderMap,
    Json(body): Json<OidcTestBody>,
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

    let issuer_url = body
        .issuer_url
        .clone()
        .filter(|s| !s.trim().is_empty())
        .or_else(|| {
            settings
                .get("oidcIssuerUrl")
                .and_then(|v| v.as_str())
                .map(|s| s.to_string())
        })
        .unwrap_or_default()
        .trim()
        .to_string();
    let client_id = body
        .client_id
        .clone()
        .filter(|s| !s.trim().is_empty())
        .or_else(|| {
            settings
                .get("oidcClientId")
                .and_then(|v| v.as_str())
                .map(|s| s.to_string())
        })
        .unwrap_or_default()
        .trim()
        .to_string();
    let scopes = body
        .scopes
        .clone()
        .filter(|s| !s.trim().is_empty())
        .or_else(|| {
            settings
                .get("oidcScopes")
                .and_then(|v| v.as_str())
                .map(|s| s.to_string())
        })
        .unwrap_or_else(|| "openid profile email".to_string());
    let scopes = if scopes.trim().is_empty() {
        "openid profile email".to_string()
    } else {
        scopes.trim().to_string()
    };
    // JS: hasOwnProperty(clientSecret) ? body.clientSecret : settings.oidcClientSecret
    let client_secret = match &body.client_secret {
        Some(s) => s.trim().to_string(),
        None => settings
            .get("oidcClientSecret")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .trim()
            .to_string(),
    };

    if issuer_url.is_empty() {
        return (
            StatusCode::BAD_REQUEST,
            Json(json!({ "error": "Issuer URL is required" })),
        )
            .into_response();
    }
    if client_id.is_empty() {
        return (
            StatusCode::BAD_REQUEST,
            Json(json!({ "error": "Client ID is required" })),
        )
            .into_response();
    }

    let discovery = match oidc::fetch_oidc_discovery(&issuer_url).await {
        Ok(d) => d,
        Err(e) => {
            return (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(json!({ "error": e })),
            )
                .into_response()
        }
    };
    let origin = request_origin(&headers, "");
    let redirect_uri = format!("{origin}/api/auth/oidc/callback");
    let token_endpoint = discovery
        .get("token_endpoint")
        .and_then(|v| v.as_str())
        .unwrap_or("");
    let probe =
        oidc::probe_oidc_client_secret(token_endpoint, &client_id, &client_secret, &redirect_uri)
            .await;

    let authorization_endpoint = discovery
        .get("authorization_endpoint")
        .and_then(|v| v.as_str())
        .unwrap_or("");
    let jwks_uri = discovery
        .get("jwks_uri")
        .and_then(|v| v.as_str())
        .unwrap_or("");

    if probe.tested && probe.valid == Some(false) {
        return (
            StatusCode::OK,
            Json(json!({
                "ok": false,
                "discoveryOk": true,
                "clientSecretTested": true,
                "clientSecretValid": false,
                "issuerUrl": issuer_url,
                "clientId": client_id,
                "scopes": scopes,
                "redirectUri": redirect_uri,
                "authorizationEndpoint": authorization_endpoint,
                "tokenEndpoint": token_endpoint,
                "jwksUri": jwks_uri,
                "error": format!("Discovery loaded, but the client secret is not valid: {}", probe.message),
            })),
        )
            .into_response();
    }

    (
        StatusCode::OK,
        Json(json!({
            "ok": true,
            "discoveryOk": true,
            "clientSecretTested": probe.tested,
            "clientSecretValid": probe.valid,
            "issuerUrl": issuer_url,
            "clientId": client_id,
            "scopes": scopes,
            "redirectUri": redirect_uri,
            "authorizationEndpoint": authorization_endpoint,
            "tokenEndpoint": token_endpoint,
            "jwksUri": jwks_uri,
            "message": probe.message,
        })),
    )
        .into_response()
}
