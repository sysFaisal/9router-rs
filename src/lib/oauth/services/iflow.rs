//! Port dari 9router `src/lib/oauth/services/iflow.js` — IFlowService.
//! Mapping: buildAuthUrl→build_auth_url, exchangeCode→exchange_code (Basic auth),
//! getUserInfo→get_user_info, saveTokens→save_tokens.

#![allow(non_snake_case)]

use anyhow::{anyhow, Result};

use crate::oauth::constants::oauth::iflow_config;
use crate::oauth::services::types::{post_save_tokens, ServerCredentials};
use crate::oauth::services::http::{base64_std, encode_query, get_json, post_form, url_encode_component};
use crate::oauth::utils::pkce::generate_state;
use crate::oauth::utils::server::{start_local_server, wait_for_callback};
use crate::oauth::utils::ui::spinner;
use crate::oauth::constants::oauth::OAUTH_TIMEOUT;

#[derive(Debug, Clone)]
pub struct IFlowService;

impl IFlowService {
    pub fn new() -> Self { IFlowService }

    /// buildAuthUrl(redirectUri, state) — loginMethod/type dari extraParams config.
    pub fn build_auth_url(&self, redirect_uri: &str, state: &str) -> String {
        let c = iflow_config();
        let get_extra = |k: &str| c.extraParams.iter().find(|(ek, _)| ek == k).map(|(_, v)| v.clone()).unwrap_or_default();
        let params: Vec<(&str, String)> = vec![
            ("loginMethod", get_extra("loginMethod")),
            ("type", get_extra("type")),
            ("redirect", redirect_uri.to_string()),
            ("state", state.to_string()),
            ("client_id", c.clientId.clone()),
        ];
        format!("{}?{}", c.authorizeUrl, encode_query(&params))
    }

    /// exchangeCode(code, redirectUri) — Basic auth header.
    pub async fn exchange_code(&self, code: &str, redirect_uri: &str) -> Result<serde_json::Value> {
        let c = iflow_config();
        let basic = base64_std(format!("{}:{}", c.clientId, c.clientSecret).as_bytes());
        post_form(&c.tokenUrl, &[
            ("grant_type", "authorization_code".into()),
            ("code", code.to_string()),
            ("redirect_uri", redirect_uri.to_string()),
            ("client_id", c.clientId.clone()),
            ("client_secret", c.clientSecret.clone()),
        ], &[("Authorization", format!("Basic {}", basic))])
        .await.map_err(|e| anyhow!("Token exchange failed: {}", e))
    }

    /// getUserInfo(accessToken) — {success, data} envelope.
    pub async fn get_user_info(&self, access_token: &str) -> Result<serde_json::Value> {
        let c = iflow_config();
        let url = format!("{}?accessToken={}", c.userInfoUrl, url_encode_component(access_token));
        let result = get_json(&url, &[])
            .await.map_err(|e| anyhow!("Failed to get user info: {}", e))?;
        if result.get("success").and_then(|v| v.as_bool()) != Some(true) {
            anyhow::bail!("Failed to get user info");
        }
        Ok(result.get("data").cloned().unwrap_or(serde_json::Value::Null))
    }

    /// saveTokens(tokens, userInfo)
    pub async fn save_tokens(
        &self, creds: &ServerCredentials, tokens: &serde_json::Value, user_info: &serde_json::Value,
    ) -> Result<serde_json::Value> {
        post_save_tokens(creds, "iflow", serde_json::json!({
            "accessToken": tokens.get("access_token"),
            "refreshToken": tokens.get("refresh_token"),
            "expiresIn": tokens.get("expires_in"),
            "apiKey": user_info.get("apiKey"),
            "email": user_info.get("email").or_else(|| user_info.get("phone")),
        })).await
    }

    /// connect()
    pub async fn connect(&self, creds: ServerCredentials) -> Result<bool> {
        let mut spin = spinner("Starting iFlow OAuth...").start(None);
        let res: Result<bool> = async {
            spin.set_text("Starting local server...");
            let (handle, rx) = start_local_server(None).await?;
            let redirect_uri = format!("http://localhost:{}/callback", handle.port);
            spin.succeed(&format!("Local server started on port {}", handle.port));
            let state = generate_state();
            let auth_url = self.build_auth_url(&redirect_uri, &state);
            println!("\nOpening browser for iFlow authentication...");
            println!("If browser doesn't open, visit:\n{}\n", auth_url);
            spin.set_text("Waiting for iFlow authorization...");
            let params = wait_for_callback(rx, OAUTH_TIMEOUT as u64).await
                .map_err(|_| anyhow!("Authentication timeout (5 minutes)"))?;
            handle.close();
            if let Some(e) = params.get("error") {
                anyhow::bail!("{}", params.get("error_description").cloned().unwrap_or_else(|| e.clone()));
            }
            let code = params.get("code").cloned()
                .ok_or_else(|| anyhow!("No authorization code received"))?;
            spin.set_text("Exchanging code for tokens...");
            let tokens = self.exchange_code(&code, &redirect_uri).await?;
            let at = tokens.get("access_token").and_then(|v| v.as_str()).unwrap_or_default().to_string();
            spin.set_text("Fetching user info...");
            let user_info = self.get_user_info(&at).await?;
            spin.set_text("Saving tokens to server...");
            self.save_tokens(&creds, &tokens, &user_info).await?;
            spin.succeed(&format!("iFlow connected successfully! ({})",
                user_info.get("email").or_else(|| user_info.get("phone")).and_then(|v| v.as_str()).unwrap_or("")));
            Ok(true)
        }.await;
        if let Err(e) = &res { spin.fail(&format!("Failed: {}", e)); }
        res
    }
}

impl Default for IFlowService { fn default() -> Self { Self::new() } }
