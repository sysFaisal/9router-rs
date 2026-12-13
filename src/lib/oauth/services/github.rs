//! Port dari 9router `src/lib/oauth/services/github.js` — GitHubService (device code).
//! Mapping: getDeviceCode→get_device_code, pollAccessToken→poll_access_token,
//! getCopilotToken→get_copilot_token, getUserInfo→get_user_info,
//! authenticate→authenticate, connect→connect.
//! ponytail: `scopes` (plural) di JS asal tidak ada di registry (field `scope`) —
//! di sini fallback ke `scope`.

#![allow(non_snake_case)]

use anyhow::{anyhow, Result};

use crate::oauth::constants::oauth::github_config;
use crate::oauth::services::oauth::OAuthService;
use crate::oauth::services::types::{post_save_tokens, ServerCredentials};
use crate::oauth::services::http::{get_json, post_form};
use crate::oauth::utils::ui::spinner;

#[derive(Debug, Clone)]
pub struct GitHubService {
    pub base: OAuthService,
}

#[derive(Debug, Clone)]
pub struct GitHubAuthResult {
    pub access_token: String,
    pub copilot_token: Option<String>,
    pub expires_in: Option<serde_json::Value>,
    pub user_info: serde_json::Value,
    pub copilot_token_info: serde_json::Value,
}

impl GitHubService {
    pub fn new() -> Self { GitHubService { base: OAuthService::new(github_config()) } }

    /// getDeviceCode()
    pub async fn get_device_code(&self) -> Result<serde_json::Value> {
        let c = github_config();
        let scope = if !c.scope.is_empty() { c.scope.clone() } else { c.scopes.join(" ") };
        post_form(&c.deviceCodeUrl, &[
            ("client_id", c.clientId.clone()),
            ("scope", scope),
        ], &[])
        .await.map_err(|e| anyhow!("Failed to get device code: {}", e))
    }

    /// pollAccessToken(deviceCode, verificationUri, userCode, interval=5000)
    pub async fn poll_access_token(
        &self, device_code: &str, verification_uri: &str, user_code: &str, mut interval_ms: u64,
    ) -> Result<serde_json::Value> {
        let c = github_config();
        let mut spin = spinner("Waiting for GitHub authentication...").start(None);
        println!("\nPlease visit: {}", verification_uri);
        println!("Enter code: {}\n", user_code);
        // Browser-open otomatis (npm `open`) tidak diport — URL dicetak di atas.
        loop {
            tokio::time::sleep(std::time::Duration::from_millis(interval_ms)).await;
            let data = post_form(&c.tokenUrl, &[
                ("client_id", c.clientId.clone()),
                ("device_code", device_code.to_string()),
                ("grant_type", "urn:ietf:params:oauth:grant-type:device_code".into()),
            ], &[]).await?;
            if data.get("access_token").and_then(|v| v.as_str()).is_some() {
                spin.succeed("GitHub authentication successful!");
                return Ok(serde_json::json!({
                    "access_token": data.get("access_token"),
                    "token_type": data.get("token_type"),
                    "scope": data.get("scope"),
                }));
            }
            match data.get("error").and_then(|v| v.as_str()) {
                Some("authorization_pending") => continue,
                Some("slow_down") => { interval_ms += 5000; continue; }
                Some("expired_token") => { spin.fail("Device code expired. Please try again."); anyhow::bail!("Device code expired"); }
                Some("access_denied") => { spin.fail("Access denied by user."); anyhow::bail!("Access denied"); }
                _ => {
                    spin.fail("Failed to get access token.");
                    anyhow::bail!("{}", data.get("error_description").and_then(|v| v.as_str())
                        .or_else(|| data.get("error").and_then(|v| v.as_str())).unwrap_or("unknown error"));
                }
            }
        }
    }

    fn gh_headers(&self, access_token: &str) -> Vec<(&'static str, String)> {
        let c = github_config();
        vec![
            ("Authorization", format!("Bearer {}", access_token)),
            ("X-GitHub-Api-Version", c.apiVersion.clone()),
            ("User-Agent", c.userAgent.clone()),
        ]
    }

    /// getCopilotToken(accessToken)
    pub async fn get_copilot_token(&self, access_token: &str) -> Result<serde_json::Value> {
        let c = github_config();
        get_json(&c.copilotTokenUrl, &self.gh_headers(access_token))
            .await.map_err(|e| anyhow!("Failed to get Copilot token: {}", e))
    }

    /// getUserInfo(accessToken)
    pub async fn get_user_info(&self, access_token: &str) -> Result<serde_json::Value> {
        let c = github_config();
        get_json(&c.userInfoUrl, &self.gh_headers(access_token))
            .await.map_err(|e| anyhow!("Failed to get user info: {}", e))
    }

    /// authenticate() — device flow penuh, tanpa simpan.
    pub async fn authenticate(&self) -> Result<GitHubAuthResult> {
        let run = async {
            let device = self.get_device_code().await?;
            let token = self.poll_access_token(
                device.get("device_code").and_then(|v| v.as_str()).unwrap_or(""),
                device.get("verification_uri").and_then(|v| v.as_str()).unwrap_or(""),
                device.get("user_code").and_then(|v| v.as_str()).unwrap_or(""),
                5000,
            ).await?;
            let at = token.get("access_token").and_then(|v| v.as_str()).unwrap_or("").to_string();
            let copilot = self.get_copilot_token(&at).await?;
            let user = self.get_user_info(&at).await?;
            println!("\n✅ Successfully authenticated as {}", user.get("login").and_then(|v| v.as_str()).unwrap_or(""));
            Ok(GitHubAuthResult {
                access_token: at,
                copilot_token: copilot.get("token").and_then(|v| v.as_str()).map(|s| s.to_string()),
                expires_in: copilot.get("expires_at").cloned(),
                user_info: serde_json::json!({
                    "id": user.get("id"), "login": user.get("login"),
                    "name": user.get("name"), "email": user.get("email"),
                }),
                copilot_token_info: copilot,
            })
        };
        run.await.map_err(|e: anyhow::Error| anyhow!("GitHub authentication failed: {}", e))
    }

    /// connect() — authenticate + POST ke server CLI.
    pub async fn connect(&self, creds: ServerCredentials) -> Result<()> {
        let auth = self.authenticate().await?;
        let mut spin = spinner("Connecting to server...").start(None);
        let res = post_save_tokens(&creds, "github", serde_json::json!({
            "accessToken": auth.access_token,
            "copilotToken": auth.copilot_token,
            "userInfo": auth.user_info,
            "copilotTokenInfo": auth.copilot_token_info,
        })).await;
        match res {
            Ok(_) => {
                spin.succeed("GitHub Copilot connected successfully!");
                println!("\nConnected as: {}", auth.user_info.get("login").and_then(|v| v.as_str()).unwrap_or(""));
                Ok(())
            }
            Err(e) => { crate::oauth::utils::ui::error(&format!("GitHub connection failed: {}", e)); Err(e) }
        }
    }
}

impl Default for GitHubService { fn default() -> Self { Self::new() } }
