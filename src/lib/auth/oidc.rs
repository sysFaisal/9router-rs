//! Port dari 9router `src/lib/auth/oidc.js`.
//!
//! Struktur fn dan nama konstanta mengikuti file asal. Bagian yang bekerja
//! penuh tanpa JWKS-crypto tambahan: config dari settings, discovery, PKCE,
//! build authorization URL, token exchange, probe client secret, display
//! name/email picking.
//!
//! `verify_oidc_id_token` mengambil JWKS via reqwest lalu memverifikasi
//! RS256/ES256 signature + iss/aud/exp/nbf/nonce seperti `jose` upstream
//! (fail-closed pada mismatch apa pun; lihat [`verify_oidc_id_token`]).

use serde_json::Value;

pub const OIDC_COOKIE_STATE: &str = "oidc_state";
pub const OIDC_COOKIE_NONCE: &str = "oidc_nonce";
pub const OIDC_COOKIE_VERIFIER: &str = "oidc_code_verifier";

/// `OIDC_COOKIE_NAMES` JS.
pub struct OidcCookieNames;
impl OidcCookieNames {
    pub const STATE: &'static str = "oidc_state";
    pub const NONCE: &'static str = "oidc_nonce";
    pub const VERIFIER: &'static str = "oidc_code_verifier";
}

const DEFAULT_SCOPES: &str = "openid profile email";
const DEFAULT_LOGIN_LABEL: &str = "Sign in with OIDC";

#[derive(Debug, Clone)]
pub struct OidcRuntimeConfig {
    pub issuer_url: String,
    pub client_id: String,
    pub client_secret: String,
    pub scopes: String,
    pub login_label: String,
}

fn trim_trailing_slashes(value: &str) -> String {
    value.trim().trim_end_matches('/').to_string()
}

fn normalize_scopes(value: &str) -> String {
    let v = value.trim();
    if v.is_empty() {
        DEFAULT_SCOPES.to_string()
    } else {
        v.to_string()
    }
}

fn settings_str(settings: &Value, key: &str) -> String {
    settings
        .get(key)
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string()
}

/// `isOidcConfigured(settings)`.
pub fn is_oidc_configured(settings: &Value) -> bool {
    !trim_trailing_slashes(&settings_str(settings, "oidcIssuerUrl")).is_empty()
        && !settings_str(settings, "oidcClientId").trim().is_empty()
        && !settings_str(settings, "oidcClientSecret").trim().is_empty()
}

/// `getOidcRuntimeConfig()` dengan settings yang sudah dibaca caller
/// (JS membaca getSettings internal; di Rust handler meneruskan settings
/// agar tidak ada SQL/fetch tersembunyi di modul auth).
pub fn get_oidc_runtime_config(settings: &Value) -> Option<OidcRuntimeConfig> {
    let auth_mode = settings_str(settings, "authMode");
    if auth_mode != "oidc" && auth_mode != "both" {
        return None;
    }
    if !is_oidc_configured(settings) {
        return None;
    }
    let issuer_url = trim_trailing_slashes(&settings_str(settings, "oidcIssuerUrl"));
    let label_raw = settings_str(settings, "oidcLoginLabel");
    let login_label = if label_raw.trim().is_empty() {
        DEFAULT_LOGIN_LABEL.to_string()
    } else {
        label_raw.trim().to_string()
    };
    Some(OidcRuntimeConfig {
        issuer_url,
        client_id: settings_str(settings, "oidcClientId").trim().to_string(),
        client_secret: settings_str(settings, "oidcClientSecret").trim().to_string(),
        scopes: normalize_scopes(&settings_str(settings, "oidcScopes")),
        login_label,
    })
}

/// `getPublicOrigin(request)` — BASE_URL / NEXT_PUBLIC_BASE_URL env menang;
/// selain itu x-forwarded-proto/host, lalu host header, lalu URL origin.
pub fn get_public_origin(headers: &axum::http::HeaderMap, request_url: &str) -> String {
    let configured = std::env::var("BASE_URL")
        .ok()
        .filter(|s| !s.trim().is_empty())
        .or_else(|| {
            std::env::var("NEXT_PUBLIC_BASE_URL")
                .ok()
                .filter(|s| !s.trim().is_empty())
        });
    if let Some(base) = configured {
        return trim_trailing_slashes(&base);
    }
    let forwarded_proto = headers
        .get("x-forwarded-proto")
        .and_then(|v| v.to_str().ok())
        .unwrap_or("");
    let forwarded_host = headers
        .get("x-forwarded-host")
        .and_then(|v| v.to_str().ok())
        .unwrap_or("");
    let host = if !forwarded_host.is_empty() {
        forwarded_host
    } else {
        headers.get("host").and_then(|v| v.to_str().ok()).unwrap_or("")
    };
    if !host.is_empty() {
        let protocol = if !forwarded_proto.is_empty() {
            forwarded_proto.trim_end_matches(':')
        } else if let Some((proto, _)) = request_url.split_once("://") {
            proto
        } else {
            "http"
        };
        return format!("{protocol}://{host}")
            .trim_end_matches('/')
            .to_string();
    }
    // Fallback: origin dari URL request.
    if let Some((proto, rest)) = request_url.split_once("://") {
        let authority = rest.split('/').next().unwrap_or("");
        if !authority.is_empty() {
            return format!("{proto}://{authority}").trim_end_matches('/').to_string();
        }
    }
    String::new()
}

/// Validasi issuer URL sebelum fetch: hanya http/https, hostname wajib
/// resolve ke IP publik (blokir loopback/private/link-local/metadata) —
/// mencegah SSRF lewat `issuerUrl` yang dikendalikan pemanggil
/// (endpoint /api/auth/oidc/test bisa dipanggil saat requireLogin=false).
fn validate_issuer_url(issuer_url: &str) -> Result<url::Url, String> {
    let url = url::Url::parse(issuer_url)
        .map_err(|e| format!("Invalid issuer URL: {e}"))?;
    if url.scheme() != "https" && url.scheme() != "http" {
        return Err("Issuer URL must use http or https".into());
    }
    let host = url
        .host_str()
        .ok_or_else(|| "Issuer URL has no host".to_string())?;
    use std::net::ToSocketAddrs;
    // IP literal langsung; hostname lewat resolusi DNS sinkron (standar std).
    let ips: Vec<std::net::IpAddr> = {
        let addrs = (host, 0)
            .to_socket_addrs()
            .map_err(|e| format!("DNS resolution failed for issuer host: {e}"))?
            .filter_map(|s| Some(s.ip()))
            .collect::<Vec<_>>();
        if addrs.is_empty() {
            return Err("Issuer host resolved to no addresses".into());
        }
        addrs
    };
    for ip in ips {
        let is_forbidden = ip.is_loopback()
            || ip.is_unspecified()
            || ip.is_multicast()
            || match ip {
                std::net::IpAddr::V4(v4) => {
                    v4.is_private() || v4.is_broadcast() || v4.is_documentation() || v4.is_link_local()
                }
                std::net::IpAddr::V6(v6) => v6.is_unique_local() || v6.is_unicast_link_local(),
            };
        if is_forbidden {
            return Err("Issuer host resolves to a private/loopback address".into());
        }
    }
    Ok(url)
}

/// `fetchOidcDiscovery(issuerUrl)` — GET `/.well-known/openid-configuration`.
pub async fn fetch_oidc_discovery(issuer_url: &str) -> Result<Value, String> {
    let _url = validate_issuer_url(issuer_url)?;
    let discovery_url = format!(
        "{}/.well-known/openid-configuration",
        trim_trailing_slashes(issuer_url)
    );
    // Timeout + tanpa redirect: SSRF surface sekecil mungkin.
    let client = reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(15))
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .map_err(|e| format!("Failed to build HTTP client: {e}"))?;
    let res = client
        .get(&discovery_url)
        .send()
        .await
        .map_err(|e| format!("Failed to load OIDC discovery document from {discovery_url}: {e}"))?;
    if !res.status().is_success() {
        return Err(format!(
            "Failed to load OIDC discovery document from {discovery_url}"
        ));
    }
    res.json::<Value>()
        .await
        .map_err(|e| format!("Invalid OIDC discovery document from {discovery_url}: {e}"))
}

// ── PKCE / state / nonce (crypto.randomBytes) ──────────────────────────────

fn random_bytes_base64url(nbytes: usize) -> String {
    use base64::Engine;
    let buf = super::dashboardSession::random_bytes_for_test(nbytes);
    base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(buf)
}

/// `createPkcePair()` — verifier 32 byte base64url, challenge = sha256(verifier).
pub fn create_pkce_pair() -> (String, String) {
    use base64::Engine;
    use sha2::{Digest, Sha256};
    let verifier = random_bytes_base64url(32);
    let mut hasher = Sha256::new();
    hasher.update(verifier.as_bytes());
    let challenge =
        base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(hasher.finalize());
    (verifier, challenge)
}

/// `createOidcState()`.
pub fn create_oidc_state() -> String {
    random_bytes_base64url(16)
}

/// `createOidcNonce()`.
pub fn create_oidc_nonce() -> String {
    random_bytes_base64url(16)
}

/// `buildOidcAuthorizationUrl({...})`.
pub fn build_oidc_authorization_url(
    authorization_endpoint: &str,
    client_id: &str,
    redirect_uri: &str,
    scopes: &str,
    state: &str,
    nonce: &str,
    code_challenge: &str,
) -> String {
    let params = [
        ("response_type", "code"),
        ("client_id", client_id),
        ("redirect_uri", redirect_uri),
        ("scope", &normalize_scopes(scopes)),
        ("state", state),
        ("nonce", nonce),
        ("code_challenge", code_challenge),
        ("code_challenge_method", "S256"),
    ];
    let separator = if authorization_endpoint.contains('?') { '&' } else { '?' };
    let query: Vec<String> = params
        .iter()
        .map(|(k, v)| format!("{}={}", url_encode(k), url_encode(v)))
        .collect();
    format!("{}{}{}", authorization_endpoint, separator, query.join("&"))
}

fn url_encode(s: &str) -> String {
    // application/x-www-form-urlencoded (URLSearchParams JS).
    let mut out = String::with_capacity(s.len());
    for &b in s.as_bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(b as char)
            }
            b' ' => out.push('+'),
            _ => out.push_str(&format!("%{:02X}", b)),
        }
    }
    out
}

/// `exchangeOidcCode({...})` — POST form ke token_endpoint.
pub async fn exchange_oidc_code(
    token_endpoint: &str,
    client_id: &str,
    client_secret: &str,
    code: &str,
    redirect_uri: &str,
    code_verifier: &str,
) -> Result<Value, String> {
    let mut params = vec![
        ("grant_type", "authorization_code"),
        ("client_id", client_id),
        ("code", code),
        ("redirect_uri", redirect_uri),
        ("code_verifier", code_verifier),
    ];
    if !client_secret.is_empty() {
        params.push(("client_secret", client_secret));
    }
    let body = params
        .iter()
        .map(|(k, v)| format!("{}={}", url_encode(k), url_encode(v)))
        .collect::<Vec<_>>()
        .join("&");
    let client = reqwest::Client::new();
    let res = client
        .post(token_endpoint)
        .header("Content-Type", "application/x-www-form-urlencoded")
        .body(body)
        .send()
        .await
        .map_err(|e| e.to_string())?;
    let status = res.status();
    let data: Value = res.json().await.unwrap_or(Value::Null);
    if !status.is_success() {
        let message = data
            .get("error_description")
            .and_then(Value::as_str)
            .or_else(|| data.get("error").and_then(Value::as_str))
            .map(|s| s.to_string())
            .unwrap_or_else(|| format!("OIDC token exchange failed ({})", status.as_u16()));
        return Err(message);
    }
    Ok(data)
}

#[derive(Debug, Clone)]
pub struct SecretProbeResult {
    pub tested: bool,
    pub valid: Option<bool>,
    pub message: String,
    pub raw: Option<Value>,
}

/// `probeOidcClientSecret({...})` — POST code/verifier invalid, klasifikasi
/// error seperti JS (invalid_client → secret salah; invalid_grant → secret ok).
pub async fn probe_oidc_client_secret(
    token_endpoint: &str,
    client_id: &str,
    client_secret: &str,
    redirect_uri: &str,
) -> SecretProbeResult {
    if client_secret.is_empty() {
        return SecretProbeResult {
            tested: false,
            valid: None,
            message: "No client secret was provided, so secret validation was skipped.".into(),
            raw: None,
        };
    }
    let params = [
        ("grant_type", "authorization_code"),
        ("client_id", client_id),
        ("client_secret", client_secret),
        ("code", "__oidc_test_invalid_code__"),
        ("redirect_uri", redirect_uri),
        ("code_verifier", "__oidc_test_invalid_verifier__"),
    ];
    let body = params
        .iter()
        .map(|(k, v)| format!("{}={}", url_encode(k), url_encode(v)))
        .collect::<Vec<_>>()
        .join("&");
    let client = reqwest::Client::new();
    let res = match client
        .post(token_endpoint)
        .header("Content-Type", "application/x-www-form-urlencoded")
        .body(body)
        .send()
        .await
    {
        Ok(r) => r,
        Err(e) => {
            return SecretProbeResult {
                tested: true,
                valid: None,
                message: e.to_string(),
                raw: None,
            }
        }
    };
    let ok = res.status().is_success();
    let data: Value = res.json().await.unwrap_or(Value::Null);
    let error = data
        .get("error")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_lowercase();
    let error_description = data
        .get("error_description")
        .and_then(Value::as_str)
        .or_else(|| data.get("error").and_then(Value::as_str))
        .unwrap_or("");
    if ok {
        return SecretProbeResult {
            tested: true,
            valid: Some(true),
            message: "Client secret was accepted by the token endpoint.".into(),
            raw: Some(data),
        };
    }
    let desc_lower = error_description.to_lowercase();
    if error == "invalid_client"
        || error == "unauthorized_client"
        || (desc_lower.contains("client")
            && (desc_lower.contains("invalid")
                || desc_lower.contains("failed")
                || desc_lower.contains("mismatch")))
    {
        return SecretProbeResult {
            tested: true,
            valid: Some(false),
            message: if error_description.is_empty() {
                "Client secret is not valid.".into()
            } else {
                error_description.to_string()
            },
            raw: Some(data),
        };
    }
    if error == "invalid_grant"
        || error == "invalid_code"
        || desc_lower.contains("grant")
        || desc_lower.contains("code")
    {
        return SecretProbeResult {
            tested: true,
            valid: Some(true),
            message: "Client secret was accepted; the token exchange failed only because the test authorization code is invalid.".into(),
            raw: Some(data),
        };
    }
    SecretProbeResult {
        tested: true,
        valid: None,
        message: if error_description.is_empty() {
            format!("Token endpoint responded with {}", if ok { 200 } else { 400 })
        } else {
            error_description.to_string()
        },
        raw: Some(data),
    }
}

/// Algorithms accepted for id_token verification — mirrors upstream `jose`
/// `jwtVerify` with a remote JWKS (RS256 pinned per task; ES256 also allowed
/// when the IdP publishes an EC key). `none`/HS* are never accepted here.
const VERIFY_ALGS: &[jsonwebtoken::Algorithm] = &[
    jsonwebtoken::Algorithm::RS256,
    jsonwebtoken::Algorithm::ES256,
];

fn jwt_header(id_token: &str) -> Result<jsonwebtoken::Header, String> {
    jsonwebtoken::decode_header(id_token).map_err(|e| format!("OIDC id_token header invalid: {e}"))
}

/// Pick the JWKS key for `kid` (any key when the token carries no `kid`).
/// Fails closed when no usable key matches.
fn select_jwk(jwks: &Value, kid: Option<&str>) -> Result<Value, String> {
    let keys = jwks
        .get("keys")
        .and_then(Value::as_array)
        .filter(|a| !a.is_empty())
        .ok_or_else(|| "OIDC JWKS response has no keys".to_string())?;
    if let Some(kid) = kid {
        keys.iter()
            .find(|k| k.get("kid").and_then(Value::as_str) == Some(kid))
            .cloned()
            .ok_or_else(|| format!("OIDC JWKS has no key for kid={kid}"))
    } else if keys.len() == 1 {
        Ok(keys[0].clone())
    } else {
        Err("OIDC id_token has no kid and JWKS has multiple keys".to_string())
    }
}

fn decoding_key_for_jwk(jwk: &Value) -> Result<jsonwebtoken::DecodingKey, String> {
    let s = |k: &str| jwk.get(k).and_then(Value::as_str).unwrap_or("").to_string();
    match s("kty").as_str() {
        "RSA" => {
            let (n, e) = (s("n"), s("e"));
            if n.is_empty() || e.is_empty() {
                return Err("OIDC JWKS RSA key missing n/e".to_string());
            }
            jsonwebtoken::DecodingKey::from_rsa_components(&n, &e)
                .map_err(|e| format!("OIDC JWKS RSA key invalid: {e}"))
        }
        "EC" => {
            let (x, y) = (s("x"), s("y"));
            if x.is_empty() || y.is_empty() {
                return Err("OIDC JWKS EC key missing x/y".to_string());
            }
            jsonwebtoken::DecodingKey::from_ec_components(&x, &y)
                .map_err(|e| format!("OIDC JWKS EC key invalid: {e}"))
        }
        other => Err(format!("OIDC JWKS unsupported kty={other:?}")),
    }
}

/// Pure verification core (offline-testable): signature + iss/aud/exp/nbf via
/// `jsonwebtoken`, nonce checked explicitly afterwards (jose checks it too).
/// Fail-closed on every mismatch; never returns unverified claims.
pub fn verify_oidc_id_token_with_jwks(
    id_token: &str,
    issuer: &str,
    audience: &str,
    jwks: &Value,
    nonce: &str,
) -> Result<Value, String> {
    if id_token.trim().is_empty() {
        return Err("OIDC id_token is empty".to_string());
    }
    let header = jwt_header(id_token)?;
    if !VERIFY_ALGS.contains(&header.alg) {
        return Err(format!(
            "OIDC id_token alg {:?} not allowed (RS256/ES256 only)",
            header.alg
        ));
    }
    let jwk = select_jwk(jwks, header.kid.as_deref())?;
    // An EC key must never verify an RSA token (and vice versa).
    let kty = jwk.get("kty").and_then(Value::as_str).unwrap_or("");
    match header.alg {
        jsonwebtoken::Algorithm::RS256 if kty != "RSA" => {
            return Err("OIDC id_token alg RS256 but JWKS key is not RSA".to_string())
        }
        jsonwebtoken::Algorithm::ES256 if kty != "EC" => {
            return Err("OIDC id_token alg ES256 but JWKS key is not EC".to_string())
        }
        _ => {}
    }
    let key = decoding_key_for_jwk(&jwk)?;
    let mut validation = jsonwebtoken::Validation::new(header.alg);
    validation.set_issuer(&[issuer]);
    validation.set_audience(&[audience]);
    validation.validate_exp = true;
    validation.validate_nbf = true;
    validation.leeway = 60;
    let data = jsonwebtoken::decode::<Value>(id_token, &key, &validation)
        .map_err(|e| format!("OIDC id_token verification failed: {e}"))?;
    let claims = data.claims;
    // Nonce wajib: kosong = konfigurasi rusak -> gagal, BUKAN lolos.
    if nonce.is_empty() {
        return Err("OIDC nonce is required".to_string());
    }
    if claims.get("nonce").and_then(Value::as_str) != Some(nonce) {
        return Err("OIDC id_token nonce mismatch".to_string());
    }
    Ok(claims)
}

/// `verifyOidcIdToken({...})` — fetch JWKS from `jwks_uri`, then verify
/// signature + iss/aud/exp/nonce exactly like upstream `jose` config.
/// Fail-closed: any fetch/parse/verify error is an Err, never Ok.
pub async fn verify_oidc_id_token(
    id_token: &str,
    issuer: &str,
    audience: &str,
    jwks_uri: &str,
    nonce: &str,
) -> Result<Value, String> {
    if jwks_uri.trim().is_empty() {
        return Err("OIDC discovery document has no jwks_uri".to_string());
    }
    let client = reqwest::Client::new();
    let res = client
        .get(jwks_uri)
        .send()
        .await
        .map_err(|e| format!("Failed to load OIDC JWKS from {jwks_uri}: {e}"))?;
    if !res.status().is_success() {
        return Err(format!("Failed to load OIDC JWKS from {jwks_uri}"));
    }
    let jwks: Value = res
        .json()
        .await
        .map_err(|e| format!("Invalid OIDC JWKS document from {jwks_uri}: {e}"))?;
    verify_oidc_id_token_with_jwks(id_token, issuer, audience, &jwks, nonce)
}

/// `pickOidcDisplayName(payload)`.
pub fn pick_oidc_display_name(payload: &Value) -> String {
    for key in ["preferred_username", "email", "name", "given_name", "sub"] {
        if let Some(v) = payload.get(key).and_then(Value::as_str) {
            if !v.is_empty() {
                return v.to_string();
            }
        }
    }
    "OIDC user".to_string()
}

/// `pickOidcEmail(payload)`.
pub fn pick_oidc_email(payload: &Value) -> String {
    payload
        .get("email")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn pkce_and_authorization_url() {
        let (verifier, challenge) = create_pkce_pair();
        assert_eq!(verifier.len(), 43); // 32 byte base64url tanpa padding
        assert_eq!(challenge.len(), 43);
        assert!(create_oidc_state().len() == 22);
        assert!(create_oidc_nonce().len() == 22);

        let url = build_oidc_authorization_url(
            "https://idp.example.com/authorize",
            "client123",
            "http://localhost:20228/api/auth/oidc/callback",
            "openid profile email",
            "state-xyz",
            "nonce-abc",
            &challenge,
        );
        assert!(url.starts_with("https://idp.example.com/authorize?response_type=code"));
        assert!(url.contains("client_id=client123"));
        assert!(url.contains("code_challenge_method=S256"));
        assert!(url.contains("state=state-xyz"));
    }

    // Fixed offline test vector (RS256, exp 2100-01-01) signed with a throwaway
    // 2048-bit key; JWKS below carries only its public n/e.
    const TEST_JWKS_N: &str = "wFiGg3_GqcQXiSnpvAAfvUnVYNVmsnh-kUKBww7MUNwoTzbuAPym68KnEOYQtknCCvI-Xnbf7SB6HB_B6BTh73msAg0HS0HMnOTk2p-PgjoWYNYsx1bOCGbI045TexgW6fl40RJxKlIZlV6WWfj3h9CDNRvHRGPHQK2ovVnNyvH3LAI7ko0TvWH49UrRwntNiCqOj7yC7GpD9MXKXghndYOba4r-laBbQg46gq5C0Otw9eH0Chg1QPoQDa5Vx0W3RkeL-Jw_9BwDC-Hdd10FblmJcOJ37Vj3FI3cykhfINq5NSA57_lvSwtBtCoDgW_vk3j2EcFpEv6nMRptIcaCUw";
    const TEST_TOKEN: &str = "eyJhbGciOiJSUzI1NiIsInR5cCI6IkpXVCIsImtpZCI6InRlc3QtMSJ9.eyJpc3MiOiJodHRwczovL2lkcC5leGFtcGxlLmNvbSIsImF1ZCI6ImNsaWVudDEyMyIsInN1YiI6InVzZXItMSIsImVtYWlsIjoiYUBleGFtcGxlLmNvbSIsImV4cCI6NDEwMjQ0NDgwMCwiaWF0IjoxNzk3MzQzOTk3LCJub25jZSI6Im5vbmNlLWFiYyJ9.ixGQCY4fZ31MQG8kcc6pZrLBTdg61ToswA0lLBbU8WXt8Owr_g9bzGE5k2NL0qQ2OCdagDMOLKr7TUQ3zsJD1PYiwxO80yIXZ8cBGYwnik0gVbdNvy4ub0tbsdeyuyDWlodyd-SQQ2RHa8rlSiWJ9p9FRuZ0lQbF3IIeHex1KXgbTZYv_uBcLBuUGTNrXBEek83Nbpxz7K4lj4xasoKSYTzKgjR7lKXhhhaxF09jSa0QelSNXRwCJ5N4mZmDTbB7gaF51KoxgiyIC6PRbxBFOIsHy1LfHWdKuuB0rX0qWWaqYmi6l5ITNz8wylIlUk5u3TfptN4usB5VnRvd8Dr6RQ";
    const TEST_TOKEN_TAMPERED: &str = "eyJhbGciOiJSUzI1NiIsInR5cCI6IkpXVCIsImtpZCI6InRlc3QtMSJ9.eyJpc3MiOiJodHRwczovL2lkcC5leGFtcGxlLmNvbSIsImF1ZCI6ImNsaWVudDEyMyIsInN1YiI6InVzZXItMSIsImVtYWlsIjoiYUBleGFtcGxlLmNvbSIsImV4cCI6NDEwMjQ0NDgwMCwiaWF0IjoxNzk3MzQzOTk3LCJub25jZSI6Im5vbmNlLWFiYyJ9.ixGQCY4fZ31MQG8Acc6pZrLBTdg61ToswA0lLBbU8WXt8Owr_g9bzGE5k2NL0qQ2OCdagDMOLKr7TUQ3zsJD1PYiwxO80yIXZ8cBGYwnik0gVbdNvy4ub0tbsdeyuyDWlodyd-SQQ2RHa8rlSiWJ9p9FRuZ0lQbF3IIeHex1KXgbTZYv_uBcLBuUGTNrXBEek83Nbpxz7K4lj4xasoKSYTzKgjR7lKXhhhaxF09jSa0QelSNXRwCJ5N4mZmDTbB7gaF51KoxgiyIC6PRbxBFOIsHy1LfHWdKuuB0rX0qWWaqYmi6l5ITNz8wylIlUk5u3TfptN4usB5VnRvd8Dr6RQ";
    fn test_jwks() -> Value {
        json!({ "keys": [{ "kty": "RSA", "kid": "test-1", "n": TEST_JWKS_N, "e": "AQAB" }] })
    }

    #[test]
    fn jwks_verify_accepts_valid_and_rejects_tamper() {
        let ok = verify_oidc_id_token_with_jwks(
            TEST_TOKEN, "https://idp.example.com", "client123", &test_jwks(), "nonce-abc",
        )
        .expect("valid token verifies");
        assert_eq!(ok["sub"], "user-1");
        assert_eq!(ok["email"], "a@example.com");
        // Tampered signature, wrong audience, wrong nonce, wrong issuer: all fail.
        assert!(verify_oidc_id_token_with_jwks(
            TEST_TOKEN_TAMPERED, "https://idp.example.com", "client123", &test_jwks(), "nonce-abc",
        ).is_err());
        assert!(verify_oidc_id_token_with_jwks(
            TEST_TOKEN, "https://idp.example.com", "other-client", &test_jwks(), "nonce-abc",
        ).is_err());
        assert!(verify_oidc_id_token_with_jwks(
            TEST_TOKEN, "https://idp.example.com", "client123", &test_jwks(), "wrong-nonce",
        ).is_err());
        assert!(verify_oidc_id_token_with_jwks(
            TEST_TOKEN, "https://evil.example.com", "client123", &test_jwks(), "nonce-abc",
        ).is_err());
        assert!(verify_oidc_id_token_with_jwks(
            "not-a-jwt", "https://idp.example.com", "client123", &test_jwks(), "",
        ).is_err());
    }

    #[test]
    fn config_gating_and_picks() {
        let settings = json!({
            "authMode": "password",
            "oidcIssuerUrl": "https://idp.example.com/",
            "oidcClientId": "cid",
            "oidcClientSecret": "sek",
        });
        assert!(is_oidc_configured(&settings));
        assert!(get_oidc_runtime_config(&settings).is_none()); // authMode password

        let mut s2 = settings.clone();
        s2["authMode"] = json!("oidc");
        let cfg = get_oidc_runtime_config(&s2).unwrap();
        assert_eq!(cfg.issuer_url, "https://idp.example.com");
        assert_eq!(cfg.scopes, "openid profile email");
        assert_eq!(cfg.login_label, "Sign in with OIDC");

        let payload = json!({ "email": "a@b.c", "name": "User A", "sub": "123" });
        assert_eq!(pick_oidc_display_name(&payload), "a@b.c"); // email sebelum name di JS? JS: preferred_username → email → name
        assert_eq!(pick_oidc_email(&payload), "a@b.c");
        let payload2 = json!({ "preferred_username": "alice", "email": "a@b.c" });
        assert_eq!(pick_oidc_display_name(&payload2), "alice");
        assert_eq!(pick_oidc_display_name(&json!({})), "OIDC user");
    }
}
