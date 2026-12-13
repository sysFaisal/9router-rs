//! port dari 9router src/lib/oauth/providers/iflow.js
//!
//! Registry authorization_code; jaringan memakai `IFlowService`.
//! postExchange asal MEWAJIBKAN userInfo (apiKey wajib) — dipertahankan.

#![allow(non_snake_case)]

use ::anyhow::Result;

use crate::oauth::constants::oauth::{iflow_config, OAuthConfig};
use crate::oauth::services::iflow::IFlowService;

/// flowType provider asal.
pub const FLOW_TYPE: &str = "authorization_code";

/// config provider (IFLOW_CONFIG).
pub fn config() -> OAuthConfig { iflow_config() }

/// buildAuthUrl(config, redirectUri, state)
pub fn build_auth_url(_cfg: &OAuthConfig, redirect_uri: &str, state: &str) -> String {
    IFlowService::new().build_auth_url(redirect_uri, state)
}

/// exchangeToken(config, code, redirectUri)
pub async fn exchange_token(_cfg: &OAuthConfig, code: &str, redirect_uri: &str) -> Result<serde_json::Value> {
    IFlowService::new().exchange_code(code, redirect_uri).await
}

/// postExchange(tokens) — WAJIB berhasil: apiKey + email/phone wajib ada.
pub async fn post_exchange(tokens: &serde_json::Value) -> Result<serde_json::Value> {
    let access_token = tokens.get("access_token").and_then(|v| v.as_str()).unwrap_or("").to_string();
    let user_info = IFlowService::new().get_user_info(&access_token).await?;
    let api_key = user_info.get("apiKey").and_then(|v| v.as_str()).unwrap_or("").trim();
    if api_key.is_empty() {
        anyhow::bail!("Empty API key returned from iFlow");
    }
    let email = user_info.get("email").and_then(|v| v.as_str()).unwrap_or("").trim().to_string();
    let phone = user_info.get("phone").and_then(|v| v.as_str()).unwrap_or("").trim().to_string();
    if email.is_empty() && phone.is_empty() {
        anyhow::bail!("Missing account email/phone in user info");
    }
    Ok(serde_json::json!({ "userInfo": user_info }))
}

/// mapTokens(tokens, extra)
pub fn map_tokens(tokens: &serde_json::Value, extra: Option<&serde_json::Value>) -> serde_json::Value {
    let user_info = extra.and_then(|e| e.get("userInfo"));
    serde_json::json!({
        "accessToken": tokens.get("access_token").cloned().unwrap_or(serde_json::Value::Null),
        "refreshToken": tokens.get("refresh_token").cloned().unwrap_or(serde_json::Value::Null),
        "expiresIn": tokens.get("expires_in").cloned().unwrap_or(serde_json::Value::Null),
        "apiKey": user_info.and_then(|u| u.get("apiKey")).cloned().unwrap_or(serde_json::Value::Null),
        "email": user_info.and_then(|u| u.get("email")).cloned().or_else(|| user_info.and_then(|u| u.get("phone")).cloned()).unwrap_or(serde_json::Value::Null),
        "displayName": user_info.and_then(|u| u.get("nickname")).cloned().or_else(|| user_info.and_then(|u| u.get("name")).cloned()).unwrap_or(serde_json::Value::Null),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn auth_url_shape() {
        let url = build_auth_url(&config(), "http://localhost:1/cb", "st");
        assert!(url.contains("client_id=10009311001"), "{url}");
        assert!(url.contains("state=st"), "{url}");
    }
}
