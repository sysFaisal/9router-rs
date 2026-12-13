//! Port dari 9router `src/lib/oauth/services/qoder.js` — QoderService (device-token flow).
//! Mapping: loginUrl→login_url, deviceTokenUrl→device_token_url, userInfoUrl→user_info_url,
//! generatePkcePair→generate_pkce_pair, initiateDeviceFlow→initiate_device_flow,
//! pollDeviceToken→poll_device_token, fetchUserInfo→fetch_user_info, parseExpiry→parse_expiry.
//! Konstanta default dari `open-sse/shared/qoder/constants.js` (intl) — sama seperti asal
//! (services/qoder.js mengimpor dari src/lib/qoder/constants.js yang re-export ke sana).

#![allow(non_snake_case)]

use anyhow::{anyhow, Result};
use std::time::Duration;

use crate::oauth::constants::oauth::OAuthConfig;
use crate::oauth::utils::pkce::{base64url, generate_code_challenge, generate_code_verifier};

/// FETCH_TIMEOUT_MS qoder.js (15_000)
pub const FETCH_TIMEOUT_MS: u64 = 15_000;

/// QODER_* default (intl) — open-sse/shared/qoder/constants.js
pub const QODER_LOGIN_URL_DEFAULT: &str = "https://qoder.com/device/selectAccounts";
pub const QODER_DEVICE_TOKEN_URL_DEFAULT: &str = "https://openapi.qoder.sh/api/v1/deviceToken/poll";
pub const QODER_USERINFO_URL_DEFAULT: &str = "https://openapi.qoder.sh/api/v1/userinfo";

/// QoderService — config kosong = intl (sama seperti JS constructor(config={})).
#[derive(Debug, Clone, Default)]
pub struct QoderService {
    pub config: OAuthConfig,
}

#[derive(Debug, Clone)]
pub struct DeviceFlowInit {
    pub verification_uri_complete: String,
    pub code_verifier: String,
    pub nonce: String,
    pub machine_id: String,
}

#[derive(Debug, Clone)]
pub enum PollResult {
    Pending,
    Ok { access_token: String, refresh_token: String, user_id: String, expire_time_ms: i64, raw: serde_json::Value },
}

#[derive(Debug, Clone, Default)]
pub struct QoderUserInfo {
    pub name: String,
    pub email: String,
    pub organization_id: String,
}

async fn fetch_with_timeout(url: &str, headers: &[(&str, String)]) -> Result<reqwest::Response> {
    let mut req = reqwest::Client::new().get(url).header("Accept", "application/json");
    for (k, v) in headers { req = req.header(*k, v.clone()); }
    tokio::time::timeout(Duration::from_millis(FETCH_TIMEOUT_MS), req.send())
        .await
        .map_err(|_| anyhow!("timeout"))?
        .map_err(|e| anyhow!("{}", e))
}

impl QoderService {
    pub fn new(config: OAuthConfig) -> Self { QoderService { config } }
    pub fn intl() -> Self { QoderService { config: Default::default() } }

    pub fn login_url(&self) -> String {
        if self.config.loginUrl.is_empty() { QODER_LOGIN_URL_DEFAULT.into() } else { self.config.loginUrl.clone() }
    }
    pub fn device_token_url(&self) -> String {
        if self.config.deviceTokenUrl.is_empty() { QODER_DEVICE_TOKEN_URL_DEFAULT.into() } else { self.config.deviceTokenUrl.clone() }
    }
    pub fn user_info_url(&self) -> String {
        if self.config.userInfoUrl.is_empty() { QODER_USERINFO_URL_DEFAULT.into() } else { self.config.userInfoUrl.clone() }
    }

    /// generatePkcePair() — 32 byte acak, S256.
    pub fn generate_pkce_pair() -> (String, String) {
        let verifier = generate_code_verifier(32);
        let challenge = generate_code_challenge(&verifier);
        (verifier, challenge)
    }

    /// initiateDeviceFlow() — URL buka browser + verifier/nonce/machineId.
    pub fn initiate_device_flow(&self) -> DeviceFlowInit {
        let (verifier, challenge) = Self::generate_pkce_pair();
        let nonce = uuid::Uuid::new_v4().to_string();
        let machine_id = uuid::Uuid::new_v4().to_string();
        let params = [
            ("challenge", challenge.as_str()),
            ("challenge_method", "S256"),
            ("machine_id", machine_id.as_str()),
            ("nonce", nonce.as_str()),
        ];
        let qs = params.iter()
            .map(|(k, v)| format!("{}={}", crate::oauth::services::http::url_encode_component(k), crate::oauth::services::http::url_encode_component(v)))
            .collect::<Vec<_>>().join("&");
        DeviceFlowInit {
            verification_uri_complete: format!("{}?{}", self.login_url(), qs),
            code_verifier: verifier, nonce, machine_id,
        }
    }

    /// Poll satu kali: Pending | Ok | Err terminal. 202/404 = pending (sama seperti asal).
    pub async fn poll_device_token(&self, nonce: &str, code_verifier: &str) -> Result<PollResult> {
        if nonce.is_empty() || code_verifier.is_empty() {
            anyhow::bail!("pollDeviceToken: missing nonce or code verifier");
        }
        let url = format!("{}?nonce={}&verifier={}&challenge_method=S256",
            self.device_token_url(),
            crate::oauth::services::http::url_encode_component(nonce),
            crate::oauth::services::http::url_encode_component(code_verifier));
        let resp = fetch_with_timeout(&url, &[("User-Agent", "Go-http-client/2.0".into())]).await?;
        let status = resp.status().as_u16();
        if status == 202 || status == 404 {
            return Ok(PollResult::Pending);
        }
        let text = resp.text().await.unwrap_or_default();
        if status < 200 || status >= 300 {
            let mut message = format!("Qoder device token poll failed: HTTP {}", status);
            if let Ok(body) = serde_json::from_str::<serde_json::Value>(&text) {
                if let Some(m) = body.get("message").and_then(|v| v.as_str()) {
                    message = format!("Qoder device token poll failed: {}", m);
                }
            }
            anyhow::bail!("{}", message);
        }
        let body: serde_json::Value = serde_json::from_str(&text)
            .map_err(|e| anyhow!("Qoder device token poll: invalid JSON response ({})", e))?;
        let token = body.get("token").and_then(|v| v.as_str()).unwrap_or_default();
        if token.is_empty() {
            anyhow::bail!("Qoder device token poll returned 200 but no token");
        }
        let expire_ms = Self::parse_expiry(
            body.get("expires_at"),
            body.get("expires_in").and_then(|v| v.as_i64()),
        );
        Ok(PollResult::Ok {
            access_token: token.to_string(),
            refresh_token: body.get("refresh_token").and_then(|v| v.as_str()).unwrap_or("").to_string(),
            user_id: body.get("user_id").and_then(|v| v.as_str()).unwrap_or("").to_string(),
            expire_time_ms: expire_ms,
            raw: body,
        })
    }

    /// fetchUserInfo(accessToken) — best-effort, gagal = string kosong (sama seperti asal).
    pub async fn fetch_user_info(&self, access_token: &str) -> QoderUserInfo {
        let attempt = async {
            let resp = fetch_with_timeout(&self.user_info_url(), &[
                ("Authorization", format!("Bearer {}", access_token)),
                ("User-Agent", "Go-http-client/2.0".into()),
            ]).await.ok()?;
            if !resp.status().is_success() { return None; }
            let body: serde_json::Value = resp.json().await.ok()?;
            Some(QoderUserInfo {
                name: body.get("name").and_then(|v| v.as_str())
                    .or_else(|| body.get("username").and_then(|v| v.as_str()))
                    .unwrap_or("").trim().to_string(),
                email: body.get("email").and_then(|v| v.as_str()).unwrap_or("").trim().to_string(),
                organization_id: body.get("organization_id").and_then(|v| v.as_str()).unwrap_or("").trim().to_string(),
            })
        };
        attempt.await.unwrap_or_default()
    }

    /// parseExpiry(expiresAt, expiresInSeconds) — statis, urutan sama persis dengan asal:
    /// number → string numerik → Date.parse (RFC3339) → expiresIn → now+30d.
    pub fn parse_expiry(expires_at: Option<&serde_json::Value>, expires_in_seconds: Option<i64>) -> i64 {
        let now_ms = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis() as i64).unwrap_or(0);
        if let Some(v) = expires_at {
            if let Some(n) = v.as_i64() {
                if n > 0 { return n; }
            }
            if let Some(s) = v.as_str() {
                let trimmed = s.trim();
                if !trimmed.is_empty() {
                    // Pure numeric string → ms-epoch (jangan biarkan parser tanggal menelan).
                    if trimmed.bytes().all(|b| b.is_ascii_digit()) {
                        if let Ok(ms) = trimmed.parse::<i64>() {
                            if ms > 0 { return ms; }
                        }
                    }
                    if let Ok(dt) = chrono::DateTime::parse_from_rfc3339(trimmed) {
                        return dt.timestamp_millis();
                    }
                }
            }
        }
        if let Some(sec) = expires_in_seconds {
            if sec >= 0 { return now_ms + sec * 1000; }
        }
        now_ms + 30 * 24 * 60 * 60 * 1000
    }
}

/// base64Url(buf) helper privat JS — diekspos untuk test/paritas (services/qoder.js:base64Url).
pub fn base64_url(buf: &[u8]) -> String { base64url(buf) }
