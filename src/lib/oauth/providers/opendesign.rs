//! port dari 9router src/lib/oauth/providers/opendesign.js
//!
//! OpenDesign Go device sign-in: satu sign-in mengembalikan runtime key
//! (sk-amr-…, gateway model) dan control key (vela_ctrl_…, baca kuota).
//! Retry transien (502-504/520-524) 3x di tempat, sama seperti asal.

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

use crate::oauth::services::http::url_encode_component;

/// API_BASE (opendesign.js asal).
pub const API_BASE: &str = "https://amr-api.open-design.ai/api/v1";
/// USER_AGENT (opendesign.js asal).
pub const USER_AGENT: &str = "open-design-cli/1.0.0";
/// REQUEST_TIMEOUT_MS (opendesign.js asal).
pub const REQUEST_TIMEOUT_MS: u64 = 20_000;
/// REQUEST_ATTEMPTS (opendesign.js asal).
pub const REQUEST_ATTEMPTS: u32 = 3;
/// RETRY_DELAY_MS (opendesign.js asal).
pub const RETRY_DELAY_MS: u64 = 500;

/// flowType provider asal.
pub const FLOW_TYPE: &str = "device_code";

fn text_of(v: &serde_json::Value) -> Option<String> {
    let s = v.as_str()?;
    let t = s.trim();
    if t.is_empty() { None } else { Some(t.to_string()) }
}

fn is_transient(status: u16) -> bool {
    matches!(status, 502 | 503 | 504 | 520 | 521 | 522 | 523 | 524)
}

struct Answer {
    ok: bool,
    status: u16,
    body: serde_json::Value,
}

async fn request_once(url: &str, method_post: bool, body: Option<&serde_json::Value>, extra_headers: &[(&str, String)]) -> Result<Answer> {
    let mut req = if method_post { reqwest::Client::new().post(url) } else { reqwest::Client::new().get(url) };
    req = req.header("accept", "application/json").header("user-agent", USER_AGENT);
    if body.is_some() { req = req.header("content-type", "application/json"); }
    for (k, v) in extra_headers { req = req.header(*k, v.clone()); }
    if let Some(b) = body { req = req.json(b); }
    let resp = req.timeout(std::time::Duration::from_millis(REQUEST_TIMEOUT_MS)).send().await?;
    let status = resp.status().as_u16();
    let ok = resp.status().is_success();
    let text = resp.text().await.unwrap_or_default();
    let parsed: serde_json::Value = if text.is_empty() {
        serde_json::Value::Null
    } else {
        serde_json::from_str(&text).unwrap_or_else(|_| serde_json::json!({ "text": text }))
    };
    Ok(Answer { ok, status, body: parsed })
}

async fn request_json(url: &str, method_post: bool, body: Option<&serde_json::Value>, extra_headers: &[(&str, String)]) -> Result<Answer> {
    let mut attempt: u32 = 0;
    loop {
        match request_once(url, method_post, body, extra_headers).await {
            Ok(answer) => {
                if !is_transient(answer.status) || attempt + 1 >= REQUEST_ATTEMPTS {
                    return Ok(answer);
                }
                attempt += 1;
                tokio::time::sleep(std::time::Duration::from_millis(RETRY_DELAY_MS * attempt as u64)).await;
            }
            Err(e) => {
                if attempt + 1 >= REQUEST_ATTEMPTS { return Err(e); }
                attempt += 1;
                tokio::time::sleep(std::time::Duration::from_millis(RETRY_DELAY_MS * attempt as u64)).await;
            }
        }
    }
}

fn seconds_until(iso: &str) -> Option<i64> {
    let t: chrono::DateTime<chrono::Utc> = iso.parse().ok()?;
    let now = chrono::Utc::now();
    let diff = (t.timestamp() - now.timestamp()).max(1);
    Some(diff)
}

fn runtime_key_of(data: &serde_json::Value) -> Option<String> {
    ["runtimeKey", "apiKey", "api_key", "access_token", "accessToken"].iter()
        .find_map(|k| data.get(*k).and_then(text_of))
}

async fn resolve_workspace_id(control_key: &str) -> Option<String> {
    let headers = vec![("authorization", format!("Bearer {}", control_key))];
    if let Ok(current) = request_json(&format!("{}/workspaces/current", API_BASE), false, None, &headers).await {
        if current.ok {
            if let Some(id) = current.body.get("activeWorkspaceId").and_then(text_of)
                .or_else(|| current.body.get("workspaceId").and_then(text_of)) {
                return Some(id);
            }
        }
    }
    if let Ok(list) = request_json(&format!("{}/workspaces", API_BASE), false, None, &headers).await {
        if !list.ok { return None; }
        let ids: Vec<String> = list.body.get("items").and_then(|v| v.as_array())
            .map(|arr| arr.iter().filter_map(|i| i.get("workspaceId").and_then(text_of)).collect())
            .unwrap_or_default();
        if ids.len() == 1 { return Some(ids[0].clone()); }
        return None;
    }
    None
}

/// requestDeviceCode()
pub async fn request_device_code() -> Result<serde_json::Value> {
    let host = std::env::var("HOSTNAME").ok().filter(|s| !s.trim().is_empty()).unwrap_or_else(|| "9router".to_string());
    let started = request_json(&format!("{}/cli/device-authorizations", API_BASE), true,
        Some(&serde_json::json!({ "cliVersion": "9router", "host": host, "profile": "prod" })), &[]).await?;
    if !started.ok {
        let detail = started.body.get("error").and_then(|e| e.get("message")).and_then(text_of)
            .or_else(|| started.body.get("message").and_then(text_of));
        anyhow::bail!("OpenDesign sign-in failed (HTTP {}){}", started.status, detail.map(|d| format!(": {}", d)).unwrap_or_default());
    }
    let device_id = started.body.get("deviceId").and_then(text_of);
    let device_secret = started.body.get("deviceSecret").and_then(text_of);
    let activation_url = started.body.get("activationUrl").and_then(text_of);
    if device_id.is_none() || device_secret.is_none() || activation_url.is_none() {
        anyhow::bail!("OpenDesign sign-in response is missing device credentials");
    }
    let poll_seconds = started.body.get("pollIntervalSeconds").and_then(|v| v.as_f64());
    let interval = match poll_seconds {
        Some(s) if s.is_finite() && s > 0.0 => s as i64,
        _ => 2,
    };
    let expires_at = started.body.get("expiresAt").and_then(|v| v.as_str()).unwrap_or("");
    Ok(serde_json::json!({
        "device_code": device_id.unwrap(),
        "user_code": started.body.get("userCode").and_then(text_of).map(serde_json::Value::String).unwrap_or(serde_json::Value::Null),
        "verification_uri": activation_url.clone().unwrap(),
        "verification_uri_complete": activation_url.unwrap(),
        "expires_in": seconds_until(expires_at).unwrap_or(600),
        "interval": interval,
        "_deviceSecret": device_secret.unwrap(),
    }))
}

/// pollToken(config, deviceCode, codeVerifier, extraData)
pub async fn poll_token(device_code: &str, _code_verifier: &str, extra: &serde_json::Value) -> Result<serde_json::Value> {
    let device_secret = extra.get("_deviceSecret").and_then(text_of);
    let device_secret = match device_secret {
        Some(s) => s,
        None => return Ok(serde_json::json!({ "ok": false, "fatal": true, "data": { "error": "missing_device_secret" } })),
    };
    let answer = match request_json(
        &format!("{}/cli/device-authorizations/{}/token", API_BASE, url_encode_component(device_code)),
        true,
        Some(&serde_json::json!({ "deviceSecret": device_secret })),
        &[],
    ).await {
        Ok(a) => a,
        Err(_) => return Ok(serde_json::json!({ "ok": true, "data": { "error": "authorization_pending" } })),
    };
    let status = answer.body.get("status").and_then(|v| v.as_str()).unwrap_or("").to_lowercase();
    let control_key = answer.body.get("controlKey").and_then(text_of);
    let runtime_key = runtime_key_of(&answer.body);

    if answer.ok && runtime_key.is_some() {
        let email = answer.body.get("user").and_then(|u| u.get("email")).and_then(text_of);
        return Ok(serde_json::json!({
            "ok": true,
            "data": {
                "access_token": runtime_key.unwrap(),
                "controlKey": control_key.map(serde_json::Value::String).unwrap_or(serde_json::Value::Null),
                "_userEmail": email.map(serde_json::Value::String).unwrap_or(serde_json::Value::Null),
            },
        }));
    }
    if answer.ok && control_key.is_some() {
        return Ok(serde_json::json!({ "ok": false, "fatal": true, "data": { "error": "no_runtime_key" } }));
    }
    let denied_status = ["expired", "canceled", "cancelled", "denied", "rejected"];
    if answer.status == 401 || answer.status == 404 || answer.status == 410 || denied_status.contains(&status.as_str()) {
        let denied = status == "denied" || status == "rejected";
        let desc = answer.body.get("message").and_then(text_of)
            .or_else(|| answer.body.get("error").and_then(|e| e.get("message")).and_then(text_of));
        return Ok(serde_json::json!({
            "ok": false,
            "data": {
                "error": if denied { "access_denied" } else { "expired_token" },
                "error_description": desc.map(serde_json::Value::String).unwrap_or(serde_json::Value::Null),
            },
        }));
    }
    Ok(serde_json::json!({ "ok": true, "data": { "error": "authorization_pending" } }))
}

/// postExchange(tokens)
pub async fn post_exchange(tokens: &serde_json::Value) -> Result<serde_json::Value> {
    let control_key = tokens.get("controlKey").and_then(text_of);
    match control_key {
        None => Ok(serde_json::Value::Null),
        Some(ck) => match resolve_workspace_id(&ck).await {
            Some(id) => Ok(serde_json::json!({ "workspaceId": id })),
            None => Ok(serde_json::Value::Null),
        },
    }
}

/// mapTokens(tokens, extra)
pub fn map_tokens(tokens: &serde_json::Value, extra: Option<&serde_json::Value>) -> serde_json::Value {
    let mut psd = serde_json::json!({ "authMethod": "oauth" });
    if let Some(ck) = tokens.get("controlKey").filter(|v| !v.is_null()) { psd["opendesignControlKey"] = ck.clone(); }
    if let Some(wid) = extra.and_then(|e| e.get("workspaceId")).filter(|v| !v.is_null()) { psd["opendesignWorkspaceId"] = wid.clone(); }
    serde_json::json!({
        "accessToken": clone_or_null(tokens, "access_token"),
        "refreshToken": serde_json::Value::Null,
        "email": clone_or_null(tokens, "_userEmail"),
        "providerSpecificData": psd,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn map_tokens_shape() {
        let t = serde_json::json!({ "access_token": "sk-x", "controlKey": "ck-1", "_userEmail": "e@x" });
        let e = serde_json::json!({ "workspaceId": "w1" });
        let m = map_tokens(&t, Some(&e));
        assert_eq!(m["accessToken"], "sk-x");
        assert_eq!(m["providerSpecificData"]["opendesignControlKey"], "ck-1");
        assert_eq!(m["providerSpecificData"]["opendesignWorkspaceId"], "w1");
    }
}
