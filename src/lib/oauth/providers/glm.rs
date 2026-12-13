//! port dari 9router src/lib/oauth/providers/glm.js
//!
//! ZCode CLI polling flow (tanpa PKCE, tanpa callback server). Fase akhir
//! (business login -> coding-plan API key) diport 1:1 termasuk
//! resolveCodingPlanApiKey.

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

use crate::oauth::constants::oauth::{glm_oauth_config, OAuthConfig};
use crate::oauth::services::http::url_encode_component;

/// flowType provider asal.
pub const FLOW_TYPE: &str = "device_code";

/// config provider (GLM_OAUTH_CONFIG).
pub fn config() -> OAuthConfig { glm_oauth_config() }

fn is_success_code(code: Option<&serde_json::Value>) -> bool {
    match code {
        None | Some(serde_json::Value::Null) => true,
        Some(v) => {
            if let Some(n) = v.as_i64() { n == 0 || n == 200 }
            else if let Some(s) = v.as_str() { s == "0" || s == "200" }
            else { false }
        }
    }
}

fn relative_seconds(expires_at: &serde_json::Value) -> Option<i64> {
    let raw = expires_at.as_f64()?;
    if !raw.is_finite() || raw <= 0.0 { return None; }
    let ms = if raw > 1e12 { raw } else { raw * 1000.0 };
    let now_ms = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis() as f64).unwrap_or(0.0);
    let seconds = ((ms - now_ms) / 1000.0).floor() as i64;
    if seconds > 0 { Some(seconds) } else { None }
}

fn random_hex_poll_token() -> String {
    let mut buf = [0u8; 32];
    getrandom::fill(&mut buf).expect("getrandom");
    buf.iter().map(|b| format!("{:02x}", b)).collect()
}

/// requestDeviceCode(config)
pub async fn request_device_code(cfg: &OAuthConfig) -> Result<serde_json::Value> {
    let poll_token = random_hex_poll_token();
    let provider_id = if cfg.providerId.is_empty() { "zai".to_string() } else { cfg.providerId.clone() };
    let resp = reqwest::Client::new().post(&cfg.cliInitUrl)
        .header("Content-Type", "application/json")
        .header("Authorization", format!("Bearer {}", poll_token))
        .json(&serde_json::json!({ "provider": provider_id }))
        .send().await?;
    let (ok, _status, payload, text) = fetch_json_text(resp).await;
    if !ok { anyhow::bail!("ZCode OAuth init failed: {}", text); }
    if !is_success_code(payload.get("code")) || payload.get("data").map(|d| d.is_null()).unwrap_or(true) {
        anyhow::bail!("{}", payload.get("msg").and_then(|v| v.as_str()).unwrap_or("ZCode OAuth init returned no data"));
    }
    let data = payload.get("data").cloned().unwrap_or(serde_json::Value::Null);
    if s_field(&data, "flow_id").is_empty() || s_field(&data, "authorize_url").is_empty() {
        anyhow::bail!("ZCode OAuth init response missing flow_id/authorize_url");
    }
    let expires_in = data.get("expires_at").and_then(|v| relative_seconds(v)).unwrap_or(300);
    let interval = n_field(&data, "poll_interval_sec").unwrap_or(3);
    Ok(serde_json::json!({
        "device_code": data.get("flow_id").cloned().unwrap_or(serde_json::Value::Null),
        "verification_uri": data.get("authorize_url").cloned().unwrap_or(serde_json::Value::Null),
        "expires_in": expires_in,
        "interval": interval,
        "_zcodePollToken": poll_token,
    }))
}

/// pollToken(config, deviceCode, codeVerifier, extraData)
pub async fn poll_token(cfg: &OAuthConfig, device_code: &str, _code_verifier: &str, extra: &serde_json::Value) -> Result<serde_json::Value> {
    let poll_token = extra.get("_zcodePollToken").and_then(|v| v.as_str()).unwrap_or("");
    if poll_token.is_empty() {
        return Ok(serde_json::json!({ "ok": true, "data": { "error": "access_denied", "error_description": "Missing ZCode poll token — restart the login flow" } }));
    }
    let url = format!("{}/{}", cfg.cliPollUrl.trim_end_matches('/'), url_encode_component(device_code));
    let resp = reqwest::Client::new().get(&url)
        .header("Authorization", format!("Bearer {}", poll_token))
        .send().await?;
    let (ok, status, payload, _text) = fetch_json_text(resp).await;
    if !ok {
        return Ok(serde_json::json!({ "ok": true, "data": { "error": "access_denied", "error_description": format!("ZCode poll failed (HTTP {})", status) } }));
    }
    if !is_success_code(payload.get("code")) {
        return Ok(serde_json::json!({ "ok": true, "data": { "error": "access_denied", "error_description": payload.get("msg").and_then(|v| v.as_str()).unwrap_or("ZCode poll failed") } }));
    }
    let data = payload.get("data").cloned().unwrap_or(serde_json::json!({}));
    let status_str = s_field(&data, "status");
    if status_str == "pending" {
        return Ok(serde_json::json!({ "ok": true, "data": { "error": "authorization_pending" } }));
    }
    if status_str == "failed" {
        return Ok(serde_json::json!({ "ok": true, "data": { "error": "access_denied", "error_description": "ZCode authorization failed or was cancelled" } }));
    }
    if status_str != "ready" {
        return Ok(serde_json::json!({ "ok": true, "data": { "error": "authorization_pending", "error_description": format!("Unknown status: {}", status_str) } }));
    }
    let provider_data = data.get(&cfg.providerId).cloned()
        .filter(|v| !v.is_null())
        .or_else(|| data.get("providerId").and_then(|p| data.get(p.as_str().unwrap_or(""))).cloned())
        .unwrap_or(serde_json::json!({}));
    let pick = |o: &serde_json::Value, ks: &[&str]| -> String {
        for k in ks { if let Some(s) = o.get(*k).and_then(|v| v.as_str()) { if !s.is_empty() { return s.to_string(); } } }
        String::new()
    };
    let zai_token = {
        let a = pick(&provider_data, &["access_token", "accessToken"]);
        if !a.is_empty() { a } else { pick(&data, &["accessToken", "access_token"]) }
    };
    if zai_token.is_empty() {
        return Ok(serde_json::json!({ "ok": true, "data": { "error": "access_denied", "error_description": "ZCode poll response missing access token" } }));
    }
    let (plan_api_key, business_token) = resolve_coding_plan_api_key(cfg, &zai_token).await?;
    let refresh = {
        let a = pick(&provider_data, &["refresh_token", "refreshToken"]);
        if !a.is_empty() { a } else { pick(&data, &["refresh_token", "refreshToken"]) }
    };
    Ok(serde_json::json!({
        "ok": true,
        "data": {
            "access_token": plan_api_key,
            "_zcodeJwtToken": data.get("token").and_then(|v| v.as_str()).unwrap_or(""),
            "_zaiBusinessToken": business_token,
            "_zaiRefreshToken": refresh,
            "_zcodeUser": data.get("user").cloned().unwrap_or(serde_json::json!({})),
        },
    }))
}

/// mapTokens(tokens)
pub fn map_tokens(tokens: &serde_json::Value) -> serde_json::Value {
    let user = tokens.get("_zcodeUser").cloned().unwrap_or(serde_json::json!({}));
    let display_name = user.get("name").and_then(|v| v.as_str())
        .or_else(|| user.get("email").and_then(|v| v.as_str()))
        .filter(|s| !s.is_empty());
    let mut mapped = serde_json::json!({
        "accessToken": clone_or_null(tokens, "access_token"),
        "refreshToken": serde_json::Value::Null,
        "email": user.get("email").and_then(|v| v.as_str()).filter(|s| !s.is_empty()).map(|s| serde_json::json!(s)).unwrap_or(serde_json::Value::Null),
        "providerSpecificData": {
            "authMethod": "cli_poll",
            "username": user.get("name").and_then(|v| v.as_str()).filter(|s| !s.is_empty()).map(|s| serde_json::json!(s)).unwrap_or(serde_json::Value::Null),
            "userId": user.get("user_id").and_then(|v| v.as_str()).filter(|s| !s.is_empty()).map(|s| serde_json::json!(s)).unwrap_or(serde_json::Value::Null),
            "zcodeJwtToken": tokens.get("_zcodeJwtToken").and_then(|v| v.as_str()).filter(|s| !s.is_empty()).map(|s| serde_json::json!(s)).unwrap_or(serde_json::Value::Null),
            "zaiBusinessToken": tokens.get("_zaiBusinessToken").and_then(|v| v.as_str()).filter(|s| !s.is_empty()).map(|s| serde_json::json!(s)).unwrap_or(serde_json::Value::Null),
        },
    });
    if let Some(r) = tokens.get("_zaiRefreshToken").and_then(|v| v.as_str()).filter(|s| !s.is_empty()) {
        mapped["providerSpecificData"]["zaiRefreshToken"] = serde_json::json!(r);
    }
    if let Some(d) = display_name { mapped["displayName"] = serde_json::json!(d); }
    mapped
}

// ── resolveCodingPlanApiKey (asal: exchangeBusinessToken + fetchBusinessJson) ──

async fn fetch_business_json(url: &str, method_post: bool, headers: &[(&str, String)], body: Option<serde_json::Value>, label: &str) -> Result<serde_json::Value> {
    let mut req = if method_post { reqwest::Client::new().post(url) } else { reqwest::Client::new().get(url) };
    for (k, v) in headers { req = req.header(*k, v.clone()); }
    if let Some(b) = &body { req = req.json(b); }
    let resp = req.send().await?;
    let (ok, status, payload, text) = fetch_json_text(resp).await;
    if !ok {
        anyhow::bail!("Z.ai {} request failed (HTTP {}): {}", label, status, text.chars().take(200).collect::<String>());
    }
    if !is_success_code(payload.get("code")) || payload.get("success").and_then(|v| v.as_bool()) == Some(false) {
        anyhow::bail!("{}", payload.get("msg").and_then(|v| v.as_str()).unwrap_or("Z.ai business error"));
    }
    Ok(payload.get("data").cloned().unwrap_or(if payload.is_null() { serde_json::Value::Null } else { payload }))
}

async fn exchange_business_token(cfg: &OAuthConfig, zai_access_token: &str) -> Result<String> {
    let payload = fetch_business_json(&cfg.businessLoginUrl, true,
        &[("Content-Type", "application/json".into())],
        Some(serde_json::json!({ "token": zai_access_token })), "Z.ai business login").await?;
    let token = payload.get("access_token").and_then(|v| v.as_str()).unwrap_or("")
        .trim().to_string();
    let token = if !token.is_empty() { token } else {
        payload.get("accessToken").and_then(|v| v.as_str()).unwrap_or("").trim().to_string()
    };
    if token.is_empty() { anyhow::bail!("Z.ai business login response is missing access_token"); }
    Ok(token)
}

fn is_default_name(name: &str) -> bool {
    let n = name.trim().to_lowercase();
    n.contains("默认机构") || n.contains("默认项目") || n == "default"
}

fn pick_org_and_project(customer_info: &serde_json::Value) -> Option<(String, String)> {
    let orgs = customer_info.get("organizations").and_then(|v| v.as_array()).cloned().unwrap_or_default();
    let mut personal: Vec<(serde_json::Value, Vec<serde_json::Value>)> = Vec::new();
    for org in &orgs {
        let projects: Vec<serde_json::Value> = org.get("projects").and_then(|v| v.as_array()).cloned().unwrap_or_default()
            .into_iter().filter(|p| p.get("projectType").map(|t| t.as_str().unwrap_or("")).unwrap_or("").trim() != "2").collect();
        let has_org = org.get("organizationId").and_then(|v| v.as_str()).map(|s| !s.is_empty()).unwrap_or(false);
        if has_org && !projects.is_empty() { personal.push((org.clone(), projects)); }
    }
    if personal.is_empty() { return None; }
    let org_idx = personal.iter().position(|(o, _)| is_default_name(o.get("organizationName").and_then(|v| v.as_str()).unwrap_or(""))).unwrap_or(0);
    let (org, projects) = &personal[org_idx];
    let proj_idx = projects.iter().position(|p| is_default_name(p.get("projectName").and_then(|v| v.as_str()).unwrap_or(""))).unwrap_or(0);
    let project = &projects[proj_idx];
    let oid = org.get("organizationId").and_then(|v| v.as_str()).unwrap_or("");
    let pid = project.get("projectId").and_then(|v| v.as_str()).unwrap_or("");
    if oid.is_empty() || pid.is_empty() { return None; }
    Some((oid.to_string(), pid.to_string()))
}

/// resolveCodingPlanApiKey(config, zaiAccessToken) -> (planApiKey, businessToken)
pub async fn resolve_coding_plan_api_key(cfg: &OAuthConfig, zai_access_token: &str) -> Result<(String, String)> {
    let business_token = exchange_business_token(cfg, zai_access_token).await?;
    let auth_headers = vec![
        ("Authorization", format!("Bearer {}", business_token)),
        ("Content-Type", "application/json".to_string()),
    ];
    let customer_info = fetch_business_json(&format!("{}/api/biz/customer/getCustomerInfo", cfg.apiBaseUrl.trim_end_matches('/')), false, &auth_headers, None, "customer info").await?;
    let (org_id, project_id) = pick_org_and_project(&customer_info)
        .ok_or_else(|| anyhow!("Unable to resolve Z.ai organization and project for the coding plan"))?;
    let list_url = format!("{}/api/biz/v1/organization/{}/projects/{}/api_keys", cfg.apiBaseUrl.trim_end_matches('/'), org_id, project_id);
    let keys = fetch_business_json(&list_url, false, &auth_headers, None, "api keys").await?;
    let mut entry = keys.as_array().and_then(|arr| arr.iter().find(|i| i.get("name").and_then(|v| v.as_str()) == Some(cfg.planApiKeyName.as_str())).cloned())
        .unwrap_or(serde_json::Value::Null);
    if entry.is_null() {
        entry = fetch_business_json(&list_url, true, &auth_headers, Some(serde_json::json!({ "name": cfg.planApiKeyName })), "api key create").await?;
    }
    let api_key = entry.get("apiKey").and_then(|v| v.as_str()).unwrap_or("").trim().to_string();
    if api_key.is_empty() { anyhow::bail!("Z.ai api_keys response is missing apiKey"); }
    let secret = fetch_business_json(&format!("{}/copy/{}", list_url, url_encode_component(&api_key)), false, &auth_headers, None, "api key copy").await?;
    let secret_key = secret.get("secretKey").and_then(|v| v.as_str()).unwrap_or("").trim().to_string();
    if secret_key.is_empty() { anyhow::bail!("Z.ai api key copy response is missing secretKey"); }
    Ok((format!("{}.{}", api_key, secret_key), business_token))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn success_code_parity() {
        assert!(is_success_code(None));
        assert!(is_success_code(Some(&serde_json::json!(0))));
        assert!(is_success_code(Some(&serde_json::json!("200"))));
        assert!(!is_success_code(Some(&serde_json::json!(500))));
    }
}
