//! port dari 9router src/lib/oauth/providers/antigravity.js
//!
//! Registry authorization_code; jaringan memakai `AntigravityService`
//! (services/antigravity.rs). postExchange port 1:1: userInfo best-effort,
//! loadCodeAssist best-effort, onboardUser hanya bila projectId kosong
//! (penolakan 4xx selain 429 berhenti; 5xx/429 retry sampai batas origin).
//! Nilai attempts/poll/timeout memakai default operasional origin yang sama
//! (10x / 5 dtk / 30 dtk) — konstanta open-sse/config/appConstants.js asal
//! tidak terport di tree oauth. Token exchange lewat service.

#![allow(non_snake_case)]

use ::anyhow::Result;

use crate::oauth::constants::oauth::{antigravity_config, get_oauth_client_metadata, OAuthConfig};
use crate::oauth::services::antigravity::AntigravityService;
use crate::oauth::services::http::encode_query;
use crate::oauth::services::http::get_json;

/// flowType provider asal.
pub const FLOW_TYPE: &str = "authorization_code";
/// Batas percobaan onboard asal (appConstants ANTIGRAVITY_ONBOARD_ATTEMPTS).
pub const ONBOARD_ATTEMPTS: usize = 10;
/// Jeda antar percobaan onboard asal (ms).
pub const ONBOARD_POLL_MS: u64 = 5_000;
/// Timeout satu request onboarding asal (ms).
pub const ONBOARD_TIMEOUT_MS: u64 = 30_000;

/// config provider (ANTIGRAVITY_CONFIG).
pub fn config() -> OAuthConfig { antigravity_config() }

fn load_headers(cfg: &OAuthConfig, tokens: &serde_json::Value) -> Vec<(&'static str, String)> {
    vec![
        ("Authorization", format!("Bearer {}", tokens.get("access_token").and_then(|v| v.as_str()).unwrap_or(""))),
        ("Content-Type", "application/json".into()),
        ("User-Agent", cfg.loadCodeAssistUserAgent.clone()),
        ("x-request-source", "local".into()),
    ]
}

/// buildAuthUrl(config, redirectUri, state)
pub fn build_auth_url(cfg: &OAuthConfig, redirect_uri: &str, state: &str) -> String {
    let params: Vec<(&str, String)> = vec![
        ("client_id", cfg.clientId.clone()),
        ("response_type", "code".into()),
        ("redirect_uri", redirect_uri.to_string()),
        ("scope", cfg.scopes.join(" ")),
        ("state", state.to_string()),
        ("access_type", "offline".into()),
        ("prompt", "consent".into()),
    ];
    format!("{}?{}", cfg.authorizeUrl, encode_query(&params))
}

/// exchangeToken(config, code, redirectUri) — via AntigravityService.
pub async fn exchange_token(_cfg: &OAuthConfig, code: &str, redirect_uri: &str) -> Result<serde_json::Value> {
    AntigravityService::new().exchange_code(code, redirect_uri).await
}

/// postExchange(tokens) — {userInfo, projectId}; semua kegagalan best-effort.
pub async fn post_exchange(tokens: &serde_json::Value) -> Result<serde_json::Value> {
    let cfg = antigravity_config();
    let access_token = tokens.get("access_token").and_then(|v| v.as_str()).unwrap_or("").to_string();
    let metadata = get_oauth_client_metadata();
    let svc = AntigravityService::new();

    // Fetch user info (gagal -> {}).
    let user_info = get_json(
        &format!("{}?alt=json", cfg.userInfoUrl),
        &[("Authorization", format!("Bearer {}", access_token)), ("x-request-source", "local".into())],
    ).await.unwrap_or_else(|_| serde_json::json!({}));

    // Load Code Assist (best-effort).
    let mut project_id = String::new();
    let mut tier_id = "legacy-tier".to_string();
    if let Ok(loaded) = svc.load_code_assist(&access_token).await {
        if let Some(p) = loaded.project_id { project_id = p; }
        tier_id = loaded.tier_id;
    }

    // Akun yang belum pernah login di IDE Antigravity belum punya project;
    // API menjawab 403. onboardUser adalah yang dijalankan IDE saat launch.
    if project_id.is_empty() {
        for _ in 0..ONBOARD_ATTEMPTS {
            let mut onboard_req = reqwest::Client::new()
                .post(&cfg.onboardUserEndpoint)
                .timeout(std::time::Duration::from_millis(ONBOARD_TIMEOUT_MS));
            for (hk, hv) in load_headers(&cfg, tokens) { onboard_req = onboard_req.header(hk, hv); }
            let resp = onboard_req
                .json(&serde_json::json!({ "tier_id": tier_id, "metadata": metadata }))
                .send().await;
            match resp {
                Ok(r) => {
                    let status = r.status().as_u16();
                    if r.status().is_success() {
                        if let Ok(result) = r.json::<serde_json::Value>().await {
                            if result.get("done").and_then(|v| v.as_bool()) == Some(true) {
                                if let Some(prov) = result.get("response").and_then(|x| x.get("cloudaicompanionProject")) {
                                    project_id = if let Some(s) = prov.as_str() {
                                        s.trim().to_string()
                                    } else {
                                        prov.get("id").and_then(|v| v.as_str()).unwrap_or("").trim().to_string()
                                    };
                                }
                                break;
                            }
                        }
                    } else if status != 429 && status < 500 {
                        // Penolakan (mis. Google mewajibkan project GCP dari
                        // pengguna) tidak berubah saat retry; biarkan kosong.
                        break;
                    }
                }
                Err(_) => break,
            }
            tokio::time::sleep(std::time::Duration::from_millis(ONBOARD_POLL_MS)).await;
        }
    }
    Ok(serde_json::json!({ "userInfo": user_info, "projectId": project_id }))
}

/// mapTokens(tokens, extra)
pub fn map_tokens(tokens: &serde_json::Value, extra: Option<&serde_json::Value>) -> serde_json::Value {
    serde_json::json!({
        "accessToken": tokens.get("access_token").cloned().unwrap_or(serde_json::Value::Null),
        "refreshToken": tokens.get("refresh_token").cloned().unwrap_or(serde_json::Value::Null),
        "expiresIn": tokens.get("expires_in").cloned().unwrap_or(serde_json::Value::Null),
        "scope": tokens.get("scope").cloned().unwrap_or(serde_json::Value::Null),
        "email": extra.and_then(|e| e.get("userInfo")).and_then(|u| u.get("email")).cloned().unwrap_or(serde_json::Value::Null),
        "projectId": extra.and_then(|e| e.get("projectId")).cloned().unwrap_or(serde_json::Value::Null),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn auth_url_shape() {
        let cfg = config();
        let url = build_auth_url(&cfg, "http://localhost:1/callback", "st1");
        assert!(url.starts_with("https://accounts.google.com/o/oauth2/v2/auth?"), "{url}");
        assert!(url.contains("state=st1"), "{url}");
        assert!(url.contains("access_type=offline"), "{url}");
    }

    #[test]
    fn map_tokens_shape() {
        let t = serde_json::json!({ "access_token": "a", "refresh_token": "r", "expires_in": 1, "scope": "s" });
        let e = serde_json::json!({ "userInfo": { "email": "e@x" }, "projectId": "p" });
        let m = map_tokens(&t, Some(&e));
        assert_eq!(m["email"], "e@x");
        assert_eq!(m["projectId"], "p");
    }
}
