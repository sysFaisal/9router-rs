//! port dari 9router src/lib/oauth/providers/windsurf.js
//!
//! Windsurf browser OAuth: windsurf.com/signin → callback lokal (firebase
//! JWT) → RegisterUser → apiKey. Paste-token mode menerima sk-ws- apiKey
//! langsung atau firebase JWT mentah.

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

use crate::oauth::constants::oauth::{windsurf_config, WindsurfConfig};
use crate::oauth::providers::_shared::extract_json_path;
use crate::oauth::services::http::encode_query;

/// flowType provider asal.
pub const FLOW_TYPE: &str = "authorization_code";

/// config provider (WINDSURF_CONFIG).
pub fn config() -> WindsurfConfig { windsurf_config() }

/// callbackPath provider asal.
pub fn callback_path() -> String { windsurf_config().callbackPath.clone() }

async fn windsurf_seat_request(cfg: &WindsurfConfig, base_url: &str, path: &str, body: &serde_json::Value) -> Result<serde_json::Value> {
    let url = format!("{}{}", base_url.trim_end_matches('/'), path);
    let resp = reqwest::Client::new().post(&url)
        .header("Accept", "application/json")
        .header("Content-Type", "application/json")
        .header("User-Agent", cfg.userAgent.clone())
        .json(body)
        .send().await?;
    let status = resp.status().as_u16();
    let text = resp.text().await.unwrap_or_default();
    if !(200..300).contains(&status) {
        anyhow::bail!("Windsurf {} HTTP {}: {}", path, status, text.chars().take(200).collect::<String>());
    }
    serde_json::from_str(&text).map_err(|_| anyhow!("Windsurf {} invalid JSON", path))
}

fn query_str_of(text: &str) -> String {
    let mut q = text.trim().to_string();
    if let Some(i) = q.find('?') { q = q[i + 1..].to_string(); }
    if q.starts_with('#') { q = q[1..].to_string(); }
    q
}

fn parse_query(query: &str) -> std::collections::HashMap<String, String> {
    let mut map = std::collections::HashMap::new();
    for pair in query.split('&') {
        if pair.is_empty() { continue; }
        let (k, v) = match pair.split_once('=') { Some((k, v)) => (k, v), None => (pair, "") };
        let dec = |s: &str| s.replace('+', " ").replace("%20", " ");
        map.insert(dec(k), dec(v));
    }
    map
}

fn pick_param(params: &std::collections::HashMap<String, String>, keys: &[&str]) -> Option<String> {
    for k in keys {
        if let Some(v) = params.get(*k) {
            if !v.trim().is_empty() { return Some(v.trim().to_string()); }
        }
    }
    None
}

/// parseWindsurfCallback(raw, expectedState) — {firebaseIdToken}
pub fn parse_windsurf_callback(raw: &str, expected_state: Option<&str>) -> Result<String> {
    let params = parse_query(&query_str_of(raw));
    if let Some(err) = pick_param(&params, &["error"]) {
        let desc = pick_param(&params, &["error_description"]);
        anyhow::bail!("Windsurf auth failed: {}{}", err, desc.map(|d| format!(" ({})", d)).unwrap_or_default());
    }
    let access_token = pick_param(&params, &["access_token", "token"])
        .ok_or_else(|| anyhow!("Windsurf callback missing access_token"))?;
    if let Some(exp) = expected_state {
        if !exp.is_empty() {
            if let Some(st) = pick_param(&params, &["state"]) {
                if st != exp { anyhow::bail!("Windsurf callback state mismatch"); }
            }
        }
    }
    Ok(access_token)
}

async fn fetch_windsurf_register_user(cfg: &WindsurfConfig, firebase_id_token: &str) -> Result<serde_json::Value> {
    let data = windsurf_seat_request(cfg, &cfg.registerApiBaseUrl, &cfg.registerPath,
        &serde_json::json!({ "firebase_id_token": firebase_id_token })).await?;
    let api_key = extract_json_path(&data, &[&["apiKey"], &["api_key"]])
        .ok_or_else(|| anyhow!("Windsurf RegisterUser missing apiKey"))?;
    let api_server_url = extract_json_path(&data, &[&["apiServerUrl"], &["api_server_url"]])
        .unwrap_or_else(|| cfg.defaultApiServerUrl.clone());
    let name = extract_json_path(&data, &[&["name"]]);
    Ok(serde_json::json!({ "apiKey": api_key, "apiServerUrl": api_server_url, "name": name }))
}

async fn fetch_windsurf_user_info(cfg: &WindsurfConfig, api_server_url: &str, firebase_id_token: &str) -> serde_json::Value {
    let attempt = async {
        let auth_res = windsurf_seat_request(cfg, api_server_url, &cfg.oneTimeAuthPath,
            &serde_json::json!({ "firebaseIdToken": firebase_id_token })).await.ok()?;
        let auth_token = extract_json_path(&auth_res, &[&["authToken"], &["auth_token"]])?;
        let user_res = windsurf_seat_request(cfg, api_server_url, &cfg.currentUserPath,
            &serde_json::json!({ "authToken": auth_token, "includeSubscription": true })).await.ok()?;
        let user = user_res.get("user").cloned().unwrap_or(user_res);
        let email = extract_json_path(&user, &[&["email"]]).map(serde_json::Value::String).unwrap_or(serde_json::Value::Null);
        let name = extract_json_path(&user, &[&["name"]]).map(serde_json::Value::String).unwrap_or(serde_json::Value::Null);
        Some(serde_json::json!({ "email": email, "name": name }))
    }.await;
    attempt.unwrap_or_else(|| serde_json::json!({ "email": serde_json::Value::Null, "name": serde_json::Value::Null }))
}

/// buildAuthUrl(config, redirectUri, state)
pub fn build_auth_url(cfg: &WindsurfConfig, redirect_uri: &str, state: &str) -> String {
    let params: Vec<(&str, String)> = vec![
        ("response_type", "token".into()),
        ("client_id", cfg.clientId.clone()),
        ("redirect_uri", redirect_uri.to_string()),
        ("state", state.to_string()),
        ("prompt", "login".into()),
        ("redirect_parameters_type", "query".into()),
        ("workflow", "onboarding".into()),
    ];
    format!("{}{}?{}", cfg.authBaseUrl, cfg.signInPath, encode_query(&params))
}

/// exchangeToken(config, code, redirectUri, codeVerifier, state)
pub async fn exchange_token(cfg: &WindsurfConfig, code: &str, _redirect_uri: &str, _code_verifier: &str, state: &str) -> Result<serde_json::Value> {
    let trimmed = code.trim();
    let looks_callback = trimmed.contains('?') || trimmed.contains("access_token=");
    if !looks_callback {
        let clean = {
            let lower = trimmed.to_lowercase();
            if lower.starts_with("bearer ") { trimmed[7..].trim().to_string() } else { trimmed.to_string() }
        };
        if clean.starts_with("sk-ws-") {
            return Ok(serde_json::json!({
                "accessToken": clean,
                "refreshToken": serde_json::Value::Null,
                "expiresIn": serde_json::Value::Null,
                "apiServerUrl": cfg.defaultApiServerUrl.clone(),
                "firebaseIdToken": serde_json::Value::Null,
                "_authMethod": "imported",
            }));
        }
        let reg = fetch_windsurf_register_user(cfg, &clean).await?;
        return Ok(serde_json::json!({
            "accessToken": clone_or_null(&reg, "apiKey"),
            "refreshToken": serde_json::Value::Null,
            "expiresIn": serde_json::Value::Null,
            "apiServerUrl": clone_or_null(&reg, "apiServerUrl"),
            "firebaseIdToken": clean,
            "_authMethod": "imported",
        }));
    }
    let firebase_id_token = parse_windsurf_callback(trimmed, Some(state))?;
    let reg = fetch_windsurf_register_user(cfg, &firebase_id_token).await?;
    Ok(serde_json::json!({
        "accessToken": clone_or_null(&reg, "apiKey"),
        "refreshToken": serde_json::Value::Null,
        "expiresIn": serde_json::Value::Null,
        "apiServerUrl": clone_or_null(&reg, "apiServerUrl"),
        "firebaseIdToken": firebase_id_token,
        "_authMethod": "oauth",
    }))
}

/// postExchange(tokens)
pub async fn post_exchange(tokens: &serde_json::Value) -> Result<serde_json::Value> {
    let cfg = windsurf_config();
    let firebase = tokens.get("firebaseIdToken").and_then(|v| v.as_str()).unwrap_or("");
    if firebase.is_empty() {
        return Ok(serde_json::json!({ "userInfo": { "email": serde_json::Value::Null, "name": serde_json::Value::Null } }));
    }
    let api_server = tokens.get("apiServerUrl").and_then(|v| v.as_str()).unwrap_or(&cfg.defaultApiServerUrl);
    let info = fetch_windsurf_user_info(&cfg, api_server, firebase).await;
    Ok(serde_json::json!({ "userInfo": info }))
}

/// mapTokens(tokens, extra)
pub fn map_tokens(tokens: &serde_json::Value, extra: Option<&serde_json::Value>) -> serde_json::Value {
    serde_json::json!({
        "accessToken": clone_or_null(tokens, "accessToken"),
        "refreshToken": serde_json::Value::Null,
        "expiresIn": serde_json::Value::Null,
        "email": extra.and_then(|e| e.get("userInfo")).and_then(|u| u.get("email")).cloned().unwrap_or(serde_json::Value::Null),
        "displayName": extra.and_then(|e| e.get("userInfo")).and_then(|u| u.get("name")).cloned().unwrap_or(serde_json::Value::Null),
        "providerSpecificData": {
            "authMethod": clone_or_null(tokens, "_authMethod"),
            "apiServerUrl": clone_or_null(tokens, "apiServerUrl"),
            "firebaseIdToken": clone_or_null(tokens, "firebaseIdToken"),
        },
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_callback_state_check() {
        let t = parse_windsurf_callback("http://x/cb?access_token=tok&state=s1", Some("s1")).unwrap();
        assert_eq!(t, "tok");
        assert!(parse_windsurf_callback("http://x/cb?access_token=tok&state=s2", Some("s1")).is_err());
    }
}
