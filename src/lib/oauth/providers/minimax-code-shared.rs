//! port dari 9router src/lib/oauth/providers/minimax-code-shared.js
//!
//! Factory provider MiniMax Code (mcode) untuk dua site: CN
//! (account.minimax.cn) dan global (account.minimax.io). Bentuk wire per
//! komentar asal: POST /oauth2/device/code (PKCE S256), lalu poll
//! POST /oauth2/token per percobaan dengan grant device_code; variant
//! user-code (tanpa device_code dari server) di-poll memakai user_code.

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


/// DEVICE_GRANT (minimax-code-shared.js asal).
pub const DEVICE_GRANT: &str = "urn:ietf:params:oauth:grant-type:device_code";
/// SIGN_IN_MS (minimax-code-shared.js asal): 10 menit.
pub const SIGN_IN_MS: i64 = 10 * 60 * 1000;

/// Site table (MINIMAX_CODE_SITES asal).
pub const MINIMAX_CODE_SITES_CN_ACCOUNT: &str = "https://account.minimax.cn";
/// Site global (MINIMAX_CODE_SITES.global.account).
pub const MINIMAX_CODE_SITES_GLOBAL_ACCOUNT: &str = "https://account.minimax.io";

fn str_trim(o: &serde_json::Value, k: &str) -> Option<String> {
    let s = o.get(k).and_then(|v| v.as_str())?;
    let t = s.trim();
    if t.is_empty() { None } else { Some(t.to_string()) }
}
fn pos_num(o: &serde_json::Value, k: &str) -> Option<f64> {
    let n = o.get(k).and_then(|v| v.as_f64())?;
    if n.is_finite() && n > 0.0 { Some(n) } else { None }
}

/// normalizeDeadline(body) — asal.
pub fn normalize_deadline(body: &serde_json::Value) -> Option<i64> {
    if let Some(e) = pos_num(body, "expires_in") { return Some(e as i64); }
    let expired = pos_num(body, "expired_in")?;
    if expired < 1e12 { return Some(expired as i64); }
    let now_ms = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis() as f64).unwrap_or(0.0);
    Some(((expired - now_ms) / 1000.0).ceil().max(1.0) as i64)
}

/// normalizeInterval(body, pollByUser) — asal.
pub fn normalize_interval(body: &serde_json::Value, poll_by_user: bool) -> i64 {
    let interval = match pos_num(body, "interval") { Some(v) => v, None => return 5 };
    if !poll_by_user { return interval as i64; }
    if interval >= 60.0 { (interval / 1000.0).round() as i64 } else { interval as i64 }
}

async fn post_form(url: &str, fields: &[(&str, String)]) -> (u16, serde_json::Value) {
    let resp = reqwest::Client::new().post(url)
        .header("Accept", "application/json")
        .header("Content-Type", "application/x-www-form-urlencoded")
        .timeout(std::time::Duration::from_millis(30000))
        .form(fields)
        .send().await;
    match resp {
        Ok(r) => {
            let status = r.status().as_u16();
            let (_ok, _s, body, _t) = fetch_json_text(r).await;
            if body.is_null() || body.as_object().is_none() {
                (status, serde_json::json!({ "error": format!("invalid_json_response (HTTP {})", status) }))
            } else {
                (status, body)
            }
        }
        Err(e) => (0, serde_json::json!({ "error": format!("request_failed: {}", e) })),
    }
}

/// Config provider satu site (createMinimaxCodeProvider asal).
#[derive(Debug, Clone)]
pub struct MinimaxCodeProvider {
    pub client_id: String,
    pub scope: String,
    pub audience: String,
    pub device_url: String,
    pub token_url: String,
}

impl MinimaxCodeProvider {
    /// createMinimaxCodeProvider(site)
    pub fn new(account: &str) -> Self {
        let base = account.trim_end_matches('/');
        MinimaxCodeProvider {
            client_id: "mcode-public".to_string(),
            scope: "agent.default".to_string(),
            audience: "agent-backend".to_string(),
            device_url: format!("{}/oauth2/device/code", base),
            token_url: format!("{}/oauth2/token", base),
        }
    }

    /// Provider CN default (minimax-code.js asal).
    pub fn cn() -> Self { Self::new(MINIMAX_CODE_SITES_CN_ACCOUNT) }

    /// Provider global default (minimax-code-global.js asal).
    pub fn global() -> Self { Self::new(MINIMAX_CODE_SITES_GLOBAL_ACCOUNT) }

    /// requestDeviceCode(config, codeChallenge)
    pub async fn request_device_code(&self, code_challenge: &str) -> Result<serde_json::Value> {
        if code_challenge.trim().is_empty() {
            anyhow::bail!("MiniMax Code sign-in requires a PKCE code challenge");
        }
        let (status, body) = post_form(&self.device_url, &[
            ("client_id", self.client_id.clone()),
            ("scope", self.scope.clone()),
            ("audience", self.audience.clone()),
            ("code_challenge", code_challenge.to_string()),
            ("code_challenge_method", "S256".into()),
        ]).await;
        let user_code = str_trim(&body, "user_code");
        let device_code = str_trim(&body, "device_code");
        let uri = str_trim(&body, "verification_uri_complete")
            .or_else(|| str_trim(&body, "verification_uri"))
            .or_else(|| str_trim(&body, "verification_url"));
        if user_code.is_none() || uri.is_none() {
            anyhow::bail!("MiniMax device code response unusable (HTTP {})", status);
        }
        let user_code = user_code.unwrap();
        let uri = uri.unwrap();
        let poll_by_user = device_code.is_none();
        let device_value = device_code.unwrap_or_else(|| user_code.clone());
        Ok(serde_json::json!({
            "device_code": device_value,
            "user_code": user_code,
            "verification_uri": uri,
            "expires_in": normalize_deadline(&body).unwrap_or(SIGN_IN_MS / 1000),
            "interval": normalize_interval(&body, poll_by_user),
            "_minimaxPollByUser": poll_by_user,
        }))
    }

    /// pollToken(config, deviceCode, codeVerifier, extraData)
    pub async fn poll_token(&self, device_code: &str, code_verifier: &str, extra: &serde_json::Value) -> Result<serde_json::Value> {
        if device_code.trim().is_empty() {
            return Ok(serde_json::json!({ "ok": true, "data": { "error": "authorization_pending" } }));
        }
        let by_user = extra.get("_minimaxPollByUser").and_then(|v| v.as_bool()) == Some(true);
        let mut fields: Vec<(&str, String)> = vec![("grant_type", DEVICE_GRANT.to_string())];
        if by_user {
            fields.push(("user_code", device_code.to_string()));
        } else {
            fields.push(("device_code", device_code.to_string()));
        }
        fields.push(("client_id", self.client_id.clone()));
        fields.push(("code_verifier", code_verifier.to_string()));
        let (_status, body) = post_form(&self.token_url, &fields).await;

        let status = str_trim(&body, "status");
        match status.as_deref() {
            Some("pending") => return Ok(serde_json::json!({ "ok": true, "data": { "error": "authorization_pending" } })),
            Some("slow_down") => return Ok(serde_json::json!({ "ok": true, "data": { "error": "slow_down" } })),
            Some("denied") | Some("access_denied") => return Ok(serde_json::json!({ "ok": true, "data": { "error": "access_denied" } })),
            Some("expired") | Some("expired_token") => return Ok(serde_json::json!({ "ok": true, "data": { "error": "expired_token" } })),
            Some(other) => return Ok(serde_json::json!({ "ok": true, "data": { "error": format!("unexpected_status:{}", other) } })),
            None => {}
        }
        if let Some(e) = str_trim(&body, "error") {
            let mut data = serde_json::json!({ "error": e });
            if let Some(d) = str_trim(&body, "error_description") { data["error_description"] = serde_json::json!(d); }
            return Ok(serde_json::json!({ "ok": true, "data": data }));
        }
        if str_trim(&body, "access_token").is_none() {
            return Ok(serde_json::json!({ "ok": true, "data": { "error": "no_access_token" } }));
        }
        Ok(serde_json::json!({ "ok": true, "data": body }))
    }

    /// mapTokens(data)
    pub fn map_tokens(&self, data: &serde_json::Value) -> serde_json::Value {
        let expires = pos_num(data, "expires_in").map(|v| v as i64).unwrap_or(3600);
        serde_json::json!({
            "accessToken": str_trim(data, "access_token").map(serde_json::Value::String).unwrap_or(serde_json::Value::Null),
            "refreshToken": str_trim(data, "refresh_token").unwrap_or_default(),
            "expiresIn": expires,
        })
    }
}

/// createMinimaxCodeProvider(site) — factory asal.
pub fn create_minimax_code_provider(account: &str) -> MinimaxCodeProvider {
    MinimaxCodeProvider::new(account)
}

/// mapTokens bebas (delegasi ke provider CN; bentuk murni fungsi data).
pub fn map_tokens(data: &serde_json::Value) -> serde_json::Value {
    MinimaxCodeProvider::cn().map_tokens(data)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalize_deadline_seconds_shape() {
        let b = serde_json::json!({ "expires_in": 600 });
        assert_eq!(normalize_deadline(&b), Some(600));
        let b2 = serde_json::json!({ "expired_in": 600 });
        assert_eq!(normalize_deadline(&b2), Some(600));
        let b3 = serde_json::json!({ "interval": 5000 });
        assert_eq!(normalize_interval(&b3, false), 5000);
        assert_eq!(normalize_interval(&b3, true), 5);
    }
}
