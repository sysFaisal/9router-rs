//! port dari 9router src/lib/oauth/providers/claude.js
//!
//! Registry authorization_code_pkce; jaringan memakai `ClaudeService`.

#![allow(non_snake_case)]

use ::anyhow::Result;

use crate::oauth::constants::oauth::{claude_config, OAuthConfig};
use crate::oauth::services::claude::ClaudeService;

/// flowType provider asal.
pub const FLOW_TYPE: &str = "authorization_code_pkce";

/// config provider (CLAUDE_CONFIG).
pub fn config() -> OAuthConfig { claude_config() }

/// buildAuthUrl(config, redirectUri, state, codeChallenge)
pub fn build_auth_url(_cfg: &OAuthConfig, redirect_uri: &str, state: &str, code_challenge: &str) -> String {
    ClaudeService::new().build_claude_auth_url(redirect_uri, state, code_challenge)
}

/// exchangeToken(config, code, redirectUri, codeVerifier, state)
pub async fn exchange_token(_cfg: &OAuthConfig, code: &str, redirect_uri: &str, code_verifier: &str, state: &str) -> Result<serde_json::Value> {
    ClaudeService::new().exchange_claude_code(code, redirect_uri, code_verifier, state).await
}

/// mapTokens(tokens)
pub fn map_tokens(tokens: &serde_json::Value) -> serde_json::Value {
    serde_json::json!({
        "accessToken": tokens.get("access_token").cloned().unwrap_or(serde_json::Value::Null),
        "refreshToken": tokens.get("refresh_token").cloned().unwrap_or(serde_json::Value::Null),
        "expiresIn": tokens.get("expires_in").cloned().unwrap_or(serde_json::Value::Null),
        "scope": tokens.get("scope").cloned().unwrap_or(serde_json::Value::Null),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn auth_url_has_code_true_and_challenge() {
        let url = build_auth_url(&config(), "http://localhost:1/cb", "st", "ch");
        assert!(url.contains("code=true"), "{url}");
        assert!(url.contains("code_challenge=ch"), "{url}");
        assert!(url.contains("state=st"), "{url}");
    }
}
