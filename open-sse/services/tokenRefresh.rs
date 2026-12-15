//! Port parsial 9router `open-sse/services/tokenRefresh.js` — HANYA fungsi
//! yang dibutuhkan `VertexExecutor` slice ini (vertex + vertex-partner).
//!
//! Cakupan file ini (worker token-refresh shared, lihat bawah):
//! - `parseVertexSaJson`: parsing murni JSON, tanpa jaringan maupun JOSE — 1:1.
//! - `refreshVertexToken`: JWT assertion RS256 (`jsonwebtoken` + `rsa`
//!   PKCS8) + exchange jwt-bearer ke token endpoint, cache per
//!   `client_email` (margin 5 menit) — 1:1, kunci privat tidak pernah
//!   masuk log/error.
//! - `refreshGoogleToken` (form POST, tanpa signing) — 1:1 untuk jalur ADC.
//!
//! Fungsi lain di file asal (refreshXaiToken, refreshClaudeOAuthToken, dst.)
//! BELUM terport — milik worker Fase 5 token-refresh. Jangan pakai file ini
//! sebagai asal kebenaran untuk provider lain.
//!
//! ponytail: file ini TIDAK punya `refreshTokenByProvider` — dispatcher nyata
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

/// `refreshVertexToken(saJson, log)` asal — port penuh: cache per
/// `client_email` (sisa > 5 menit), JWT RS256 assertion
/// (`scope=cloud-platform`, iss=client_email, aud=token endpoint,
/// iat..iat+3600), POST jwt-bearer, cache hasil. Kegagalan apa pun
/// -> None (asal `return null` setelah log error tanpa key material;
/// body error token endpoint tidak di-log di sini demi keamanan —
/// deviasi sadar dari asal yang me-log body, dicatat di laporan).
pub async fn refresh_vertex_token(sa_json: &JsonValue, proxy_options: Option<&ProxyOptions>) -> Option<(String, u64)> {
    use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine as _};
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
    // SA JSON menyimpan `\n` literal; asal `replace(/\\n/g, "\n")`.
    let pem = private_key_pem.replace("\\n", "\n");
    let key = match jsonwebtoken::EncodingKey::from_rsa_pem(pem.as_bytes()) {
        Ok(k) => k,
        Err(e) => {
            tracing::error!(target: "TOKEN_REFRESH", "Vertex token error: {e}");
            return None;
        }
    };
    let now_s = (now_ms_rt() / 1000) as i64;
    let header = jsonwebtoken::Header::new(jsonwebtoken::Algorithm::RS256);
    let claims = serde_json::json!({
        "scope": "https://www.googleapis.com/auth/cloud-platform",
        "iss": client_email,
        "aud": GOOGLE_TOKEN_URL,
        "iat": now_s,
        "exp": now_s + 3600,
    });
    let jwt = match jsonwebtoken::encode(&header, &claims, &key) {
        Ok(j) => j,
        Err(e) => {
            tracing::error!(target: "TOKEN_REFRESH", "Vertex token error: {e}");
            return None;
        }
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
        Err(e) => {
            tracing::error!(target: "TOKEN_REFRESH", "Vertex token error: {e}");
            return None;
        }
    };
    if !response.status().is_success() {
        tracing::error!(target: "TOKEN_REFRESH", "Vertex token mint failed with status {}", response.status());
        return None;
    }
    let tokens: JsonValue = match response.json().await {
        Ok(v) => v,
        Err(e) => {
            tracing::error!(target: "TOKEN_REFRESH", "Vertex token error: {e}");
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
    let _ = URL_SAFE_NO_PAD;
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
