//! port dari 9router src/lib/oauth/providers/gemini-cli.js
//!
//! Provider registry (authorization_code, tanpa PKCE). Kode jaringan memakai
//! service `GeminiCliService` yang sudah diport (services/gemini.rs); file ini
//! hanya bentuk registry `index.js` (buildAuthUrl/exchangeToken/postExchange/mapTokens).
//! Token exchange dikembalikan apa adanya; penyimpanan DB tugas route handler.

#![allow(non_snake_case)]

use ::anyhow::Result;

use crate::oauth::constants::oauth::gemini_config;
use crate::oauth::services::gemini::GeminiCliService;
use crate::oauth::services::http::{encode_query, get_json, post_json_req};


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

/// config provider (GEMINI_CONFIG).
pub fn config() -> crate::oauth::constants::oauth::OAuthConfig {
    gemini_config()
}

/// flowType provider asal.
pub const FLOW_TYPE: &str = "authorization_code";

/// buildAuthUrl(config, redirectUri, state)
pub fn build_auth_url(
    cfg: &crate::oauth::constants::oauth::OAuthConfig,
    redirect_uri: &str,
    state: &str,
) -> String {
    let params: Vec<(&str, String)> = vec![
        ("client_id", cfg.clientId.clone()),
        ("response_type", "code".into()),
        ("redirect_uri", redirect_uri.to_string()),
        ("scope", cfg.scopes.join(" ")),
        ("state", state.to_string()),
        ("access_type", "offline".into()),
        ("prompt", "consent".into()),
    ];
    format!("{}?{}", cfg.authorizeUrl, encode_query(&params))
}

/// exchangeToken(config, code, redirectUri) — via GeminiCliService::exchange_code.
pub async fn exchange_token(
    _cfg: &crate::oauth::constants::oauth::OAuthConfig,
    code: &str,
    redirect_uri: &str,
) -> Result<serde_json::Value> {
    GeminiCliService::new().exchange_code(code, redirect_uri).await
}

/// postExchange(tokens) — userInfo + projectId (best-effort, sama seperti asal).
pub async fn post_exchange(tokens: &serde_json::Value) -> Result<serde_json::Value> {
    let access_token = str_field(tokens, "access_token");
    let cfg = gemini_config();
    // Fetch user info (gagal -> {}).
    let user_info = match get_json(
        &format!("{}?alt=json", cfg.userInfoUrl),
        &[("Authorization", format!("Bearer {}", access_token))],
    )
    .await
    {
        Ok(v) => v,
        Err(_) => serde_json::json!({}),
    };
    // Fetch project ID (loadCodeAssist mode 1).
    let mut project_id = String::new();
    let meta = crate::oauth::constants::oauth::get_oauth_client_metadata();
    if let Ok(data) = post_json_req(
        "https://cloudcode-pa.googleapis.com/v1internal:loadCodeAssist",
        &serde_json::json!({ "metadata": meta, "mode": 1 }),
        &[
            ("Authorization", format!("Bearer {}", access_token)),
            ("Content-Type", "application/json".into()),
        ],
    )
    .await
    {
        if let Some(p) = data.get("cloudaicompanionProject") {
            if let Some(s) = p.as_str() {
                project_id = s.to_string();
            } else if let Some(id) = p.get("id").and_then(|v| v.as_str()) {
                project_id = id.to_string();
            }
        }
    }
    Ok(serde_json::json!({ "userInfo": user_info, "projectId": project_id }))
}

/// mapTokens(tokens, extra)
pub fn map_tokens(tokens: &serde_json::Value, extra: Option<&serde_json::Value>) -> serde_json::Value {
    let user_info = extra.and_then(|e| e.get("userInfo"));
    let project_id = extra.and_then(|e| e.get("projectId")).cloned().unwrap_or(serde_json::Value::Null);
    serde_json::json!({
        "accessToken": clone_or_null(tokens, "access_token"),
        "refreshToken": clone_or_null(tokens, "refresh_token"),
        "expiresIn": clone_or_null(tokens, "expires_in"),
        "scope": clone_or_null(tokens, "scope"),
        "email": user_info.and_then(|u| u.get("email")).cloned().unwrap_or(serde_json::Value::Null),
        "projectId": project_id,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn auth_url_contains_client_redirect_state() {
        let cfg = config();
        let url = build_auth_url(&cfg, "http://localhost:9999/callback", "state-xyz");
        assert!(url.contains(&format!("client_id={}", cfg.clientId)), "{url}");
        assert!(url.contains("redirect_uri=http%3A%2F%2Flocalhost%3A9999%2Fcallback"), "{url}");
        assert!(url.contains("state=state-xyz"), "{url}");
        assert!(url.contains("response_type=code"), "{url}");
        assert!(url.contains("access_type=offline"), "{url}");
    }

    #[test]
    fn map_tokens_shape() {
        let tokens = serde_json::json!({ "access_token": "a", "refresh_token": "r", "expires_in": 3600, "scope": "s" });
        let extra = serde_json::json!({ "userInfo": { "email": "e@x.id" }, "projectId": "p1" });
        let m = map_tokens(&tokens, Some(&extra));
        assert_eq!(m["accessToken"], "a");
        assert_eq!(m["email"], "e@x.id");
        assert_eq!(m["projectId"], "p1");
    }
}
