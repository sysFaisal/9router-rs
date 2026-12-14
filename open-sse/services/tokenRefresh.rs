//! Port parsial 9router `open-sse/services/tokenRefresh.js` — HANYA fungsi
//! yang dibutuhkan `VertexExecutor` slice ini (vertex + vertex-partner).
//!
//! Keputusan tokenRefresh slice ini (koordinator memilih a/b):
//! - (a) DIAMBIL untuk `parseVertexSaJson`: parsing murni JSON, tanpa jaringan
//!   maupun JOSE — dip port 1:1 di sini.
//! - (b) PONMYTAIL FAIL-CLOSED untuk minting token:
//!   - `refreshVertexToken` butuh JWT assertion RS256 (signing key PEM) —
//!     signing baru dilarang dibuat di slice ini. Mengembalikan None; executor
//!     menolak dengan error jelas persis asal bila token tak tersedia.
//!   - `refreshGoogleToken` TIDAK butuh signing (form POST refresh_token ke
//!     `https://oauth2.googleapis.com/token`) sehingga DIPORT PENUH untuk
//!     jalur ADC di vertex: request form-urlencoded + parse JSON, kegagalan
//!     apa pun -> None (asal: return null, executor melempar errornya sendiri).
//!
//! Fungsi lain di file asal (refreshXaiToken, refreshClaudeOAuthToken, dst.)
//! BELUM terport — milik worker Fase 5 token-refresh. Jangan pakai file ini
//! sebagai asal kebenaran untuk provider lain.

#![allow(dead_code)]

use serde_json::Value as JsonValue;

/// `OAUTH_ENDPOINTS.google.token` (config/appConstants.js, nilai statis asal).
pub const GOOGLE_TOKEN_URL: &str = "https://oauth2.googleapis.com/token";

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

/// `refreshVertexToken(saJson, log)` asal — BELUM terport (ponytail (b)):
/// butuh JWT RS256 signing + exchange ke token endpoint. Selalu None di slice
/// ini; `VertexExecutor` menolak SA JSON dengan error jelas mengikuti pola
/// asal ("Vertex: failed to mint access token from Service Account JSON").
/// Upgrade path: port setelah worker Fase 5 menyediakan signing RS256 +
/// cache token per client_email, lalu sambungkan di sini.
pub async fn refresh_vertex_token(_sa_json: &JsonValue) -> Option<(String, u64)> {
    // ponytail: fail-closed — jangan implementasi signing baru di slice ini.
    None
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
    let response = reqwest::Client::new()
        .post(GOOGLE_TOKEN_URL)
        .header("Content-Type", "application/x-www-form-urlencoded")
        .header("Accept", "application/json")
        .body(body)
        .send()
        .await
        .ok()?;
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
