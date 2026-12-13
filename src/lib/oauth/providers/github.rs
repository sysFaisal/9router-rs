//! port dari 9router src/lib/oauth/providers/github.js
//!
//! Registry device_code; jaringan memakai `GitHubService` (services/github.rs).

#![allow(non_snake_case)]

use ::anyhow::Result;

use crate::oauth::constants::oauth::{github_config, OAuthConfig};
use crate::oauth::services::github::GitHubService;

/// flowType provider asal.
pub const FLOW_TYPE: &str = "device_code";

/// config provider (GITHUB_CONFIG).
pub fn config() -> OAuthConfig { github_config() }

/// requestDeviceCode(config)
pub async fn request_device_code(_cfg: &OAuthConfig) -> Result<serde_json::Value> {
    GitHubService::new().get_device_code().await
}

/// pollToken(config, deviceCode) — satu percobaan poll via service.
/// ponytail: service melakukan loop sampai selesai (perilaku CLI asal);
/// bentuk {ok,data} registry dipertahankan di sini sebagai pembungkus.
pub async fn poll_token(_cfg: &OAuthConfig, device_code: &str) -> Result<serde_json::Value> {
    let svc = GitHubService::new();
    let data = svc.poll_access_token(device_code, "", "", 5000).await?;
    Ok(serde_json::json!({ "ok": true, "data": data }))
}

/// postExchange(tokens) — copilotToken + userInfo (best-effort -> {}).
pub async fn post_exchange(tokens: &serde_json::Value) -> Result<serde_json::Value> {
    let access_token = tokens.get("access_token").and_then(|v| v.as_str()).unwrap_or("").to_string();
    let svc = GitHubService::new();
    let copilot_token = svc.get_copilot_token(&access_token).await.unwrap_or_else(|_| serde_json::json!({}));
    let user_info = svc.get_user_info(&access_token).await.unwrap_or_else(|_| serde_json::json!({}));
    Ok(serde_json::json!({ "copilotToken": copilot_token, "userInfo": user_info }))
}

/// mapTokens(tokens, extra)
pub fn map_tokens(tokens: &serde_json::Value, extra: Option<&serde_json::Value>) -> serde_json::Value {
    let user_info = extra.and_then(|e| e.get("userInfo"));
    let copilot = extra.and_then(|e| e.get("copilotToken"));
    serde_json::json!({
        "accessToken": tokens.get("access_token").cloned().unwrap_or(serde_json::Value::Null),
        "refreshToken": tokens.get("refresh_token").cloned().unwrap_or(serde_json::Value::Null),
        "expiresIn": tokens.get("expires_in").cloned().unwrap_or(serde_json::Value::Null),
        "name": user_info.and_then(|u| u.get("login")).cloned().or_else(|| user_info.and_then(|u| u.get("name")).cloned()).unwrap_or(serde_json::Value::Null),
        "displayName": user_info.and_then(|u| u.get("name")).cloned().or_else(|| user_info.and_then(|u| u.get("login")).cloned()).unwrap_or(serde_json::Value::Null),
        "email": user_info.and_then(|u| u.get("email")).cloned().unwrap_or(serde_json::Value::Null),
        "providerSpecificData": {
            "copilotToken": copilot.and_then(|c| c.get("token")).cloned().unwrap_or(serde_json::Value::Null),
            "copilotTokenExpiresAt": copilot.and_then(|c| c.get("expires_at")).cloned().unwrap_or(serde_json::Value::Null),
            "githubUserId": user_info.and_then(|u| u.get("id")).cloned().unwrap_or(serde_json::Value::Null),
            "githubLogin": user_info.and_then(|u| u.get("login")).cloned().unwrap_or(serde_json::Value::Null),
            "githubName": user_info.and_then(|u| u.get("name")).cloned().unwrap_or(serde_json::Value::Null),
            "githubEmail": user_info.and_then(|u| u.get("email")).cloned().unwrap_or(serde_json::Value::Null),
        },
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn map_tokens_shape() {
        let t = serde_json::json!({ "access_token": "a", "refresh_token": "r", "expires_in": 1 });
        let e = serde_json::json!({
            "userInfo": { "login": "octo", "name": "Octo", "email": "o@x", "id": 7 },
            "copilotToken": { "token": "ct", "expires_at": 99 },
        });
        let m = map_tokens(&t, Some(&e));
        assert_eq!(m["name"], "octo");
        assert_eq!(m["providerSpecificData"]["copilotToken"], "ct");
    }
}
