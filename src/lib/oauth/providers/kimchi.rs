//! port dari 9router src/lib/oauth/providers/kimchi.js
//!
//! flowType browser_token: token datang langsung dari URL callback portal
//! Kimchi; exchangeToken memvalidasi ke validationUrl lalu fetch userInfo.
//! Service `KimchiService` (services/kimchi.rs) dipakai untuk validasi profil.

#![allow(non_snake_case)]

use ::anyhow::Result;

fn s_field(v: &serde_json::Value, k: &str) -> String { v.get(k).and_then(|x| x.as_str()).unwrap_or("").to_string() }
fn opt_s(v: &serde_json::Value, k: &str) -> Option<String> { let s = v.get(k).and_then(|x| x.as_str())?; if s.trim().is_empty() { None } else { Some(s.to_string()) } }
fn n_field(v: &serde_json::Value, k: &str) -> Option<i64> { v.get(k).and_then(|x| x.as_i64()) }
fn clone_or_null(v: &serde_json::Value, k: &str) -> serde_json::Value { v.get(k).cloned().unwrap_or(serde_json::Value::Null) }
async fn fetch_json_text(resp: reqwest::Response) -> (bool, u16, serde_json::Value, String) {
    let ok = resp.status().is_success(); let status = resp.status().as_u16();
    let text = resp.text().await.unwrap_or_default();
    let json = serde_json::from_str::<serde_json::Value>(&text).unwrap_or(serde_json::Value::Null);
    (ok, status, json, text)
}

use crate::oauth::constants::oauth::{kimchi_config, OAuthConfig};
use crate::oauth::services::http::encode_query;
use crate::oauth::services::kimchi::KimchiService;

/// flowType provider asal.
pub const FLOW_TYPE: &str = "browser_token";

/// config provider (KIMCHI_CONFIG).
pub fn config() -> OAuthConfig { kimchi_config() }

/// buildAuthUrl(config, redirectUri, state)
pub fn build_auth_url(cfg: &OAuthConfig, redirect_uri: &str, state: &str) -> String {
    let base = if cfg.webAppUrl.is_empty() { "https://app.kimchi.dev".to_string() } else { cfg.webAppUrl.trim_end_matches('/').to_string() };
    format!("{}/cli-auth?{}", base, encode_query(&[("callback", redirect_uri.to_string()), ("state", state.to_string())]))
}

/// exchangeToken(config, token) — token adalah access token mentah dari callback.
pub async fn exchange_token(cfg: &OAuthConfig, token: &str) -> Result<serde_json::Value> {
    let access_token = token.trim().to_string();
    if access_token.is_empty() { anyhow::bail!("Missing Kimchi token"); }
    let validation_url = if cfg.validationUrl.is_empty() {
        "https://api.cast.ai/v1/llm/openai/supported-providers".to_string()
    } else { cfg.validationUrl.clone() };
    let resp = reqwest::Client::new().get(&validation_url)
        .header("Accept", "application/json")
        .header("Authorization", format!("Bearer {}", access_token))
        .send().await?;
    if !resp.status().is_success() {
        anyhow::bail!("Kimchi token validation failed: {}", resp.status().as_u16());
    }
    // userInfo best-effort via service ({} bila gagal).
    let user_info = if cfg.userInfoUrl.is_empty() {
        serde_json::json!({})
    } else {
        KimchiService::new().fetch_profile(&access_token).await
    };
    Ok(serde_json::json!({
        "access_token": access_token,
        "token_type": "Bearer",
        "_kimchiUser": user_info,
    }))
}

/// mapTokens(tokens)
pub fn map_tokens(tokens: &serde_json::Value) -> serde_json::Value {
    let user = tokens.get("_kimchiUser").cloned().unwrap_or(serde_json::json!({}));
    let user_id = user.get("id").map(|v| match v {
        serde_json::Value::String(s) => s.clone(),
        other => other.to_string(),
    }).unwrap_or_default();
    let username = s_field(&user, "username");
    let email_raw = s_field(&user, "email");
    let email = if !email_raw.is_empty() {
        serde_json::json!(email_raw)
    } else if !user_id.is_empty() {
        serde_json::json!(format!("kimchi-user-{}", user_id))
    } else {
        serde_json::Value::Null
    };
    let display = {
        let n = s_field(&user, "name");
        if !n.is_empty() { serde_json::json!(n) } else if !username.is_empty() { serde_json::json!(username.clone()) } else { serde_json::Value::Null }
    };
    serde_json::json!({
        "accessToken": clone_or_null(tokens, "access_token"),
        "refreshToken": serde_json::Value::Null,
        "email": email,
        "displayName": display,
        "providerSpecificData": {
            "authMethod": "browser_token",
            "userId": user_id,
            "username": username,
        },
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn auth_url_shape() {
        let u = build_auth_url(&config(), "http://localhost:1/callback", "st");
        assert!(u.contains("/cli-auth?"), "{u}");
        assert!(u.contains("state=st"), "{u}");
    }
}
