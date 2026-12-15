//! port dari 9router src/lib/oauth/providers/chatgpt.js
//!
//! OpenAI "Sign in with ChatGPT" (SIWC) plan-usage OAuth. Client diregistrasi
//! dinamis: authorize dengan `dynamic_agent_client`, exchange memakai issued
//! client_id (oaiapp_…) dari callback. Konstanta CHATGPT_* dari
//! open-sse/config/chatgpt.js asal (klien JSON tidak tersedia di tree oauth;
//! nilai disalin dari berkas asal).
//!
//! `verifyIdentity` diport penuh: fetch JWKS dari CHATGPT_JWKS_URL lalu
//! verifikasi RS256 + iss/aud/exp/nonce via `crate::auth::oidc` (fail-closed;
//! lihat `verify_identity` / `verify_identity_with_jwks`).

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

use crate::oauth::constants::oauth::{provider_oauth_entry, OAuthConfig};
use crate::oauth::services::http::{encode_query, post_form};

/// CHATGPT_ISSUER (open-sse/config/chatgpt.js asal).
pub const CHATGPT_ISSUER: &str = "https://auth.openai.com";
/// CHATGPT_TOKEN_URL (asal).
pub const CHATGPT_TOKEN_URL: &str = "https://auth.openai.com/api/accounts/oauth/token";
/// CHATGPT_AUTHORIZE_URL (asal).
pub const CHATGPT_AUTHORIZE_URL: &str = "https://auth.openai.com/api/accounts/authorize";
/// CHATGPT_JWKS_URL (asal).
pub const CHATGPT_JWKS_URL: &str = "https://auth.openai.com/.well-known/jwks.json";
/// CHATGPT_RESOURCE (asal).
pub const CHATGPT_RESOURCE: &str = "https://api.openai.com/v1";
/// CHATGPT_AGENT_NAME (asal).
pub const CHATGPT_AGENT_NAME: &str = "ChatGPT";
/// CHATGPT_FIXED_PORT (asal).
pub const CHATGPT_FIXED_PORT: u16 = 1456;
/// CHATGPT_PLAN_SCOPE (asal).
pub const CHATGPT_PLAN_SCOPE: &str = "chatgpt.tokens.use.direct";
/// CHATGPT_SCOPES (asal).
pub const CHATGPT_SCOPES: &str = "openid profile email offline_access resource.invoke chatgpt.tokens.use.direct";

/// flowType provider asal.
pub const FLOW_TYPE: &str = "authorization_code_pkce";

/// config provider (registry chatgpt, constants/oauth.rs).
pub fn config() -> OAuthConfig { provider_oauth_entry("chatgpt") }

/// fixedPort provider asal.
pub fn fixed_port() -> u16 { CHATGPT_FIXED_PORT }

/// callbackPath provider asal.
pub fn callback_path() -> &'static str { "/auth/callback" }

/// issuedClientId(value) — /^oaiapp_[A-Za-z0-9_-]+$/
pub fn issued_client_id(value: &str) -> String {
    let ok = value.strip_prefix("oaiapp_").map(|rest| {
        !rest.is_empty() && rest.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
    }).unwrap_or(false);
    if ok { value.to_string() } else { String::new() }
}

fn verify_client_id(returned: &str) -> Result<String> {
    if !issued_client_id(returned).is_empty() {
        return Ok(returned.to_string());
    }
    anyhow::bail!("ChatGPT did not return an issued client id; start sign-in again")
}

/// Opsi prepareConfig asal: {nonce, issuedClientId}.
#[derive(Debug, Clone)]
pub struct ChatgptPrepared {
    pub nonce: String,
    pub issued_client_id: String,
}

/// prepareConfig(config, meta) — nonce baru per percobaan; issued client id
/// dari meta bila valid (returning sign-in memakai registrasi yang sama).
pub fn prepare_config(meta_client_id: &str) -> ChatgptPrepared {
    let mut buf = [0u8; 32];
    getrandom::fill(&mut buf).expect("getrandom");
    ChatgptPrepared {
        nonce: crate::oauth::utils::pkce::base64url(&buf),
        issued_client_id: issued_client_id(meta_client_id),
    }
}

/// buildAuthUrl(config, redirectUri, state, codeChallenge) — bentuk registry;
/// issued id mengalahkan placeholder; agent_name_hint hanya untuk registrasi baru.
pub fn build_auth_url(prepared: &ChatgptPrepared, redirect_uri: &str, state: &str, code_challenge: &str) -> String {
    let cfg = config();
    let authorize = if cfg.authorizeUrl.is_empty() { CHATGPT_AUTHORIZE_URL.to_string() } else { cfg.authorizeUrl.clone() };
    let scope = if cfg.scope.is_empty() { CHATGPT_SCOPES.to_string() } else { cfg.scope.clone() };
    let resource = if cfg.resource.is_empty() { CHATGPT_RESOURCE.to_string() } else { cfg.resource.clone() };
    let client_id = if !prepared.issued_client_id.is_empty() { prepared.issued_client_id.clone() } else if !cfg.clientId.is_empty() { cfg.clientId.clone() } else { "dynamic_agent_client".to_string() };
    let mut params: Vec<(&str, String)> = vec![("client_id", client_id)];
    if prepared.issued_client_id.is_empty() {
        params.push(("agent_name_hint", CHATGPT_AGENT_NAME.to_string()));
    }
    params.extend([
        ("response_type", "code".to_string()),
        ("redirect_uri", redirect_uri.to_string()),
        ("scope", scope),
        ("resource", resource),
        ("state", state.to_string()),
        ("nonce", prepared.nonce.clone()),
        ("code_challenge_method", "S256".to_string()),
        ("code_challenge", code_challenge.to_string()),
    ]);
    format!("{}?{}", authorize, encode_query(&params))
}

/// Klaim identitas terverifikasi (verifyIdentity asal).
#[derive(Debug, Clone)]
pub struct VerifiedIdentity {
    pub subject: String,
    pub email: Option<String>,
}

/// Pure verify core (offline-testable): RS256 signature + iss/aud/exp/nbf via
/// OIDC helper against an already-fetched JWKS. Fail-closed. Audience is the
/// issued `oaiapp_…` client id (upstream SIWC `jwtVerify` config).
pub fn verify_identity_with_jwks(id_token: &str, client_id: &str, nonce: &str, jwks: &serde_json::Value) -> Result<VerifiedIdentity> {
    let claims = crate::auth::oidc::verify_oidc_id_token_with_jwks(
        id_token, CHATGPT_ISSUER, client_id, jwks, nonce,
    ).map_err(|e| anyhow::anyhow!("ChatGPT SIWC identity verification failed: {e}"))?;
    let subject = claims.get("sub").and_then(|v| v.as_str()).unwrap_or("").to_string();
    if subject.is_empty() {
        anyhow::bail!("ChatGPT SIWC identity verification failed: missing sub claim");
    }
    Ok(VerifiedIdentity {
        subject,
        email: claims.get("email").and_then(|v| v.as_str()).map(|s| s.to_string()).filter(|s| !s.is_empty()),
    })
}

/// verifyIdentity(idToken, clientId, nonce) — fetch JWKS from
/// CHATGPT_JWKS_URL (upstream `createRemoteJWKSet` + `jwtVerify` RS256) and
/// verify signature + iss/aud/exp/nonce. Fail-closed on any mismatch.
pub async fn verify_identity(id_token: &str, client_id: &str, nonce: &str) -> Result<VerifiedIdentity> {
    let jwks: serde_json::Value = reqwest::Client::new()
        .get(CHATGPT_JWKS_URL)
        .send()
        .await
        .map_err(|e| anyhow!("ChatGPT JWKS fetch failed: {e}"))?
        .error_for_status()
        .map_err(|e| anyhow!("ChatGPT JWKS fetch failed: {e}"))?
        .json()
        .await
        .map_err(|e| anyhow!("ChatGPT JWKS parse failed: {e}"))?;
    verify_identity_with_jwks(id_token, client_id, nonce, &jwks)
}

/// Klaim ID token yang belum terverifikasi-semantik (hanya decode untuk
/// tampilan email/subject setelah exchange berhasil di jalur non-JWKS).
/// TIDAK menggantikan verify_identity.
pub fn decode_unverified_claims(id_token: &str) -> serde_json::Value {
    let parts: Vec<&str> = id_token.split('.').collect();
    if parts.len() < 2 { return serde_json::Value::Null; }
    match crate::oauth::utils::pkce::base64url_decode(parts[1]) {
        Some(b) => serde_json::from_slice(&b).unwrap_or(serde_json::Value::Null),
        None => serde_json::Value::Null,
    }
}

/// exchangeToken(config, code, redirectUri, codeVerifier, state, meta)
/// Urutan asal dipertahankan: verifikasi issued id → POST token → pastikan
/// access_token → verifyIdentity (JWKS RS256, fail-closed).
pub async fn exchange_token(
    cfg: &OAuthConfig,
    code: &str,
    redirect_uri: &str,
    code_verifier: &str,
    _state: &str,
    meta_nonce: &str,
    meta_client_id: &str,
    prepared_issued_client_id: &str,
) -> Result<serde_json::Value> {
    let issued = {
        let a = issued_client_id(meta_client_id);
        if !a.is_empty() { a } else { issued_client_id(prepared_issued_client_id) }
    };
    let client_id = verify_client_id(&issued)?;
    let token_url = if cfg.tokenUrl.is_empty() { CHATGPT_TOKEN_URL.to_string() } else { cfg.tokenUrl.clone() };
    let resource = if cfg.resource.is_empty() { CHATGPT_RESOURCE.to_string() } else { cfg.resource.clone() };
    let form: Vec<(&str, String)> = vec![
        ("grant_type", "authorization_code".into()),
        ("client_id", client_id.clone()),
        ("code", code.to_string()),
        ("code_verifier", code_verifier.to_string()),
        ("redirect_uri", redirect_uri.to_string()),
        ("resource", resource),
    ];
    let tokens = post_form(&token_url, &form, &[]).await
        .map_err(|e| anyhow!("ChatGPT token exchange failed: {}", e))?;
    if s_field(&tokens, "access_token").is_empty() {
        anyhow::bail!("ChatGPT sign-in returned no access token");
    }
    let verified = verify_identity(&s_field(&tokens, "id_token"), &client_id, meta_nonce).await?;
    let mut out = tokens.clone();
    if let Some(o) = out.as_object_mut() {
        o.insert("_clientId".into(), serde_json::json!(client_id));
        o.insert("_verified".into(), serde_json::json!({
            "subject": verified.subject,
            "email": verified.email.unwrap_or_default(),
        }));
    }
    Ok(out)
}

/// hasChatGptPlanScope(scopes) — chatgpt.js asal.
pub fn has_chatgpt_plan_scope(scopes: &[String]) -> bool {
    scopes.iter().any(|s| s == CHATGPT_PLAN_SCOPE)
}

/// mapTokens(tokens)
pub fn map_tokens(tokens: &serde_json::Value) -> serde_json::Value {
    let scopes: Vec<String> = tokens.get("scope").and_then(|v| v.as_str())
        .map(|s| s.split_whitespace().filter(|x| !x.is_empty()).map(|x| x.to_string()).collect())
        .unwrap_or_default();
    let permitted = has_chatgpt_plan_scope(&scopes);
    let verified_email = tokens.get("_verified").and_then(|v| v.get("email")).and_then(|v| v.as_str()).filter(|s| !s.is_empty());
    let subject = tokens.get("_verified").and_then(|v| v.get("subject")).cloned().unwrap_or(serde_json::Value::Null);
    serde_json::json!({
        "accessToken": clone_or_null(tokens, "access_token"),
        "refreshToken": clone_or_null(tokens, "refresh_token"),
        "idToken": clone_or_null(tokens, "id_token"),
        "expiresIn": clone_or_null(tokens, "expires_in"),
        "email": verified_email.map(|s| serde_json::json!(s)).unwrap_or(serde_json::Value::Null),
        "isActive": permitted,
        "lastError": if permitted { serde_json::Value::Null } else { serde_json::json!("ChatGPT plan usage was not authorized. Sign in again to enable it.") },
        "providerSpecificData": {
            "issuer": CHATGPT_ISSUER,
            "subject": subject,
            "clientId": clone_or_null(tokens, "_clientId"),
            "scopes": scopes,
            "earliestRefreshAt": clone_or_null(tokens, "earliest_refresh_at"),
        },
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn issued_id_guard_and_auth_url() {
        assert_eq!(issued_client_id("oaiapp_AbC-123_x"), "oaiapp_AbC-123_x");
        assert_eq!(issued_client_id("dynamic_agent_client"), "");
        assert_eq!(issued_client_id("oaiapp_"), "");
        let p = prepare_config("oaiapp_abc123");
        assert!(!p.nonce.is_empty());
        let url = build_auth_url(&p, "http://localhost:1456/auth/callback", "st", "ch");
        assert!(url.contains("client_id=oaiapp_abc123"), "{url}");
        assert!(!url.contains("agent_name_hint"), "{url}");
        let p2 = prepare_config("");
        let url2 = build_auth_url(&p2, "http://localhost:1456/auth/callback", "st", "ch");
        assert!(url2.contains("agent_name_hint=ChatGPT"), "{url2}");
    }

    #[test]
    fn verify_identity_with_jwks_offline_vector() {
        // Same fixed RS256 vector as oidc tests, but ChatGPT issuer/audience.
        // (Vector was signed for idp.example.com, so iss must reject here.)
        let jwks = serde_json::json!({ "keys": [{
            "kty": "RSA", "kid": "test-1",
            "n": "wFiGg3_GqcQXiSnpvAAfvUnVYNVmsnh-kUKBww7MUNwoTzbuAPym68KnEOYQtknCCvI-Xnbf7SB6HB_B6BTh73msAg0HS0HMnOTk2p-PgjoWYNYsx1bOCGbI045TexgW6fl40RJxKlIZlV6WWfj3h9CDNRvHRGPHQK2ovVnNyvH3LAI7ko0TvWH49UrRwntNiCqOj7yC7GpD9MXKXghndYOba4r-laBbQg46gq5C0Otw9eH0Chg1QPoQDa5Vx0W3RkeL-Jw_9BwDC-Hdd10FblmJcOJ37Vj3FI3cykhfINq5NSA57_lvSwtBtCoDgW_vk3j2EcFpEv6nMRptIcaCUw",
            "e": "AQAB",
        }]});
        let token = "eyJhbGciOiJSUzI1NiIsInR5cCI6IkpXVCIsImtpZCI6InRlc3QtMSJ9.eyJpc3MiOiJodHRwczovL2lkcC5leGFtcGxlLmNvbSIsImF1ZCI6ImNsaWVudDEyMyIsInN1YiI6InVzZXItMSIsImVtYWlsIjoiYUBleGFtcGxlLmNvbSIsImV4cCI6NDEwMjQ0NDgwMCwiaWF0IjoxNzk3MzQzOTk3LCJub25jZSI6Im5vbmNlLWFiYyJ9.ixGQCY4fZ31MQG8kcc6pZrLBTdg61ToswA0lLBbU8WXt8Owr_g9bzGE5k2NL0Q2OCdagDMOLKr7TUQ3zsJD1PYiwxO80yIXZ8cBGYwnik0gVbdNvy4ub0tbsdeyuyDWlodyd-SQQ2RHa8rlSiWJ9p9FRuZ0lQbF3IIeHex1KXgbTZYv_uBcLBuUGTNrXBEek83Nbpxz7K4lj4xasoKSYTzKgjR7lKXhhhaxF09jSa0QelSNXRwCJ5N4mZmDTbB7gaF51KoxgiyIC6PRbxBFOIsHy1LfHWdKuuB0rX0qWWaqYmi6l5ITNz8wylIlUk5u3TfptN4usB5VnRvd8Dr6RQ";
        // iss is idp.example.com, not auth.openai.com → must fail closed.
        assert!(verify_identity_with_jwks(token, "client123", "nonce-abc", &jwks).is_err());
        assert!(verify_identity_with_jwks("garbage", "oaiapp_x", "", &jwks).is_err());
    }

    #[test]
    fn map_tokens_plan_scope_gate() {
        let t = serde_json::json!({ "access_token": "a", "scope": "openid chatgpt.tokens.use.direct", "_clientId": "oaiapp_x" });
        let m = map_tokens(&t);
        assert_eq!(m["isActive"], true);
    }
}
