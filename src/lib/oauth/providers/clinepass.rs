//! port dari 9router src/lib/oauth/providers/clinepass.js
//!
//! Sama dengan cline kecuali tokenUrl (bukan tokenExchangeUrl) dan pesan error.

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

use crate::oauth::constants::oauth::{clinepass_config, OAuthConfig};
use crate::oauth::providers::cline::{base64_decode_std_pub, build_auth_url as cline_build_auth_url, map_tokens as cline_map_tokens};

/// flowType provider asal.
pub const FLOW_TYPE: &str = "authorization_code";

/// config provider (CLINEPASS_CONFIG).
pub fn config() -> OAuthConfig { clinepass_config() }

/// buildAuthUrl(config, redirectUri) — sama bentuknya dengan cline.
#[allow(deprecated)]
pub fn build_auth_url(cfg: &OAuthConfig, redirect_uri: &str) -> String {
    cline_build_auth_url(cfg, redirect_uri)
}

/// exchangeToken(config, code, redirectUri)
pub async fn exchange_token(cfg: &OAuthConfig, code: &str, redirect_uri: &str) -> Result<serde_json::Value> {
    let decoded = base64_decode_std_pub(code)
        .and_then(|b| String::from_utf8(b).ok())
        .and_then(|text| {
            let last = text.rfind('}')?;
            serde_json::from_str::<serde_json::Value>(&text[..=last]).ok()
        });
    if let Some(td) = decoded {
        return Ok(serde_json::json!({
            "access_token": clone_or_null(&td, "accessToken"),
            "refresh_token": clone_or_null(&td, "refreshToken"),
            "email": clone_or_null(&td, "email"),
            "firstName": clone_or_null(&td, "firstName"),
            "lastName": clone_or_null(&td, "lastName"),
            "expires_at": clone_or_null(&td, "expiresAt"),
        }));
    }
    let url = if cfg.tokenExchangeUrl.is_empty() { cfg.tokenUrl.clone() } else { cfg.tokenExchangeUrl.clone() };
    let resp = reqwest::Client::new().post(&url)
        .header("Content-Type", "application/json").header("Accept", "application/json")
        .json(&serde_json::json!({ "grant_type": "authorization_code", "code": code, "client_type": "extension", "redirect_uri": redirect_uri }))
        .send().await?;
    let (ok, _status, data, text) = fetch_json_text(resp).await;
    if !ok { anyhow::bail!("ClinePass token exchange failed: {}", text); }
    let inner = data.get("data").cloned().unwrap_or(serde_json::Value::Null);
    let pick = |o: &serde_json::Value, ks: &[&str]| -> serde_json::Value {
        for k in ks { if let Some(v) = o.get(*k) { if !v.is_null() { return v.clone(); } } }
        serde_json::Value::Null
    };
    let at = pick(&inner, &["accessToken"]); let at = if at.is_null() { pick(&data, &["accessToken"]) } else { at };
    let rt = pick(&inner, &["refreshToken"]); let rt = if rt.is_null() { pick(&data, &["refreshToken"]) } else { rt };
    let em = inner.get("userInfo").and_then(|u| u.get("email")).cloned().unwrap_or_else(|| serde_json::json!(""));
    let ex = pick(&inner, &["expiresAt"]); let ex = if ex.is_null() { pick(&data, &["expiresAt"]) } else { ex };
    Ok(serde_json::json!({
        "access_token": at,
        "refresh_token": rt,
        "email": em,
        "expires_at": ex,
    }))
}

/// mapTokens(tokens) — sama dengan cline.
pub fn map_tokens(tokens: &serde_json::Value) -> serde_json::Value {
    cline_map_tokens(tokens)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn auth_url_shape() {
        let url = build_auth_url(&config(), "http://localhost:1/cb");
        assert!(url.contains("client_type=extension"), "{url}");
    }
}
