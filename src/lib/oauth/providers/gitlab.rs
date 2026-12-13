//! port dari 9router src/lib/oauth/providers/gitlab.js
//!
//! Authorization code + PKCE; baseUrl/clientId dari meta (mode oauth).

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

use crate::oauth::constants::oauth::{gitlab_config, OAuthConfig};
use crate::oauth::services::http::{encode_query, post_form};

/// flowType provider asal.
pub const FLOW_TYPE: &str = "authorization_code_pkce";

/// config provider (GITLAB_CONFIG).
pub fn config() -> OAuthConfig { gitlab_config() }

fn meta_base_url(cfg: &OAuthConfig, meta: &serde_json::Value) -> String {
    meta.get("baseUrl").and_then(|v| v.as_str()).filter(|s| !s.is_empty())
        .map(|s| s.to_string())
        .unwrap_or_else(|| cfg.defaultBaseUrl.clone())
}
fn meta_client_id(meta: &serde_json::Value) -> String {
    meta.get("clientId").and_then(|v| v.as_str()).unwrap_or("").to_string()
}
fn meta_client_secret(meta: &serde_json::Value) -> String {
    meta.get("clientSecret").and_then(|v| v.as_str()).unwrap_or("").to_string()
}

/// buildAuthUrl(config, redirectUri, state, codeChallenge, meta)
pub fn build_auth_url(cfg: &OAuthConfig, redirect_uri: &str, state: &str, code_challenge: &str, meta: &serde_json::Value) -> String {
    let base_url = meta_base_url(cfg, meta);
    let params: Vec<(&str, String)> = vec![
        ("client_id", meta_client_id(meta)),
        ("redirect_uri", redirect_uri.to_string()),
        ("response_type", "code".into()),
        ("state", state.to_string()),
        ("scope", cfg.scope.clone()),
        ("code_challenge", code_challenge.to_string()),
        ("code_challenge_method", cfg.codeChallengeMethod.clone()),
    ];
    format!("{}{}?{}", base_url.trim_end_matches('/'), cfg.authorizeUrlPath, encode_query(&params))
}

/// exchangeToken(config, code, redirectUri, codeVerifier, state, meta)
pub async fn exchange_token(cfg: &OAuthConfig, code: &str, redirect_uri: &str, code_verifier: &str, _state: &str, meta: &serde_json::Value) -> Result<serde_json::Value> {
    let base_url = meta_base_url(cfg, meta);
    let client_id = meta_client_id(meta);
    let client_secret = meta_client_secret(meta);
    let mut form: Vec<(&str, String)> = vec![
        ("client_id", client_id.clone()),
        ("grant_type", "authorization_code".into()),
        ("code", code.to_string()),
        ("redirect_uri", redirect_uri.to_string()),
        ("code_verifier", code_verifier.to_string()),
    ];
    if !client_secret.is_empty() {
        form.push(("client_secret", client_secret.clone()));
    }
    let url = format!("{}{}", base_url.trim_end_matches('/'), cfg.tokenUrlPath);
    let mut tokens = post_form(&url, &form, &[]).await
        .map_err(|e| anyhow!("GitLab token exchange failed: {}", e))?;
    // Fetch user info (best-effort -> {}).
    let access_token = tokens.get("access_token").and_then(|v| v.as_str()).unwrap_or("").to_string();
    let user_url = format!("{}{}", base_url.trim_end_matches('/'), cfg.userInfoUrlPath);
    let user = crate::oauth::services::http::get_json(&user_url, &[("Authorization", format!("Bearer {}", access_token))])
        .await.unwrap_or_else(|_| serde_json::json!({}));
    if let Some(obj) = tokens.as_object_mut() {
        obj.insert("_user".into(), user);
        obj.insert("_baseUrl".into(), serde_json::json!(base_url));
        obj.insert("_clientId".into(), serde_json::json!(client_id));
    }
    Ok(tokens)
}

/// mapTokens(tokens)
pub fn map_tokens(tokens: &serde_json::Value) -> serde_json::Value {
    let user = tokens.get("_user").cloned().unwrap_or(serde_json::Value::Null);
    let email_val = {
        let e = user.get("email").and_then(|v| v.as_str()).unwrap_or("");
        if e.is_empty() { user.get("public_email").and_then(|v| v.as_str()).unwrap_or("") } else { e }
    };
    serde_json::json!({
        "accessToken": clone_or_null(tokens, "access_token"),
        "refreshToken": clone_or_null(tokens, "refresh_token"),
        "expiresIn": clone_or_null(tokens, "expires_in"),
        "scope": clone_or_null(tokens, "scope"),
        "providerSpecificData": {
            "username": user.get("username").and_then(|v| v.as_str()).unwrap_or(""),
            "email": email_val,
            "name": user.get("name").and_then(|v| v.as_str()).unwrap_or(""),
            "baseUrl": clone_or_null(tokens, "_baseUrl"),
            "clientId": clone_or_null(tokens, "_clientId"),
            "authKind": "oauth",
        },
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn auth_url_uses_meta_client() {
        let cfg = config();
        let meta = serde_json::json!({ "clientId": "cid", "baseUrl": "https://gitlab.example.com" });
        let url = build_auth_url(&cfg, "http://localhost:1/cb", "st", "ch", &meta);
        assert!(url.starts_with("https://gitlab.example.com/oauth/authorize?"), "{url}");
        assert!(url.contains("client_id=cid"), "{url}");
    }
}
