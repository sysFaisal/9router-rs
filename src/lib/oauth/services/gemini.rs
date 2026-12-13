//! Port dari 9router `src/lib/oauth/services/gemini.js` — GeminiCLIService.
//! Mapping: buildAuthUrl→build_auth_url, exchangeCode→exchange_code,
//! fetchProjectId→fetch_project_id, getUserInfo→get_user_info, saveTokens→save_tokens.

#![allow(non_snake_case)]

use anyhow::{anyhow, Result};

use crate::oauth::constants::oauth::{gemini_config, get_oauth_client_metadata};
use crate::oauth::services::types::{post_save_tokens, ServerCredentials};
use crate::oauth::services::http::{encode_query, get_json, post_form, post_json_req};
use crate::oauth::utils::pkce::generate_state;
use crate::oauth::utils::server::{start_local_server, wait_for_callback};
use crate::oauth::utils::ui::spinner;
use crate::oauth::constants::oauth::OAUTH_TIMEOUT;

#[derive(Debug, Clone)]
pub struct GeminiCliService;

impl GeminiCliService {
    pub fn new() -> Self { GeminiCliService }

    /// buildAuthUrl(redirectUri, state)
    pub fn build_auth_url(&self, redirect_uri: &str, state: &str) -> String {
        let c = gemini_config();
        let params: Vec<(&str, String)> = vec![
            ("client_id", c.clientId.clone()),
            ("response_type", "code".into()),
            ("redirect_uri", redirect_uri.to_string()),
            ("scope", c.scopes.join(" ")),
            ("state", state.to_string()),
            ("access_type", "offline".into()),
            ("prompt", "consent".into()),
        ];
        format!("{}?{}", c.authorizeUrl, encode_query(&params))
    }

    /// exchangeCode(code, redirectUri)
    pub async fn exchange_code(&self, code: &str, redirect_uri: &str) -> Result<serde_json::Value> {
        let c = gemini_config();
        post_form(&c.tokenUrl, &[
            ("grant_type", "authorization_code".into()),
            ("client_id", c.clientId.clone()),
            ("client_secret", c.clientSecret.clone()),
            ("code", code.to_string()),
            ("redirect_uri", redirect_uri.to_string()),
        ], &[])
        .await.map_err(|e| anyhow!("Token exchange failed: {}", e))
    }

    /// fetchProjectId(accessToken) — loadCodeAssist, mode 1.
    pub async fn fetch_project_id(&self, access_token: &str) -> Result<String> {
        let meta = get_oauth_client_metadata();
        let headers = vec![
            ("Authorization", format!("Bearer {}", access_token)),
            ("User-Agent", "google-api-nodejs-client/9.15.1".into()),
            ("X-Goog-Api-Client", "google-cloud-sdk vscode_cloudshelleditor/0.1".into()),
            ("Client-Metadata", meta.to_string()),
        ];
        let data = post_json_req(
            "https://cloudcode-pa.googleapis.com/v1internal:loadCodeAssist",
            &serde_json::json!({ "metadata": meta, "mode": 1 }),
            &headers,
        ).await.map_err(|e| anyhow!("Failed to fetch project ID: {}", e))?;
        let mut project_id = String::new();
        if let Some(s) = data.get("cloudaicompanionProject").and_then(|v| v.as_str()) {
            project_id = s.trim().to_string();
        } else if let Some(id) = data.get("cloudaicompanionProject")
            .and_then(|v| v.get("id")).and_then(|v| v.as_str()) {
            project_id = id.trim().to_string();
        }
        if project_id.is_empty() {
            anyhow::bail!("No project ID found in response");
        }
        Ok(project_id)
    }

    /// getUserInfo(accessToken)
    pub async fn get_user_info(&self, access_token: &str) -> Result<serde_json::Value> {
        let c = gemini_config();
        get_json(&format!("{}?alt=json", c.userInfoUrl),
            &[("Authorization", format!("Bearer {}", access_token))])
            .await.map_err(|e| anyhow!("Failed to get user info: {}", e))
    }

    /// saveTokens(tokens, userInfo, projectId)
    pub async fn save_tokens(
        &self, creds: &ServerCredentials, tokens: &serde_json::Value,
        user_info: &serde_json::Value, project_id: &str,
    ) -> Result<serde_json::Value> {
        post_save_tokens(creds, "gemini-cli", serde_json::json!({
            "accessToken": tokens.get("access_token"),
            "refreshToken": tokens.get("refresh_token"),
            "expiresIn": tokens.get("expires_in"),
            "scope": tokens.get("scope"),
            "email": user_info.get("email"),
            "projectId": project_id,
        })).await
    }

    /// connect()
    pub async fn connect(&self, creds: ServerCredentials) -> Result<bool> {
        let mut spin = spinner("Starting Gemini OAuth...").start(None);
        let res: Result<bool> = async {
            spin.set_text("Starting local server...");
            let (handle, rx) = start_local_server(None).await?;
            let redirect_uri = format!("http://localhost:{}/callback", handle.port);
            spin.succeed(&format!("Local server started on port {}", handle.port));
            let state = generate_state();
            let auth_url = self.build_auth_url(&redirect_uri, &state);
            println!("\nOpening browser for Google authentication...");
            println!("If browser doesn't open, visit:\n{}\n", auth_url);
            spin.set_text("Waiting for Google authorization...");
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
            spin.set_text("Fetching project ID...");
            let project_id = self.fetch_project_id(&at).await?;
            spin.set_text("Saving tokens to server...");
            self.save_tokens(&creds, &tokens, &user_info, &project_id).await?;
            spin.succeed(&format!("Gemini CLI connected successfully! ({}, Project: {})",
                user_info.get("email").and_then(|v| v.as_str()).unwrap_or(""), project_id));
            Ok(true)
        }.await;
        if let Err(e) = &res { spin.fail(&format!("Failed: {}", e)); }
        res
    }
}

impl Default for GeminiCliService { fn default() -> Self { Self::new() } }
