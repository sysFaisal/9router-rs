//! Port dari 9router `src/lib/auth/oidc.js`.
//!
//! Struktur fn dan nama konstanta mengikuti file asal. Bagian yang bekerja
//! penuh tanpa JWKS-crypto tambahan: config dari settings, discovery, PKCE,
//! build authorization URL, token exchange, probe client secret, display
//! name/email picking.
//!
//! `verify_oidc_id_token` memakai `reqwest` untuk mengambil JWKS dan
//! `jsonwebtoken`-style verify manual HS/RS? — ponytail: JWKS RSA verify
//! butuh crate tambahan (bukan di Fase 0). Fungsi ini mengembalikan error
//! eksplisit `OIDC id_token verification not implemented` sampai koordinator
//! menambahkan crate verifikasi JWKS; handler callback menerjemahkannya ke
//! redirect `/login?error=...` seperti path error JS asalnya. Jangan anggap
//! callback OIDC berfungsi sebelum fungsi ini terisi.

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

/// `fetchOidcDiscovery(issuerUrl)` — GET `/.well-known/openid-configuration`.
pub async fn fetch_oidc_discovery(issuer_url: &str) -> Result<Value, String> {
    let discovery_url = format!(
        "{}/.well-known/openid-configuration",
        trim_trailing_slashes(issuer_url)
    );
    let client = reqwest::Client::new();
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

/// `verifyOidcIdToken({...})` — TODO terstruktur (lihat doc modul): JWKS RSA
/// verify belum terporting; kembalikan error eksplisit, jangan terima token
/// tanpa verifikasi.
pub async fn verify_oidc_id_token(
    _id_token: &str,
    _issuer: &str,
    _audience: &str,
    _jwks_uri: &str,
    _nonce: &str,
) -> Result<Value, String> {
    Err("OIDC id_token verification is not implemented yet (JWKS verify pending Fase 1B follow-up)".to_string())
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
