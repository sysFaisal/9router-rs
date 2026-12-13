//! port dari 9router src/lib/oauth/providers/grok-cli.js
//!
//! Device code flow ke auth.x.ai; profil best-effort dari cli-chat-proxy.

#![allow(non_snake_case)]

use ::anyhow::{anyhow, Result};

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

use crate::oauth::constants::oauth::{grok_cli_config, OAuthConfig};
use crate::oauth::providerHelpers::{decode_xai_id_token_email, extract_email_from_access_token};
use crate::oauth::services::http::post_form;

/// flowType provider asal.
pub const FLOW_TYPE: &str = "device_code";
/// GROK_CLI_PAGER_USER_AGENT (open-sse/config/grokCli.js asal, versi 1.0.44).
pub const GROK_CLI_PAGER_USER_AGENT: &str = "grok-pager/1.0.44 grok-shell/1.0.44 (linux; x86_64)";
/// GROK_CLI_VERSION (open-sse/config/grokCli.js asal).
pub const GROK_CLI_VERSION: &str = "1.0.44";

/// config provider (GROK_CLI_CONFIG).
pub fn config() -> OAuthConfig { grok_cli_config() }

/// requestDeviceCode(config)
pub async fn request_device_code(cfg: &OAuthConfig) -> Result<serde_json::Value> {
    let mut form: Vec<(&str, String)> = vec![
        ("client_id", cfg.clientId.clone()),
        ("scope", cfg.scope.clone()),
    ];
    if !cfg.referrer.is_empty() {
        form.push(("referrer", cfg.referrer.clone()));
    }
    post_form(&cfg.deviceCodeUrl, &form, &[("User-Agent", GROK_CLI_PAGER_USER_AGENT.into())])
        .await.map_err(|e| anyhow!("Grok CLI device code request failed: {}", e))
}

/// pollToken(config, deviceCode) — satu percobaan poll.
pub async fn poll_token(cfg: &OAuthConfig, device_code: &str) -> Result<serde_json::Value> {
    let resp = reqwest::Client::new().post(&cfg.tokenUrl)
        .header("Content-Type", "application/x-www-form-urlencoded")
        .header("Accept", "application/json")
        .header("User-Agent", GROK_CLI_PAGER_USER_AGENT)
        .form(&[
            ("grant_type", "urn:ietf:params:oauth:grant-type:device_code"),
            ("device_code", device_code),
            ("client_id", cfg.clientId.as_str()),
        ])
        .send().await?;
    let (ok, _status, data, text) = fetch_json_text(resp).await;
    let data = if data.is_null() { serde_json::json!({ "error": "invalid_response", "error_description": text }) } else { data };
    let err = s_field(&data, "error");
    let pending = err == "authorization_pending" || err == "slow_down";
    Ok(serde_json::json!({ "ok": ok || pending, "data": data }))
}

/// postExchange(tokens) — profil best-effort (gagal -> {user: null}).
pub async fn post_exchange(tokens: &serde_json::Value) -> Result<serde_json::Value> {
    let access_token = s_field(tokens, "access_token");
    let result = async {
        let resp = reqwest::Client::new().get("https://cli-chat-proxy.grok.com/v1/user")
            .header("Authorization", format!("Bearer {}", access_token))
            .header("Accept", "application/json")
            .header("User-Agent", GROK_CLI_PAGER_USER_AGENT)
            .header("x-xai-token-auth", "xai-grok-cli")
            .header("x-grok-client-version", GROK_CLI_VERSION)
            .send().await.ok()?;
        if !resp.status().is_success() { return None; }
        resp.json::<serde_json::Value>().await.ok()
    }.await;
    Ok(serde_json::json!({ "user": result.unwrap_or(serde_json::Value::Null) }))
}

/// mapTokens(tokens, extra)
pub fn map_tokens(tokens: &serde_json::Value, extra: Option<&serde_json::Value>) -> serde_json::Value {
    let user = extra.and_then(|e| e.get("user")).cloned().unwrap_or(serde_json::Value::Null);
    let id_token = s_field(tokens, "id_token");
    let access_token = s_field(tokens, "access_token");
    let email = decode_xai_id_token_email(&id_token)
        .or_else(|| extract_email_from_access_token(&access_token))
        .or_else(|| opt_s(&user, "email"));
    let user_id = opt_s(&user, "userId").or_else(|| opt_s(&user, "principalId"));
    let display_name = {
        let first = opt_s(&user, "firstName").unwrap_or_default();
        let last = opt_s(&user, "lastName").unwrap_or_default();
        let joined = format!("{} {}", first, last).trim().to_string();
        if joined.is_empty() { None } else { Some(joined) }
    };
    let expires_at = match n_field(tokens, "expires_in") {
        Some(secs) if secs > 0 => {
            let now_ms = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis() as i64).unwrap_or(0);
            let dt = chrono::DateTime::from_timestamp_millis(now_ms + secs * 1000).unwrap_or_else(|| chrono::Utc::now());
            Some(dt.to_rfc3339_opts(chrono::SecondsFormat::Millis, true))
        }
        _ => None,
    };
    let mut mapped = serde_json::json!({
        "accessToken": clone_or_null(tokens, "access_token"),
        "refreshToken": tokens.get("refresh_token").and_then(|v| if v.is_null() { None } else { Some(v.clone()) }).unwrap_or(serde_json::Value::Null),
        "expiresIn": clone_or_null(tokens, "expires_in"),
        "scope": clone_or_null(tokens, "scope"),
        "providerSpecificData": {
            "authMethod": "device_code",
            "idToken": tokens.get("id_token").and_then(|v| if v.is_null() { None } else { Some(v.clone()) }).unwrap_or(serde_json::Value::Null),
            "email": email.clone().map(serde_json::Value::String).unwrap_or(serde_json::Value::Null),
            "userId": user_id.clone().map(serde_json::Value::String).unwrap_or(serde_json::Value::Null),
            "hasGrokCodeAccess": user.get("hasGrokCodeAccess").cloned().unwrap_or(serde_json::Value::Null),
            "subscriptionTier": user.get("subscriptionTier").cloned().unwrap_or(serde_json::Value::Null),
        },
    });
    if let Some(e) = expires_at { mapped["expiresAt"] = serde_json::json!(e); }
    if let Some(e) = email { mapped["email"] = serde_json::json!(e); }
    if let Some(d) = display_name { mapped["displayName"] = serde_json::json!(d); }
    mapped
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn map_tokens_shape_minimal() {
        let t = serde_json::json!({ "access_token": "a", "refresh_token": "r", "expires_in": 60, "id_token": "x.y.z" });
        let m = map_tokens(&t, None);
        assert_eq!(m["accessToken"], "a");
        assert_eq!(m["providerSpecificData"]["authMethod"], "device_code");
        assert!(m.get("expiresAt").is_some());
    }
}
