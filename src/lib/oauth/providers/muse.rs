//! port dari 9router src/lib/oauth/providers/muse.js
//!
//! Muse Code subscription: device flow ke auth.meta.com lalu mint Model API
//! key (endpoint muse.ai/muse-code/key). postExchange retry transient
//! (429/5xx) maksimal 2x dengan jeda 5s/10s, sama seperti asal.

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

use crate::oauth::constants::oauth::{muse_config, OAuthConfig};

/// flowType provider asal.
pub const FLOW_TYPE: &str = "device_code";

/// MUSE_KEY_URL (muse.js asal).
pub const MUSE_KEY_URL: &str = "https://api.meta.ai/muse-code/key";
/// API_VERSION (muse.js asal).
pub const API_VERSION: &str = "1.0.0";

/// config provider (MUSE_CONFIG).
pub fn config() -> OAuthConfig { muse_config() }

async fn post_form_headers(url: &str, form: &[(&str, &str)]) -> Result<(bool, serde_json::Value, String)> {
    let resp = reqwest::Client::new().post(url)
        .header("Content-Type", "application/x-www-form-urlencoded")
        .header("Accept", "application/json")
        .header("x-api-version", API_VERSION)
        .form(form)
        .send().await?;
    let (ok, _status, data, text) = fetch_json_text(resp).await;
    Ok((ok, data, text))
}

/// requestDeviceCode(config)
pub async fn request_device_code(cfg: &OAuthConfig) -> Result<serde_json::Value> {
    let (ok, data, text) = post_form_headers(&cfg.deviceCodeUrl, &[("client_id", &cfg.clientId)]).await?;
    if !ok { anyhow::bail!("Muse Code device code request failed: {}", text); }
    Ok(data)
}

/// pollToken(config, deviceCode) — satu percobaan poll.
pub async fn poll_token(cfg: &OAuthConfig, device_code: &str) -> Result<serde_json::Value> {
    let (ok, mut data, text) = post_form_headers(&cfg.tokenUrl, &[
        ("grant_type", "urn:ietf:params:oauth:grant-type:device_code"),
        ("device_code", device_code),
        ("client_id", &cfg.clientId),
    ]).await?;
    if data.is_null() { data = serde_json::json!({ "error": "invalid_response", "error_description": text }); }
    let pending = s_field(&data, "error") == "authorization_pending" || s_field(&data, "error") == "slow_down";
    Ok(serde_json::json!({ "ok": ok || pending, "data": data }))
}

/// postExchange(tokens) — mint API key; error bila langganan tak aktif.
pub async fn post_exchange(tokens: &serde_json::Value) -> Result<serde_json::Value> {
    let access_token = s_field(tokens, "access_token");
    let mut attempt: u32 = 0;
    let (status, text) = loop {
        let resp = reqwest::Client::new().post(MUSE_KEY_URL)
            .header("Accept", "application/json")
            .header("Authorization", format!("Bearer {}", access_token))
            .header("Content-Type", "application/json")
            .header("x-api-version", API_VERSION)
            .json(&serde_json::json!({ "onboard": true }))
            .send().await?;
        let st = resp.status().as_u16();
        let transient = st == 429 || st >= 500;
        if !transient || attempt >= 2 {
            let t = resp.text().await.unwrap_or_default();
            break (st, t);
        }
        attempt += 1;
        tokio::time::sleep(std::time::Duration::from_millis(5000u64 * attempt as u64)).await;
    };
    if !(200..300).contains(&status) {
        let mut msg = format!("{} {}", status, text.chars().take(200).collect::<String>());
        if let Ok(err) = serde_json::from_str::<serde_json::Value>(&text) {
            let title = opt_s(&err, "title");
            let detail = opt_s(&err, "detail");
            if title.is_some() || detail.is_some() {
                let mut parts: Vec<String> = Vec::new();
                if let Some(t) = &title { parts.push(t.clone()); }
                if let Some(d) = &detail { parts.push(d.clone()); }
                msg = parts.join(": ");
                if let Some(u) = opt_s(&err, "action_url") { msg = format!("{} — {}", msg, u); }
            }
        }
        anyhow::bail!("Muse Code key mint failed: {}", msg);
    }
    let payload: serde_json::Value = serde_json::from_str(&text)
        .map_err(|_| anyhow!("Muse Code key mint returned invalid JSON"))?;
    if payload.get("is_subs_active").and_then(|v| v.as_bool()) == Some(false) {
        anyhow::bail!("Muse Code subscription is inactive — activate it on muse.ai first");
    }
    let action_url = opt_s(&payload, "action_url").or_else(|| opt_s(&payload, "require_payment_action_url"));
    let need_payment = payload.get("require_payment").and_then(|v| v.as_bool()) == Some(true);
    if s_field(&payload, "api_key").is_empty() && (need_payment || action_url.is_some()) {
        let suffix = action_url.as_deref().map(|u| format!(": {}", u)).unwrap_or_default();
        anyhow::bail!("Muse Code subscription required{}", suffix);
    }
    if s_field(&payload, "api_key").is_empty() {
        anyhow::bail!("Muse Code key response is missing api_key");
    }
    Ok(serde_json::json!({ "key": payload }))
}

/// mapTokens(tokens, extra)
pub fn map_tokens(tokens: &serde_json::Value, extra: Option<&serde_json::Value>) -> serde_json::Value {
    let payload = extra.and_then(|e| e.get("key")).cloned().unwrap_or(serde_json::json!({}));
    let email = opt_s(&payload, "user_email").map(|e| e.trim().to_lowercase());
    serde_json::json!({
        "accessToken": clone_or_null(&payload, "api_key"),
        "refreshToken": serde_json::Value::Null,
        "expiresIn": serde_json::Value::Null,
        "email": email.map(serde_json::Value::String).unwrap_or(serde_json::Value::Null),
        "providerSpecificData": {
            "authMethod": "device_code",
            "oauthAccessToken": clone_or_null(tokens, "access_token"),
            "subscriptionTier": clone_or_null(&payload, "subs_tier_name"),
        },
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn map_tokens_uses_minted_key() {
        let t = serde_json::json!({ "access_token": "meta-tok" });
        let e = serde_json::json!({ "key": { "api_key": "LLM|x", "user_email": "  A@X.ID ", "subs_tier_name": "Pro" } });
        let m = map_tokens(&t, Some(&e));
        assert_eq!(m["accessToken"], "LLM|x");
        assert_eq!(m["email"], "a@x.id");
        assert_eq!(m["providerSpecificData"]["oauthAccessToken"], "meta-tok");
    }
}
