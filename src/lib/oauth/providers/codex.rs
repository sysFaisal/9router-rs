//! port dari 9router src/lib/oauth/providers/codex.js
//!
//! Registry authorization_code_pkce (fixedPort 1455). URL authorize memakai
//! service `CodexService::build_codex_auth_url` (spasi %20); exchange form
//! memakai `OAuthService::exchange_code` dengan config codex.

#![allow(non_snake_case)]

use ::anyhow::Result;

use crate::oauth::constants::oauth::{codex_config, OAuthConfig};
use crate::oauth::providerHelpers::{extract_codex_account_info, extract_email_from_access_token};
use crate::oauth::services::codex::CodexService;
use crate::oauth::services::oauth::OAuthService;

/// flowType provider asal.
pub const FLOW_TYPE: &str = "authorization_code_pkce";

/// config provider (CODEX_CONFIG).
pub fn config() -> OAuthConfig { codex_config() }

/// fixedPort provider asal.
pub fn fixed_port() -> u16 { codex_config().fixedPort }

/// callbackPath provider asal.
pub fn callback_path() -> String { codex_config().callbackPath }

/// buildAuthUrl(config, redirectUri, state, codeChallenge)
pub fn build_auth_url(_cfg: &OAuthConfig, redirect_uri: &str, state: &str, code_challenge: &str) -> String {
    CodexService::new().build_codex_auth_url(redirect_uri, state, code_challenge)
}

/// exchangeToken(config, code, redirectUri, codeVerifier)
pub async fn exchange_token(cfg: &OAuthConfig, code: &str, redirect_uri: &str, code_verifier: &str) -> Result<serde_json::Value> {
    OAuthService::new(cfg.clone())
        .exchange_code(code, redirect_uri, code_verifier, "application/x-www-form-urlencoded")
        .await
}

/// mapTokens(tokens) — email dari id_token/access_token; lastRefreshAt ISO.
pub fn map_tokens(tokens: &serde_json::Value) -> serde_json::Value {
    let id_token = tokens.get("id_token").and_then(|v| v.as_str()).unwrap_or("");
    let access_token = tokens.get("access_token").and_then(|v| v.as_str()).unwrap_or("");
    let info = extract_codex_account_info(id_token);
    let email = info.email.clone().or_else(|| extract_email_from_access_token(access_token));
    let mut mapped = serde_json::json!({
        "accessToken": tokens.get("access_token").cloned().unwrap_or(serde_json::Value::Null),
        "refreshToken": tokens.get("refresh_token").cloned().unwrap_or(serde_json::Value::Null),
        "idToken": tokens.get("id_token").cloned().unwrap_or(serde_json::Value::Null),
        "expiresIn": tokens.get("expires_in").cloned().unwrap_or(serde_json::Value::Null),
        "lastRefreshAt": chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Millis, true),
    });
    if let Some(e) = email { mapped["email"] = serde_json::json!(e); }
    if info.chatgpt_account_id.is_some() || info.chatgpt_plan_type.is_some() {
        mapped["providerSpecificData"] = serde_json::json!({
            "chatgptAccountId": info.chatgpt_account_id.clone().map(serde_json::Value::String).unwrap_or(serde_json::Value::Null),
            "chatgptPlanType": info.chatgpt_plan_type.clone().map(serde_json::Value::String).unwrap_or(serde_json::Value::Null),
        });
    }
    mapped
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn auth_url_shape() {
        let url = build_auth_url(&config(), "http://localhost:1455/auth/callback", "st", "ch");
        assert!(url.contains("code_challenge=ch"), "{url}");
        assert!(url.contains("state=st"), "{url}");
        assert_eq!(fixed_port(), 1455);
    }
}
