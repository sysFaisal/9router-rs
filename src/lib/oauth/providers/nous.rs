//! port dari 9router src/lib/oauth/providers/nous.js
//!
//! Nous Portal device flow (RFC 8628) + mint agent key. Mint best-effort:
//! gagal di sini tidak menggagalkan login; apiKey jatuh ke access_token.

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

use crate::oauth::constants::oauth::{nous_config, OAuthConfig};

/// flowType provider asal.
pub const FLOW_TYPE: &str = "device_code";

/// config provider (NOUS_CONFIG, constants/oauth.rs).
pub fn config() -> OAuthConfig { nous_config() }

fn portal_base(cfg: &OAuthConfig) -> String {
    if cfg.authorizeUrl.is_empty() { "https://portal.nousresearch.com".to_string() }
    else { cfg.authorizeUrl.trim_end_matches('/').to_string() }
}

/// agentKeyUrl asal (`${portal}/api/oauth/agent-key`); di registry Rust
/// nilainya sama dengan refreshUrl nous.
pub fn agent_key_url(cfg: &OAuthConfig) -> String {
    if !cfg.refreshUrl.is_empty() { return cfg.refreshUrl.clone(); }
    format!("{}/api/oauth/agent-key", portal_base(cfg))
}

/// inferenceBaseUrl asal (NOUS_CONFIG.inferenceBaseUrl = baseUrl registry).
pub fn inference_base_url(cfg: &OAuthConfig) -> String {
    if !cfg.baseUrl.is_empty() { return cfg.baseUrl.clone(); }
    "https://inference-api.nousresearch.com/v1".to_string()
}

async fn post_form(url: &str, form: &[(&str, &str)]) -> Result<(bool, serde_json::Value, String)> {
    let resp = reqwest::Client::new().post(url)
        .header("Content-Type", "application/x-www-form-urlencoded")
        .header("Accept", "application/json")
        .form(form)
        .send().await?;
    let (ok, _status, data, text) = fetch_json_text(resp).await;
    Ok((ok, data, text))
}

/// requestDeviceCode(config)
pub async fn request_device_code(cfg: &OAuthConfig) -> Result<serde_json::Value> {
    let (ok, data, text) = post_form(&cfg.deviceCodeUrl, &[("client_id", &cfg.clientId), ("scope", &cfg.scope)]).await?;
    if !ok { anyhow::bail!("Nous device code request failed: {}", text); }
    Ok(serde_json::json!({
        "device_code": clone_or_null(&data, "device_code"),
        "user_code": clone_or_null(&data, "user_code"),
        "verification_uri": clone_or_null(&data, "verification_uri"),
        "verification_uri_complete": clone_or_null(&data, "verification_uri_complete"),
        "expires_in": clone_or_null(&data, "expires_in"),
        "interval": clone_or_null(&data, "interval"),
    }))
}

/// pollToken(config, deviceCode) — satu percobaan poll.
pub async fn poll_token(cfg: &OAuthConfig, device_code: &str) -> Result<serde_json::Value> {
    let (ok, mut data, text) = post_form(&cfg.tokenUrl, &[
        ("grant_type", "urn:ietf:params:oauth:grant-type:device_code"),
        ("client_id", &cfg.clientId),
        ("device_code", device_code),
    ]).await?;
    if data.is_null() { data = serde_json::json!({ "error": "invalid_response", "error_description": text }); }
    let pending = s_field(&data, "error") == "authorization_pending" || s_field(&data, "error") == "slow_down";
    Ok(serde_json::json!({ "ok": ok || pending, "data": data }))
}

/// postExchange(tokens) — mint agent key (best-effort; gagal -> {agentKey: null}).
pub async fn post_exchange(tokens: &serde_json::Value) -> Result<serde_json::Value> {
    let cfg = nous_config();
    let access_token = s_field(tokens, "access_token");
    let resp = reqwest::Client::new().post(agent_key_url(&cfg))
        .header("Content-Type", "application/json")
        .header("Accept", "application/json")
        .header("Authorization", format!("Bearer {}", access_token))
        .json(&serde_json::json!({ "min_ttl_seconds": 7200 }))
        .send().await;
    let resp = match resp {
        Ok(r) => r,
        Err(_) => return Ok(serde_json::json!({ "agentKey": serde_json::Value::Null })),
    };
    if !resp.status().is_success() {
        return Ok(serde_json::json!({ "agentKey": serde_json::Value::Null }));
    }
    let data: serde_json::Value = match resp.json().await { Ok(v) => v, Err(_) => return Ok(serde_json::json!({ "agentKey": serde_json::Value::Null })) };
    Ok(serde_json::json!({
        "agentKey": opt_s(&data, "api_key").map(serde_json::Value::String).unwrap_or(serde_json::Value::Null),
        "agentKeyId": clone_or_null(&data, "key_id"),
        "agentKeyExpiresAt": clone_or_null(&data, "expires_at"),
        "agentKeyExpiresIn": clone_or_null(&data, "expires_in"),
    }))
}

/// mapTokens(tokens, extra)
pub fn map_tokens(tokens: &serde_json::Value, extra: Option<&serde_json::Value>) -> serde_json::Value {
    let cfg = nous_config();
    let agent_key = extra.and_then(|e| e.get("agentKey")).filter(|v| !v.is_null()).cloned();
    let mut psd = serde_json::json!({ "inferenceBaseUrl": inference_base_url(&cfg) });
    if let Some(v) = extra.and_then(|e| e.get("agentKeyId")).filter(|v| !v.is_null()) { psd["agentKeyId"] = v.clone(); }
    if let Some(v) = extra.and_then(|e| e.get("agentKeyExpiresAt")).filter(|v| !v.is_null()) { psd["agentKeyExpiresAt"] = v.clone(); }
    serde_json::json!({
        "accessToken": clone_or_null(tokens, "access_token"),
        "refreshToken": clone_or_null(tokens, "refresh_token"),
        "expiresIn": clone_or_null(tokens, "expires_in"),
        "scope": clone_or_null(tokens, "scope"),
        "apiKey": agent_key.unwrap_or_else(|| clone_or_null(tokens, "access_token")),
        "providerSpecificData": psd,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn map_tokens_falls_back_to_access_token() {
        let t = serde_json::json!({ "access_token": "at", "refresh_token": "rt", "expires_in": 9, "scope": "s" });
        let m = map_tokens(&t, None);
        assert_eq!(m["apiKey"], "at");
        assert_eq!(m["providerSpecificData"]["inferenceBaseUrl"], "https://inference-api.nousresearch.com/v1");
    }
}
