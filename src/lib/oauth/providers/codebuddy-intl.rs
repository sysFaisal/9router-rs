//! port dari 9router src/lib/oauth/providers/codebuddy-intl.js
//!
//! Browser OAuth polling flow: POST stateUrl lalu GET tokenUrl?state=...
//! (code 11217 = pending, code 0 = sukses).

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

use crate::oauth::constants::oauth::{codebuddy_intl_config, OAuthConfig};
use crate::oauth::services::http::url_encode_component;

/// flowType provider asal.
pub const FLOW_TYPE: &str = "device_code";

/// config provider (CODEBUDDY_INTL_CONFIG).
pub fn config() -> OAuthConfig { codebuddy_intl_config() }

const DOMAIN_STR: &str = "www.codebuddy.ai";

fn base_headers(domain: &str, cfg: &OAuthConfig) -> Vec<(&'static str, String)> {
    vec![
        ("Content-Type", "application/json".into()),
        ("Accept", "application/json".into()),
        ("User-Agent", cfg.userAgent.clone()),
        ("X-Requested-With", "XMLHttpRequest".into()),
        ("X-Domain", domain.to_string()),
        ("X-No-Authorization", "true".into()),
        ("X-No-User-Id", "true".into()),
        ("X-Product", "SaaS".into()),
    ]
}

/// requestDeviceCode(config)
pub async fn request_device_code(cfg: &OAuthConfig) -> Result<serde_json::Value> {
    let url = format!("{}?platform={}", cfg.stateUrl, cfg.platform);
    let mut req = reqwest::Client::new().post(&url).body("{}");
    for (k, v) in base_headers(DOMAIN_STR, cfg) { req = req.header(k, v); }
    let resp = req.send().await?;
    let (ok, _status, data, text) = fetch_json_text(resp).await;
    if !ok { anyhow::bail!("CodeBuddy state request failed: {}", text); }
    let inner = data.get("data").cloned().unwrap_or(serde_json::Value::Null);
    if data.get("code").and_then(|v| v.as_i64()) != Some(0)
        || inner.get("state").and_then(|v| v.as_str()).map(|s| s.is_empty()).unwrap_or(true)
        || inner.get("authUrl").and_then(|v| v.as_str()).map(|s| s.is_empty()).unwrap_or(true)
    {
        let msg = data.get("msg").and_then(|v| v.as_str()).unwrap_or("missing state/authUrl");
        anyhow::bail!("CodeBuddy state error: {}", msg);
    }
    Ok(serde_json::json!({
        "device_code": inner.get("state").cloned().unwrap_or(serde_json::Value::Null),
        "verification_uri": inner.get("authUrl").cloned().unwrap_or(serde_json::Value::Null),
        "user_code": "",
        "interval": if cfg.pollInterval > 0 { cfg.pollInterval / 1000 } else { 5 },
        "_isCodeBuddy": true,
    }))
}

/// pollToken(config, deviceCode) — satu percobaan poll GET.
pub async fn poll_token(cfg: &OAuthConfig, device_code: &str) -> Result<serde_json::Value> {
    let url = format!("{}?state={}", cfg.tokenUrl, url_encode_component(device_code));
    let mut req = reqwest::Client::new().get(&url);
    for (k, v) in base_headers(DOMAIN_STR, cfg) {
        if k == "Content-Type" { continue; }
        req = req.header(k, v);
    }
    req = req.header("X-No-Enterprise-Id", "true").header("X-No-Department-Info", "true");
    let resp = req.send().await?;
    let (ok, _status, data, _text) = fetch_json_text(resp).await;
    if !ok {
        return Ok(serde_json::json!({ "ok": false, "data": { "error": "request_failed" } }));
    }
    let inner = data.get("data").cloned().unwrap_or(serde_json::Value::Null);
    let code = data.get("code").and_then(|v| v.as_i64()).unwrap_or(-1);
    if code == 0 && inner.get("accessToken").and_then(|v| v.as_str()).map(|s| !s.is_empty()).unwrap_or(false) {
        return Ok(serde_json::json!({
            "ok": true,
            "data": {
                "access_token": inner.get("accessToken").cloned().unwrap_or(serde_json::Value::Null),
                "refresh_token": inner.get("refreshToken").and_then(|v| v.as_str()).unwrap_or(""),
                "token_type": inner.get("tokenType").and_then(|v| v.as_str()).filter(|s| !s.is_empty()).unwrap_or("Bearer"),
                "expires_in": inner.get("expiresIn").cloned().unwrap_or(serde_json::Value::Null),
            },
        }));
    }
    if code == 11217 {
        return Ok(serde_json::json!({ "ok": true, "data": { "error": "authorization_pending" } }));
    }
    Ok(serde_json::json!({
        "ok": false,
        "data": { "error": data.get("msg").and_then(|v| v.as_str()).unwrap_or("unknown_error") },
    }))
}

/// mapTokens(tokens)
pub fn map_tokens(tokens: &serde_json::Value) -> serde_json::Value {
    serde_json::json!({
        "accessToken": clone_or_null(tokens, "access_token"),
        "refreshToken": clone_or_null(tokens, "refresh_token"),
        "expiresIn": tokens.get("expires_in").and_then(|v| if v.is_null() { None } else { Some(v.clone()) }).unwrap_or(serde_json::json!(86400)),
        "providerSpecificData": {},
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn map_tokens_default_expiry() {
        let m = map_tokens(&serde_json::json!({ "access_token": "a" }));
        assert_eq!(m["expiresIn"], 86400);
    }
}
