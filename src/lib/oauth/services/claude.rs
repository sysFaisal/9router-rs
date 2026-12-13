//! Port dari 9router `src/lib/oauth/services/claude.js` — ClaudeService extends OAuthService.
//! Mapping: buildClaudeAuthUrl→build_claude_auth_url, exchangeClaudeCode→exchange_claude_code.

#![allow(non_snake_case)]

use anyhow::{anyhow, Result};

use crate::oauth::constants::oauth::{claude_config, OAuthConfig};
use crate::oauth::services::oauth::OAuthService;
use crate::oauth::services::types::{post_save_tokens, ServerCredentials};
use crate::oauth::services::http::{encode_query, post_json_req};
use crate::oauth::utils::ui::spinner;

/// ClaudeService
#[derive(Debug, Clone)]
pub struct ClaudeService {
    pub base: OAuthService,
}

impl ClaudeService {
    pub fn new() -> Self { ClaudeService { base: OAuthService::new(claude_config()) } }

    /// buildClaudeAuthUrl(redirectUri, state, codeChallenge)
    pub fn build_claude_auth_url(&self, redirect_uri: &str, state: &str, code_challenge: &str) -> String {
        let c = claude_config();
        let params: Vec<(&str, String)> = vec![
            ("code", "true".into()),
            ("client_id", c.clientId.clone()),
            ("response_type", "code".into()),
            ("redirect_uri", redirect_uri.to_string()),
            ("scope", c.scopes.join(" ")),
            ("code_challenge", code_challenge.to_string()),
            ("code_challenge_method", c.codeChallengeMethod.clone()),
            ("state", state.to_string()),
        ];
        format!("{}?{}", c.authorizeUrl, encode_query(&params))
    }

    /// exchangeClaudeCode(code, redirectUri, codeVerifier, state) — JSON, code dapat berisi `#state`.
    pub async fn exchange_claude_code(
        &self, code: &str, redirect_uri: &str, code_verifier: &str, state: &str,
    ) -> Result<serde_json::Value> {
        let c = claude_config();
        let (auth_code, code_state) = match code.split_once('#') {
            Some((a, s)) => (a.to_string(), s.to_string()),
            None => (code.to_string(), String::new()),
        };
        let payload = serde_json::json!({
            "code": auth_code,
            "state": if code_state.is_empty() { state } else { &code_state },
            "grant_type": "authorization_code",
            "client_id": c.clientId,
            "redirect_uri": redirect_uri,
            "code_verifier": code_verifier,
        });
        post_json_req(&c.tokenUrl, &payload, &[])
            .await.map_err(|e| anyhow!("Token exchange failed: {}", e))
    }

    /// saveTokens(tokens) — ke server CLI. creds dari argumen (config/index.js asal hilang).
    pub async fn save_tokens(&self, creds: &ServerCredentials, tokens: &serde_json::Value) -> Result<serde_json::Value> {
        post_save_tokens(creds, "claude", serde_json::json!({
            "accessToken": tokens.get("access_token"),
            "refreshToken": tokens.get("refresh_token"),
            "expiresIn": tokens.get("expires_in"),
            "scope": tokens.get("scope"),
        })).await
    }

    /// connect() — flow penuh CLI (authenticate → exchange → save). Token tidak disimpan lokal.
    pub async fn connect(&self, creds: ServerCredentials) -> Result<bool> {
        let mut spin = spinner("Starting Claude OAuth...").start(None);
        let res = async {
            spin.set_text("Starting local server...");
            let this = self.clone();
            let auth = self.base.authenticate("Claude", |uri, st, ch| this.build_claude_auth_url(uri, st, ch)).await?;
            spin.set_text("Exchanging code for tokens...");
            let tokens = self.exchange_claude_code(&auth.code, &auth.redirect_uri, &auth.code_verifier, &auth.state).await?;
            spin.set_text("Saving tokens to server...");
            self.save_tokens(&creds, &tokens).await?;
            Ok::<(), anyhow::Error>(())
        }.await;
        match res {
            Ok(()) => { spin.succeed("Claude connected successfully!"); Ok(true) }
            Err(e) => { spin.fail(&format!("Failed: {}", e)); Err(e) }
        }
    }
}

impl Default for ClaudeService { fn default() -> Self { Self::new() } }

pub fn base_config() -> OAuthConfig { claude_config() }
