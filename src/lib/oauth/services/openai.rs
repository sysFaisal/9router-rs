//! Port dari 9router `src/lib/oauth/services/openai.js` — OpenAIService.
//! OPENAI_CONFIG di registry asal kosong (provider `openai` tanpa blok oauth) —
//! perilaku dipertahankan: authorize/token URL kosong sampai registry dilengkapi.
//! ponytail: perbaiki di registry provider openai (worker E), bukan di sini.

#![allow(non_snake_case)]

use anyhow::{anyhow, Result};

use crate::oauth::constants::oauth::openai_config;
use crate::oauth::services::oauth::OAuthService;
use crate::oauth::services::types::{post_save_tokens, ServerCredentials};
use crate::oauth::services::http::{encode_query, post_form};
use crate::oauth::utils::ui::spinner;

#[derive(Debug, Clone)]
pub struct OpenAIService {
    pub base: OAuthService,
}

impl OpenAIService {
    pub fn new() -> Self { OpenAIService { base: OAuthService::new(openai_config()) } }

    /// buildOpenAIAuthUrl(redirectUri, state, codeChallenge)
    pub fn build_openai_auth_url(&self, redirect_uri: &str, state: &str, code_challenge: &str) -> String {
        let c = openai_config();
        let mut params: Vec<(&str, String)> = vec![
            ("client_id", c.clientId.clone()),
            ("response_type", "code".into()),
            ("redirect_uri", redirect_uri.to_string()),
            ("scope", c.scope.clone()),
            ("state", state.to_string()),
            ("code_challenge", code_challenge.to_string()),
            ("code_challenge_method", c.codeChallengeMethod.clone()),
        ];
        for (k, v) in &c.extraParams { params.push((k, v.clone())); }
        format!("{}?{}", c.authorizeUrl, encode_query(&params))
    }

    /// exchangeOpenAICode(code, redirectUri, codeVerifier)
    pub async fn exchange_openai_code(&self, code: &str, redirect_uri: &str, code_verifier: &str) -> Result<serde_json::Value> {
        let c = openai_config();
        post_form(&c.tokenUrl, &[
            ("grant_type", "authorization_code".into()),
            ("client_id", c.clientId.clone()),
            ("code", code.to_string()),
            ("redirect_uri", redirect_uri.to_string()),
            ("code_verifier", code_verifier.to_string()),
        ], &[])
        .await.map_err(|e| anyhow!("Token exchange failed: {}", e))
    }

    /// saveTokens(tokens)
    pub async fn save_tokens(&self, creds: &ServerCredentials, tokens: &serde_json::Value) -> Result<serde_json::Value> {
        post_save_tokens(creds, "openai", serde_json::json!({
            "accessToken": tokens.get("access_token"),
            "refreshToken": tokens.get("refresh_token"),
            "expiresIn": tokens.get("expires_in"),
            "idToken": tokens.get("id_token"),
            "scope": tokens.get("scope"),
        })).await
    }

    /// connect()
    pub async fn connect(&self, creds: ServerCredentials) -> Result<bool> {
        let mut spin = spinner("Starting OpenAI OAuth...").start(None);
        let this = self.clone();
        let res = async {
            spin.set_text("Starting local server...");
            let auth = self.base.authenticate("OpenAI", |uri, st, ch| this.build_openai_auth_url(uri, st, ch)).await?;
            spin.set_text("Exchanging code for tokens...");
            let tokens = self.exchange_openai_code(&auth.code, &auth.redirect_uri, &auth.code_verifier).await?;
            spin.set_text("Saving tokens to server...");
            self.save_tokens(&creds, &tokens).await?;
            Ok::<(), anyhow::Error>(())
        }.await;
        match res {
            Ok(()) => { spin.succeed("OpenAI connected successfully!"); Ok(true) }
            Err(e) => { spin.fail(&format!("Failed: {}", e)); Err(e) }
        }
    }
}

impl Default for OpenAIService { fn default() -> Self { Self::new() } }
