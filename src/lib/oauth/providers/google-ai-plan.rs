//! port dari 9router src/lib/oauth/providers/google-ai-plan.js
//!
//! authorization_code_pkce dengan nonce OIDC + DPoP key per sign-in.
//! Cabang yang secara eksplisit TIDAK diport di sini:
//! - `exchangeGoogleAiPlanCode` / `refreshGoogleAiPlanToken`
//!   (open-sse/services/googleAiPlanAuth.js) dan `generateDpopKey`
//!   (open-sse/utils/dpop.js) — keduanya di luar tree oauth Rust (milik
//!   Agent E/open-sse). exchangeToken membalas Err eksplisit sampai kedua
//!   util itu tersedia; buildAuthUrl + verifikasi klaim ID token diport penuh.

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

use std::collections::{HashMap, HashSet};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use crate::oauth::constants::oauth::{google_ai_plan_config, OAuthConfig};
use crate::oauth::services::http::encode_query;
use crate::oauth::utils::pkce::{base64url, sha256};

/// flowType provider asal.
pub const FLOW_TYPE: &str = "authorization_code_pkce";

// GOOGLE_ISSUERS asal.
fn google_issuers() -> HashSet<&'static str> {
    HashSet::from(["https://accounts.google.com", "accounts.google.com"])
}
// ID_TOKEN_SKEW_S asal.
const ID_TOKEN_SKEW_S: i64 = 60;
// NONCE_TTL_MS asal.
const NONCE_TTL_MS: u64 = 10 * 60 * 1000;
// GOOGLE_AI_PLAN_QUOTA_SCOPE (registry google-ai-plan asal).
const GOOGLE_AI_PLAN_QUOTA_SCOPE: &str = "https://www.googleapis.com/auth/generative-language.peruserquota";

static PENDING_NONCES: Mutex<Option<HashMap<String, (String, Instant)>>> = Mutex::new(None);
static RECONSENT: Mutex<Option<(bool, Option<String>)>> = Mutex::new(None);

/// config provider (GOOGLE_AI_PLAN_CONFIG).
pub fn config() -> OAuthConfig { google_ai_plan_config() }

/// nonceFromChallenge(codeChallenge) — sha256("nonce:<challenge>") base64url.
pub fn nonce_from_challenge(code_challenge: &str) -> String {
    base64url(&sha256(format!("nonce:{}", code_challenge).as_bytes()))
}

fn remember_nonce(state: &str, nonce: &str) {
    let now = Instant::now();
    let mut g = PENDING_NONCES.lock().unwrap();
    let map = g.get_or_insert_with(HashMap::new);
    map.retain(|_, (_, at)| now.duration_since(*at) <= Duration::from_millis(NONCE_TTL_MS));
    map.insert(state.to_string(), (nonce.to_string(), now));
}

fn take_nonce(state: &str) -> Option<String> {
    let mut g = PENDING_NONCES.lock().unwrap();
    g.as_mut()?.remove(state).map(|(n, _)| n)
}

fn reconsent_state() -> (bool, Option<String>) {
    RECONSENT.lock().unwrap().clone().unwrap_or((false, None))
}
fn set_reconsent(required: bool, email: Option<String>) {
    *RECONSENT.lock().unwrap() = Some((required, email));
}

/// verifyIdToken(idToken, clientId, nonce) — klaim saja (asal tidak
/// memverifikasi signature; token tiba lewat TLS dari token endpoint).
pub fn verify_id_token(id_token: &str, client_id: &str, nonce: &str) -> Result<serde_json::Value> {
    let parts: Vec<&str> = id_token.split('.').collect();
    let claims: serde_json::Value = if parts.len() >= 2 {
        crate::oauth::utils::pkce::base64url_decode(parts[1])
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or(serde_json::Value::Null)
    } else { serde_json::Value::Null };
    let now_s = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(0);
    let iss_ok = claims.get("iss").and_then(|v| v.as_str()).map(|s| google_issuers().contains(s)).unwrap_or(false);
    let aud_ok = claims.get("aud").and_then(|v| v.as_str()) == Some(client_id);
    let exp_ok = claims.get("exp").and_then(|v| v.as_i64()).map(|e| e + ID_TOKEN_SKEW_S >= now_s).unwrap_or(false);
    let nonce_ok = claims.get("nonce").and_then(|v| v.as_str()) == Some(nonce);
    let sub = claims.get("sub").and_then(|v| v.as_str()).unwrap_or("");
    if !(iss_ok && aud_ok && exp_ok && nonce_ok && !sub.is_empty()) {
        anyhow::bail!("Google returned an unexpected identity. Sign in again.");
    }
    let email = claims.get("email").and_then(|v| v.as_str()).map(|s| s.to_string());
    Ok(serde_json::json!({ "sub": sub, "email": email }))
}

/// buildAuthUrl(config, redirectUri, state, codeChallenge, meta)
pub fn build_auth_url(cfg: &OAuthConfig, redirect_uri: &str, state: &str, code_challenge: &str, meta: &serde_json::Value) -> String {
    let mut nonce_buf = [0u8; 32];
    getrandom::fill(&mut nonce_buf).expect("getrandom");
    let nonce = base64url(&nonce_buf);
    remember_nonce(state, &nonce);
    let (required, reconsent_email) = reconsent_state();
    let force = required || meta.get("forceConsent").and_then(|v| v.as_str()) == Some("1") || meta.get("forceConsent").and_then(|v| v.as_bool()) == Some(true);
    let mut params: Vec<(&str, String)> = vec![
        ("client_id", cfg.clientId.clone()),
        ("redirect_uri", redirect_uri.to_string()),
        ("response_type", "code".into()),
        ("scope", cfg.scopes.join(" ")),
        ("access_type", "offline".into()),
        ("code_challenge", code_challenge.to_string()),
        ("code_challenge_method", "S256".into()),
        ("state", state.to_string()),
        ("nonce", nonce),
    ];
    if force {
        params.push(("prompt", "consent".into()));
        if let Some(e) = reconsent_email.as_deref().filter(|s| !s.is_empty()) {
            params.push(("login_hint", e.to_string()));
        }
    }
    format!("{}?{}", cfg.authorizeUrl, encode_query(&params))
}

/// exchangeToken — Err eksplisit: butuh DPoP key + googleAiPlanAuth
/// (open-sse, di luar tree oauth; lihat doc module).
pub async fn exchange_token(_cfg: &OAuthConfig, _code: &str, _redirect_uri: &str, _code_verifier: &str, _state: &str) -> Result<serde_json::Value> {
    anyhow::bail!("google-ai-plan exchangeToken: DPoP (open-sse/utils/dpop) + googleAiPlanAuth (open-sse/services) belum terport di tree oauth")
}

/// mapTokens(tokens)
pub fn map_tokens(tokens: &serde_json::Value) -> serde_json::Value {
    let mut psd = serde_json::json!({
        "sub": clone_or_null(tokens, "sub"),
        "dpopJwk": clone_or_null(tokens, "dpopJwk"),
    });
    if let Some(v) = tokens.get("dpopNonce").filter(|v| !v.is_null()) { psd["dpopNonce"] = v.clone(); }
    if let Some(v) = tokens.get("refreshExpiresAt").filter(|v| !v.is_null()) { psd["refreshExpiresAt"] = v.clone(); }
    serde_json::json!({
        "accessToken": clone_or_null(tokens, "access_token"),
        "refreshToken": clone_or_null(tokens, "refresh_token"),
        "expiresIn": clone_or_null(tokens, "expires_in"),
        "scope": clone_or_null(tokens, "scope"),
        "email": clone_or_null(tokens, "email"),
        "providerSpecificData": psd,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nonce_from_challenge_deterministic() {
        let n1 = nonce_from_challenge("abc");
        let n2 = nonce_from_challenge("abc");
        assert_eq!(n1, n2);
        assert!(!n1.is_empty());
    }

    #[test]
    fn verify_id_token_rejects_bad_nonce() {
        let claims = serde_json::json!({
            "iss": "https://accounts.google.com", "aud": "cid", "exp": 4102444800u64,
            "nonce": "n1", "sub": "s1", "email": "e@x",
        });
        let payload = crate::oauth::utils::pkce::base64url(claims.to_string().as_bytes());
        let token = format!("h.{}.s", payload);
        assert!(verify_id_token(&token, "cid", "n1").is_ok());
        assert!(verify_id_token(&token, "cid", "wrong").is_err());
    }

    #[test]
    fn scope_check_constant() {
        assert!(GOOGLE_AI_PLAN_QUOTA_SCOPE.contains("peruserquota"));
        set_reconsent(false, None);
    }
}
