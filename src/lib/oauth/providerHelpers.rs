//! Port dari 9router `src/lib/oauth/providerHelpers.js`.
//! decodeJwtPayload dipakai lintas file (xai service, kiroExternalIdp) — satu implementasi
//! di sini, dipakai ulang dari modul sibling.

#![allow(non_snake_case)]

use std::collections::HashMap;

/// BASE64_BLOCK_SIZE = 4 (providerHelpers.js:4)
pub const BASE64_BLOCK_SIZE: usize = 4;

/// buildKiroIdentityHeaders — port `open-sse/shared/kiroIdentity.js`
/// (konstanta dari `open-sse/config/kiroClient.js`). Akar seed sama persis:
/// providerSpecificData.clientId || refreshToken || profileArn || apiKey || accessToken.
pub fn build_kiro_identity_headers(seed: &str) -> HashMap<String, String> {
    let machine_id = hex(&crate::oauth::utils::pkce::sha256(seed.as_bytes()));
    let identity = format!("KiroIDE-1.4.154-{}", machine_id);
    HashMap::from([
        ("User-Agent".into(), format!(
            "aws-sdk-js/1.0.0 ua/2.1 os/windows#10.0.26200 lang/js md/nodejs#22.21.1 api/codewhispererruntime#1.0.0 m/N,E {}",
            identity)),
        ("x-amz-user-agent".into(), format!("aws-sdk-js/1.0.0 {}", identity)),
    ])
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// Ekstrak hostname dari authority URL https (setelah "https://"), mengikuti
/// semantik URL WHATWG: authority berakhir di '/', '\\', '?', atau '#' (untuk
/// skema special https, backslash juga terminator — parser reqwest/url sama);
/// bila ada userinfo, host sebenarnya adalah bagian SETELAH '@' terakhir di
/// dalam authority (bukan sebelum '@'); port (':') setelah host dibuang.
/// Mengembalikan "" bila authority kosong atau berakhir persis di '@' tanpa
/// host — pemanggil wajib menolaknya.
/// SECURITY: tanpa penanganan '@', `https://auth.x.ai@evil.com/` lolos
/// validasi host `auth.x.ai` lalu reqwest POST ke evil.com (SSRF userinfo);
/// tanpa '\\' sebagai terminator, `https://evil.com\@auth.x.ai/` dibaca
/// host=`auth.x.ai` oleh validator tetapi evil.com oleh reqwest (SSRF backslash,
/// temuan re-review FAIL task_291e5ec41beb).
pub fn url_hostname(rest_after_scheme: &str) -> String {
    let authority = rest_after_scheme.split(['/', '\\', '?', '#']).next().unwrap_or("");
    let hostport = match authority.rfind('@') {
        Some(at) => &authority[at + 1..],
        None => authority,
    };
    hostport.split(':').next().unwrap_or("").to_lowercase()
}

/// validateXaiOAuthEndpoint(rawUrl, field) — https + host x.ai/*.x.ai.
pub fn validate_xai_oauth_endpoint(raw_url: &str, field: &str) -> Result<String, String> {
    let value = raw_url.trim();
    if value.is_empty() { return Err(format!("xai discovery {} is empty", field)); }
    let rest = value.strip_prefix("https://")
        .ok_or_else(|| format!("xai discovery {} must use https: {}", field, value))?;
    let host = url_hostname(rest);
    if host != "x.ai" && !host.ends_with(".x.ai") {
        return Err(format!("xai discovery {} host {} is not on x.ai", field, host));
    }
    Ok(value.to_string())
}

/// decodeXaiIdTokenEmail(idToken) — email/preferred_username/sub, tanpa verifikasi signature.
pub fn decode_xai_id_token_email(id_token: &str) -> Option<String> {
    let payload = decode_jwt_payload(id_token)?;
    payload.get("email").and_then(|v| v.as_str())
        .or_else(|| payload.get("preferred_username").and_then(|v| v.as_str()))
        .or_else(|| payload.get("sub").and_then(|v| v.as_str()))
        .map(|s| s.to_string())
}

/// decodeJwtPayload(jwt) — payload JSON atau null (None).
pub fn decode_jwt_payload(jwt: &str) -> Option<serde_json::Value> {
    let parts: Vec<&str> = jwt.split('.').collect();
    if parts.len() != 3 { return None; }
    let bytes = crate::oauth::utils::pkce::base64url_decode(parts[1])?;
    serde_json::from_slice(&bytes).ok()
}

/// extractEmailFromAccessToken(accessToken)
pub fn extract_email_from_access_token(access_token: &str) -> Option<String> {
    let payload = decode_jwt_payload(access_token)?;
    payload.get("email").and_then(|v| v.as_str())
        .or_else(|| payload.get("preferred_username").and_then(|v| v.as_str()))
        .or_else(|| payload.get("sub").and_then(|v| v.as_str()))
        .map(|s| s.to_string())
}

/// extractCodexAccountInfo(idToken) → {email, chatgptAccountId, chatgptPlanType}
#[derive(Debug, Clone, Default)]
pub struct CodexAccountInfo {
    pub email: Option<String>,
    pub chatgpt_account_id: Option<String>,
    pub chatgpt_plan_type: Option<String>,
}

pub fn extract_codex_account_info(id_token: &str) -> CodexAccountInfo {
    let Some(payload) = decode_jwt_payload(id_token) else { return CodexAccountInfo::default() };
    let chatgpt = payload.get("https://api.openai.com/auth").cloned().unwrap_or(serde_json::Value::Null);
    let get = |o: &serde_json::Value, k: &str| o.get(k).and_then(|v| v.as_str()).map(|s| s.to_string());
    CodexAccountInfo {
        email: get(&payload, "email"),
        chatgpt_account_id: get(&chatgpt, "chatgpt_account_id").or_else(|| get(&payload, "account_id")),
        chatgpt_plan_type: get(&chatgpt, "chatgpt_plan_type").or_else(|| get(&payload, "plan_type")),
    }
}

/// fetchKiroProfileArn(accessToken) — POST ListAvailableProfiles, best-effort (null bila gagal).
pub async fn fetch_kiro_profile_arn(access_token: &str) -> Option<String> {
    if access_token.is_empty() { return None; }
    let headers = build_kiro_identity_headers(access_token);
    let resp = reqwest::Client::new()
        .post("https://codewhisperer.us-east-1.amazonaws.com/ListAvailableProfiles")
        .header("Content-Type", "application/json")
        .header("Accept", "application/json")
        .header("Authorization", format!("Bearer {}", access_token))
        .header("User-Agent", headers.get("User-Agent").cloned().unwrap_or_default())
        .header("x-amz-user-agent", headers.get("x-amz-user-agent").cloned().unwrap_or_default())
        .json(&serde_json::json!({ "maxResults": 10 }))
        .send().await.ok()?;
    if !resp.status().is_success() { return None; }
    let data: serde_json::Value = resp.json().await.ok()?;
    data.get("profiles")?.as_array()?
        .iter()
        .find_map(|p| p.get("arn").and_then(|v| v.as_str()).map(|s| s.trim().to_string()))
        .filter(|s| !s.is_empty())
}

#[cfg(test)]
mod tests {
    use super::*;

    // SECURITY regression (review FAIL-A): userinfo "@" tidak boleh membuat
    // host allowlist palsu lolos — host sebenarnya adalah setelah '@' terakhir.
    #[test]
    fn xai_endpoint_rejects_userinfo_bypass() {
        assert!(validate_xai_oauth_endpoint("https://auth.x.ai@evil.com/", "authorization_endpoint").is_err());
        assert!(validate_xai_oauth_endpoint("https://auth.x.ai@evil.com:443/", "token_endpoint").is_err());
        assert!(validate_xai_oauth_endpoint("https://user:pass@auth.x.ai@evil.com/", "authorization_endpoint").is_err());
        assert!(validate_xai_oauth_endpoint("https://auth.x.ai@/x", "authorization_endpoint").is_err());
        assert!(validate_xai_oauth_endpoint("HTTPS://auth.x.ai/oauth2/authorize", "authorization_endpoint").is_err());
        assert!(validate_xai_oauth_endpoint("https://auth.x.ai/", "authorization_endpoint").is_ok());
        assert!(validate_xai_oauth_endpoint("https://x.ai/oauth2/token", "token_endpoint").is_ok());
        assert!(validate_xai_oauth_endpoint("https://api.x.ai/v1", "token_endpoint").is_ok());
        assert_eq!(url_hostname("auth.x.ai@evil.com:443/path"), "evil.com");
        assert_eq!(url_hostname("auth.x.ai:443/path"), "auth.x.ai");
    }

    // SECURITY regression (re-review FAIL): backslash adalah terminator
    // authority WHATWG — tanpa itu `evil.com\@auth.x.ai` lolos validator
    // (host dibaca setelah '@') tetapi reqwest mengirim ke evil.com.
    #[test]
    fn xai_endpoint_rejects_backslash_bypass() {
        assert!(validate_xai_oauth_endpoint("https://evil.com\\@auth.x.ai/", "token_endpoint").is_err());
        assert!(validate_xai_oauth_endpoint("https://evil.com\\auth.x.ai/", "token_endpoint").is_err());
        assert_eq!(url_hostname("evil.com\\@auth.x.ai/"), "evil.com");
        assert_eq!(url_hostname("evil.com\\auth.x.ai/"), "evil.com");
        // Backslash setelah host allowlist: JS membaca host=auth.x.ai, tetap ok.
        assert!(validate_xai_oauth_endpoint("https://auth.x.ai\\@evil.com/", "token_endpoint").is_ok());
    }
}
