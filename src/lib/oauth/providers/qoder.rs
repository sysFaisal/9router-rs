//! port dari 9router src/lib/oauth/providers/qoder.js
//!
//! Factory provider device flow Qoder (`createQoderProvider`); intl dan CN
//! hanya berbeda config. PKCE+nonce+machineId lokal via `QoderService`.

#![allow(non_snake_case)]

use ::anyhow::Result;

use crate::oauth::constants::oauth::{qoder_config, OAuthConfig};
use crate::oauth::services::qoder::{PollResult, QoderService};

/// flowType provider asal.
pub const FLOW_TYPE: &str = "device_code";

/// config provider intl (QODER_CONFIG).
pub fn config() -> OAuthConfig { qoder_config() }

/// createQoderProvider(config) — bentuk registry untuk satu region.
#[derive(Debug, Clone)]
pub struct QoderProvider {
    pub cfg: OAuthConfig,
}

impl QoderProvider {
    pub fn new(cfg: OAuthConfig) -> Self { QoderProvider { cfg } }

    /// requestDeviceCode(cfg)
    pub async fn request_device_code(&self) -> Result<serde_json::Value> {
        let svc = QoderService::new(self.cfg.clone());
        let flow = svc.initiate_device_flow();
        let user_code = flow.nonce.chars().take(8).collect::<String>().to_uppercase();
        Ok(serde_json::json!({
            "device_code": flow.nonce.clone(),
            "user_code": user_code,
            "verification_uri": svc.login_url(),
            "verification_uri_complete": flow.verification_uri_complete,
            "expires_in": 300,
            "interval": 2,
            "codeVerifier": flow.code_verifier.clone(),
            "_qoderNonce": flow.nonce,
            "_qoderMachineId": flow.machine_id,
        }))
    }

    /// pollToken(cfg, deviceCode, codeVerifier, extraData)
    pub async fn poll_token(&self, device_code: &str, code_verifier: &str, extra: &serde_json::Value) -> Result<serde_json::Value> {
        let svc = QoderService::new(self.cfg.clone());
        let nonce = if !device_code.is_empty() { device_code.to_string() } else { extra.get("_qoderNonce").and_then(|v| v.as_str()).unwrap_or("").to_string() };
        let verifier = if !code_verifier.is_empty() { code_verifier.to_string() } else { extra.get("_qoderVerifier").and_then(|v| v.as_str()).unwrap_or("").to_string() };
        if nonce.is_empty() || verifier.is_empty() {
            return Ok(serde_json::json!({ "ok": false, "data": { "error": "invalid_request", "error_description": "Missing nonce/verifier" } }));
        }
        let result = match svc.poll_device_token(&nonce, &verifier).await {
            Ok(r) => r,
            Err(e) => return Ok(serde_json::json!({ "ok": false, "data": { "error": "poll_failed", "error_description": e.to_string() } })),
        };
        match result {
            PollResult::Pending => Ok(serde_json::json!({ "ok": false, "data": { "error": "authorization_pending" } })),
            PollResult::Ok { access_token, refresh_token, user_id, expire_time_ms, .. } => {
                let user_info = svc.fetch_user_info(&access_token).await;
                let now_ms = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis() as i64).unwrap_or(0);
                let remaining = (expire_time_ms - now_ms) / 1000;
                let expires_in = remaining.max(24 * 60 * 60);
                Ok(serde_json::json!({
                    "ok": true,
                    "data": {
                        "access_token": access_token,
                        "refresh_token": refresh_token,
                        "expires_in": expires_in,
                        "_qoderUserId": user_id,
                        "_qoderMachineId": extra.get("_qoderMachineId").and_then(|v| v.as_str()).unwrap_or(""),
                        "_qoderName": user_info.name,
                        "_qoderEmail": user_info.email,
                        "_qoderOrganizationId": user_info.organization_id,
                    },
                }))
            }
        }
    }

    /// mapTokens(tokens)
    pub fn map_tokens(&self, tokens: &serde_json::Value) -> serde_json::Value {
        map_tokens(tokens)
    }
}

/// createQoderProvider(config) — factory asal.
pub fn create_qoder_provider(cfg: OAuthConfig) -> QoderProvider {
    QoderProvider::new(cfg)
}

/// Provider intl default (export default asal).
pub fn provider() -> QoderProvider {
    QoderProvider::new(qoder_config())
}

/// mapTokens(tokens)
pub fn map_tokens(tokens: &serde_json::Value) -> serde_json::Value {
    let raw_email = tokens.get("_qoderEmail").and_then(|v| v.as_str()).unwrap_or("").trim().to_string();
    let display_name = tokens.get("_qoderName").and_then(|v| v.as_str()).unwrap_or("").trim().to_string();
    let user_id = tokens.get("_qoderUserId").and_then(|v| v.as_str()).unwrap_or("").to_string();
    let email = if !raw_email.is_empty() {
        serde_json::Value::String(raw_email)
    } else if !user_id.is_empty() {
        serde_json::json!(format!("qoder-user-{}", user_id))
    } else {
        serde_json::Value::Null
    };
    serde_json::json!({
        "accessToken": tokens.get("access_token").cloned().unwrap_or(serde_json::Value::Null),
        "refreshToken": tokens.get("refresh_token").cloned().unwrap_or(serde_json::Value::Null),
        "expiresIn": tokens.get("expires_in").cloned().unwrap_or(serde_json::Value::Null),
        "email": email,
        "displayName": if display_name.is_empty() { serde_json::Value::Null } else { serde_json::json!(display_name) },
        "providerSpecificData": {
            "authMethod": "device",
            "userId": user_id,
            "machineId": tokens.get("_qoderMachineId").and_then(|v| v.as_str()).unwrap_or(""),
            "organizationId": tokens.get("_qoderOrganizationId").and_then(|v| v.as_str()).unwrap_or(""),
        },
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn request_device_code_shape_no_network() {
        let p = provider();
        let d = p.request_device_code().await.unwrap();
        assert!(!d["device_code"].as_str().unwrap().is_empty(), "{d}");
        assert!(d["verification_uri_complete"].as_str().unwrap().contains("challenge="), "{d}");
        assert_eq!(d["interval"], 2);
    }

    #[test]
    fn map_tokens_email_fallback() {
        let t = serde_json::json!({ "access_token": "a", "refresh_token": "r", "expires_in": 9, "_qoderUserId": "u7", "_qoderMachineId": "m" });
        let m = map_tokens(&t);
        assert_eq!(m["email"], "qoder-user-u7");
    }
}
