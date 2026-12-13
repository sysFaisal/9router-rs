//! Port dari 9router `src/lib/oauth/services/codex.js` — CodexService.
//! Mapping: buildCodexAuthUrl→build_codex_auth_url (spasi %20 via encodeURIComponent manual).

#![allow(non_snake_case)]

use anyhow::{anyhow, Result};

use crate::oauth::constants::oauth::codex_config;
use crate::oauth::services::oauth::OAuthService;
use crate::oauth::services::types::{post_save_tokens, ServerCredentials};
use crate::oauth::services::http::encode_query;
use crate::oauth::utils::pkce::generate_pkce;
use crate::oauth::utils::server::{start_local_server, wait_for_callback};
use crate::oauth::utils::ui::spinner;
use crate::oauth::constants::oauth::OAUTH_TIMEOUT;

#[derive(Debug, Clone)]
pub struct CodexService {
    pub base: OAuthService,
}

impl CodexService {
    pub fn new() -> Self { CodexService { base: OAuthService::new(codex_config()) } }

    /// buildCodexAuthUrl(redirectUri, state, codeChallenge) — urutan param sama seperti asal.
    pub fn build_codex_auth_url(&self, redirect_uri: &str, state: &str, code_challenge: &str) -> String {
        let c = codex_config();
        let mut params: Vec<(&str, String)> = vec![
            ("response_type", "code".into()),
            ("client_id", c.clientId.clone()),
            ("redirect_uri", redirect_uri.to_string()),
            ("scope", c.scope.clone()),
            ("code_challenge", code_challenge.to_string()),
            ("code_challenge_method", c.codeChallengeMethod.clone()),
        ];
        for (k, v) in &c.extraParams { params.push((k, v.clone())); }
        params.push(("state", state.to_string()));
        format!("{}?{}", c.authorizeUrl, encode_query(&params))
    }

    /// saveTokens(tokens) — + lastRefreshAt (now ISO) seperti asal.
    pub async fn save_tokens(&self, creds: &ServerCredentials, tokens: &serde_json::Value) -> Result<serde_json::Value> {
        post_save_tokens(creds, "codex", serde_json::json!({
            "accessToken": tokens.get("access_token"),
            "refreshToken": tokens.get("refresh_token"),
            "expiresIn": tokens.get("expires_in"),
            "lastRefreshAt": chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Millis, true),
        })).await
    }

    /// connect() — server lokal fixedPort (1455), callback /auth/callback.
    pub async fn connect(&self, creds: ServerCredentials) -> Result<bool> {
        let mut spin = spinner("Starting Codex OAuth...").start(None);
        let res: Result<bool> = async {
            spin.set_text("Starting local server...");
            let c = codex_config();
            let (handle, rx) = start_local_server(Some(c.fixedPort)).await?;
            let redirect_uri = format!("http://localhost:{}/auth/callback", handle.port);
            spin.succeed(&format!("Local server started on port {}", handle.port));
            let pkce = generate_pkce(32);
            let auth_url = self.build_codex_auth_url(&redirect_uri, &pkce.state, &pkce.code_challenge);
            println!("\nOpening browser for OpenAI authentication...");
            println!("If browser doesn't open, visit:\n{}\n", auth_url);
            spin.set_text("Waiting for OpenAI authorization...");
            let params = wait_for_callback(rx, OAUTH_TIMEOUT as u64).await
                .map_err(|_| anyhow!("Authentication timeout (5 minutes)"))?;
            handle.close();
            if let Some(e) = params.get("error") {
                anyhow::bail!("{}", params.get("error_description").cloned().unwrap_or_else(|| e.clone()));
            }
            let code = params.get("code").cloned()
                .ok_or_else(|| anyhow!("No authorization code received"))?;
            spin.set_text("Exchanging code for tokens...");
            let tokens = self.base.exchange_code(&code, &redirect_uri, &pkce.code_verifier,
                "application/x-www-form-urlencoded").await?;
            spin.set_text("Saving tokens to server...");
            self.save_tokens(&creds, &tokens).await?;
            Ok(true)
        }.await;
        match res {
            Ok(b) => { spin.succeed("Codex connected successfully!"); Ok(b) }
            Err(e) => { spin.fail(&format!("Failed: {}", e)); Err(e) }
        }
    }
}

impl Default for CodexService { fn default() -> Self { Self::new() } }
