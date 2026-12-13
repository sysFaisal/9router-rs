//! port dari 9router src/lib/oauth/providers/trae.js
//!
//! Trae (ByteDance marscode) browser OAuth: GetLoginGuidance → verification
//! URL → callback lokal (refreshToken+loginHost) → ExchangeToken →
//! GetUserInfo. ORIGIN API hanya dari allowlist hardcoded TRAE_CONFIG
//! (SSRF guard: loginHost callback sengaja TIDAK dipakai untuk API).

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

use crate::oauth::constants::oauth::{trae_config, TraeConfig};
use crate::oauth::providers::_shared::extract_json_path;
use crate::oauth::services::http::encode_query;

/// flowType provider asal.
pub const FLOW_TYPE: &str = "authorization_code";

/// config provider (TRAE_CONFIG).
pub fn config() -> TraeConfig { trae_config() }

/// callbackPath provider asal.
pub fn callback_path() -> String { trae_config().callbackPath.clone() }

#[derive(Debug, Clone)]
pub struct TraeDeviceContext {
    plugin_version: String,
    machine_id: String,
    device_id: String,
    x_device_brand: String,
    x_device_type: String,
    x_os_version: String,
    x_env: String,
    x_app_version: String,
    x_app_type: String,
}

fn build_trae_device_context(cfg: &TraeConfig) -> TraeDeviceContext {
    TraeDeviceContext {
        plugin_version: cfg.defaultPluginVersion.clone(),
        machine_id: uuid::Uuid::new_v4().to_string(),
        device_id: cfg.defaultDeviceId.clone(),
        x_device_brand: "unknown".into(),
        x_device_type: "unknown".into(),
        x_os_version: "unknown".into(),
        x_env: String::new(),
        x_app_version: cfg.defaultAppVersion.clone(),
        x_app_type: cfg.defaultAppType.clone(),
    }
}

/// buildTraeVerificationUrl(loginHost, loginTraceId, callbackUrl, ctx)
pub fn build_trae_verification_url(login_host: &str, login_trace_id: &str, callback_url: &str, ctx: &TraeDeviceContext) -> String {
    let cfg = trae_config();
    let base = if login_host.starts_with("http") {
        login_host.to_string()
    } else {
        format!("https://{}", login_host.trim_start_matches('/'))
    };
    // URL asal: new URL(maybe bare host) lalu set pathname; bare host tanpa
    // skema menjadi origin https://host/authorization.
    let origin = {
        let b = base.trim_end_matches('/');
        match b.find("://") {
            Some(i) => {
                let after = &b[i + 3..];
                match after.find('/') {
                    Some(j) => format!("{}{}", &b[..i + 3 + j], ""),
                    None => b.to_string(),
                }
            }
            None => b.to_string(),
        }
    };
    let params: Vec<(&str, String)> = vec![
        ("login_version", "1".into()),
        ("auth_from", "trae".into()),
        ("login_channel", "native_ide".into()),
        ("plugin_version", ctx.plugin_version.clone()),
        ("auth_type", "local".into()),
        ("client_id", cfg.clientId.clone()),
        ("redirect", "0".into()),
        ("login_trace_id", login_trace_id.to_string()),
        ("auth_callback_url", callback_url.to_string()),
        ("machine_id", ctx.machine_id.clone()),
        ("device_id", ctx.device_id.clone()),
        ("x_device_id", ctx.device_id.clone()),
        ("x_machine_id", ctx.machine_id.clone()),
        ("x_device_brand", ctx.x_device_brand.clone()),
        ("x_device_type", ctx.x_device_type.clone()),
        ("x_os_version", ctx.x_os_version.clone()),
        ("x_env", ctx.x_env.clone()),
        ("x_app_version", ctx.x_app_version.clone()),
        ("x_app_type", ctx.x_app_type.clone()),
    ];
    format!("{}{}?{}", origin, cfg.authorizationPath, encode_query(&params))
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

/// parseTraeCallback(raw) — {refreshToken, loginHost, cloudideToken?}
pub fn parse_trae_callback(raw: &str) -> Result<TraeCallback> {
    let params = parse_query(&query_str_of(raw));
    if let Some(err) = pick_param(&params, &["error", "error_code", "errorCode"]) {
        let desc = pick_param(&params, &["error_description", "error_desc", "message"]);
        anyhow::bail!("Trae auth failed: {}{}", err, desc.map(|d| format!(" ({})", d)).unwrap_or_default());
    }
    let refresh_token = pick_param(&params, &["refreshToken", "refresh_token", "RefreshToken"])
        .ok_or_else(|| anyhow!("Trae callback missing refreshToken"))?;
    let login_host = pick_param(&params, &["loginHost", "login_host", "LoginHost", "host", "consoleHost"])
        .ok_or_else(|| anyhow!("Trae callback missing loginHost"))?;
    let cloudide_token = pick_param(&params, &["x-cloudide-token", "xCloudideToken", "accessToken", "access_token", "token"]);
    Ok(TraeCallback { refresh_token, login_host, cloudide_token })
}

/// TraeCallback (parseTraeCallback asal).
#[derive(Debug, Clone)]
pub struct TraeCallback {
    pub refresh_token: String,
    pub login_host: String,
    pub cloudide_token: Option<String>,
}

/// traeScopeForRegion(aiRegion) — asal.
pub fn trae_scope_for_region(ai_region: &str) -> String {
    let r = ai_region.to_lowercase();
    if r == "sg" || r.contains("singapore") { return "marscode-sg".to_string(); }
    if r == "cn" || r.contains("cn") || r.contains("china") { return "marscode-cn".to_string(); }
    "marscode-us".to_string()
}

async fn fetch_trae_login_guidance(cfg: &TraeConfig, login_trace_id: &str) -> Result<String> {
    let body = serde_json::json!({ "loginTraceID": login_trace_id, "login_trace_id": login_trace_id });
    let mut last_err = "no successful response".to_string();
    for url in &cfg.loginGuidanceUrls {
        let resp = reqwest::Client::new().post(url)
            .header("Accept", "application/json")
            .header("Content-Type", "application/json")
            .header("User-Agent", cfg.userAgent.clone())
            .json(&body)
            .send().await;
        match resp {
            Ok(r) => {
                if !r.status().is_success() { last_err = format!("{} HTTP {}", url, r.status().as_u16()); continue; }
                let data: serde_json::Value = match r.json().await { Ok(v) => v, Err(_) => { last_err = format!("{} invalid JSON", url); continue; } };
                if let Some(host) = extract_json_path(&data, &[
                    &["Result", "LoginHost"], &["Result", "loginHost"], &["Result", "LoginURL"],
                    &["result", "loginHost"], &["data", "Result", "LoginHost"], &["data", "loginHost"],
                    &["LoginHost"], &["loginHost"],
                ]) {
                    return Ok(host);
                }
                last_err = format!("{} missing LoginHost", url);
            }
            Err(e) => { last_err = format!("{} {}", url, e); }
        }
    }
    anyhow::bail!("Trae GetLoginGuidance failed: {}", last_err)
}

/// Hasil prepareConfig asal: config + loginTraceID + loginHost.
#[derive(Debug, Clone)]
pub struct TraePrepared {
    pub login_trace_id: String,
    pub login_host: String,
}

/// prepareConfig(config) — generate trace id lalu guidance.
pub async fn prepare_config(cfg: &TraeConfig) -> Result<TraePrepared> {
    let login_trace_id = uuid::Uuid::new_v4().to_string();
    let login_host = fetch_trae_login_guidance(cfg, &login_trace_id).await?;
    Ok(TraePrepared { login_trace_id, login_host })
}

/// buildAuthUrl(config, redirectUri, state)
pub fn build_auth_url(prepared: &TraePrepared, redirect_uri: &str, _state: &str) -> String {
    let cfg = trae_config();
    let ctx = build_trae_device_context(&cfg);
    build_trae_verification_url(&prepared.login_host, &prepared.login_trace_id, redirect_uri, &ctx)
}

/// buildAuthUrl langsung dari host+trace (tes/dispatch memakai ini).
pub fn build_auth_url_parts(login_host: &str, login_trace_id: &str, redirect_uri: &str) -> String {
    let cfg = trae_config();
    let ctx = build_trae_device_context(&cfg);
    build_trae_verification_url(login_host, login_trace_id, redirect_uri, &ctx)
}

async fn fetch_trae_exchange_token(cfg: &TraeConfig, refresh_token: &str, cloudide_token: Option<&str>) -> Result<serde_json::Value> {
    let body = serde_json::json!({
        "ClientID": cfg.clientId,
        "RefreshToken": refresh_token,
        "ClientSecret": cfg.clientSecret,
        "UserID": "",
    });
    let mut last_err = "no successful response".to_string();
    for origin in &cfg.apiOrigins {
        let url = format!("{}{}", origin.trim_end_matches('/'), cfg.exchangeTokenPath);
        let mut req = reqwest::Client::new().post(&url)
            .header("Accept", "application/json")
            .header("Content-Type", "application/json")
            .header("User-Agent", cfg.userAgent.clone());
        if let Some(t) = cloudide_token { req = req.header("x-cloudide-token", t); }
        let resp = req.json(&body).send().await;
        match resp {
            Ok(r) => {
                let status = r.status().as_u16();
                let text = r.text().await.unwrap_or_default();
                if !(200..300).contains(&status) { last_err = format!("{} HTTP {}", url, status); continue; }
                let data: serde_json::Value = match serde_json::from_str(&text) { Ok(v) => v, Err(_) => { last_err = format!("{} invalid JSON", url); continue; } };
                let access = extract_json_path(&data, &[&["Result", "AccessToken"], &["Result", "accessToken"], &["result", "access_token"], &["accessToken"]]);
                let access = match access {
                    Some(a) => a,
                    None => {
                        let msg = extract_json_path(&data, &[&["message"], &["msg"], &["error"], &["Result", "Message"]])
                            .unwrap_or_else(|| "missing AccessToken".to_string());
                        last_err = format!("{} {}", url, msg);
                        continue;
                    }
                };
                let refresh = extract_json_path(&data, &[&["Result", "RefreshToken"], &["result", "refresh_token"], &["refreshToken"]])
                    .unwrap_or_else(|| refresh_token.to_string());
                let expires_at = extract_json_path(&data, &[&["Result", "ExpiresAt"], &["Result", "expiresAt"], &["result", "expires_at"], &["expiresAt"]]);
                return Ok(serde_json::json!({
                    "accessToken": access,
                    "refreshToken": refresh,
                    "expiresIn": serde_json::Value::Null,
                    "expiresAt": expires_at.map(serde_json::Value::String).unwrap_or(serde_json::Value::Null),
                }));
            }
            Err(e) => { last_err = format!("{} {}", url, e); }
        }
    }
    anyhow::bail!("Trae ExchangeToken failed: {}", last_err)
}

async fn fetch_trae_user_info(cfg: &TraeConfig, access_token: &str) -> serde_json::Value {
    for origin in &cfg.apiOrigins {
        let url = format!("{}{}", origin.trim_end_matches('/'), cfg.getUserInfoPath);
        let resp = reqwest::Client::new().post(&url)
            .header("Accept", "application/json")
            .header("Content-Type", "application/json")
            .header("User-Agent", cfg.userAgent.clone())
            .header("x-cloudide-token", access_token)
            .json(&serde_json::json!({}))
            .send().await;
        if let Ok(r) = resp {
            if !r.status().is_success() { continue; }
            if let Ok(data) = r.json::<serde_json::Value>().await {
                let opt = |paths: &[&[&str]]| extract_json_path(&data, paths).map(serde_json::Value::String).unwrap_or(serde_json::Value::Null);
                return serde_json::json!({
                    "email": opt(&[&["Result", "NonPlainTextEmail"], &["Result", "Email"], &["Result", "email"], &["email"], &["data", "email"]]),
                    "name": opt(&[&["Result", "ScreenName"], &["Result", "Nickname"], &["Result", "Name"], &["result", "nickname"], &["nickname"], &["name"]]),
                    "aiRegion": opt(&[&["Result", "AIRegion"], &["Result", "aiRegion"], &["aiRegion"]]),
                    "region": opt(&[&["Result", "Region"], &["Result", "region"], &["region"]]),
                    "tenant": opt(&[&["Result", "TenantID"], &["Result", "tenantId"], &["tenantId"]]),
                    "userId": opt(&[&["Result", "UserID"], &["Result", "userId"], &["userId"]]),
                });
            }
        }
    }
    serde_json::json!({ "email": serde_json::Value::Null, "name": serde_json::Value::Null })
}

/// exchangeToken(config, code) — paste-token atau callback penuh.
pub async fn exchange_token(cfg: &TraeConfig, code: &str) -> Result<serde_json::Value> {
    let trimmed = code.trim();
    let looks_callback = trimmed.contains(|c| c == '?' || c == '=' || c == '&')
        && (trimmed.contains("refreshToken") || trimmed.contains("refresh_token"));
    if !looks_callback {
        let clean = {
            let lower = trimmed.to_lowercase();
            if lower.starts_with("cloud-ide-jwt ") { trimmed[14..].trim().to_string() }
            else if lower.starts_with("bearer ") { trimmed[7..].trim().to_string() }
            else { trimmed.to_string() }
        };
        let lifetime = cfg.tokenLifetimeDays * 24 * 60 * 60;
        return Ok(serde_json::json!({
            "accessToken": clean,
            "refreshToken": serde_json::Value::Null,
            "expiresIn": lifetime,
            "_authMethod": "imported",
        }));
    }
    let parsed = parse_trae_callback(trimmed)?;
    let mut tokens = fetch_trae_exchange_token(cfg, &parsed.refresh_token, parsed.cloudide_token.as_deref()).await?;
    if let Some(o) = tokens.as_object_mut() { o.insert("_authMethod".into(), serde_json::json!("oauth")); }
    Ok(tokens)
}

/// postExchange(tokens)
pub async fn post_exchange(tokens: &serde_json::Value) -> Result<serde_json::Value> {
    let cfg = trae_config();
    let access = s_field(tokens, "accessToken");
    let user_info = fetch_trae_user_info(&cfg, &access).await;
    Ok(serde_json::json!({ "userInfo": user_info }))
}

/// mapTokens(tokens, extra)
pub fn map_tokens(tokens: &serde_json::Value, extra: Option<&serde_json::Value>) -> serde_json::Value {
    let cfg = trae_config();
    let expires_in: serde_json::Value = match tokens.get("expiresIn").filter(|v| !v.is_null()) {
        Some(v) => v.clone(),
        None => {
            let at = tokens.get("expiresAt").and_then(|v| v.as_i64())
                .or_else(|| tokens.get("expiresAt").and_then(|v| v.as_str()).and_then(|s| s.parse::<i64>().ok()));
            match at {
                Some(ts) => {
                    let now_s = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(0);
                    serde_json::json!((ts - now_s).max(60))
                }
                None => serde_json::json!(cfg.tokenLifetimeDays * 24 * 60 * 60),
            }
        }
    };
    let ui = extra.and_then(|e| e.get("userInfo")).cloned().unwrap_or(serde_json::json!({}));
    let ai_region = opt_s(&ui, "aiRegion").unwrap_or_else(|| "US-East".to_string());
    let scope = trae_scope_for_region(&ai_region);
    let user_region = if ai_region == "SG" { "SG".to_string() } else { "US".to_string() };
    serde_json::json!({
        "accessToken": clone_or_null(tokens, "accessToken"),
        "refreshToken": clone_or_null(tokens, "refreshToken"),
        "expiresIn": expires_in,
        "email": opt_s(&ui, "email").map(serde_json::Value::String).unwrap_or(serde_json::Value::Null),
        "displayName": opt_s(&ui, "name").map(serde_json::Value::String).unwrap_or(serde_json::Value::Null),
        "providerSpecificData": {
            "authMethod": clone_or_null(tokens, "_authMethod"),
            "aiRegion": ai_region,
            "region": opt_s(&ui, "region").unwrap_or_else(|| ai_region.clone()),
            "tenant": opt_s(&ui, "tenant").unwrap_or_else(|| "marscode".to_string()),
            "userId": opt_s(&ui, "userId").unwrap_or_default(),
            "scope": scope,
            "webId": "",
            "bizUserId": "",
            "userUniqueId": "",
            "appLanguage": "en",
            "appVersion": cfg.defaultAppVersion.clone(),
            "userRegion": user_region,
            "userIdentity": "Free",
        },
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_callback_and_scope() {
        let cb = parse_trae_callback("http://localhost/cb?refreshToken=rt&loginHost=host.example&x-cloudide-token=ct").unwrap();
        assert_eq!(cb.refresh_token, "rt");
        assert_eq!(cb.login_host, "host.example");
        assert_eq!(trae_scope_for_region("SG"), "marscode-sg");
        assert_eq!(trae_scope_for_region("CN"), "marscode-cn");
        assert_eq!(trae_scope_for_region("US"), "marscode-us");
    }
}
