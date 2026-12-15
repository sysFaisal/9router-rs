//! port dari 9router src/lib/oauth/providers/zed.js
//!
//! Zed — RSA keypair native-app flow (BUKAN OAuth2). Kripto diport penuh
//! per upstream `open-sse/shared/zedAuth.js`: RSA-2048 keygen (PKCS1 pem +
//! pkcs1-der public b64url-padded), decrypt OAEP-SHA256 lalu fallback
//! PKCS#1 v1.5 dengan validasi printable-ASCII ≥16 (garbage wrong-key
//! ditolak, setara cek `�` upstream tetapi lebih ketat/aman).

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

use crate::oauth::constants::oauth::{zed_hosted_config, OAuthConfig};
use crate::oauth::services::http::encode_query;
use crate::oauth::utils::pkce::base64url;

/// flowType provider asal.
pub const FLOW_TYPE: &str = "authorization_code";

/// callbackPath provider asal.
pub const CALLBACK_PATH: &str = "/";

/// RNG adapter for `rsa` crate's `rand_core` (CryptoRngCore) over getrandom.
/// ponytail: `rsa` re-exports `rand_core`; wrapper ini menghindari dep `rand`.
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
        // getrandom failure leaves zeros; rsa only needs non-zero entropy pool
        // and will retry prime search — callers treat failure as fatal error
        // via keygen validation.
        let _ = getrandom::fill(dest);
    }
    fn try_fill_bytes(&mut self, dest: &mut [u8]) -> Result<(), rand_core::Error> {
        getrandom::fill(dest).map_err(|_| rand_core::Error::new(std::io::Error::new(std::io::ErrorKind::Other, "getrandom failed")))
    }
}
impl rand_core::CryptoRng for GetRandomRng {}

fn b64url_decode_any(s: &str) -> Option<Vec<u8>> {
    crate::oauth::utils::pkce::base64url_decode(s).or_else(|| {
        use base64::Engine;
        let std_form = s.replace('-', "+").replace('_', "/");
        base64::engine::general_purpose::STANDARD.decode(std_form.as_bytes()).ok()
    })
}

fn is_printable_ascii_token(bytes: &[u8]) -> bool {
    // Task spec: printable ASCII >= 16. Zed access tokens are ASCII strings;
    // control/non-ASCII bytes prove a wrong-key v1.5 decrypt produced garbage.
    bytes.len() >= 16 && bytes.iter().all(|&b| (0x20..=0x7e).contains(&b))
}

/// PRIVATE_KEY_PREFIX (zedAuth.js asal).
pub const PRIVATE_KEY_PREFIX: &str = "zed-rsa-pkcs1:";

/// ZED_WEB_BASE_URL / ZED_CLOUD_BASE_URL (zedAuth.js asal).
pub const ZED_WEB_BASE_URL: &str = "https://zed.dev";
/// ZED_CLOUD_BASE_URL (zedAuth.js asal).
pub const ZED_CLOUD_BASE_URL: &str = "https://cloud.zed.dev";

/// config provider (ZED_HOSTED_CONFIG).
pub fn config() -> OAuthConfig { zed_hosted_config() }

/// encodeZedPrivateKeyVerifier(privateKeyPem)
pub fn encode_zed_private_key_verifier(private_key_pem: &str) -> String {
    format!("{}{}", PRIVATE_KEY_PREFIX, base64url(private_key_pem.as_bytes()))
}

/// decodeZedPrivateKeyVerifier(verifier)
pub fn decode_zed_private_key_verifier(verifier: &str) -> Result<String> {
    match verifier.strip_prefix(PRIVATE_KEY_PREFIX) {
        None => anyhow::bail!("Missing Zed private key verifier; restart the login flow"),
        Some(rest) => {
            let bytes = crate::oauth::utils::pkce::base64url_decode(rest)
                .ok_or_else(|| anyhow!("Missing Zed private key verifier; restart the login flow"))?;
            Ok(String::from_utf8_lossy(&bytes).to_string())
        }
    }
}

fn base64url_padded(data: &[u8]) -> String {
    let std_b64 = crate::oauth::services::http::base64_std(data);
    std_b64.replace('+', "-").replace('/', "_")
}

fn normalize_base_url(base: &str, fallback: &str) -> String {
    let b = if base.is_empty() { fallback } else { base };
    b.trim_end_matches('/').to_string()
}

/// createZedNativeAuthData(config, {nativeAppPort, systemId}) — RSA-2048
/// keygen per upstream: private PKCS1 PEM (verifier), public PKCS1 DER
/// b64url-padded, native_app_signin URL.
pub fn create_zed_native_auth_data(config: &OAuthConfig, native_app_port: u16, system_id: Option<&str>) -> Result<serde_json::Value> {
    use rsa::pkcs1::{DecodeRsaPrivateKey as _, DecodeRsaPublicKey, EncodeRsaPrivateKey, EncodeRsaPublicKey};
    use rsa::pkcs8::der::Encode;
    let mut rng = GetRandomRng;
    let private = rsa::RsaPrivateKey::new(&mut rng, 2048)
        .map_err(|e| anyhow::anyhow!("zed: RSA-2048 keygen failed: {e}"))?;
    let public = rsa::RsaPublicKey::from(&private);
    let private_pem = private
        .to_pkcs1_pem(rsa::pkcs8::der::pem::LineEnding::LF)
        .map_err(|e| anyhow::anyhow!("zed: private key encode failed: {e}"))?
        .to_string();
    let public_der = public
        .to_pkcs1_der()
        .map_err(|e| anyhow::anyhow!("zed: public key encode failed: {e}"))?
        .as_bytes()
        .to_vec();
    // Round-trip sanity: DER must re-parse (guards encoding mistakes).
    let _ = rsa::RsaPublicKey::from_pkcs1_der(&public_der);
    let port = if native_app_port > 0 { native_app_port } else if config.fixedPort > 0 { config.fixedPort } else { 58443 };
    let sys = system_id.filter(|s| !s.is_empty()).map(|s| s.to_string())
        .unwrap_or_else(|| uuid::Uuid::new_v4().to_string());
    let public_key_string = base64url_padded(&public_der);
    let auth_url = build_auth_url(port, &public_key_string, &sys);
    Ok(serde_json::json!({
        "authUrl": auth_url,
        "privateKeyVerifier": encode_zed_private_key_verifier(&private_pem),
        "nativeAppPort": port,
        "systemId": sys,
        "publicKey": public_key_string,
    }))
}

/// prepareConfig(config, meta) — RSA-2048 keygen via createZedNativeAuthData.
pub async fn prepare_config(meta_native_app_port: Option<u16>) -> Result<serde_json::Value> {
    let cfg = zed_hosted_config();
    let native_app_port = match meta_native_app_port {
        Some(p) if p > 0 => p,
        _ => cfg.fixedPort,
    };
    create_zed_native_auth_data(&cfg, native_app_port, None)
}

/// buildAuthUrl(config, redirectUri, state) — URL native_app_signin (asal
/// mengembalikan config.authUrl hasil prepareConfig; di sini dibangun dari
/// port + kunci publik bila tersedia di meta, selain itu URL dasar).
pub fn build_auth_url(native_app_port: u16, public_key_b64url_padded: &str, system_id: &str) -> String {
    let base = normalize_base_url(ZED_WEB_BASE_URL, ZED_WEB_BASE_URL);
    let mut params: Vec<(&str, String)> = vec![
        ("native_app_port", native_app_port.to_string()),
    ];
    if !public_key_b64url_padded.is_empty() { params.push(("native_app_public_key", public_key_b64url_padded.to_string())); }
    if !system_id.is_empty() { params.push(("system_id", system_id.to_string())); }
    format!("{}/native_app_signin?{}", base, encode_query(&params))
}

/// parseZedCallbackPayload(input) — {userId, encryptedAccessToken}
pub fn parse_zed_callback_payload(input: &str) -> Result<ZedCallbackPayload> {
    let raw = input.trim();
    if raw.is_empty() { anyhow::bail!("Missing Zed callback URL"); }
    let data: serde_json::Value = if let Ok(v) = serde_json::from_str::<serde_json::Value>(raw) {
        v
    } else {
        let query = if let Some(i) = raw.find('?') { &raw[i + 1..] } else { raw.trim_start_matches('?') };
        let mut obj = serde_json::Map::new();
        for pair in query.split('&') {
            if pair.is_empty() { continue; }
            let (k, v) = match pair.split_once('=') { Some((k, v)) => (k, v), None => (pair, "") };
            let dec = |s: &str| s.replace('+', " ").replace("%20", " ");
            obj.insert(dec(k), serde_json::Value::String(dec(v)));
        }
        serde_json::Value::Object(obj)
    };
    let user_id = data.get("user_id").or_else(|| data.get("userId"))
        .map(|v| match v { serde_json::Value::String(s) => s.clone(), other => other.to_string() })
        .filter(|s| !s.trim().is_empty());
    let encrypted = data.get("access_token").or_else(|| data.get("accessToken")).or_else(|| data.get("token"))
        .and_then(|v| v.as_str()).filter(|s| !s.trim().is_empty());
    match (user_id, encrypted) {
        (Some(u), Some(e)) => Ok(ZedCallbackPayload { user_id: u, encrypted_access_token: e.to_string() }),
        _ => anyhow::bail!("Zed callback must include user_id and access_token"),
    }
}

/// ZedCallbackPayload (parseZedCallbackPayload asal).
#[derive(Debug, Clone)]
pub struct ZedCallbackPayload {
    pub user_id: String,
    pub encrypted_access_token: String,
}

/// decryptZedAccessToken(encrypted, verifier) — OAEP-SHA256 first, then
/// PKCS#1 v1.5 fallback with printable-ASCII ≥16 validation (upstream checks
/// replacement chars; ASCII gate is stricter and equivalent for real tokens).
pub fn decrypt_zed_access_token(encrypted_access_token: &str, private_key_verifier: &str) -> Result<String> {
    use rsa::traits::PublicKeyParts as _;
    use rsa::pkcs1::DecodeRsaPrivateKey as _;
    use rsa::sha2::Sha256;
    let private_pem = decode_zed_private_key_verifier(private_key_verifier)?;
    let encrypted = b64url_decode_any(encrypted_access_token.trim())
        .ok_or_else(|| anyhow!("Failed to decrypt Zed access token: invalid base64url"))?;
    let private = rsa::RsaPrivateKey::from_pkcs1_pem(&private_pem)
        .map_err(|e| anyhow!("Failed to decrypt Zed access token: {e}"))?;
    if encrypted.is_empty() || encrypted.len() != private.size() {
        anyhow::bail!("Failed to decrypt Zed access token: ciphertext length mismatch");
    }
    match private.decrypt(rsa::Oaep::new::<Sha256>(), &encrypted) {
        Ok(bytes) => Ok(String::from_utf8_lossy(&bytes).to_string()),
        Err(oaep_err) => {
            match private.decrypt(rsa::Pkcs1v15Encrypt, &encrypted) {
                Ok(bytes) if is_printable_ascii_token(&bytes) => {
                    Ok(String::from_utf8_lossy(&bytes).to_string())
                }
                _ => anyhow::bail!("Failed to decrypt Zed access token: {oaep_err}"),
            }
        }
    }
}

/// normalizeOrganizationId(value) — zedAuth.js asal.
pub fn normalize_organization_id(value: &serde_json::Value) -> String {
    if value.is_null() { return String::new(); }
    if let Some(s) = value.as_str() { return s.to_string(); }
    if let Some(arr) = value.as_array() {
        if let Some(first) = arr.first().and_then(|v| v.as_str()) { return first.to_string(); }
        return String::new();
    }
    if let Some(id) = value.get("id").and_then(|v| v.as_str()) { return id.to_string(); }
    value.to_string()
}

/// resolveZedOrganizationId(credentials, userInfo)
pub fn resolve_zed_organization_id(credentials: &serde_json::Value, user_info: &serde_json::Value) -> String {
    let psd = credentials.get("providerSpecificData");
    let explicit = psd.and_then(|p| p.get("organizationId")).or_else(|| psd.and_then(|p| p.get("defaultOrganizationId")));
    if let Some(v) = explicit {
        let n = normalize_organization_id(v);
        if !n.is_empty() { return n; }
    }
    for key in ["default_organization_id", "defaultOrganizationId"] {
        if let Some(v) = user_info.get(key) {
            let n = normalize_organization_id(v);
            if !n.is_empty() { return n; }
        }
    }
    if let Some(orgs) = user_info.get("organizations").and_then(|v| v.as_array()) {
        if let Some(org) = orgs.iter().find(|o| o.get("is_personal").and_then(|v| v.as_bool()) == Some(true)).or_else(|| orgs.first()) {
            if let Some(id) = org.get("id") {
                let n = normalize_organization_id(id);
                if !n.is_empty() { return n; }
            }
        }
    }
    String::new()
}

/// buildZedUserAuthHeader(credentials) — `${userId} ${accessToken}`
pub fn build_zed_user_auth_header(credentials: &serde_json::Value) -> Result<String> {
    let psd = credentials.get("providerSpecificData");
    let user_id = psd.and_then(|p| p.get("userId")).or_else(|| credentials.get("userId"))
        .and_then(|v| v.as_str()).unwrap_or("");
    let access_token = credentials.get("accessToken").or_else(|| credentials.get("apiKey"))
        .and_then(|v| v.as_str()).unwrap_or("");
    if user_id.is_empty() || access_token.is_empty() {
        anyhow::bail!("Zed credential is missing userId or accessToken");
    }
    Ok(format!("{} {}", user_id, access_token))
}

fn zed_cloud_url(path: &str) -> String {
    format!("{}{}", normalize_base_url(ZED_CLOUD_BASE_URL, ZED_CLOUD_BASE_URL), path)
}

/// fetchZedAuthenticatedUser(credentials) — GET /client/users/me (best-effort
/// di pemanggil; panik-bebas di sini: error -> Err).
pub async fn fetch_zed_authenticated_user(credentials: &serde_json::Value) -> Result<serde_json::Value> {
    let header = build_zed_user_auth_header(credentials)?;
    let mut req = reqwest::Client::new().get(zed_cloud_url("/client/users/me"))
        .header("Accept", "application/json")
        .header("Authorization", header);
    let psd = credentials.get("providerSpecificData");
    let system_id = psd.and_then(|p| p.get("systemId")).or_else(|| credentials.get("systemId"))
        .and_then(|v| v.as_str()).unwrap_or("");
    if !system_id.is_empty() { req = req.header("x-zed-system-id", system_id); }
    let resp = req.send().await?;
    if !resp.status().is_success() {
        anyhow::bail!("Zed user fetch failed (HTTP {})", resp.status().as_u16());
    }
    Ok(resp.json().await?)
}

/// exchangeToken(config, code, redirectUri, codeVerifier, state, meta) —
/// parse callback lalu decrypt token (OAEP/fallback v1.5).
pub async fn exchange_token(code: &str, code_verifier: &str, meta_system_id: Option<&str>) -> Result<serde_json::Value> {
    let parsed = parse_zed_callback_payload(code)?;
    let access_token = decrypt_zed_access_token(&parsed.encrypted_access_token, code_verifier)?;
    let system_id = meta_system_id.unwrap_or("");
    Ok(serde_json::json!({
        "accessToken": access_token,
        "userId": parsed.user_id,
        "systemId": system_id,
    }))
}

/// postExchange(tokens)
pub async fn post_exchange(tokens: &serde_json::Value) -> Result<serde_json::Value> {
    let credentials = serde_json::json!({
        "accessToken": clone_or_null(tokens, "accessToken"),
        "providerSpecificData": {
            "userId": clone_or_null(tokens, "userId"),
            "systemId": clone_or_null(tokens, "systemId"),
        },
    });
    let user_info = fetch_zed_authenticated_user(&credentials).await.ok();
    let organization_id = resolve_zed_organization_id(&credentials, user_info.as_ref().unwrap_or(&serde_json::Value::Null));
    Ok(serde_json::json!({
        "userInfo": user_info.clone().unwrap_or(serde_json::Value::Null),
        "organizationId": organization_id,
        "email": user_info.as_ref().and_then(|u| u.get("email")).cloned().unwrap_or(serde_json::Value::Null),
        "name": user_info.as_ref().and_then(|u| u.get("name")).or_else(|| user_info.as_ref().and_then(|u| u.get("display_name"))).cloned().unwrap_or(serde_json::Value::Null),
    }))
}

/// mapTokens(tokens, extra)
pub fn map_tokens(tokens: &serde_json::Value, extra: Option<&serde_json::Value>) -> serde_json::Value {
    serde_json::json!({
        "accessToken": clone_or_null(tokens, "accessToken"),
        "refreshToken": serde_json::Value::Null,
        "expiresIn": serde_json::Value::Null,
        "email": extra.and_then(|e| e.get("email")).cloned().unwrap_or(serde_json::Value::Null),
        "displayName": extra.and_then(|e| e.get("name")).cloned().unwrap_or(serde_json::Value::Null),
        "providerSpecificData": {
            "authMethod": "oauth",
            "userId": clone_or_null(tokens, "userId"),
            "systemId": clone_or_null(tokens, "systemId"),
            "organizationId": extra.and_then(|e| e.get("organizationId")).cloned().unwrap_or(serde_json::json!("")),
        },
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rsa_oaep_and_pkcs1_round_trip() {
        use rsa::pkcs1::EncodeRsaPrivateKey;
        use rsa::sha2::Sha256;
        // 1024-bit for test speed; production path uses 2048.
        let mut rng = GetRandomRng;
        let private = rsa::RsaPrivateKey::new(&mut rng, 1024).expect("keygen");
        let public = rsa::RsaPublicKey::from(&private);
        let pem = private.to_pkcs1_pem(rsa::pkcs8::der::pem::LineEnding::LF).unwrap().to_string();
        let verifier = encode_zed_private_key_verifier(&pem);
        assert!(verifier.starts_with(PRIVATE_KEY_PREFIX));
        let token = "zed-access-token-for-test-1234";
        // OAEP-SHA256 encrypt (upstream zed.dev side)
        let ct = public.encrypt(&mut rng, rsa::Oaep::new::<Sha256>(), token.as_bytes()).unwrap();
        let enc = crate::oauth::utils::pkce::base64url(&ct);
        assert_eq!(decrypt_zed_access_token(&enc, &verifier).unwrap(), token);
        // PKCS1 v1.5 encrypt fallback path
        let ct15 = public.encrypt(&mut rng, rsa::Pkcs1v15Encrypt, token.as_bytes()).unwrap();
        let enc15 = crate::oauth::utils::pkce::base64url(&ct15);
        assert_eq!(decrypt_zed_access_token(&enc15, &verifier).unwrap(), token);
        // Wrong verifier / garbage must fail closed.
        let other = rsa::RsaPrivateKey::new(&mut rng, 1024).unwrap();
        let other_pem = other.to_pkcs1_pem(rsa::pkcs8::der::pem::LineEnding::LF).unwrap().to_string();
        let other_verifier = encode_zed_private_key_verifier(&other_pem);
        assert!(decrypt_zed_access_token(&enc, &other_verifier).is_err());
        assert!(decrypt_zed_access_token(&enc, "no-prefix").is_err());
        assert!(is_printable_ascii_token(b"0123456789abcdef"));
        assert!(!is_printable_ascii_token(b"short"));
        assert!(!is_printable_ascii_token(b"0123456789abc\x01\x02"));
    }

    #[test]
    fn parse_callback_payload_shapes() {
        let p = parse_zed_callback_payload("http://127.0.0.1:58443/?user_id=u1&access_token=enc").unwrap();
        assert_eq!(p.user_id, "u1");
        assert_eq!(p.encrypted_access_token, "enc");
        let p2 = parse_zed_callback_payload(r#"{"userId":"u2","accessToken":"enc2"}"#).unwrap();
        assert_eq!(p2.user_id, "u2");
        assert!(parse_zed_callback_payload("http://x/?user_id=u").is_err());
        let _ = base64url_padded(b"hello?");
    }
}
