//! Port parsial 9router `open-sse/services/tokenRefresh.js` — HANYA fungsi
//! yang dibutuhkan `VertexExecutor` slice ini (vertex + vertex-partner).
//!
//! Cakupan file ini (worker token-refresh shared, lihat bawah):
//! - `parseVertexSaJson`: parsing murni JSON, tanpa jaringan maupun JOSE — 1:1.
//! - `refreshVertexToken`: JWT assertion RS256 di-sign manual dengan
//!   crate `rsa` + `sha2` (RSASSA-PKCS1-v1_5 atas digest SHA-256 signing
//!   input, kunci PKCS8 — fallback PKCS1) + exchange jwt-bearer ke token
//!   endpoint, cache per `client_email` (margin 5 menit) — 1:1; private
//!   key, assertion, dan access token tidak pernah masuk log/error.
//! - `refreshGoogleToken` (form POST, tanpa signing) — 1:1 untuk jalur ADC.
//!
//! Fungsi lain di file asal (refreshXaiToken, refreshClaudeOAuthToken, dst.)
//! BELUM terport — milik worker Fase 5 token-refresh. Jangan pakai file ini
//! sebagai asal kebenaran untuk provider lain.
//!
//! Catatan cakupan: file ini TIDAK punya `refreshTokenByProvider` — dispatcher nyata
//! ada di `crate::sse_services::token_refresh` (open-sse/index.rs). File ini
//! hanya menyediakan jalur vertex/google slice ini PLUS helper
//! [`proxy_from_psd`]/[`proxy_options_from_credentials`] (cermin helper src:
//! intended-check + alias `connectionProxyPoolId` -> `proxy_pool_id`) supaya
//! pemanggil engine-side bisa menurunkan `ProxyOptions` dari psd credentials
//! dengan semantik pool-only/strict yang sama. `refresh_vertex_token` dan
//! `refresh_google_token` kini menerima `proxy_options: Option<&ProxyOptions>`
//! eksplisit: `Some` -> `proxy_aware_fetch` (strict gagal tertutup, tidak
//! downgrade ke direct), `None` -> reqwest direct seperti sebelumnya.

#![allow(dead_code)]

use serde_json::Value as JsonValue;

use crate::open_sse_executors::base::Headers;
use crate::open_sse_utils_proxy_fetch::{proxy_aware_fetch, ProxyAwareFetchOptions, ProxyOptions};

/// `OAUTH_ENDPOINTS.google.token` (config/appConstants.js, nilai statis asal).
pub const GOOGLE_TOKEN_URL: &str = "https://oauth2.googleapis.com/token";

fn psd_str<'a>(psd: &'a JsonValue, key: &str) -> Option<&'a str> {
    psd.get(key).and_then(JsonValue::as_str).filter(|s| !s.trim().is_empty())
}

/// `ProxyOptions` dari psd mentah/resolve (cermin `proxy_json_from_psd`/
/// `proxy_options_from_credentials` di src wrapper): intended-check dua nama
/// key (pool/enabled/url) + `vercelRelayUrl`, lalu `ProxyOptions::from_json`
/// dengan alias `connectionProxyPoolId` -> `proxy_pool_id` (karena
/// `from_json` hanya membaca `proxyPoolId`). None bila proxy tidak
/// dimaksudkan (jalur direct dipertahankan pemanggil). Pool-only + strict
/// tetap `Some` di sini — kegagalan resolve ditangani fail-closed oleh
/// `proxy_aware_fetch`, bukan didowngrade di sini.
pub fn proxy_from_psd(psd: Option<&JsonValue>) -> Option<ProxyOptions> {
    let psd = psd.filter(|v| v.is_object())?;
    let intended = psd_str(psd, "proxyPoolId").is_some()
        || psd_str(psd, "connectionProxyPoolId").is_some()
        || psd.get("enabled").and_then(JsonValue::as_bool) == Some(true)
        || psd.get("connectionProxyEnabled").and_then(JsonValue::as_bool) == Some(true)
        || psd_str(psd, "url").is_some()
        || psd_str(psd, "connectionProxyUrl").is_some()
        || psd_str(psd, "vercelRelayUrl").is_some();
    if !intended {
        return None;
    }
    let mut opts = ProxyOptions::from_json(Some(psd));
    if opts.proxy_pool_id.is_none() {
        opts.proxy_pool_id = psd_str(psd, "connectionProxyPoolId").map(str::to_string);
    }
    Some(opts)
}

/// `ProxyOptions` dari credentials: psd atas bila object, else
/// `_connection.providerSpecificData` (bentuk auth-selection mentah).
pub fn proxy_options_from_credentials(credentials: Option<&JsonValue>) -> Option<ProxyOptions> {
    let psd = credentials.and_then(|c| {
        c.get("providerSpecificData")
            .filter(|v| v.is_object())
            .or_else(|| c.get("_connection").and_then(|x| x.get("providerSpecificData")).filter(|v| v.is_object()))
    });
    proxy_from_psd(psd)
}

/// `parseVertexSaJson(apiKey)` asal — port 1:1 (murni, tanpa jaringan/JOSE):
/// JSON valid bertipe `service_account` dengan `client_email`, `private_key`,
/// `project_id` non-kosong; selain itu None.
pub fn parse_vertex_sa_json(api_key: &str) -> Option<JsonValue> {
    let parsed: JsonValue = serde_json::from_str(api_key).ok()?;
    let is_sa = parsed.get("type").and_then(JsonValue::as_str) == Some("service_account");
    if !is_sa {
        return None;
    }
    for key in ["client_email", "private_key", "project_id"] {
        let ok = parsed
            .get(key)
            .and_then(JsonValue::as_str)
            .map(|s| !s.is_empty())
            .unwrap_or(false);
        if !ok {
            return None;
        }
    }
    Some(parsed)
}

/// Cache token Vertex per `client_email` (asal `vertexTokenCache` Map).
static VERTEX_TOKEN_CACHE: std::sync::OnceLock<
    std::sync::Mutex<std::collections::HashMap<String, (String, u64)>>,
> = std::sync::OnceLock::new();

fn vertex_token_cache() -> &'static std::sync::Mutex<std::collections::HashMap<String, (String, u64)>> {
    VERTEX_TOKEN_CACHE.get_or_init(|| std::sync::Mutex::new(std::collections::HashMap::new()))
}

fn now_ms_rt() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

/// Mint JWT assertion RS256 untuk Vertex (cermin `importPKCS8` +
/// `SignJWT` jose di asal): header `{alg:RS256, typ:JWT}`, klaim
/// `scope=cloud-platform`, `iss=client_email`,
/// `aud=GOOGLE_TOKEN_URL`, `iat=now_s`, `exp=now_s+3600`. Signing manual
/// RSASSA-PKCS1-v1_5 atas digest SHA-256 `header.payload` via crate
/// `rsa`+`sha2` (pola sama dengan `src/lib/auth/saml.rs`). Kegagalan
/// parse kunci/sign -> None; tidak ada key material yang terekspos.
fn mint_vertex_jwt_rs256(client_email: &str, private_key_pem: &str, now_s: i64) -> Option<String> {
    use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine as _};
    use rsa::pkcs8::DecodePrivateKey as _;
    use sha2::{Digest as _, Sha256};

    // SA JSON menyimpan `\n` literal; asal `replace(/\\n/g, "\n")`.
    let pem = private_key_pem.replace("\\n", "\n");
    // PKCS8 (format SA Google) dulu, fallback PKCS1; `.ok()` menyamakan
    // tipe error pkcs8/pkcs1 yang berbeda.
    let key = rsa::RsaPrivateKey::from_pkcs8_pem(&pem).ok().or_else(|| {
        use rsa::pkcs1::DecodeRsaPrivateKey as _;
        rsa::RsaPrivateKey::from_pkcs1_pem(&pem).ok()
    })?;
    let header_json = serde_json::to_string(&serde_json::json!({"alg": "RS256", "typ": "JWT"})).ok()?;
    let claims_json = serde_json::to_string(&serde_json::json!({
        "scope": "https://www.googleapis.com/auth/cloud-platform",
        "iss": client_email,
        "aud": GOOGLE_TOKEN_URL,
        "iat": now_s,
        "exp": now_s + 3600,
    }))
    .ok()?;
    let signing_input = format!(
        "{}.{}",
        URL_SAFE_NO_PAD.encode(header_json.as_bytes()),
        URL_SAFE_NO_PAD.encode(claims_json.as_bytes())
    );
    let hashed = Sha256::digest(signing_input.as_bytes());
    let sig = key.sign(rsa::Pkcs1v15Sign::new::<Sha256>(), &hashed).ok()?;
    Some(format!("{signing_input}.{}", URL_SAFE_NO_PAD.encode(&sig)))
}

/// `refreshVertexToken(saJson, log)` asal — port penuh: cache per
/// `client_email` (sisa > 5 menit), JWT RS256 assertion
/// (`scope=cloud-platform`, iss=client_email, aud=token endpoint,
/// iat..iat+3600), POST jwt-bearer, cache hasil. Kegagalan apa pun
/// -> None dengan log values-free (asal me-log body error token
/// endpoint; di sini hanya status HTTP — deviasi sadar demi keamanan).
pub async fn refresh_vertex_token(sa_json: &JsonValue, proxy_options: Option<&ProxyOptions>) -> Option<(String, u64)> {
    let client_email = sa_json.get("client_email").and_then(JsonValue::as_str)?;
    let private_key_pem = sa_json.get("private_key").and_then(JsonValue::as_str)?;
    if client_email.is_empty() || private_key_pem.is_empty() {
        return None;
    }
    if let Ok(guard) = vertex_token_cache().lock() {
        if let Some((token, expires_at)) = guard.get(client_email) {
            if *expires_at > now_ms_rt() + 5 * 60 * 1000 {
                return Some((token.clone(), *expires_at));
            }
        }
    }
    tracing::debug!(target: "TOKEN_REFRESH", "Vertex minting token for {client_email}");
    let now_s = (now_ms_rt() / 1000) as i64;
    let Some(jwt) = mint_vertex_jwt_rs256(client_email, private_key_pem, now_s) else {
        // Values-free: private key/assertion tidak pernah masuk log/error.
        tracing::error!(target: "TOKEN_REFRESH", "Vertex token error: failed to sign JWT assertion");
        return None;
    };
    fn form_encode_rt(value: &str) -> String {
        let mut out = String::with_capacity(value.len());
        for byte in value.bytes() {
            match byte {
                b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'*' => out.push(byte as char),
                b' ' => out.push('+'),
                _ => out.push_str(&format!("%{byte:02X}")),
            }
        }
        out
    }
    let body = format!(
        "grant_type={}&assertion={}",
        form_encode_rt("urn:ietf:params:oauth:grant-type:jwt-bearer"),
        form_encode_rt(&jwt),
    );
    let response = match proxy_options {
        Some(po) => {
            let mut headers = Headers::new();
            headers.set("Content-Type", "application/x-www-form-urlencoded");
            let opts = ProxyAwareFetchOptions {
                method: Some("POST".to_string()),
                headers,
                body: Some(body.into_bytes()),
                ..Default::default()
            };
            proxy_aware_fetch(GOOGLE_TOKEN_URL, &opts, Some(po)).await
        }
        None => {
            reqwest::Client::new()
                .post(GOOGLE_TOKEN_URL)
                .header("Content-Type", "application/x-www-form-urlencoded")
                .body(body)
                .send()
                .await
                .map_err(|e| e.to_string())
        }
    };
    let response = match response {
        Ok(r) => r,
        Err(_) => {
            tracing::error!(target: "TOKEN_REFRESH", "Vertex token error: token endpoint request failed");
            return None;
        }
    };
    if !response.status().is_success() {
        tracing::error!(target: "TOKEN_REFRESH", "Vertex token mint failed with status {}", response.status());
        return None;
    }
    let tokens: JsonValue = match response.json().await {
        Ok(v) => v,
        Err(_) => {
            tracing::error!(target: "TOKEN_REFRESH", "Vertex token error: invalid token endpoint response");
            return None;
        }
    };
    let access_token = tokens.get("access_token").and_then(JsonValue::as_str)?;
    if access_token.is_empty() {
        return None;
    }
    let expires_in_ms = tokens
        .get("expires_in")
        .and_then(JsonValue::as_u64)
        .unwrap_or(3600)
        .saturating_mul(1000);
    let expires_at = now_ms_rt() + expires_in_ms;
    if let Ok(mut guard) = vertex_token_cache().lock() {
        guard.insert(client_email.to_string(), (access_token.to_string(), expires_at));
    }
    tracing::info!(target: "TOKEN_REFRESH", "Vertex token minted for {client_email}");
    Some((access_token.to_string(), expires_at))
}

/// `refreshGoogleToken(refreshToken, clientId, clientSecret, log)` asal —
/// port penuh (form POST, tanpa signing). Kegagalan jaringan/non-2xx -> None.
/// Mengembalikan `(accessToken, expiresIn?)` mengikuti bentuk asal
/// `{accessToken, refreshToken, expiresIn}` (refreshToken dipertahankan
/// pemanggil bila endpoint tidak mengembalikan yang baru).
pub async fn refresh_google_token(
    refresh_token: &str,
    client_id: &str,
    client_secret: &str,
    proxy_options: Option<&ProxyOptions>,
) -> Option<JsonValue> {
    if refresh_token.is_empty() {
        return None;
    }
    fn form_encode(value: &str) -> String {
        let mut out = String::with_capacity(value.len());
        for byte in value.bytes() {
            match byte {
                b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'*' => {
                    out.push(byte as char)
                }
                b' ' => out.push('+'),
                _ => out.push_str(&format!("%{byte:02X}")),
            }
        }
        out
    }
    let body = format!(
        "grant_type={}&refresh_token={}&client_id={}&client_secret={}",
        form_encode("refresh_token"),
        form_encode(refresh_token),
        form_encode(client_id),
        form_encode(client_secret),
    );
    let response = match proxy_options {
        Some(po) => {
            let mut headers = Headers::new();
            headers.set("Content-Type", "application/x-www-form-urlencoded");
            headers.set("Accept", "application/json");
            let opts = ProxyAwareFetchOptions {
                method: Some("POST".to_string()),
                headers,
                body: Some(body.into_bytes()),
                ..Default::default()
            };
            match proxy_aware_fetch(GOOGLE_TOKEN_URL, &opts, Some(po)).await {
                Ok(r) => r,
                Err(_) => return None,
            }
        }
        None => reqwest::Client::new()
            .post(GOOGLE_TOKEN_URL)
            .header("Content-Type", "application/x-www-form-urlencoded")
            .header("Accept", "application/json")
            .body(body)
            .send()
            .await
            .ok()?,
    };
    if !response.status().is_success() {
        // Jangan log body error (bisa memuat detail token endpoint; asal hanya log status).
        tracing::warn!(target: "TOKEN_REFRESH", "Google token refresh failed with status {}", response.status());
        return None;
    }
    let tokens: JsonValue = response.json().await.ok()?;
    let access_token = tokens.get("access_token").and_then(JsonValue::as_str)?;
    if access_token.is_empty() {
        return None;
    }
    let mut out = serde_json::Map::new();
    out.insert(
        "accessToken".to_string(),
        JsonValue::String(access_token.to_string()),
    );
    out.insert(
        "refreshToken".to_string(),
        tokens
            .get("refresh_token")
            .and_then(JsonValue::as_str)
            .filter(|s| !s.is_empty())
            .map(|s| JsonValue::String(s.to_string()))
            .unwrap_or_else(|| JsonValue::String(refresh_token.to_string())),
    );
    if let Some(expires_in) = tokens.get("expires_in") {
        out.insert("expiresIn".to_string(), expires_in.clone());
    }
    Some(JsonValue::Object(out))
}

pub fn module_name() -> &'static str {
    "open-sse/services/tokenRefresh.js"
}

#[cfg(test)]
mod tests {
    use super::*;
    use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine as _};
    use rsa::pkcs8::EncodePrivateKey as _;
    use sha2::{Digest as _, Sha256};

    /// RNG adapter untuk `rsa` di atas getrandom (pola `zed.rs`/`saml.rs`).
    struct GetRandomRng;
    impl rsa::rand_core::RngCore for GetRandomRng {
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
        fn try_fill_bytes(&mut self, dest: &mut [u8]) -> Result<(), rsa::rand_core::Error> {
            getrandom::fill(dest).map_err(|_| {
                rsa::rand_core::Error::new(std::io::Error::new(std::io::ErrorKind::Other, "getrandom failed"))
            })
        }
    }
    impl rsa::rand_core::CryptoRng for GetRandomRng {}

    #[test]
    fn vertex_jwt_rs256_signs_claims_and_verifies() {
        let mut rng = GetRandomRng;
        // 1024-bit hanya untuk kecepatan test; jalur nyata memakai kunci SA 2048-bit.
        let private = rsa::RsaPrivateKey::new(&mut rng, 1024).unwrap();
        let public = rsa::RsaPublicKey::from(&private);
        let pem = private.to_pkcs8_pem(rsa::pkcs8::der::pem::LineEnding::LF).unwrap();
        let jwt = mint_vertex_jwt_rs256("svc@proj.iam.gserviceaccount.com", pem.as_str(), 1_700_000_000).expect("sign");
        let parts: Vec<&str> = jwt.split('.').collect();
        assert_eq!(parts.len(), 3);
        let header: JsonValue = serde_json::from_slice(&URL_SAFE_NO_PAD.decode(parts[0]).unwrap()).unwrap();
        assert_eq!(header["alg"], "RS256");
        assert_eq!(header["typ"], "JWT");
        let claims: JsonValue = serde_json::from_slice(&URL_SAFE_NO_PAD.decode(parts[1]).unwrap()).unwrap();
        assert_eq!(claims["iss"], "svc@proj.iam.gserviceaccount.com");
        assert_eq!(claims["aud"], GOOGLE_TOKEN_URL);
        assert_eq!(claims["scope"], "https://www.googleapis.com/auth/cloud-platform");
        assert_eq!(claims["iat"], 1_700_000_000);
        assert_eq!(claims["exp"], 1_700_000_000 + 3600);
        // Signature lolos verifikasi public key (RSASSA-PKCS1-v1_5 + SHA-256).
        let sig = URL_SAFE_NO_PAD.decode(parts[2]).unwrap();
        let hashed = Sha256::digest(format!("{}.{}", parts[0], parts[1]).as_bytes());
        public
            .verify(rsa::Pkcs1v15Sign::new::<Sha256>(), &hashed, &sig)
            .unwrap();
        // Payload yang diubah tidak boleh lolos verifikasi.
        let tampered = Sha256::digest(format!("{}.{}", parts[0], URL_SAFE_NO_PAD.encode(b"{}")).as_bytes());
        assert!(public.verify(rsa::Pkcs1v15Sign::new::<Sha256>(), &tampered, &sig).is_err());
    }

    #[test]
    fn vertex_jwt_rejects_garbage_key() {
        assert!(mint_vertex_jwt_rs256("a@b.c", "not a pem", 0).is_none());
        assert!(mint_vertex_jwt_rs256("a@b.c", "", 0).is_none());
    }
}
