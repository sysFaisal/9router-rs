//! port dari 9router src/lib/oauth/providers/kiro.js
//!
//! Provider registry device_code untuk AWS SSO OIDC. Register-client +
//! device-authorization + satu kali poll token didelegasikan ke
//! `crate::oauth::services::kiro::KiroService` (sudah diport, termasuk
//! guard region `assert_valid_aws_region`). Token exchange dikembalikan
//! sebagai `serde_json::Value`; penyimpanan DB tugas route handler.

#![allow(non_snake_case)]

use ::anyhow::{anyhow, Result};

use crate::oauth::constants::oauth::{assert_valid_aws_region, kiro_config, OAuthConfig};
use crate::oauth::providerHelpers::extract_email_from_access_token;
use crate::oauth::services::kiro::KiroService;


pub(crate) fn err_text(t: &serde_json::Value) -> String {
    t.as_str().unwrap_or("").to_string()
}
pub(crate) fn str_field(v: &serde_json::Value, key: &str) -> String {
    v.get(key).and_then(|x| x.as_str()).unwrap_or("").to_string()
}
pub(crate) fn opt_str_field(v: &serde_json::Value, key: &str) -> Option<String> {
    let s = v.get(key).and_then(|x| x.as_str())?;
    if s.trim().is_empty() { None } else { Some(s.to_string()) }
}
pub(crate) fn num_field(v: &serde_json::Value, key: &str) -> Option<i64> {
    v.get(key).and_then(|x| x.as_i64())
}
pub(crate) fn clone_or_null(v: &serde_json::Value, key: &str) -> serde_json::Value {
    v.get(key).cloned().unwrap_or(serde_json::Value::Null)
}
pub(crate) async fn fetch_json_text(resp: reqwest::Response) -> (bool, u16, serde_json::Value, String) {
    let ok = resp.status().is_success();
    let status = resp.status().as_u16();
    let text = resp.text().await.unwrap_or_default();
    let json = serde_json::from_str::<serde_json::Value>(&text).unwrap_or(serde_json::Value::Null);
    (ok, status, json, text)
}
pub(crate) fn poll_ok(data: &serde_json::Value) -> (bool, serde_json::Value) {
    (str_field(data, "access_token") != "" || !data.get("access_token").map(|v| v.is_null()).unwrap_or(true), data.clone())
}
pub(crate) fn poll_result(ok: bool, data: serde_json::Value) -> serde_json::Value {
    serde_json::json!({ "ok": ok, "data": data })
}
pub(crate) fn str_or<'a>(v: &'a serde_json::Value, key: &str, fallback: &'a str) -> &'a str {
    v.get(key).and_then(|x| x.as_str()).filter(|s| !s.trim().is_empty()).unwrap_or(fallback)
}

/// config provider (KIRO_CONFIG).
pub fn config() -> OAuthConfig {
    kiro_config()
}

/// flowType provider asal.
pub const FLOW_TYPE: &str = "device_code";

/// Pilihan requestDeviceCode (asal: options.region/startUrl/authMethod).
#[derive(Debug, Clone, Default)]
pub struct KiroRequestOptions {
    pub region: Option<String>,
    pub start_url: Option<String>,
    pub auth_method: Option<String>,
}

fn region_of(options: &KiroRequestOptions) -> String {
    match options.region.as_deref() {
        Some(r) if !r.trim().is_empty() => r.trim().to_string(),
        _ => "us-east-1".into(),
    }
}

fn start_url_of(cfg: &OAuthConfig, options: &KiroRequestOptions) -> String {
    match options.start_url.as_deref() {
        Some(s) if !s.trim().is_empty() => s.trim().to_string(),
        _ => cfg.startUrl.clone(),
    }
}

fn auth_method_of(options: &KiroRequestOptions) -> String {
    if options.auth_method.as_deref() == Some("idc") {
        "idc".into()
    } else {
        "builder-id".into()
    }
}

/// requestDeviceCode(config, codeChallenge, options) — register client lalu
/// device authorization; region divalidasi dengan pola yang sama seperti asal
/// (SSRF guard) SEBELUM request jaringan apa pun.
pub async fn request_device_code(
    cfg: &OAuthConfig,
    _code_challenge: &str,
    options: &KiroRequestOptions,
) -> Result<serde_json::Value> {
    let region = region_of(options);
    // Pola sama persis seperti asal: ^[a-z]{2}-[a-z]+-\d{1,2}$ (constants).
    assert_valid_aws_region(&region).map_err(|e| anyhow!("{}", e))?;
    let start_url = start_url_of(cfg, options);
    let auth_method = auth_method_of(options);
    let svc = KiroService::new();
    let client = svc.register_client(Some(&region)).await?;
    let device = svc
        .start_device_authorization(&client.client_id, &client.client_secret, &start_url, Some(&region))
        .await?;
    Ok(serde_json::json!({
        "device_code": device.device_code,
        "user_code": device.user_code,
        "verification_uri": device.verification_uri,
        "verification_uri_complete": if device.verification_uri_complete.is_empty() {
            serde_json::Value::Null
        } else {
            serde_json::json!(device.verification_uri_complete)
        },
        "expires_in": device.expires_in,
        "interval": if device.interval == 0 { 5 } else { device.interval },
        "_clientId": client.client_id,
        "_clientSecret": client.client_secret,
        "_region": region,
        "_authMethod": auth_method,
        "_startUrl": start_url,
    }))
}

/// Extra data poll (asal: extraData._clientId/_clientSecret/_region/...).
#[derive(Debug, Clone, Default)]
pub struct KiroPollExtra {
    pub client_id: Option<String>,
    pub client_secret: Option<String>,
    pub region: Option<String>,
    pub auth_method: Option<String>,
    pub start_url: Option<String>,
}

impl KiroPollExtra {
    pub fn from_value(v: &serde_json::Value) -> Self {
        KiroPollExtra {
            client_id: opt_str_field(v, "_clientId"),
            client_secret: opt_str_field(v, "_clientSecret"),
            region: opt_str_field(v, "_region"),
            auth_method: opt_str_field(v, "_authMethod"),
            start_url: opt_str_field(v, "_startUrl"),
        }
    }
}

/// pollToken(config, deviceCode, codeVerifier, extraData) — satu percobaan poll.
pub async fn poll_token(
    _cfg: &OAuthConfig,
    device_code: &str,
    _code_verifier: &str,
    extra: &KiroPollExtra,
) -> Result<serde_json::Value> {
    let region = extra.region.clone().filter(|r| !r.trim().is_empty()).unwrap_or_else(|| "us-east-1".into());
    assert_valid_aws_region(&region).map_err(|e| anyhow!("{}", e))?;
    let client_id = extra.client_id.clone().unwrap_or_default();
    let client_secret = extra.client_secret.clone().unwrap_or_default();
    let result = KiroService::new()
        .poll_device_token(&client_id, &client_secret, device_code, Some(&region))
        .await?;
    if result.success {
        if let Some(t) = result.tokens {
            return Ok(poll_result(true, serde_json::json!({
                "access_token": t.access_token,
                "refresh_token": t.refresh_token,
                "expires_in": t.expires_in,
                "profile_arn": t.profile_arn.clone().map(serde_json::Value::String).unwrap_or(serde_json::Value::Null),
                "_clientId": extra.client_id.clone().map(serde_json::Value::String).unwrap_or(serde_json::Value::Null),
                "_clientSecret": extra.client_secret.clone().map(serde_json::Value::String).unwrap_or(serde_json::Value::Null),
                "_region": extra.region.clone().map(serde_json::Value::String).unwrap_or(serde_json::Value::Null),
                "_authMethod": extra.auth_method.clone().map(serde_json::Value::String).unwrap_or(serde_json::Value::Null),
                "_startUrl": extra.start_url.clone().map(serde_json::Value::String).unwrap_or(serde_json::Value::Null),
            })));
        }
    }
    let mut data = serde_json::json!({
        "error": result.error.clone().unwrap_or_else(|| "authorization_pending".into()),
    });
    if let Some(d) = &result.error_description {
        data["error_description"] = serde_json::json!(d);
    }
    Ok(poll_result(false, data))
}

/// mapTokens(tokens)
pub fn map_tokens(tokens: &serde_json::Value) -> serde_json::Value {
    let cfg = kiro_config();
    let access_token = str_field(tokens, "access_token");
    let email = extract_email_from_access_token(&access_token);
    serde_json::json!({
        "accessToken": clone_or_null(tokens, "access_token"),
        "refreshToken": clone_or_null(tokens, "refresh_token"),
        "expiresIn": clone_or_null(tokens, "expires_in"),
        "email": email.map(serde_json::Value::String).unwrap_or(serde_json::Value::Null),
        "providerSpecificData": {
            "profileArn": tokens.get("profile_arn").cloned().unwrap_or(serde_json::Value::Null),
            "clientId": clone_or_null(tokens, "_clientId"),
            "clientSecret": clone_or_null(tokens, "_clientSecret"),
            "region": opt_str_field(tokens, "_region").unwrap_or_else(|| "us-east-1".into()),
            "authMethod": opt_str_field(tokens, "_authMethod").unwrap_or_else(|| "builder-id".into()),
            "startUrl": opt_str_field(tokens, "_startUrl").unwrap_or(cfg.startUrl.clone()),
        },
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    // SSRF guard: region tak valid ditolak SEBELUM jaringan (pola asal).
    #[tokio::test]
    async fn invalid_region_rejected_before_network() {
        let cfg = config();
        for bad in ["", "US-EAST-1", "us-east-1.evil.com", "us-east-1@evil.com", "u-east-1", "us_east_1", "../x"] {
            // string kosong berarti default us-east-1 di asal; lewati kasus itu.
            if bad.is_empty() {
                continue;
            }
            let opts = KiroRequestOptions { region: Some(bad.to_string()), ..Default::default() };
            let err = request_device_code(&cfg, "", &opts).await.unwrap_err().to_string();
            assert!(err.contains("Invalid region"), "{bad}: {err}");
        }
    }

    #[tokio::test]
    async fn poll_invalid_region_rejected() {
        let cfg = config();
        let extra = KiroPollExtra { region: Some("bad region!".into()), ..Default::default() };
        let err = poll_token(&cfg, "dc", "", &extra).await.unwrap_err().to_string();
        assert!(err.contains("Invalid region"), "{err}");
    }
}
