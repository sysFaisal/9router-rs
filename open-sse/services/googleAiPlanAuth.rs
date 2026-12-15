//! Port dari 9router `open-sse/services/googleAiPlanAuth.js` (138 baris) —
//! token endpoint client Google AI plan (per-user quota). Setiap code
//! exchange dan refresh membawa DPoP proof yang ditandatangani device key
//! pengikat grant.
//!
//! DPoP ES256 penuh di `open-sse/utils/dpop.rs` (`sign_dpop_proof`):
//! [`exchange_google_ai_plan_code`] dan loop refresh
//! [`refresh_google_ai_plan_token`] menandatangani proof nyata; kegagalan
//! signing/validasi JWK tetap fail-closed dengan error eksplisit.
//! - `isDpopPrivateJwk`, `sha256Base64Url`, `randomJti` dip port penuh di
//!   `dpop.rs`; `dedupRefresh` dip port penuh di
//!   `open-sse/services/tokenRefresh/dedup.rs`.
//! - URL tidak di-hardcode di luar registry: `tokenUrl`/`clientId`/
//!   `clientSecret` dibaca dari `crate::registry` provider `google-ai-plan`
//!   (asal: `PROVIDERS[GOOGLE_AI_PLAN_PROVIDER]`).
//! - Token/refresh-token/code-verifier tidak masuk log/error/tracing; log
//!   hanya provider/status/kode error token endpoint.
//!
//! Perbedaan yang dipaksa bahasa:
//! - `fetch` + `AbortSignal.timeout(30s)` asal dipetakan ke reqwest dengan
//!   `redirect::Policy::none()` (`redirect: "error"` asal: redirect tidak
//!   pernah diikuti) dan timeout 30 detik per request.
//! - ponytail proxy: [`refresh_google_ai_plan_token`] menerima
//!   `proxy_options: Option<&ProxyOptions>` eksplisit; `Some` -> token
//!   endpoint lewat `proxy_aware_fetch` (pool-only + strict gagal tertutup di
//!   sana, timeout 30s dipertahankan via `tokio::time::timeout`), `None` ->
//!   reqwest direct persis sebelumnya. `exchange_google_ai_plan_code` belum
//!   membawa credentials/proxy sehingga tetap `None` (upgrade path: tambah
//!   param proxy di sana bila sign-in perlu proxy koneksi).
//! - `log` JS (`{warn?, error?}` target `"TOKEN_REFRESH"`) diganti `tracing`
//!   dengan target yang sama dan teks yang sama.
//! - `Date.parse(response.headers.get("date"))` memakai
//!   `chrono::DateTime::parse_from_rfc2822` (header Date HTTP adalah RFC 2822).
//!
//! Nama fungsi mengikuti mapping JS: `exchangeGoogleAiPlanCode ->
//! exchange_google_ai_plan_code`, `refreshGoogleAiPlanToken ->
//! refresh_google_ai_plan_token`, `GOOGLE_AI_PLAN_PROVIDER` tetap.

#![allow(dead_code)]

use std::sync::Mutex;
use std::sync::OnceLock;

use serde_json::{json, Value as JsonValue};

use super::open_sse_utils_dpop::{is_dpop_private_jwk, random_jti, sha256_base64_url, sign_dpop_proof};
use crate::open_sse_executors::base::Headers;
use crate::open_sse_executors::open_sse_services_token_refresh_dedup::dedup_refresh;
use crate::open_sse_utils_proxy_fetch::{proxy_aware_fetch, ProxyAwareFetchOptions, ProxyOptions};

/// `GOOGLE_AI_PLAN_PROVIDER` asal.
pub const GOOGLE_AI_PLAN_PROVIDER: &str = "google-ai-plan";

/// `DEAD_GRANT_CODES` asal: penolakan token endpoint yang mengakhiri grant;
/// kegagalan lain mempertahankan grant.
const DEAD_GRANT_CODES: &[&str] = &["invalid_grant", "unauthorized_client"];

/// `TOKEN_REQUEST_TIMEOUT_MS` asal.
const TOKEN_REQUEST_TIMEOUT_MS: u64 = 30_000;

/// Offset (detik) dari jam Google, dipelajari dari header Date pada proof
/// yang ditolak (`clockOffsetS` asal; global module-level asal).
static CLOCK_OFFSET_S: OnceLock<Mutex<i64>> = OnceLock::new();

fn clock_offset_s() -> i64 {
    *CLOCK_OFFSET_S
        .get_or_init(|| Mutex::new(0))
        .lock()
        .unwrap_or_else(|e| e.into_inner())
}

fn set_clock_offset_s(value: i64) {
    *CLOCK_OFFSET_S
        .get_or_init(|| Mutex::new(0))
        .lock()
        .unwrap_or_else(|e| e.into_inner()) = value;
}

/// `nowS()` asal: `Math.floor(Date.now()/1000) + clockOffsetS`.
fn now_s() -> i64 {
    let wall = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);
    wall + clock_offset_s()
}

/// `clientConfig()` asal: `{clientId, clientSecret, tokenUrl}` dari registry
/// provider. Field absen -> `None` (asal: `undefined`, masuk form sebagai
/// teks `"undefined"` bila endpoint dipanggil — di sini kegagalan dibiarkan
/// di lapisan postToken persis asal).
pub struct ClientConfig {
    pub client_id: Option<String>,
    pub client_secret: Option<String>,
    pub token_url: Option<String>,
}

pub fn client_config() -> ClientConfig {
    let def = crate::registry::by_id(GOOGLE_AI_PLAN_PROVIDER);
    let get = |key: &str| {
        def.and_then(|d| d.jget(&["oauth", key]))
            .or_else(|| def.and_then(|d| d.get(key)))
            .and_then(|v| v.as_str())
            .map(str::to_string)
    };
    ClientConfig {
        client_id: get("clientId"),
        client_secret: get("clientSecret"),
        token_url: get("tokenUrl"),
    }
}

/// `URLSearchParams` asal: `application/x-www-form-urlencoded`
/// (spasi -> `+`, unreserved dipertahankan).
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

/// `postToken(form, proof)` asal. Mengembalikan bentuk hasil asal
/// `{ok, status, json, error, errorDescription, nonce, serverTimeS}` sebagai
/// struct. Token material tidak menang log apa pun; body error endpoint
/// hanya dibaca untuk field `error`/`error_description` persis asal.
///
/// ponytail: `redirect: "error"` asal dipetakan ke
/// `reqwest::redirect::Policy::none()` — redirect tidak pernah diikuti dan
/// kegagalan jaringan apa pun mengembalikan Err (asal: throw, pemanggil
/// menangkap). Jalur proxy (`Some`) lewat `proxy_aware_fetch` yang client
/// cache-nya mengikuti redirect default; timeout 30s tetap dipertahankan.
struct PostTokenResult {
    ok: bool,
    status: u16,
    json: Option<JsonValue>,
    error: Option<String>,
    error_description: Option<String>,
    nonce: Option<String>,
    server_time_s: Option<i64>,
}

/// Parse header HTTP `Date` (RFC 2822) menjadi detik epoch, seperti
/// `Date.parse` asal. `None` bila header absen/tidak terparse (asal: `NaN`
/// -> `Number.isFinite` false -> `null`).
fn parse_http_date_s(header: Option<&str>) -> Option<i64> {
    let raw = header?;
    chrono::DateTime::parse_from_rfc2822(raw.trim())
        .ok()
        .map(|dt| dt.timestamp())
}

async fn post_token(
    form: &[(String, String)],
    proof: &str,
    proxy_options: Option<&ProxyOptions>,
) -> Result<PostTokenResult, String> {
    let cfg = client_config();
    let token_url = cfg
        .token_url
        .clone()
        .ok_or_else(|| "google-ai-plan: tokenUrl tidak ada di registry".to_string())?;
    let mut pairs: Vec<(String, String)> = form.to_vec();
    // `{...form, client_id, client_secret}` asal: client_id/client_secret
    // selalu menang dan selalu ada (undefined -> teks "undefined" di JS;
    // di sini nilai kosong bila registry absen).
    pairs.push((
        "client_id".to_string(),
        cfg.client_id.clone().unwrap_or_default(),
    ));
    pairs.push((
        "client_secret".to_string(),
        cfg.client_secret.clone().unwrap_or_default(),
    ));
    let body = pairs
        .iter()
        .map(|(k, v)| format!("{}={}", form_encode(k), form_encode(v)))
        .collect::<Vec<_>>()
        .join("&");
    let response = match proxy_options {
        Some(po) => {
            let mut headers = Headers::new();
            headers.set("Content-Type", "application/x-www-form-urlencoded");
            headers.set("Accept", "application/json");
            headers.set("DPoP", proof);
            let opts = ProxyAwareFetchOptions {
                method: Some("POST".to_string()),
                headers,
                body: Some(body.into_bytes()),
                ..Default::default()
            };
            // ponytail: ProxyAwareFetchOptions tidak membawa timeout_ms;
            // timeout 30s asal dipertahankan dengan membungkus future-nya.
            match tokio::time::timeout(
                std::time::Duration::from_millis(TOKEN_REQUEST_TIMEOUT_MS),
                proxy_aware_fetch(&token_url, &opts, Some(po)),
            )
            .await
            {
                Ok(result) => result
                    .map_err(|e| format!("google-ai-plan token request failed: {e}"))?,
                Err(_) => {
                    return Err(format!(
                        "google-ai-plan token request failed: timeout after {TOKEN_REQUEST_TIMEOUT_MS}ms"
                    ))
                }
            }
        }
        None => {
            let client = reqwest::Client::builder()
                .redirect(reqwest::redirect::Policy::none())
                .timeout(std::time::Duration::from_millis(TOKEN_REQUEST_TIMEOUT_MS))
                .build()
                .map_err(|e| format!("google-ai-plan token request setup failed: {e}"))?;
            client
                .post(&token_url)
                .header("Content-Type", "application/x-www-form-urlencoded")
                .header("Accept", "application/json")
                .header("DPoP", proof)
                .body(body)
                .send()
                .await
                .map_err(|e| format!("google-ai-plan token request failed: {e}"))?
        }
    };
    let status = response.status().as_u16();
    let date_header = response
        .headers()
        .get("date")
        .and_then(|v| v.to_str().ok())
        .map(str::to_string);
    let nonce = response
        .headers()
        .get("dpop-nonce")
        .and_then(|v| v.to_str().ok())
        .map(str::to_string);
    let server_time_s = parse_http_date_s(date_header.as_deref());
    let text = response.text().await.unwrap_or_default();
    let json: Option<JsonValue> = if text.trim().is_empty() {
        None
    } else {
        serde_json::from_str::<JsonValue>(&text).ok()
    };
    let str_field = |j: &Option<JsonValue>, key: &str| {
        j.as_ref()
            .and_then(|v| v.get(key))
            .and_then(JsonValue::as_str)
            .map(str::to_string)
    };
    let error = str_field(&json, "error");
    let error_description = str_field(&json, "error_description");
    Ok(PostTokenResult {
        ok: (200..300).contains(&(status as usize)),
        status,
        json,
        error,
        error_description,
        nonce,
        server_time_s,
    })
}

/// `isValidTokenResponse(json)` asal.
fn is_valid_token_response(json: Option<&JsonValue>) -> bool {
    let Some(json) = json else { return false };
    let has_token = json
        .get("access_token")
        .and_then(JsonValue::as_str)
        .map(|s| !s.is_empty())
        .unwrap_or(false);
    let expires_ok = json
        .get("expires_in")
        .and_then(JsonValue::as_f64)
        .map(|n| n > 0.0)
        .unwrap_or(false);
    has_token && expires_ok
}

/// Argumen `exchangeGoogleAiPlanCode({code, codeVerifier, redirectUri, key})`
/// asal. `key` adalah JWK privat placeholder (proof saat ini fail-closed).
pub struct ExchangeCodeInput<'a> {
    pub code: &'a str,
    pub code_verifier: &'a str,
    pub redirect_uri: &'a str,
    pub key: Option<&'a JsonValue>,
}

/// `exchangeGoogleAiPlanCode(...)` asal: proof ber-`jti` = SHA-256(code)
/// base64url (jti acak membakar code), tanpa nonce; code sekali pakai tidak
/// pernah di-retry. Kegagalan validasi token -> Err dengan teks asal
/// `Google sign-in failed ({status} {errorDescription || error || ...})`.
///
/// Proof ditandatangani lebih dulu; kegagalan signing JWK mengembalikan
/// Err sebelum jaringan disentuh.
pub async fn exchange_google_ai_plan_code(input: ExchangeCodeInput<'_>) -> Result<JsonValue, String> {
    let token_url = client_config()
        .token_url
        .ok_or_else(|| "google-ai-plan: tokenUrl tidak ada di registry".to_string())?;
    let jti = sha256_base64_url(input.code);
    let proof = sign_dpop_proof(
        input.key,
        &token_url,
        &jti,
        now_s(),
        None,
    )?;
    let form = vec![
        ("grant_type".to_string(), "authorization_code".to_string()),
        ("code".to_string(), input.code.to_string()),
        ("code_verifier".to_string(), input.code_verifier.to_string()),
        ("redirect_uri".to_string(), input.redirect_uri.to_string()),
    ];
    let result = post_token(&form, &proof, None).await?;
    if !result.ok || !is_valid_token_response(result.json.as_ref()) {
        let detail = result
            .error_description
            .as_deref()
            .or(result.error.as_deref())
            .unwrap_or("invalid token response");
        return Err(format!(
            "Google sign-in failed ({} {})",
            result.status, detail
        ));
    }
    Ok(result.json.unwrap_or(JsonValue::Null))
}

/// Baca string credential dengan key camelCase asal (truthy JS: string
/// non-kosong). Mirip `credential_str` di base executor, lokal di sini agar
/// file ini tidak bergantung pada tree executors.
fn cred_str<'a>(credentials: &'a JsonValue, key: &str) -> Option<&'a str> {
    credentials
        .get(key)
        .and_then(JsonValue::as_str)
        .filter(|s| !s.is_empty())
}

/// `refreshGoogleAiPlanToken(credentials, log)` asal — port 1:1.
///
/// Mengembalikan:
/// - `Ok(None)` bila tidak ada refresh token (asal: `null`) atau kegagalan
///   jaringan/endpoint non-dead-grant (asal: `null`, pemanggil memakai
///   kredensial lama).
/// - `Ok(Some(json!({"error": ...})))` untuk dead-grant / tanpa DPoP key
///   (asal: `{error: "invalid_grant"}` / `{error: "unrecoverable_refresh_error"}`).
/// - `Ok(Some({accessToken, refreshToken, expiresIn, providerSpecificData}))`
///   pada sukses (asal), termasuk retry nonce/clock persis asal.
///
/// Err proof (JWK invalid) ditangkap catch loop asal: di-log sebagai
/// `network error` (tanpa token/key material) lalu `None`.
pub async fn refresh_google_ai_plan_token(
    credentials: &JsonValue,
    proxy_options: Option<&ProxyOptions>,
) -> Result<Option<JsonValue>, String> {
    let Some(refresh_token) = cred_str(credentials, "refreshToken") else {
        return Ok(None);
    };
    let psd = credentials
        .get("providerSpecificData")
        .cloned()
        .filter(|v| v.is_object())
        .unwrap_or_else(|| JsonValue::Object(serde_json::Map::new()));
    if !is_dpop_private_jwk(psd.get("dpopJwk")) {
        tracing::warn!(target: "TOKEN_REFRESH", "google-ai-plan: connection has no DPoP key, sign in again");
        return Ok(Some(json!({ "error": "unrecoverable_refresh_error" })));
    }

    let token_url = client_config().token_url.clone();
    let dpop_key = psd.get("dpopJwk").cloned();
    let initial_nonce = psd
        .get("dpopNonce")
        .and_then(JsonValue::as_str)
        .filter(|s| !s.is_empty())
        .map(str::to_string);
    let refresh_token_owned = refresh_token.to_string();

    let old_token_for_key = refresh_token_owned.clone();
    let result = dedup_refresh(GOOGLE_AI_PLAN_PROVIDER, &old_token_for_key, || async move {
        let mut nonce: Option<String> = initial_nonce.clone();
        let mut nonce_retried = false;
        let mut clock_retried = false;
        let run = async {
            loop {
                let url = token_url
                    .clone()
                    .ok_or_else(|| "google-ai-plan: tokenUrl tidak ada di registry".to_string())?;
                let proof = sign_dpop_proof(
                    dpop_key.as_ref(),
                    &url,
                    &random_jti(),
                    now_s(),
                    nonce.as_deref(),
                )?;
                let form = vec![
                    ("grant_type".to_string(), "refresh_token".to_string()),
                    (
                        "refresh_token".to_string(),
                        refresh_token_owned.clone(),
                    ),
                ];
                let result = post_token(&form, &proof, proxy_options).await?;
                let next_nonce = result.nonce.clone().or_else(|| nonce.clone());

                if result.ok && is_valid_token_response(result.json.as_ref()) {
                    let tokens = result.json.clone().unwrap_or(JsonValue::Null);
                    let mut psd_out = serde_json::Map::new();
                    if let Some(n) = &next_nonce {
                        psd_out.insert(
                            "dpopNonce".to_string(),
                            JsonValue::String(n.clone()),
                        );
                    }
                    if let Some(scope) = tokens.get("scope").and_then(JsonValue::as_str) {
                        psd_out.insert(
                            "scope".to_string(),
                            JsonValue::String(scope.to_string()),
                        );
                    }
                    let refreshed: Option<JsonValue> = Some(json!({
                        "accessToken": tokens.get("access_token").cloned().unwrap_or(JsonValue::Null),
                        "refreshToken": tokens.get("refresh_token").cloned().filter(|v| !v.is_null()).unwrap_or_else(|| JsonValue::String(refresh_token_owned.clone())),
                        "expiresIn": tokens.get("expires_in").cloned().unwrap_or(JsonValue::Null),
                        "providerSpecificData": JsonValue::Object(psd_out),
                    }));
                    return Ok::<Option<JsonValue>, String>(refreshed);
                }
                if result.status == 400
                    && result.error.as_deref() == Some("use_dpop_nonce")
                    && result.nonce.is_some()
                    && result.nonce != nonce
                    && !nonce_retried
                {
                    nonce_retried = true;
                    nonce = result.nonce.clone();
                    continue;
                }
                if result.status == 400
                    && result.error.as_deref() == Some("invalid_dpop_proof")
                    && result.server_time_s.is_some()
                    && !clock_retried
                {
                    clock_retried = true;
                    let wall_s = std::time::SystemTime::now()
                        .duration_since(std::time::UNIX_EPOCH)
                        .map(|d| d.as_secs() as i64)
                        .unwrap_or(0);
                    set_clock_offset_s(result.server_time_s.unwrap() - wall_s);
                    continue;
                }
                if let Some(error) = &result.error {
                    if DEAD_GRANT_CODES.contains(&error.as_str()) {
                        tracing::warn!(target: "TOKEN_REFRESH", "google-ai-plan grant ended ({error}); sign in again");
                        return Ok(Some(json!({ "error": "invalid_grant" })));
                    }
                }
                tracing::error!(target: "TOKEN_REFRESH", "google-ai-plan refresh failed ({} {})", result.status, result.error.as_deref().unwrap_or(""));
                return Ok(None);
            }
        };
        match run.await {
            Ok(value) => Ok(value),
            Err(error) => {
                // catch asal: log error.message lalu return null. Pesan saat
                // ini adalah pesan fail-closed proof (tanpa token material).
                tracing::error!(target: "TOKEN_REFRESH", "google-ai-plan refresh network error: {error}");
                Ok(None)
            }
        }
    })
    .await;
    result
}

pub fn module_name() -> &'static str {
    "open-sse/services/googleAiPlanAuth.js"
}
