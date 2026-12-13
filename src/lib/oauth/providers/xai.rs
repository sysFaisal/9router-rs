//! port dari 9router src/lib/oauth/providers/xai.js
//!
//! Registry authorization_code_pkce (fixedPort 56121). Discovery endpoint
//! memakai `services::xai::discover_endpoints` (cache + validasi https/host
//! x.ai). `prepareConfig` asal menimpa authorizeUrl/tokenUrl dari discovery.

#![allow(non_snake_case)]

use ::anyhow::Result;

use crate::oauth::constants::xai::xai_config;
use crate::oauth::providerHelpers::decode_xai_id_token_email;
use crate::oauth::services::xai::{discover_endpoints, XaiService};

/// flowType provider asal.
pub const FLOW_TYPE: &str = "authorization_code_pkce";

/// fixedPort provider asal (XAI_CONFIG.loopbackPort).
pub fn fixed_port() -> u16 { xai_config().loopbackPort }

/// callbackPath provider asal.
pub fn callback_path() -> String { xai_config().callbackPath.clone() }

/// pkceVerifierBytes provider asal.
pub fn pkce_verifier_bytes() -> usize { xai_config().pkceVerifierBytes }

/// config provider (XAI_CONFIG, constants/xai.rs).
pub fn config() -> crate::oauth::constants::xai::XaiConfig { xai_config() }

/// prepareConfig(config) — discovery menimpa authorizeUrl/tokenUrl.
pub async fn prepare_config() -> Result<crate::oauth::constants::xai::XaiConfig> {
    let (authorize_url, token_url) = discover_endpoints().await;
    let mut cfg = xai_config();
    cfg.authorizeUrl = authorize_url;
    cfg.tokenUrl = token_url;
    Ok(cfg)
}

/// buildAuthUrl(config, redirectUri, state, codeChallenge)
pub fn build_auth_url(cfg_authorize_url: &str, redirect_uri: &str, state: &str, code_challenge: &str) -> String {
    XaiService::new().build_xai_auth_url(redirect_uri, state, code_challenge, cfg_authorize_url)
}

/// exchangeToken(config, code, redirectUri, codeVerifier)
pub async fn exchange_token(token_url: &str, code: &str, redirect_uri: &str, code_verifier: &str) -> Result<serde_json::Value> {
    XaiService::new().exchange_xai_code(token_url, code, redirect_uri, code_verifier).await
}

/// mapTokens(tokens)
pub fn map_tokens(tokens: &serde_json::Value) -> serde_json::Value {
    let mut mapped = serde_json::json!({
        "accessToken": tokens.get("access_token").cloned().unwrap_or(serde_json::Value::Null),
        "refreshToken": tokens.get("refresh_token").cloned().unwrap_or(serde_json::Value::Null),
        "expiresIn": tokens.get("expires_in").cloned().unwrap_or(serde_json::Value::Null),
        "scope": tokens.get("scope").cloned().unwrap_or(serde_json::Value::Null),
    });
    let id_token = tokens.get("id_token").and_then(|v| v.as_str()).unwrap_or("");
    if let Some(email) = decode_xai_id_token_email(id_token) {
        mapped["email"] = serde_json::json!(email);
    }
    if !id_token.is_empty() {
        mapped["providerSpecificData"] = serde_json::json!({ "idToken": tokens.get("id_token").cloned().unwrap_or(serde_json::Value::Null) });
    }
    mapped
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn build_auth_url_contains_pkce_fields() {
        let cfg = config();
        let url = build_auth_url(&cfg.authorizeUrl, "http://127.0.0.1:56121/callback", "st", "ch");
        assert!(url.contains("code_challenge=ch"), "{url}");
        assert!(url.contains("nonce="), "{url}");
        assert!(url.contains("plan=generic"), "{url}");
        assert_eq!(fixed_port(), 56121);
    }
}
