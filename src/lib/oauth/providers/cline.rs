//! port dari 9router src/lib/oauth/providers/cline.js
//!
//! Registry authorization_code. exchangeToken: code adalah base64 JSON
//! (tokenData) — didekode lokal; gagal decode fallback POST tokenExchangeUrl.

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

use crate::oauth::constants::oauth::{cline_config, OAuthConfig};
use crate::oauth::services::http::encode_query;
use crate::oauth::utils::pkce::base64url_decode;

/// flowType provider asal.
pub const FLOW_TYPE: &str = "authorization_code";

/// config provider (CLINE_CONFIG).
pub fn config() -> OAuthConfig { cline_config() }

/// buildAuthUrl(config, redirectUri)
pub fn build_auth_url(cfg: &OAuthConfig, redirect_uri: &str) -> String {
    let params: Vec<(&str, String)> = vec![
        ("client_type", "extension".into()),
        ("callback_url", redirect_uri.to_string()),
        ("redirect_uri", redirect_uri.to_string()),
    ];
    format!("{}?{}", cfg.authorizeUrl, encode_query(&params))
}

pub(crate) fn base64_decode_std_pub(input: &str) -> Option<Vec<u8>> {
    // Buffer.from(x, "base64") JS: toleran terhadap padding hilang.
    let mut s = input.trim().to_string();
    while s.len() % 4 != 0 { s.push('='); }
    if let Some(v) = base64url_decode(&s) { return Some(v); }
    // alphabet standar (+/) dipetakan ke url-safe (-_) lalu coba lagi.
    let mapped: String = s.chars().map(|c| match c { '+' => '-', '/' => '_', other => other }).collect();
    base64url_decode(&mapped)
}

/// exchangeToken(config, code, redirectUri)
pub async fn exchange_token(cfg: &OAuthConfig, code: &str, redirect_uri: &str) -> Result<serde_json::Value> {
    // Jalur utama asal: code adalah base64 JSON tokenData.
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
    // Fallback: POST JSON ke tokenExchangeUrl.
    let url = if cfg.tokenExchangeUrl.is_empty() { cfg.tokenUrl.clone() } else { cfg.tokenExchangeUrl.clone() };
    let resp = reqwest::Client::new().post(&url)
        .header("Content-Type", "application/json").header("Accept", "application/json")
        .json(&serde_json::json!({ "grant_type": "authorization_code", "code": code, "client_type": "extension", "redirect_uri": redirect_uri }))
        .send().await?;
    let (ok, _status, data, text) = fetch_json_text(resp).await;
    if !ok { anyhow::bail!("Cline token exchange failed: {}", text); }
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

/// mapTokens(tokens)
pub fn map_tokens(tokens: &serde_json::Value) -> serde_json::Value {
    let expires_in = match tokens.get("expires_at") {
        Some(v) if !v.is_null() => {
            let ms = v.as_i64().or_else(|| v.as_str().and_then(|s| s.parse::<i64>().ok())).unwrap_or(0);
            if ms > 0 {
                let now_ms = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis() as i64).unwrap_or(0);
                ((ms - now_ms) / 1000).max(0)
            } else { 3600 }
        }
        _ => 3600,
    };
    serde_json::json!({
        "accessToken": clone_or_null(tokens, "access_token"),
        "refreshToken": clone_or_null(tokens, "refresh_token"),
        "expiresIn": expires_in,
        "email": clone_or_null(tokens, "email"),
        "providerSpecificData": { "firstName": clone_or_null(tokens, "firstName"), "lastName": clone_or_null(tokens, "lastName") },
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn base64_code_roundtrip_decodes() {
        let raw = br#"{"accessToken":"at","refreshToken":"rt","email":"e@x"}"#;
        let code = crate::oauth::services::http::base64_std(raw);
        let code = code.trim_end_matches('=');
        let decoded = base64_decode_std_pub(code).and_then(|b| String::from_utf8(b).ok());
        assert!(decoded.unwrap().contains("\"accessToken\":\"at\""));
    }
}
