//! port dari 9router src/lib/oauth/providers/kilocode.js
//!
//! Device code flow Kilo Code; profil best-effort untuk orgId.

#![allow(non_snake_case)]

use ::anyhow::Result;

fn s_field(v: &serde_json::Value, k: &str) -> String { v.get(k).and_then(|x| x.as_str()).unwrap_or("").to_string() }
fn opt_s(v: &serde_json::Value, k: &str) -> Option<String> { let s = v.get(k).and_then(|x| x.as_str())?; if s.trim().is_empty() { None } else { Some(s.to_string()) } }
fn n_field(v: &serde_json::Value, k: &str) -> Option<i64> { v.get(k).and_then(|x| x.as_i64()) }
fn clone_or_null(v: &serde_json::Value, k: &str) -> serde_json::Value { v.get(k).cloned().unwrap_or(serde_json::Value::Null) }
async fn fetch_json_text(resp: reqwest::Response) -> (bool, u16, serde_json::Value, String) {
    let ok = resp.status().is_success(); let status = resp.status().as_u16();
    let text = resp.text().await.unwrap_or_default();
    let json = serde_json::from_str::<serde_json::Value>(&text).unwrap_or(serde_json::Value::Null);
    (ok, status, json, text)
}

use crate::oauth::constants::oauth::{kilocode_config, OAuthConfig};

/// flowType provider asal.
pub const FLOW_TYPE: &str = "device_code";

/// config provider (KILOCODE_CONFIG).
pub fn config() -> OAuthConfig { kilocode_config() }

/// requestDeviceCode(config)
pub async fn request_device_code(cfg: &OAuthConfig) -> Result<serde_json::Value> {
    let resp = reqwest::Client::new().post(&cfg.initiateUrl)
        .header("Content-Type", "application/json")
        .send().await?;
    let (ok, status, data, text) = fetch_json_text(resp).await;
    if !ok {
        if status == 429 { anyhow::bail!("Too many pending authorization requests. Please try again later."); }
        anyhow::bail!("Device auth initiation failed: {}", text);
    }
    Ok(serde_json::json!({
        "device_code": clone_or_null(&data, "code"),
        "user_code": clone_or_null(&data, "code"),
        "verification_uri": clone_or_null(&data, "verificationUrl"),
        "verification_uri_complete": clone_or_null(&data, "verificationUrl"),
        "expires_in": n_field(&data, "expiresIn").unwrap_or(300),
        "interval": 3,
    }))
}

/// pollToken(config, deviceCode) — satu percobaan poll.
pub async fn poll_token(cfg: &OAuthConfig, device_code: &str) -> Result<serde_json::Value> {
    let url = format!("{}/{}", cfg.pollUrlBase.trim_end_matches('/'), device_code);
    let resp = reqwest::Client::new().get(&url).send().await?;
    let status = resp.status().as_u16();
    let (ok, _s, data, _t) = fetch_json_text(resp).await;
    if status == 202 { return Ok(serde_json::json!({ "ok": false, "data": { "error": "authorization_pending" } })); }
    if status == 403 { return Ok(serde_json::json!({ "ok": false, "data": { "error": "access_denied", "error_description": "Authorization denied by user" } })); }
    if status == 410 { return Ok(serde_json::json!({ "ok": false, "data": { "error": "expired_token", "error_description": "Authorization code expired" } })); }
    if !ok { return Ok(serde_json::json!({ "ok": false, "data": { "error": "poll_failed", "error_description": format!("Poll failed: {}", status) } })); }
    if s_field(&data, "status") == "approved" && !s_field(&data, "token").is_empty() {
        let token = s_field(&data, "token");
        let mut org_id: Option<String> = None;
        if let Ok(profile_resp) = reqwest::Client::new().get(&format!("{}/api/profile", cfg.apiBaseUrl.trim_end_matches('/')))
            .header("Authorization", format!("Bearer {}", token)).send().await {
            if profile_resp.status().is_success() {
                if let Ok(profile) = profile_resp.json::<serde_json::Value>().await {
                    org_id = profile.get("organizations").and_then(|v| v.as_array())
                        .and_then(|a| a.first()).and_then(|o| o.get("id")).and_then(|v| v.as_str()).map(|s| s.to_string());
                }
            }
        }
        let mut out = serde_json::json!({
            "access_token": token,
            "_userEmail": clone_or_null(&data, "userEmail"),
        });
        if let Some(o) = org_id { out["_orgId"] = serde_json::json!(o); }
        return Ok(serde_json::json!({ "ok": true, "data": out }));
    }
    Ok(serde_json::json!({ "ok": false, "data": { "error": "authorization_pending" } }))
}

/// mapTokens(tokens)
pub fn map_tokens(tokens: &serde_json::Value) -> serde_json::Value {
    let mut mapped = serde_json::json!({
        "accessToken": clone_or_null(tokens, "access_token"),
        "refreshToken": serde_json::Value::Null,
        "expiresIn": serde_json::Value::Null,
        "email": clone_or_null(tokens, "_userEmail"),
    });
    if let Some(o) = tokens.get("_orgId").filter(|v| !v.is_null()) {
        mapped["providerSpecificData"] = serde_json::json!({ "orgId": o.clone() });
    }
    mapped
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn map_tokens_shape() {
        let m = map_tokens(&serde_json::json!({ "access_token": "a", "_userEmail": "e@x", "_orgId": "o1" }));
        assert_eq!(m["providerSpecificData"]["orgId"], "o1");
    }
}
