//! port dari 9router src/lib/oauth/providers/kimi.js
//!
//! Device code flow Kimi Code. Header X-Msh-* mengikuti buildKimiHeaders
//! (open-sse/config/appConstants.js asal): platform "9router", versi dari
//! env npm_package_version (fallback "0.0.0"), deviceId stabil per sesi.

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

use crate::oauth::constants::oauth::{kimi_config, OAuthConfig};

/// flowType provider asal.
pub const FLOW_TYPE: &str = "device_code";

/// config provider (KIMI_CONFIG).
pub fn config() -> OAuthConfig { kimi_config() }

/// buildKimiHeaders(deviceId) — appConstants.js asal.
pub fn build_kimi_headers(device_id: Option<&str>) -> Vec<(&'static str, String)> {
    let os_name = std::env::consts::OS;
    let arch = std::env::consts::ARCH;
    let device_model = match os_name {
        "macos" => format!("macOS {}", arch),
        "windows" => format!("Windows {}", arch),
        "linux" => format!("Linux {}", arch),
        other => format!("{} {}", other, arch),
    };
    let device_name = std::env::var("HOSTNAME").ok().filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| "unknown".to_string());
    let resolved = match device_id {
        Some(d) if !d.trim().is_empty() => d.trim().to_string(),
        _ => format!("kimi-{}", std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis()).unwrap_or(0)),
    };
    let version = std::env::var("npm_package_version").ok().filter(|s| !s.trim().is_empty()).unwrap_or_else(|| "0.0.0".to_string());
    vec![
        ("X-Msh-Platform", "9router".to_string()),
        ("X-Msh-Version", version),
        ("X-Msh-Device-Name", device_name),
        ("X-Msh-Device-Model", device_model),
        ("X-Msh-Device-Id", resolved),
    ]
}

fn with_kimi_headers(req: reqwest::RequestBuilder, device_id: Option<&str>) -> reqwest::RequestBuilder {
    let mut r = req.header("Content-Type", "application/x-www-form-urlencoded").header("Accept", "application/json");
    for (k, v) in build_kimi_headers(device_id) { r = r.header(k, v); }
    r
}

/// requestDeviceCode(config)
pub async fn request_device_code(cfg: &OAuthConfig) -> Result<serde_json::Value> {
    let device_id = uuid::Uuid::new_v4().to_string();
    let resp = with_kimi_headers(reqwest::Client::new().post(&cfg.deviceCodeUrl), Some(&device_id))
        .form(&[("client_id", cfg.clientId.as_str())])
        .send().await?;
    let (ok, _status, data, text) = fetch_json_text(resp).await;
    if !ok { anyhow::bail!("Device code request failed: {}", text); }
    let authorize = if cfg.authorizeDeviceUrl.is_empty() { "https://www.kimi.com/code/authorize_device".to_string() } else { cfg.authorizeDeviceUrl.clone() };
    let verification = { let v = s_field(&data, "verification_uri"); if v.is_empty() { authorize.clone() } else { v } };
    let complete = { let v = s_field(&data, "verification_uri_complete"); if v.is_empty() { format!("{}?user_code={}", authorize, s_field(&data, "user_code")) } else { v } };
    let interval_val = n_field(&data, "interval").map(|i| serde_json::json!(i)).unwrap_or_else(|| serde_json::json!(5));
    Ok(serde_json::json!({
        "device_code": clone_or_null(&data, "device_code"),
        "user_code": clone_or_null(&data, "user_code"),
        "verification_uri": verification,
        "verification_uri_complete": complete,
        "expires_in": clone_or_null(&data, "expires_in"),
        "interval": interval_val,
        "_kimiDeviceId": device_id,
    }))
}

/// pollToken(config, deviceCode, codeVerifier, extraData)
pub async fn poll_token(cfg: &OAuthConfig, device_code: &str, _code_verifier: &str, extra: &serde_json::Value) -> Result<serde_json::Value> {
    let device_id = extra.get("_kimiDeviceId").and_then(|v| v.as_str()).filter(|s| !s.is_empty());
    let resp = with_kimi_headers(reqwest::Client::new().post(&cfg.tokenUrl), device_id)
        .form(&[("grant_type", "urn:ietf:params:oauth:grant-type:device_code"), ("client_id", cfg.clientId.as_str()), ("device_code", device_code)])
        .send().await?;
    let (ok, _status, mut data, _text) = fetch_json_text(resp).await;
    if data.is_null() { data = serde_json::json!({ "error": "invalid_response", "error_description": "non-json token response" }); }
    let err = s_field(&data, "error");
    if err == "authorization_pending" || err == "slow_down" {
        return Ok(serde_json::json!({ "ok": true, "data": data }));
    }
    if !s_field(&data, "access_token").is_empty() {
        if let Some(d) = device_id {
            if let Some(o) = data.as_object_mut() { o.insert("_kimiDeviceId".into(), serde_json::json!(d)); }
        }
    }
    let ok_out = ok || !s_field(&data, "access_token").is_empty() || !err.is_empty();
    Ok(serde_json::json!({ "ok": ok_out, "data": data }))
}

/// mapTokens(tokens)
pub fn map_tokens(tokens: &serde_json::Value) -> serde_json::Value {
    let mut psd = serde_json::json!({ "authMethod": "device_code" });
    if let Some(d) = tokens.get("_kimiDeviceId").filter(|v| !v.is_null()) { psd["deviceId"] = d.clone(); }
    serde_json::json!({
        "accessToken": clone_or_null(tokens, "access_token"),
        "refreshToken": clone_or_null(tokens, "refresh_token"),
        "expiresIn": clone_or_null(tokens, "expires_in"),
        "providerSpecificData": psd,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kimi_headers_shape() {
        let h = build_kimi_headers(Some("dev-1"));
        let m: std::collections::HashMap<&str, &String> = h.iter().map(|(k, v)| (*k, v)).collect();
        assert_eq!(m["X-Msh-Platform"], "9router");
        assert_eq!(m["X-Msh-Device-Id"], "dev-1");
        assert!(!m["X-Msh-Device-Model"].is_empty());
    }
}
