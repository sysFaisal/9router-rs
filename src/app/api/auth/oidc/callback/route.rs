//! Handler Axum port dari 9router `src/app/api/auth/oidc/callback/route.js`.
//! GET /api/auth/oidc/callback — tukar code, verifikasi id_token (TODO di
//! `crate::auth::oidc::verify_oidc_id_token`), pasang cookie sesi.
//!
//! Coordinator wiring: daftarkan `get(...)` di `src/proxy.rs`.

use axum::extract::{Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Redirect};
use serde_json::json;

use crate::auth::dashboardSession;
use crate::auth::oidc;

use super::super::{request_origin, SettingsStore};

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

fn clear_oidc_headers(headers_out: &mut HeaderMap) {
    for name in [
        oidc::OIDC_COOKIE_STATE,
        oidc::OIDC_COOKIE_NONCE,
        oidc::OIDC_COOKIE_VERIFIER,
    ] {
        let v = dashboardSession::clear_cookie_header_value(name);
        if let Ok(hv) = axum::http::HeaderValue::from_str(&v) {
            headers_out.append(axum::http::header::SET_COOKIE, hv);
        }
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

/// GET /api/auth/oidc/callback
pub async fn get<S: SettingsStore>(
    State(store): State<S>,
    headers: HeaderMap,
    Query(query): Query<std::collections::HashMap<String, String>>,
) -> impl IntoResponse {
    let origin = request_origin(&headers, "");
    if let Some(error) = query.get("error") {
        return Redirect::to(&format!(
            "{origin}/login?error={}",
            urlencoding_minimal(error)
        ))
        .into_response();
    }
    let code = query.get("code").cloned().unwrap_or_default();
    let state_param = query.get("state").cloned().unwrap_or_default();
    if code.is_empty() || state_param.is_empty() {
        return Redirect::to(&format!("{origin}/login?error=oidc_missing_code")).into_response();
    }

    let stored_state = cookie_value(&headers, oidc::OIDC_COOKIE_STATE).unwrap_or_default();
    let stored_nonce = cookie_value(&headers, oidc::OIDC_COOKIE_NONCE).unwrap_or_default();
    let code_verifier = cookie_value(&headers, oidc::OIDC_COOKIE_VERIFIER).unwrap_or_default();

    if stored_state.is_empty()
        || stored_nonce.is_empty()
        || code_verifier.is_empty()
        || stored_state != state_param
    {
        let mut out = HeaderMap::new();
        clear_oidc_headers(&mut out);
        return (
            StatusCode::FOUND,
            out,
            Redirect::to(&format!("{origin}/login?error=oidc_invalid_state")),
        )
            .into_response();
    }

    let settings = match store.get_settings().await {
        Ok(s) => s,
        Err(_) => {
            let mut out = HeaderMap::new();
            clear_oidc_headers(&mut out);
            return (
                StatusCode::FOUND,
                out,
                Redirect::to(&format!("{origin}/login?error=oidc_not_configured")),
            )
                .into_response();
        }
    };
    let Some(config) = oidc::get_oidc_runtime_config(&settings) else {
        let mut out = HeaderMap::new();
        clear_oidc_headers(&mut out);
        return (
            StatusCode::FOUND,
            out,
            Redirect::to(&format!("{origin}/login?error=oidc_not_configured")),
        )
            .into_response();
    };

    let discovery = match oidc::fetch_oidc_discovery(&config.issuer_url).await {
        Ok(d) => d,
        Err(e) => {
            let mut out = HeaderMap::new();
            clear_oidc_headers(&mut out);
            return (
                StatusCode::FOUND,
                out,
                Redirect::to(&format!("{origin}/login?error={}", urlencoding_minimal(&e))),
            )
                .into_response();
        }
    };
    let discovered_issuer = discovery
        .get("issuer")
        .and_then(|v| v.as_str())
        .unwrap_or(&config.issuer_url);
    let redirect_uri = format!("{origin}/api/auth/oidc/callback");
    let token_endpoint = discovery
        .get("token_endpoint")
        .and_then(|v| v.as_str())
        .unwrap_or("");
    let token_data = match oidc::exchange_oidc_code(
        token_endpoint,
        &config.client_id,
        &config.client_secret,
        &code,
        &redirect_uri,
        &code_verifier,
    )
    .await
    {
        Ok(d) => d,
        Err(e) => {
            let mut out = HeaderMap::new();
            clear_oidc_headers(&mut out);
            return (
                StatusCode::FOUND,
                out,
                Redirect::to(&format!("{origin}/login?error={}", urlencoding_minimal(&e))),
            )
                .into_response();
        }
    };

    let id_token = token_data
        .get("id_token")
        .and_then(|v| v.as_str())
        .unwrap_or("");
    if id_token.is_empty() {
        let mut out = HeaderMap::new();
        clear_oidc_headers(&mut out);
        return (
            StatusCode::FOUND,
            out,
            Redirect::to(&format!(
                "{origin}/login?error={}",
                urlencoding_minimal("OIDC provider did not return an id_token")
            )),
        )
            .into_response();
    }

    let jwks_uri = discovery
        .get("jwks_uri")
        .and_then(|v| v.as_str())
        .unwrap_or("");
    let payload = match oidc::verify_oidc_id_token(
        id_token,
        discovered_issuer,
        &config.client_id,
        jwks_uri,
        &stored_nonce,
    )
    .await
    {
        Ok(p) => p,
        Err(e) => {
            let mut out = HeaderMap::new();
            clear_oidc_headers(&mut out);
            return (
                StatusCode::FOUND,
                out,
                Redirect::to(&format!("{origin}/login?error={}", urlencoding_minimal(&e))),
            )
                .into_response();
        }
    };

    let mut claims = serde_json::Map::new();
    claims.insert("oidc".to_string(), json!(true));
    claims.insert(
        "oidcSub".to_string(),
        payload
            .get("sub")
            .cloned()
            .unwrap_or(serde_json::Value::Null),
    );
    let email = oidc::pick_oidc_email(&payload);
    claims.insert(
        "oidcEmail".to_string(),
        if email.is_empty() {
            serde_json::Value::Null
        } else {
            json!(email)
        },
    );
    claims.insert(
        "oidcName".to_string(),
        json!(oidc::pick_oidc_display_name(&payload)),
    );
    let token = dashboardSession::create_dashboard_auth_token(&claims);
    let cookie = dashboardSession::auth_cookie_header_value(&token, &headers);

    let mut out = HeaderMap::new();
    clear_oidc_headers(&mut out);
    if let Ok(hv) = axum::http::HeaderValue::from_str(&cookie) {
        out.append(axum::http::header::SET_COOKIE, hv);
    }
    (
        StatusCode::FOUND,
        out,
        Redirect::to(&format!("{origin}/dashboard")),
    )
        .into_response()
}
