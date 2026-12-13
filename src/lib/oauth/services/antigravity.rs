//! Port dari 9router `src/lib/oauth/services/antigravity.js` — AntigravityService.
//! Mapping: buildAuthUrl→build_auth_url, exchangeCode→exchange_code,
//! getUserInfo→get_user_info, getApiHeaders→api_headers, getMetadata→metadata,
//! loadCodeAssist→load_code_assist, onboardUser→onboard_user,
//! completeOnboarding→complete_onboarding, fetchProjectId→fetch_project_id.

#![allow(non_snake_case)]

use anyhow::{anyhow, Result};
use std::collections::HashMap;

use crate::oauth::constants::oauth::{antigravity_config, get_oauth_client_metadata};
use crate::oauth::services::types::{post_save_tokens, ServerCredentials};
use crate::oauth::services::http::{encode_query, get_json, post_form, post_json_req};
use crate::oauth::utils::pkce::generate_state;
use crate::oauth::utils::server::{start_local_server, wait_for_callback};
use crate::oauth::utils::ui::spinner;
use crate::oauth::constants::oauth::OAUTH_TIMEOUT;

#[derive(Debug, Clone)]
pub struct AntigravityService;

#[derive(Debug, Clone)]
pub struct LoadCodeAssistResult {
    pub project_id: Option<String>,
    pub tier_id: String,
    pub raw: serde_json::Value,
}

impl AntigravityService {
    pub fn new() -> Self { AntigravityService }

    /// buildAuthUrl(redirectUri, state)
    pub fn build_auth_url(&self, redirect_uri: &str, state: &str) -> String {
        let c = antigravity_config();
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
        let c = antigravity_config();
        post_form(&c.tokenUrl, &[
            ("grant_type", "authorization_code".into()),
            ("client_id", c.clientId.clone()),
            ("client_secret", c.clientSecret.clone()),
            ("code", code.to_string()),
            ("redirect_uri", redirect_uri.to_string()),
        ], &[])
        .await.map_err(|e| anyhow!("Token exchange failed: {}", e))
    }

    /// getUserInfo(accessToken)
    pub async fn get_user_info(&self, access_token: &str) -> Result<serde_json::Value> {
        let c = antigravity_config();
        get_json(&format!("{}?alt=json", c.userInfoUrl),
            &[("Authorization", format!("Bearer {}", access_token))])
            .await.map_err(|e| anyhow!("Failed to get user info: {}", e))
    }

    /// getApiHeaders(accessToken)
    pub fn api_headers(&self, access_token: &str) -> HashMap<String, String> {
        let c = antigravity_config();
        HashMap::from([
            ("Authorization".into(), format!("Bearer {}", access_token)),
            ("Content-Type".into(), "application/json".into()),
            ("User-Agent".into(), c.loadCodeAssistUserAgent.clone()),
        ])
    }

    /// getMetadata()
    pub fn metadata(&self) -> serde_json::Value { get_oauth_client_metadata() }

    /// loadCodeAssist(accessToken) → {projectId, tierId, raw}
    pub async fn load_code_assist(&self, access_token: &str) -> Result<LoadCodeAssistResult> {
        let c = antigravity_config();
        let headers = self.api_headers(access_token);
        let hv: Vec<(&str, String)> = headers.iter().map(|(k, v)| (k.as_str(), v.clone())).collect();
        let data = post_json_req(&c.loadCodeAssistEndpoint,
            &serde_json::json!({ "metadata": self.metadata() }), &hv)
            .await.map_err(|e| anyhow!("Failed to load code assist: {}", e))?;
        let mut project_id: Option<String> = None;
        if let Some(p) = data.get("cloudaicompanionProject") {
            if let Some(s) = p.as_str() { project_id = Some(s.to_string()); }
            else if let Some(id) = p.get("id").and_then(|v| v.as_str()) { project_id = Some(id.to_string()); }
        }
        let mut tier_id = "legacy-tier".to_string();
        if let Some(tiers) = data.get("allowedTiers").and_then(|v| v.as_array()) {
            for t in tiers {
                if t.get("isDefault").and_then(|v| v.as_bool()).unwrap_or(false) {
                    if let Some(id) = t.get("id").and_then(|v| v.as_str()) {
                        tier_id = id.trim().to_string();
                        break;
                    }
                }
            }
        }
        Ok(LoadCodeAssistResult { project_id, tier_id, raw: data })
    }

    /// onboardUser(accessToken, projectId, tierId)
    pub async fn onboard_user(&self, access_token: &str, _project_id: &str, tier_id: &str) -> Result<serde_json::Value> {
        let c = antigravity_config();
        let headers = self.api_headers(access_token);
        let hv: Vec<(&str, String)> = headers.iter().map(|(k, v)| (k.as_str(), v.clone())).collect();
        post_json_req(&c.onboardUserEndpoint,
            &serde_json::json!({ "tier_id": tier_id, "metadata": self.metadata() }), &hv)
            .await.map_err(|e| anyhow!("Failed to onboard user: {}", e))
    }

    /// completeOnboarding(accessToken, projectId, tierId, maxRetries=10) — polling 5 detik.
    pub async fn complete_onboarding(
        &self, access_token: &str, project_id: &str, tier_id: &str, max_retries: usize,
    ) -> Result<(bool, String)> {
        for _ in 0..max_retries {
            let result = self.onboard_user(access_token, project_id, tier_id).await?;
            if result.get("done").and_then(|v| v.as_bool()).unwrap_or(false) {
                let mut final_project = project_id.to_string();
                if let Some(resp) = result.get("response").and_then(|r| r.get("cloudaicompanionProject")) {
                    if let Some(s) = resp.as_str() { final_project = s.trim().to_string(); }
                    else if let Some(id) = resp.get("id").and_then(|v| v.as_str()) { final_project = id.trim().to_string(); }
                }
                return Ok((true, final_project));
            }
            tokio::time::sleep(std::time::Duration::from_secs(5)).await;
        }
        anyhow::bail!("Onboarding timeout - please try again")
    }

    /// fetchProjectId(accessToken) — legacy kompatibilitas.
    pub async fn fetch_project_id(&self, access_token: &str) -> Result<String> {
        let r = self.load_code_assist(access_token).await?;
        r.project_id.ok_or_else(|| anyhow!("No cloudaicompanionProject found in response"))
    }

    /// saveTokens(tokens, userInfo, projectId)
    pub async fn save_tokens(
        &self, creds: &ServerCredentials, tokens: &serde_json::Value,
        user_info: &serde_json::Value, project_id: &str,
    ) -> Result<serde_json::Value> {
        post_save_tokens(creds, "antigravity", serde_json::json!({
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
        let mut spin = spinner("Starting Antigravity OAuth...").start(None);
        let res: Result<bool> = async {
            spin.set_text("Starting local server...");
            let (handle, rx) = start_local_server(None).await?;
            let redirect_uri = format!("http://localhost:{}/callback", handle.port);
            spin.succeed(&format!("Local server started on port {}", handle.port));
            let state = generate_state();
            let auth_url = self.build_auth_url(&redirect_uri, &state);
            println!("\nOpening browser for Antigravity authentication...");
            println!("If browser doesn't open, visit:\n{}\n", auth_url);
            spin.set_text("Waiting for Antigravity authorization...");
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
            spin.set_text("Loading Code Assist configuration...");
            let loaded = self.load_code_assist(&at).await?;
            let project_id = loaded.project_id
                .ok_or_else(|| anyhow!("No Google Cloud Project found. Please ensure you have a GCP project with Gemini Code Assist enabled."))?;
            spin.set_text("Onboarding to Gemini Code Assist...");
            let (_ok, final_project) = self.complete_onboarding(&at, &project_id, &loaded.tier_id, 10).await?;
            let final_project = if final_project.is_empty() { project_id.clone() } else { final_project };
            spin.set_text("Saving tokens to server...");
            self.save_tokens(&creds, &tokens, &user_info, &final_project).await?;
            spin.succeed(&format!("Antigravity connected successfully! ({}, Project: {})",
                user_info.get("email").and_then(|v| v.as_str()).unwrap_or(""), final_project));
            Ok(true)
        }.await;
        if let Err(e) = &res { spin.fail(&format!("Failed: {}", e)); }
        res
    }
}

impl Default for AntigravityService { fn default() -> Self { Self::new() } }
