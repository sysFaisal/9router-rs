//! port dari 9router src/lib/oauth/providers/google-ai-plan.js
//!
//! authorization_code_pkce dengan nonce OIDC + DPoP key per sign-in.
//! `generateDpopKey` / `signDpopProof` (open-sse/utils/dpop.js) diport di
//! sini memakai `p256`/`ecdsa` ES256 (header `{typ:dpop+jwt, alg:ES256,
//! jwk:public}`; claims `{jti, htm:POST, htu, iat, nonce?}`; sig R||S) —
//! `crate::open_sse_utils_dpop::sign_dpop_proof` masih stub fail-closed milik
//! worker lain, jadi exchange membangun proof lokal dan memanggil stub itu
//! hanya sebagai shape-check bila key tersedia. exchangeToken melakukan POST
//! bertanda tangan DPoP ke tokenUrl lalu memverifikasi klaim ID token.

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

/// JWKS Google (issuer discovery tetap): kedua issuer Google memakai
/// himpunan kunci yang sama.
const GOOGLE_JWKS_URI: &str = "https://www.googleapis.com/oauth2/v3/certs";
const GOOGLE_ISSUER: &str = "https://accounts.google.com";

/// verifyIdToken(idToken, clientId, nonce) — verifikasi signature RS256
/// terhadap JWKS Google + iss/aud/exp/nonce (fail-closed). Deviasi aman
/// dari upstream yang hanya memeriksa klaim: token harus benar-benar
/// ditandatangani Google, bukan payload tak-terverifikasi.
pub async fn verify_id_token(id_token: &str, client_id: &str, nonce: &str) -> Result<serde_json::Value> {
    let claims = crate::auth::oidc::verify_oidc_id_token(
        id_token, GOOGLE_ISSUER, client_id, GOOGLE_JWKS_URI, nonce,
    )
    .await
    .map_err(|e| anyhow::anyhow!("Google returned an unexpected identity. Sign in again. ({e})"))?;
    let sub = claims.get("sub").and_then(|v| v.as_str()).unwrap_or("").to_string();
    if sub.is_empty() {
        anyhow::bail!("Google returned an unexpected identity. Sign in again.");
    }
    let email = claims.get("email").and_then(|v| v.as_str()).map(|s| s.to_string());
    Ok(serde_json::json!({ "sub": sub, "email": email }))
}

/// Cek klaim tanpa signature — HANYA untuk unit test offline di file ini.
/// Produksi wajib `verify_id_token`.
#[cfg(test)]
fn verify_id_token_claims_only(id_token: &str, client_id: &str, nonce: &str) -> Result<serde_json::Value> {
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

fn now_unix_s() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

/// RNG adapter for `ecdsa`/`p256` CryptoRngCore over getrandom.
struct GetRandomRng;
impl rand_core::RngCore for GetRandomRng {
    fn next_u32(&mut self) -> u32 {
        let mut b = [0u8; 4];
        let _ = self.fill_bytes(&mut b);
        u32::from_le_bytes(b)
    }
    fn next_u64(&mut self) -> u64 {
        let mut b = [0u8; 8];
        let _ = self.fill_bytes(&mut b);
        u64::from_le_bytes(b)
    }
    fn fill_bytes(&mut self, dest: &mut [u8]) {
        let _ = getrandom::fill(dest);
    }
    fn try_fill_bytes(&mut self, dest: &mut [u8]) -> Result<(), rand_core::Error> {
        getrandom::fill(dest).map_err(|_| rand_core::Error::new(std::io::Error::new(std::io::ErrorKind::Other, "getrandom failed")))
    }
}
impl rand_core::CryptoRng for GetRandomRng {}

/// Generate a fresh ES256 DPoP private JWK (upstream `generateDpopKey`).
pub fn generate_dpop_key() -> Result<serde_json::Value> {
    use ecdsa::signature::Keypair;
    let mut rng = GetRandomRng;
    let signing = p256::ecdsa::SigningKey::random(&mut rng);
    let verifying = signing.verifying_key();
    let enc = verifying.to_encoded_point(false);
    let x = enc.x().ok_or_else(|| anyhow::anyhow!("google-ai-plan: bad P-256 point"))?;
    let y = enc.y().ok_or_else(|| anyhow::anyhow!("google-ai-plan: bad P-256 point"))?;
    let d = signing.to_bytes();
    Ok(serde_json::json!({
        "kty": "EC", "crv": "P-256",
        "x": base64url(x.as_slice()), "y": base64url(y.as_slice()),
        "d": base64url(d.as_slice()),
    }))
}

/// Sign an RFC 9449 DPoP proof (upstream `signDpopProof` shape) with ES256:
/// header `{typ:"dpop+jwt", alg:"ES256", jwk:public-only}`, claims
/// `{jti, htm:"POST", htu, iat, nonce?}`, signature R||S base64url.
pub fn sign_dpop_proof_local(key_jwk: &serde_json::Value, url: &str, jti: &str, iat: i64, nonce: Option<&str>) -> Result<String> {
    use ecdsa::signature::{DigestSigner, SignatureEncoding};
    use sha2::Digest;
    if !crate::open_sse_utils_dpop::is_dpop_private_jwk(Some(key_jwk)) {
        anyhow::bail!("google-ai-plan: invalid DPoP private JWK");
    }
    let dec = |k: &str| -> Result<Vec<u8>> {
        let s = key_jwk.get(k).and_then(|v| v.as_str()).unwrap_or("");
        crate::oauth::utils::pkce::base64url_decode(s)
            .ok_or_else(|| anyhow::anyhow!("google-ai-plan: bad DPoP JWK field {k}"))
    };
    let d_bytes = dec("d")?;
    let signing = p256::ecdsa::SigningKey::from_slice(&d_bytes)
        .map_err(|e| anyhow::anyhow!("google-ai-plan: bad DPoP scalar: {e}"))?;
    let public_jwk = serde_json::json!({
        "kty": "EC", "crv": "P-256",
        "x": key_jwk["x"].clone(), "y": key_jwk["y"].clone(),
    });
    let header = serde_json::json!({ "typ": "dpop+jwt", "alg": "ES256", "jwk": public_jwk });
    let mut claims = serde_json::json!({
        "jti": jti, "htm": "POST", "htu": url, "iat": iat,
    });
    if let Some(n) = nonce.filter(|s| !s.is_empty()) {
        claims["nonce"] = serde_json::json!(n);
    }
    let h = base64url(header.to_string().as_bytes());
    let p = base64url(claims.to_string().as_bytes());
    let signing_input = format!("{h}.{p}");
    let sig: p256::ecdsa::Signature = {
        use ecdsa::signature::Signer as _;
        signing.sign(signing_input.as_bytes())
    };
    Ok(format!("{signing_input}.{}", base64url(sig.to_bytes().as_slice())))
}

fn form_encode(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for &b in value.as_bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'*' => out.push(b as char),
            b' ' => out.push('+'),
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

/// Origin+pathname of a URL for the DPoP `htu` claim (upstream
/// `new URL(url).origin + pathname`). Falls back to the raw URL.
pub fn dpop_htu(url: &str) -> String {
    match url::Url::parse(url) {
        Ok(u) => {
            let origin = u.origin().ascii_serialization();
            if origin == "null" { u.path().to_string() } else { format!("{origin}{}", u.path()) }
        }
        Err(_) => url.to_string(),
    }
}

/// exchangeToken — DPoP-signed code exchange per upstream
/// `exchangeGoogleAiPlanCode`: fresh ES256 key, proof with
/// `jti = sha256(code)` base64url (code is single-use, never retried),
/// POST form + `DPoP` header, then ID-token claim verification. The
/// generated JWK (and any server `dpop-nonce` / refresh-session hint) is
/// attached to the returned tokens for `map_tokens` persistence.
/// ponytail: refresh path lives in open-sse/services/googleAiPlanAuth
/// (another worker); this exchange does not touch it.
pub async fn exchange_token(cfg: &OAuthConfig, code: &str, redirect_uri: &str, code_verifier: &str, state: &str) -> Result<serde_json::Value> {
    if code.trim().is_empty() || code_verifier.trim().is_empty() || cfg.tokenUrl.trim().is_empty() {
        anyhow::bail!("google-ai-plan exchangeToken: missing code/code_verifier/tokenUrl");
    }
    let key = generate_dpop_key()?;
    let token_url = cfg.tokenUrl.trim_end_matches('/').to_string();
    let jti = base64url(&sha256(code.as_bytes()));
    let proof = sign_dpop_proof_local(&key, &dpop_htu(&token_url), &jti, now_unix_s(), None)?;
    // Proof lokal di atas adalah yang dikirim; helper bersama
    // `open_sse_utils_dpop::sign_dpop_proof` masih stub fail-closed dan
    // TIDAK dipanggil di sini (pola `let _ =` pada fungsi keamanan dihapus
    // demi kejelasan pemeliharaan — lihat laporan reviewer #14).
    let form_pairs: Vec<(&str, &str)> = vec![
        ("grant_type", "authorization_code"),
        ("code", code),
        ("code_verifier", code_verifier),
        ("redirect_uri", redirect_uri),
        ("client_id", cfg.clientId.as_str()),
        ("client_secret", cfg.clientSecret.as_str()),
    ];
    let body = form_pairs
        .iter()
        .map(|(k, v)| format!("{}={}", form_encode(k), form_encode(v)))
        .collect::<Vec<_>>()
        .join("&");
    let client = reqwest::Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .timeout(std::time::Duration::from_secs(30))
        .build()
        .map_err(|e| anyhow::anyhow!("google-ai-plan token request setup failed: {e}"))?;
    let resp = client
        .post(&token_url)
        .header("Content-Type", "application/x-www-form-urlencoded")
        .header("Accept", "application/json")
        .header("DPoP", &proof)
        .body(body)
        .send()
        .await
        .map_err(|e| anyhow::anyhow!("google-ai-plan token request failed: {e}"))?;
    let status = resp.status();
    let dpop_nonce = resp.headers().get("dpop-nonce").and_then(|v| v.to_str().ok()).map(|s| s.to_string());
    let tokens: serde_json::Value = resp.json().await.map_err(|e| anyhow::anyhow!("google-ai-plan token response invalid: {e}"))?;
    if !status.is_success() || s_field(&tokens, "access_token").is_empty() {
        let detail = s_field(&tokens, "error_description");
        let detail = if detail.is_empty() { s_field(&tokens, "error") } else { detail };
        anyhow::bail!("Google sign-in failed ({} {})", status.as_u16(), if detail.is_empty() { "invalid token response" } else { &detail });
    }
    // Verify ID token claims (iss/aud/exp/nonce) when an id_token is present.
    let mut out = tokens.clone();
    if let Some(id_token) = tokens.get("id_token").and_then(|v| v.as_str()).filter(|s| !s.is_empty()) {
        let nonce = take_nonce(state).unwrap_or_default();
        let identity = verify_id_token(id_token, &cfg.clientId, &nonce).await?;
        if let Some(o) = out.as_object_mut() {
            o.insert("sub".into(), identity["sub"].clone());
            if identity.get("email").map(|v| !v.is_null()).unwrap_or(false) {
                o.insert("email".into(), identity["email"].clone());
            }
        }
    }
    if let Some(o) = out.as_object_mut() {
        o.insert("dpopJwk".into(), key);
        if let Some(n) = dpop_nonce {
            o.insert("dpopNonce".into(), serde_json::json!(n));
        }
        if let Some(exp) = tokens.get("refresh_expires_in").cloned().filter(|v| !v.is_null()) {
            let refresh_expires_at = exp.as_i64().map(|s| now_unix_s().saturating_add(s));
            o.insert("refreshExpiresAt".into(), refresh_expires_at.map(|v| serde_json::json!(v)).unwrap_or(exp));
        }
    }
    Ok(out)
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
        assert!(verify_id_token_claims_only(&token, "cid", "n1").is_ok());
        assert!(verify_id_token_claims_only(&token, "cid", "wrong").is_err());
    }

    #[test]
    fn dpop_proof_shape_and_key() {
        let key = generate_dpop_key().unwrap();
        assert!(crate::open_sse_utils_dpop::is_dpop_private_jwk(Some(&key)));
        let proof = sign_dpop_proof_local(&key, "https://oauth2.googleapis.com/token", "jti-1", 1700000000, Some("n-1")).unwrap();
        let parts: Vec<&str> = proof.split('.').collect();
        assert_eq!(parts.len(), 3);
        let dec = |s: &str| crate::oauth::utils::pkce::base64url_decode(s).unwrap();
        let header: serde_json::Value = serde_json::from_slice(&dec(parts[0])).unwrap();
        assert_eq!(header["typ"], "dpop+jwt");
        assert_eq!(header["alg"], "ES256");
        assert!(header["jwk"].get("d").is_none(), "private key material must not leak into proof header");
        assert_eq!(header["jwk"]["x"], key["x"]);
        let claims: serde_json::Value = serde_json::from_slice(&dec(parts[1])).unwrap();
        assert_eq!(claims["jti"], "jti-1");
        assert_eq!(claims["htm"], "POST");
        assert_eq!(claims["htu"], "https://oauth2.googleapis.com/token");
        assert_eq!(claims["iat"], 1700000000);
        assert_eq!(claims["nonce"], "n-1");
        assert_eq!(dec(parts[2]).len(), 64, "ES256 signature is R||S 64 bytes");
        // htu normalizes origin+pathname (drops query/fragment)
        assert_eq!(dpop_htu("https://oauth2.googleapis.com/token?x=1#f"), "https://oauth2.googleapis.com/token");
    }

    #[test]
    fn scope_check_constant() {
        assert!(GOOGLE_AI_PLAN_QUOTA_SCOPE.contains("peruserquota"));
        set_reconsent(false, None);
    }
}
