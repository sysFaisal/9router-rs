//! port dari 9router src/lib/oauth/providers/opencode-console.js
//!
//! OpenCode Console device sign-in (RFC 8628) — dipakai opencode-go dan
//! opencode-zen (lihat registry `index.rs`). Tanpa service khusus di
//! services/*; HTTP mengikuti fetch asal memakai helper http.rs.

#![allow(non_snake_case)]

use ::anyhow::Result;

use crate::oauth::constants::oauth::{opencode_console_config, OAuthConfig};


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

/// DEVICE_GRANT opencode-console.js.
pub const DEVICE_GRANT: &str = "urn:ietf:params:oauth:grant-type:device_code";

/// config provider (OPENCODE_CONSOLE_CONFIG).
pub fn config() -> OAuthConfig {
    opencode_console_config()
}

/// flowType provider asal.
pub const FLOW_TYPE: &str = "device_code";

/// serverOf(config) — field `server` asal dipetakan ke authorizeUrl di
/// constants (https://opencode.ai/console); tanpa trailing slash.
pub fn server_of(cfg: &OAuthConfig) -> String {
    let raw = if cfg.authorizeUrl.is_empty() {
        "https://opencode.ai/console"
    } else {
        cfg.authorizeUrl.as_str()
    };
    raw.trim_end_matches('/').to_string()
}

/// absoluteUrl(value, server) — URL absolut; path relatif diselesaikan ke server.
pub fn absolute_url(value: &str, server: &str) -> String {
    if value.is_empty() {
        return value.to_string();
    }
    if value.starts_with("http://") || value.starts_with("https://") {
        return value.to_string();
    }
    if let Some(rest) = value.strip_prefix('/') {
        return format!("{}/{}", server.trim_end_matches('/'), rest);
    }
    format!("{}/{}", server.trim_end_matches('/'), value)
}

async fn console_user(server: &str, access_token: &str, path: &str) -> Option<serde_json::Value> {
    let url = format!("{}{}", server.trim_end_matches('/'), path);
    let ua = opencode_console_config().userAgent;
    match crate::oauth::services::http::get_json(
        &url,
        &[
            ("Authorization", format!("Bearer {}", access_token)),
            ("User-Agent", ua),
        ],
    )
    .await
    {
        Ok(v) => Some(v),
        Err(_) => None,
    }
}

/// requestDeviceCode(config)
pub async fn request_device_code(cfg: &OAuthConfig) -> Result<serde_json::Value> {
    let server = server_of(cfg);
    let device_url = if cfg.deviceCodeUrl.is_empty() {
        format!("{}/auth/device/code", server)
    } else {
        cfg.deviceCodeUrl.clone()
    };
    let resp = reqwest::Client::new()
        .post(&device_url)
        .header("Content-Type", "application/json")
        .header("Accept", "application/json")
        .header("User-Agent", cfg.userAgent.clone())
        .timeout(std::time::Duration::from_millis(20000))
        .json(&serde_json::json!({
            "client_id": cfg.clientId,
            "supports_org_scope": true,
        }))
        .send()
        .await?;
    let (ok, status, data, text) = fetch_json_text(resp).await;
    if !ok {
        anyhow::bail!(
            "OpenCode device sign-in failed (HTTP {}): {}",
            status,
            text.chars().take(200).collect::<String>()
        );
    }
    let device_code = str_field(&data, "device_code");
    if device_code.is_empty() {
        anyhow::bail!("OpenCode device sign-in response is missing device_code");
    }
    let verification = absolute_url(&str_field(&data, "verification_uri"), &server);
    let verification_complete_raw = str_field(&data, "verification_uri_complete");
    let verification_complete = if verification_complete_raw.is_empty() {
        verification.clone()
    } else {
        absolute_url(&verification_complete_raw, &server)
    };
    Ok(serde_json::json!({
        "device_code": device_code,
        "user_code": clone_or_null(&data, "user_code"),
        "verification_uri": verification,
        "verification_uri_complete": verification_complete,
        "expires_in": num_field(&data, "expires_in").unwrap_or(600),
        "interval": num_field(&data, "interval").unwrap_or(5),
    }))
}

/// pollToken(config, deviceCode)
pub async fn poll_token(cfg: &OAuthConfig, device_code: &str) -> Result<serde_json::Value> {
    let server = server_of(cfg);
    let token_url = if cfg.tokenUrl.is_empty() {
        format!("{}/auth/device/token", server)
    } else {
        cfg.tokenUrl.clone()
    };
    let send = reqwest::Client::new()
        .post(&token_url)
        .header("Content-Type", "application/json")
        .header("Accept", "application/json")
        .header("User-Agent", cfg.userAgent.clone())
        .timeout(std::time::Duration::from_millis(20000))
        .json(&serde_json::json!({
            "grant_type": DEVICE_GRANT,
            "device_code": device_code,
            "client_id": cfg.clientId,
        }))
        .send()
        .await;
    let resp = match send {
        Ok(r) => r,
        Err(e) => {
            return Ok(poll_result(true, serde_json::json!({
                "error": "poll_failed",
                "error_description": e.to_string(),
            })));
        }
    };
    let (ok, status, data, _text) = fetch_json_text(resp).await;
    if !ok || !data.get("error").map(|v| v.is_null()).unwrap_or(true) {
        let err = opt_str_field(&data, "error").unwrap_or_else(|| format!("HTTP {}", status));
        let mut body = serde_json::json!({ "error": err });
        if let Some(d) = data.get("error_description").cloned() {
            body["error_description"] = d;
        }
        return Ok(poll_result(true, body));
    }
    if str_field(&data, "access_token").is_empty() {
        return Ok(poll_result(true, serde_json::json!({
            "error": "no_access_token",
            "error_description": "No access token received",
        })));
    }
    let access_token = str_field(&data, "access_token");
    // Identity + workspace bersifat best-effort; gagal di sini tidak membuang sign-in.
    let user = console_user(&server, &access_token, "/api/user").await;
    let orgs = console_user(&server, &access_token, "/api/orgs").await;
    let list: Vec<serde_json::Value> = orgs
        .as_ref()
        .and_then(|o| o.as_array().cloned())
        .unwrap_or_default();
    let org_id_from_data = str_field(&data, "org_id");
    let org: Option<serde_json::Value> = if !org_id_from_data.is_empty() {
        list.iter().find(|i| str_field(i, "id") == org_id_from_data).cloned()
    } else {
        let mut sorted = list.clone();
        sorted.sort_by(|a, b| {
            let na = str_field(a, "name");
            let nb = str_field(b, "name");
            na.cmp(&nb).then_with(|| str_field(a, "id").cmp(&str_field(b, "id")))
        });
        sorted.into_iter().next()
    };
    let mut out = data.clone();
    out["_server"] = serde_json::json!(server);
    out["_userEmail"] = user
        .as_ref()
        .and_then(|u| u.get("email")).cloned().unwrap_or(serde_json::Value::Null);
    out["_accountId"] = user
        .as_ref()
        .and_then(|u| u.get("id")).cloned().unwrap_or(serde_json::Value::Null);
    out["_orgId"] = org.as_ref().and_then(|o| o.get("id")).cloned().unwrap_or(serde_json::Value::Null);
    out["_orgName"] = org.as_ref().and_then(|o| o.get("name")).cloned().unwrap_or(serde_json::Value::Null);
    Ok(poll_result(true, out))
}

/// mapTokens(tokens)
pub fn map_tokens(tokens: &serde_json::Value) -> serde_json::Value {
    let mut psd = serde_json::json!({
        "authMethod": "oauth",
        "server": clone_or_null(tokens, "_server"),
    });
    if let Some(v) = tokens.get("_accountId").filter(|v| !v.is_null()) {
        psd["accountId"] = v.clone();
    }
    if let Some(v) = tokens.get("_orgId").filter(|v| !v.is_null()) {
        psd["orgId"] = v.clone();
    }
    if let Some(v) = tokens.get("_orgName").filter(|v| !v.is_null()) {
        psd["orgName"] = v.clone();
    }
    serde_json::json!({
        "accessToken": clone_or_null(tokens, "access_token"),
        "refreshToken": tokens.get("refresh_token").cloned().unwrap_or(serde_json::Value::Null),
        "expiresIn": clone_or_null(tokens, "expires_in"),
        "email": tokens.get("_userEmail").cloned().unwrap_or(serde_json::Value::Null),
        "providerSpecificData": psd,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn device_flow_shape_helpers() {
        let cfg = config();
        assert_eq!(cfg.clientId, "opencode-cli");
        assert_eq!(server_of(&cfg), "https://opencode.ai/console");
        assert_eq!(absolute_url("/console/device?x=1", "https://opencode.ai/console"), "https://opencode.ai/console/console/device?x=1");
        assert_eq!(absolute_url("https://example.com/a", "https://opencode.ai/console"), "https://example.com/a");
    }

    #[test]
    fn map_tokens_shape() {
        let t = serde_json::json!({
            "access_token": "at", "refresh_token": "rt", "expires_in": 3600,
            "_server": "https://opencode.ai/console", "_userEmail": "e@x.id",
            "_accountId": "acc1", "_orgId": "org1", "_orgName": "Org One",
        });
        let m = map_tokens(&t);
        assert_eq!(m["accessToken"], "at");
        assert_eq!(m["providerSpecificData"]["orgId"], "org1");
        assert_eq!(m["providerSpecificData"]["accountId"], "acc1");
    }
}
