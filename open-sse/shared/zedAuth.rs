//! Port dari 9router `open-sse/shared/zedAuth.js` (437 baris).
//!
//! Auth + katalog model aggregator hosted Zed (`cloud.zed.dev`): alih-alih
//! OAuth client_id/secret, client membuat keypair RSA ephemeral, mengirim
//! public key ke `zed.dev/native_app_signin`, lalu menerima access token
//! terenkripsi RSA pada callback lokal dan mendekripsinya lokal dengan
//! private key yang tidak pernah meninggalkan host.
//!
//! SECURITY / ponytail (krypto `decryptZedAccessToken`):
//! - Primitif asal persis: RSA PKCS#1 v1.5 padding sebagai fallback setelah
//!   OAEP-SHA256 (`crypto.privateDecrypt` OAEP `{oaepHash:"sha256"}`, lalu
//!   `RSA_PKCS1_PADDING` dengan validasi printable-ASCII >= 16 char untuk
//!   menutup implicit-rejection OpenSSL).
//! - Cargo.toml TIDAK menyediakan crate RSA/OAEP (tidak ada `rsa`, `ring`
//!   sebagai dependensi langsung, `openssl`, `pkcs1`/`pkcs8`). Sesuai aturan
//!   batch (dependency baru dilarang), [`decrypt_zed_access_token`] fail-closed:
//!   selalu `Err("Failed to decrypt Zed access token: ...")` — TIDAK PERNAH
//!   plaintext fallback untuk ciphertext. Request path di `zed.rs` tidak
//!   memanggil fungsi ini (access token tersimpan sudah plaintext), jadi
//!   fail-closed hanya mematikan jalur login native baru sampai koordinator
//!   menambahkan crate RSA.
//! - Upgrade path: tambah crate `rsa` (+ `pkcs1`/`pkcs8` untuk parse PEM PKCS#1)
//!   di Cargo.toml oleh koordinator, lalu implementasikan OAEP-SHA256 +
//!   fallback PKCS#1 v1.5 + validasi regex yang sama di fungsi itu.
//!
//! `createZedNativeAuthData` juga fail-closed dengan alasan sama (generasi
//! keypair RSA-2048 butuh crate yang sama): mengembalikan `Err` jelas, bukan
//! keypair lemah/palsu. Login Zed lama (credentials tersimpan dengan
//! accessToken plaintext) tidak terpengaruh.
//!
//! ponytail (deklarasi lokal): file ini belum terdaftar di `src/main.rs`.
//! Dimuat lewat deklarasi lokal di tree-root executors
//! (`open-sse/executors/index.rs`: `#[path = "../shared/zedAuth.rs"] pub mod
//! open_sse_shared_zed_auth;`). Koordinator hoist ke `crate::` di main.rs saat
//! commit; setelah itu deklarasi lokal di index.rs dihapus.
//!
//! ponytail (jaringan): `fetchJson`/`fetchZedAuthenticatedUser`/
//! `fetchZedLlmToken`/`zedLlmFetch`/`resolveZedModels` memakai
//! `crate::open_sse_utils_proxy_fetch::proxy_aware_fetch` (sudah terdaftar di
//! crate root `src/main.rs`). Pola options final fondasi itu
//! (`ProxyAwareFetchOptions{method, headers, body}` + `Option<&ProxyOptions>`,
//! pola yang sama dengan vertex.rs) dipakai langsung; tidak ada `signal`
//! (abort) di API final — pemanggil membatalkan lewat futurenya sendiri.
//! Access token / LLM token tidak pernah masuk log.
//! Error jaringan mengikuti kontrak asal: `Error` dengan `status`+`body`
//! (`fetchJson`); di Rust berupa [`ZedAuthError`] yang membawa status/body.

#![allow(dead_code)]

use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};
use std::time::{SystemTime, UNIX_EPOCH};

use base64::engine::general_purpose::{STANDARD as B64_STANDARD, URL_SAFE, URL_SAFE_NO_PAD};
use base64::Engine;
use serde_json::{json, Map, Value as JsonValue};

use crate::open_sse_executors::base::Headers;
use crate::open_sse_utils_proxy_fetch::{
    proxy_aware_fetch, ProxyAwareFetchOptions, ProxyOptions,
};

/// `ZED_WEB_BASE_URL` (zedAuth.js).
pub const ZED_WEB_BASE_URL: &str = "https://zed.dev";
/// `ZED_CLOUD_BASE_URL` (zedAuth.js).
pub const ZED_CLOUD_BASE_URL: &str = "https://cloud.zed.dev";
/// `ZED_LLM_BASE_URL` (zedAuth.js).
pub const ZED_LLM_BASE_URL: &str = "https://cloud.zed.dev";

/// `ZED_HEADERS` (zedAuth.js) — kunci header persis asal.
pub mod ZED_HEADERS {
    pub const EXPIRED_TOKEN: &str = "x-zed-expired-token";
    pub const OUTDATED_TOKEN: &str = "x-zed-outdated-token";
    pub const CLIENT_SUPPORTS_STATUS: &str = "x-zed-client-supports-status-messages";
    pub const CLIENT_SUPPORTS_STREAM_ENDED: &str =
        "x-zed-client-supports-stream-ended-request-completion-status";
    pub const SERVER_SUPPORTS_STATUS: &str = "x-zed-server-supports-status-messages";
    pub const CLIENT_SUPPORTS_XAI: &str = "x-zed-client-supports-x-ai";
    pub const SYSTEM_ID: &str = "x-zed-system-id";
}

const PRIVATE_KEY_PREFIX: &str = "zed-rsa-pkcs1:";
const LLM_TOKEN_TTL_MS: i64 = 50 * 60 * 1000;
const MODEL_CACHE_TTL_MS: i64 = 60 * 60 * 1000;

/// Error jaringan `fetchJson` asal (`Error` + `.status` + `.body`).
#[derive(Debug, Clone)]
pub struct ZedAuthError {
    pub message: String,
    pub status: Option<u16>,
    pub body: Option<JsonValue>,
}

impl ZedAuthError {
    fn new(message: impl Into<String>) -> Self {
        ZedAuthError { message: message.into(), status: None, body: None }
    }
    fn with_status(message: impl Into<String>, status: u16, body: Option<JsonValue>) -> Self {
        ZedAuthError { message: message.into(), status: Some(status), body }
    }
}

impl std::fmt::Display for ZedAuthError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.message)
    }
}

impl std::error::Error for ZedAuthError {}

/// `b64url(value)` asal: Buffer -> base64url tanpa padding.
fn b64url(value: &[u8]) -> String {
    URL_SAFE_NO_PAD.encode(value)
}

/// `b64urlPadded(buf)` asal: base64 standar dengan `+`/`/` diganti `-`/`_`
/// (padding dipertahankan).
fn b64url_padded(buf: &[u8]) -> String {
    B64_STANDARD
        .encode(buf)
        .replace('+', "-")
        .replace('/', "_")
}

/// `fromB64url(value)` asal: base64url -> utf8 (invalid utf8 -> replacement,
/// mengikuti `Buffer.toString("utf8")`).
fn from_b64url(value: &str) -> String {
    match URL_SAFE_NO_PAD.decode(value).or_else(|_| URL_SAFE.decode(value)) {
        Ok(bytes) => String::from_utf8_lossy(&bytes).into_owned(),
        Err(_) => String::new(),
    }
}

/// `normalizeBaseUrl(baseUrl, fallback)` asal: strip trailing `/` (semua).
fn normalize_base_url(base_url: Option<&str>, fallback: &str) -> String {
    let raw = base_url.filter(|s| !s.is_empty()).unwrap_or(fallback);
    raw.trim_end_matches('/').to_string()
}

/// `zedUrl(config, key, path, fallbackBase)` asal.
fn zed_url(config: Option<&JsonValue>, key: &str, path: &str, fallback_base: &str) -> String {
    let base = normalize_base_url(
        config.and_then(|c| c.get(key)).and_then(JsonValue::as_str),
        fallback_base,
    );
    format!("{base}{path}")
}

fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

/// `encodeZedPrivateKeyVerifier(privateKeyPem)` — PEM private key menjadi
/// verifier opaque (mengalir lewat slot OAuth codeVerifier).
pub fn encode_zed_private_key_verifier(private_key_pem: &str) -> String {
    format!("{PRIVATE_KEY_PREFIX}{}", b64url(private_key_pem.as_bytes()))
}

/// `decodeZedPrivateKeyVerifier(verifier)` — kebalikan encode di atas.
pub fn decode_zed_private_key_verifier(verifier: Option<&str>) -> Result<String, String> {
    let value = verifier.unwrap_or("");
    let Some(rest) = value.strip_prefix(PRIVATE_KEY_PREFIX) else {
        return Err("Missing Zed private key verifier; restart the login flow".to_string());
    };
    Ok(from_b64url(rest))
}

/// Hasil `createZedNativeAuthData` asal.
#[derive(Debug, Clone)]
pub struct ZedNativeAuthData {
    pub auth_url: String,
    pub private_key_verifier: String,
    pub native_app_port: u64,
    pub system_id: String,
    pub public_key: String,
}

/// `createZedNativeAuthData(config, options)` — fail-closed: generasi RSA-2048
/// butuh crate `rsa` yang tidak ada di Cargo.toml (lihat header modul).
/// ponytail: kembalikan `Err` jelas; jangan pernah keypair palsu/lemah.
pub fn create_zed_native_auth_data(
    _config: Option<&JsonValue>,
    _options: Option<&JsonValue>,
) -> Result<ZedNativeAuthData, String> {
    Err(
        "Zed RSA keypair generation unavailable: no RSA crate in Cargo.toml \
         (decrypt/generate fail-closed; coordinator must add the `rsa` crate)"
            .to_string(),
    )
}

/// Hasil `parseZedCallbackPayload` asal.
#[derive(Debug, Clone, PartialEq)]
pub struct ZedCallbackPayload {
    pub user_id: String,
    pub encrypted_access_token: String,
}

/// Decode percent-encoding ala `URLSearchParams` (`+` = spasi). Input yang
/// tidak valid dikembalikan apa adanya mengikuti URL parser lenient Node.
fn percent_decode(value: &str) -> String {
    let bytes = value.as_bytes();
    let mut out: Vec<u8> = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'+' => {
                out.push(b' ');
                i += 1;
            }
            b'%' if i + 2 < bytes.len() => {
                let hex = std::str::from_utf8(&bytes[i + 1..i + 3]).unwrap_or("");
                match u8::from_str_radix(hex, 16) {
                    Ok(b) => {
                        out.push(b);
                        i += 3;
                    }
                    Err(_) => {
                        out.push(bytes[i]);
                        i += 1;
                    }
                }
            }
            b => {
                out.push(b);
                i += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// `new URL(raw).searchParams` asal untuk query string mentah: pasangan
/// `k=v` dipisah `&`, key duplikat terakhir menang (object assignment asal).
fn parse_query_string(query: &str) -> Vec<(String, String)> {
    let mut pairs: Vec<(String, String)> = Vec::new();
    for part in query.split('&') {
        if part.is_empty() {
            continue;
        }
        let (k, v) = match part.split_once('=') {
            Some((k, v)) => (k, v),
            None => (part, ""),
        };
        let key = percent_decode(k);
        let val = percent_decode(v);
        if let Some(existing) = pairs.iter_mut().find(|(ek, _)| *ek == key) {
            existing.1 = val;
        } else {
            pairs.push((key, val));
        }
    }
    pairs
}

/// `parseZedCallbackPayload(input)` — terima URL callback penuh, JSON,
/// pathname+query (`/?user_id=..&access_token=..`), bare query, atau query
/// telanjang. Kegagalan bentuk apa pun -> `Err` persis pesan asal (pemanggil
/// asal mengandalkan throw untuk menolak callback liar).
pub fn parse_zed_callback_payload(input: Option<&str>) -> Result<ZedCallbackPayload, String> {
    let raw = input.unwrap_or("").trim();
    if raw.is_empty() {
        return Err("Missing Zed callback URL".to_string());
    }

    let mut data: Map<String, JsonValue> = Map::new();
    match serde_json::from_str::<JsonValue>(raw) {
        Ok(parsed) => {
            if let Some(obj) = parsed.as_object() {
                data = obj.clone();
            }
        }
        Err(_) => {
            // `new URL(raw)` sukses hanya untuk URL absolut; selain itu asal
            // jatuh ke cabang query lokal. URL absolut invalid total
            // (mis. berskema tapi tak terparse) tetap berakhir di query lokal
            // dengan hasil yang sama: hanya query yang dibaca.
            let query: &str = match raw.find('?') {
                Some(idx) => &raw[idx + 1..],
                None => raw.strip_prefix('?').unwrap_or(raw),
            };
            for (k, v) in parse_query_string(query) {
                data.insert(k, JsonValue::String(v));
            }
        }
    }

    let truthy_str = |key: &str| -> Option<String> {
        data.get(key).and_then(|v| match v {
            JsonValue::String(s) if !s.is_empty() => Some(s.clone()),
            JsonValue::Number(n) => Some(n.to_string()),
            _ => None,
        })
    };
    let user_id = truthy_str("user_id").or_else(|| truthy_str("userId"));
    let encrypted = truthy_str("access_token")
        .or_else(|| truthy_str("accessToken"))
        .or_else(|| truthy_str("token"));
    match (user_id, encrypted) {
        (Some(user_id), Some(encrypted_access_token)) => {
            Ok(ZedCallbackPayload { user_id, encrypted_access_token })
        }
        _ => Err("Zed callback must include user_id and access_token".to_string()),
    }
}

/// `decryptZedAccessToken(encryptedAccessToken, privateKeyVerifier)` — RSA
/// OAEP-SHA256, fallback PKCS#1 v1.5 (validasi printable >= 16 char).
///
/// SECURITY: fail-closed. Tidak ada crate RSA di Cargo.toml, jadi fungsi ini
/// SELALU `Err` dan tidak pernah mengembalikan ciphertext/plaintext palsu.
/// Verifier yang hilang tetap ditolak lebih dulu dengan pesan asal persis
/// (kontrak pemanggil: "rejects a missing verifier"; lihat header modul).
pub fn decrypt_zed_access_token(
    _encrypted_access_token: &str,
    private_key_verifier: Option<&str>,
) -> Result<String, String> {
    // Kontrak asal: verifier hilang/invalid ditolak sebelum decrypt apa pun.
    let _private_key_pem = decode_zed_private_key_verifier(private_key_verifier)?;
    Err(
        "Failed to decrypt Zed access token: RSA decryption unavailable \
         (no RSA crate in Cargo.toml; fail-closed, coordinator must add the `rsa` crate)"
            .to_string(),
    )
}

/// `buildZedUserAuthHeader(credentials)` — header `Authorization` bentuk
/// `<userId> <accessToken>` asal (bukan Bearer).
pub fn build_zed_user_auth_header(credentials: &JsonValue) -> Result<String, String> {
    let psd = credentials.get("providerSpecificData");
    let user_id = psd
        .and_then(|d| d.get("userId"))
        .and_then(JsonValue::as_str)
        .filter(|s| !s.is_empty())
        .or_else(|| credentials.get("userId").and_then(JsonValue::as_str).filter(|s| !s.is_empty()));
    let access_token = credentials
        .get("accessToken")
        .and_then(JsonValue::as_str)
        .filter(|s| !s.is_empty())
        .or_else(|| credentials.get("apiKey").and_then(JsonValue::as_str).filter(|s| !s.is_empty()));
    match (user_id, access_token) {
        (Some(u), Some(t)) => Ok(format!("{u} {t}")),
        _ => Err("Zed credential is missing userId or accessToken".to_string()),
    }
}

/// `getSystemId(credentials)` asal (privat di JS).
fn get_system_id(credentials: &JsonValue) -> String {
    credentials
        .get("providerSpecificData")
        .and_then(|d| d.get("systemId"))
        .and_then(JsonValue::as_str)
        .filter(|s| !s.is_empty())
        .or_else(|| credentials.get("systemId").and_then(JsonValue::as_str).filter(|s| !s.is_empty()))
        .unwrap_or("")
        .to_string()
}

/// Opsi jaringan zedAuth asal (`{config, signal, proxyOptions, forceRefresh,
/// organizationId}`); `signal` tidak dibawa (API final proxy_fetch tanpa
/// abort signal — lihat header modul).
#[derive(Debug, Clone, Default)]
pub struct ZedFetchOptions {
    pub config: Option<JsonValue>,
    pub proxy_options: Option<JsonValue>,
    pub force_refresh: bool,
    pub organization_id: Option<String>,
}

impl ZedFetchOptions {
    fn proxy(&self) -> Option<ProxyOptions> {
        self.proxy_options.as_ref().map(|v| ProxyOptions::from_json(Some(v)))
    }
}

/// `fetchJson(url, options, proxyOptions)` asal via `proxy_aware_fetch`.
/// Adaptor tipis file ini: `ProxyAwareFetchOptions` final fondasi hanya
/// membawa `{method, headers, body}` — seluruh yang dibutuhkan asal.
async fn fetch_json(
    url: &str,
    options: &ProxyAwareFetchOptions,
    proxy_options: Option<&ProxyOptions>,
) -> Result<JsonValue, ZedAuthError> {
    let res = proxy_aware_fetch(url, options, proxy_options)
        .await
        .map_err(ZedAuthError::new)?;
    let status = res.status().as_u16();
    let text = res.text().await.unwrap_or_default();
    let data: Option<JsonValue> = if text.is_empty() {
        None
    } else {
        Some(serde_json::from_str::<JsonValue>(&text).unwrap_or_else(|_| json!({ "raw": text })))
    };
    if !(200..300).contains(&status) {
        let message = data
            .as_ref()
            .and_then(|d| d.get("message"))
            .and_then(JsonValue::as_str)
            .map(str::to_string)
            .or_else(|| {
                data.as_ref()
                    .and_then(|d| d.get("error"))
                    .and_then(|e| match e.get("message") {
                        Some(m) => m.as_str().map(str::to_string),
                        None => match e.as_str() {
                            Some(s) => Some(s.to_string()),
                            None => None,
                        },
                    })
            })
            .or_else(|| {
                data.as_ref()
                    .and_then(|d| d.get("error"))
                    .and_then(|e| e.as_str())
                    .map(str::to_string)
            })
            .unwrap_or_else(|| {
                if text.is_empty() {
                    format!("HTTP {status}")
                } else {
                    text.clone()
                }
            });
        return Err(ZedAuthError::with_status(message, status, data));
    }
    Ok(data.unwrap_or(JsonValue::Null))
}

/// `fetchZedAuthenticatedUser(credentials, options)` asal.
pub async fn fetch_zed_authenticated_user(
    credentials: &JsonValue,
    options: &ZedFetchOptions,
) -> Result<JsonValue, ZedAuthError> {
    let headers = {
        let mut h = Headers::new();
        h.set("Accept", "application/json");
        h.set("Authorization", &build_zed_user_auth_header(credentials).map_err(ZedAuthError::new)?);
        let system_id = get_system_id(credentials);
        if !system_id.is_empty() {
            h.set(ZED_HEADERS::SYSTEM_ID, &system_id);
        }
        h
    };
    let url = zed_url(options.config.as_ref(), "cloudBaseUrl", "/client/users/me", ZED_CLOUD_BASE_URL);
    let fetch_options = ProxyAwareFetchOptions {
        method: Some("GET".to_string()),
        headers,
        ..Default::default()
    };
    let proxy = options.proxy();
    fetch_json(&url, &fetch_options, proxy.as_ref()).await
}

/// `normalizeOrganizationId(value)` asal (privat di JS).
fn normalize_organization_id(value: Option<&JsonValue>) -> String {
    match value {
        None | Some(JsonValue::Null) => String::new(),
        Some(JsonValue::String(s)) => s.clone(),
        Some(JsonValue::Array(arr)) => match arr.first().and_then(JsonValue::as_str) {
            Some(s) => s.to_string(),
            None => String::new(),
        },
        Some(JsonValue::Object(obj)) => match obj.get("id").and_then(JsonValue::as_str) {
            Some(s) => s.to_string(),
            None => String::new(),
        },
        Some(JsonValue::Bool(false)) => String::new(),
        Some(other) => other.to_string(),
    }
}

/// `resolveZedOrganizationId(credentials, userInfo)` — precedence persis asal:
/// `providerSpecificData.organizationId || .defaultOrganizationId`, lalu
/// `userInfo.default_organization_id || .defaultOrganizationId`, lalu
/// organisasi `is_personal` pertama (atau organisasi pertama).
pub fn resolve_zed_organization_id(
    credentials: &JsonValue,
    user_info: Option<&JsonValue>,
) -> String {
    let psd = credentials.get("providerSpecificData");
    let explicit = normalize_organization_id(
        psd.and_then(|d| d.get("organizationId").or_else(|| d.get("defaultOrganizationId"))),
    );
    if !explicit.is_empty() {
        return explicit;
    }
    let from_user = normalize_organization_id(
        user_info.and_then(|u| u.get("default_organization_id").or_else(|| u.get("defaultOrganizationId"))),
    );
    if !from_user.is_empty() {
        return from_user;
    }
    let orgs = user_info
        .and_then(|u| u.get("organizations"))
        .and_then(JsonValue::as_array);
    let org = orgs
        .and_then(|arr| arr.iter().find(|item| item.get("is_personal").and_then(JsonValue::as_bool) == Some(true)).or_else(|| arr.first()));
    normalize_organization_id(org.and_then(|o| o.get("id")))
}

/// `zedUserCacheKey(credentials, organizationId)` asal. Token hanya 16 char
/// terakhir sebagai kunci memori — tidak pernah di-log.
fn zed_user_cache_key(credentials: &JsonValue, organization_id: &str) -> String {
    let psd = credentials.get("providerSpecificData");
    let user_id = psd
        .and_then(|d| d.get("userId"))
        .and_then(JsonValue::as_str)
        .filter(|s| !s.is_empty())
        .or_else(|| credentials.get("userId").and_then(JsonValue::as_str).filter(|s| !s.is_empty()))
        .unwrap_or("unknown");
    let token = credentials
        .get("accessToken")
        .and_then(JsonValue::as_str)
        .filter(|s| !s.is_empty())
        .or_else(|| credentials.get("apiKey").and_then(JsonValue::as_str).filter(|s| !s.is_empty()))
        .unwrap_or("");
    let tail: String = token.chars().rev().take(16).collect::<String>().chars().rev().collect();
    format!("{user_id}:{}:{tail}", if organization_id.is_empty() { "default" } else { organization_id })
}

/// `zedModelCacheKey(credentials)` asal (16 char terakhir token; tak pernah di-log).
fn zed_model_cache_key(credentials: &JsonValue) -> String {
    let psd = credentials.get("providerSpecificData");
    let org = psd
        .and_then(|d| d.get("organizationId").or_else(|| d.get("defaultOrganizationId")))
        .and_then(JsonValue::as_str)
        .filter(|s| !s.is_empty())
        .unwrap_or("default");
    let user_id = psd.and_then(|d| d.get("userId")).and_then(JsonValue::as_str).filter(|s| !s.is_empty()).unwrap_or("unknown");
    let token = credentials
        .get("accessToken")
        .and_then(JsonValue::as_str)
        .filter(|s| !s.is_empty())
        .or_else(|| credentials.get("apiKey").and_then(JsonValue::as_str).filter(|s| !s.is_empty()))
        .unwrap_or("");
    let tail: String = token.chars().rev().take(16).collect::<String>().chars().rev().collect();
    format!("{user_id}:{org}:{tail}")
}

struct LlmTokenCacheEntry {
    token: String,
    expires_at_ms: i64,
}

fn llm_token_cache() -> &'static Mutex<HashMap<String, LlmTokenCacheEntry>> {
    static CACHE: OnceLock<Mutex<HashMap<String, LlmTokenCacheEntry>>> = OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(HashMap::new()))
}

struct ModelCacheEntry {
    expires_at_ms: i64,
    models: Vec<JsonValue>,
    raw_models: Vec<JsonValue>,
    raw_by_id: HashMap<String, JsonValue>,
    default_model: String,
    default_fast_model: String,
    recommended_models: Vec<String>,
}

fn model_cache() -> &'static Mutex<HashMap<String, ModelCacheEntry>> {
    static CACHE: OnceLock<Mutex<HashMap<String, ModelCacheEntry>>> = OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(HashMap::new()))
}

/// `fetchZedLlmToken(credentials, options)` asal: tukar access token
/// long-lived menjadi LLM bearer token berumur 50 menit (cache in-memory).
pub async fn fetch_zed_llm_token(
    credentials: &JsonValue,
    options: &ZedFetchOptions,
) -> Result<String, ZedAuthError> {
    let mut organization_id = options
        .organization_id
        .clone()
        .unwrap_or_else(|| resolve_zed_organization_id(credentials, None));
    if organization_id.is_empty() {
        let user_info = fetch_zed_authenticated_user(credentials, options).await?;
        organization_id = resolve_zed_organization_id(credentials, Some(&user_info));
    }
    if organization_id.is_empty() {
        return Err(ZedAuthError::new("No Zed organization selected"));
    }

    let cache_key = zed_user_cache_key(credentials, &organization_id);
    if !options.force_refresh {
        if let Ok(guard) = llm_token_cache().lock() {
            if let Some(cached) = guard.get(&cache_key) {
                if cached.expires_at_ms > now_ms() {
                    return Ok(cached.token.clone());
                }
            }
        }
    }

    let headers = {
        let mut h = Headers::new();
        h.set("Content-Type", "application/json");
        h.set("Accept", "application/json");
        h.set("Authorization", &build_zed_user_auth_header(credentials).map_err(ZedAuthError::new)?);
        let system_id = get_system_id(credentials);
        if !system_id.is_empty() {
            h.set(ZED_HEADERS::SYSTEM_ID, &system_id);
        }
        h
    };
    let url = zed_url(options.config.as_ref(), "cloudBaseUrl", "/client/llm_tokens", ZED_CLOUD_BASE_URL);
    let fetch_options = ProxyAwareFetchOptions {
        method: Some("POST".to_string()),
        headers,
        body: Some(json!({ "organization_id": organization_id }).to_string().into_bytes()),
        ..Default::default()
    };
    let proxy = options.proxy();
    let data = fetch_json(&url, &fetch_options, proxy.as_ref()).await?;
    let token = match data.get("token") {
        Some(JsonValue::String(s)) if !s.is_empty() => Some(s.clone()),
        Some(JsonValue::Array(arr)) => arr.first().and_then(JsonValue::as_str).map(str::to_string),
        Some(JsonValue::Object(obj)) => obj.get("value").and_then(JsonValue::as_str).map(str::to_string),
        _ => None,
    };
    let Some(token) = token else {
        return Err(ZedAuthError::new("Zed did not return an LLM token"));
    };
    if let Ok(mut guard) = llm_token_cache().lock() {
        guard.insert(
            cache_key,
            LlmTokenCacheEntry { token: token.clone(), expires_at_ms: now_ms() + LLM_TOKEN_TTL_MS },
        );
    }
    Ok(token)
}

/// `shouldRefreshZedLlmToken(response)` asal: 401 atau header expired/outdated.
pub fn should_refresh_zed_llm_token(status: u16, headers: &reqwest::header::HeaderMap) -> bool {
    status == 401
        || headers.contains_key(ZED_HEADERS::EXPIRED_TOKEN)
        || headers.contains_key(ZED_HEADERS::OUTDATED_TOKEN)
}

/// `zedLlmFetch(credentials, path, options)` asal: fetch dengan LLM bearer
/// token; header expired/outdated/401 memicu satu retry dengan token segar.
pub async fn zed_llm_fetch(
    credentials: &JsonValue,
    path: &str,
    options: &ZedFetchOptions,
    fetch_options: &ProxyAwareFetchOptions,
) -> Result<reqwest::Response, ZedAuthError> {
    let url = zed_url(options.config.as_ref(), "llmBaseUrl", path, ZED_LLM_BASE_URL);

    async fn build_request(
        credentials: &JsonValue,
        url: &str,
        options: &ZedFetchOptions,
        fetch_options: &ProxyAwareFetchOptions,
        force_refresh: bool,
    ) -> Result<reqwest::Response, ZedAuthError> {
        let mut opts = options.clone();
        opts.force_refresh = force_refresh;
        let token = fetch_zed_llm_token(credentials, &opts).await?;
        let mut headers = fetch_options.headers.clone();
        headers.set("Authorization", &format!("Bearer {token}"));
        let request_options = ProxyAwareFetchOptions { headers, ..fetch_options.clone() };
        let proxy = opts.proxy();
        proxy_aware_fetch(url, &request_options, proxy.as_ref())
            .await
            .map_err(ZedAuthError::new)
    }

    let response = build_request(credentials, &url, options, fetch_options, false).await?;
    if should_refresh_zed_llm_token(response.status().as_u16(), response.headers()) {
        let retry = build_request(credentials, &url, options, fetch_options, true).await?;
        return Ok(retry);
    }
    Ok(response)
}

/// `normalizeZedModelId(id)` asal (privat di JS).
fn normalize_zed_model_id(id: Option<&JsonValue>) -> String {
    match id {
        None | Some(JsonValue::Null) => String::new(),
        Some(JsonValue::String(s)) => s.clone(),
        Some(JsonValue::Array(arr)) => arr.first().and_then(JsonValue::as_str).unwrap_or("").to_string(),
        Some(JsonValue::Object(obj)) => obj.get("id").and_then(JsonValue::as_str).unwrap_or("").to_string(),
        Some(other) => other.to_string(),
    }
}

fn js_truthy_str<'a>(v: Option<&'a JsonValue>) -> Option<&'a str> {
    v.and_then(JsonValue::as_str).filter(|s| !s.is_empty())
}

/// `mapZedModel(model)` asal: satu entri katalog mentah -> bentuk ringkas.
pub fn map_zed_model(model: &JsonValue) -> Option<JsonValue> {
    let id = normalize_zed_model_id(model.get("id"));
    if id.is_empty() {
        return None;
    }
    let first_str = |keys: &[&str]| keys.iter().find_map(|k| js_truthy_str(model.get(*k))).map(str::to_string);
    let flag = |key: &str| model.get(key).and_then(JsonValue::as_bool).unwrap_or(false);
    let pick = |snake: &str, camel: &str| -> JsonValue {
        model
            .get(snake)
            .cloned()
            .or_else(|| model.get(camel).cloned())
            .unwrap_or(JsonValue::Null)
    };
    let mut supported_effort = model
        .get("supported_effort_levels")
        .cloned()
        .or_else(|| model.get("supportedEffortLevels").cloned())
        .unwrap_or_else(|| JsonValue::Array(Vec::new()));
    if !supported_effort.is_array() {
        supported_effort = JsonValue::Array(Vec::new());
    }
    Some(json!({
        "id": id,
        "name": first_str(&["display_name", "displayName"]).unwrap_or_else(|| id.clone()),
        "provider": model.get("provider").cloned().unwrap_or(JsonValue::Null),
        "isLatest": flag("is_latest"),
        "contextLength": pick("max_token_count", "maxTokenCount"),
        "contextLengthInMaxMode": pick("max_token_count_in_max_mode", "maxTokenCountInMaxMode"),
        "maxOutputTokens": pick("max_output_tokens", "maxOutputTokens"),
        "supportsTools": flag("supports_tools"),
        "supportsImages": flag("supports_images"),
        "supportsThinking": flag("supports_thinking"),
        "supportsDisablingThinking": flag("supports_disabling_thinking"),
        "supportsFastMode": flag("supports_fast_mode"),
        "supportsServerSideCompaction": flag("supports_server_side_compaction"),
        "supportedEffortLevels": supported_effort,
        "supportsStreamingTools": flag("supports_streaming_tools"),
        "supportsParallelToolCalls": flag("supports_parallel_tool_calls"),
        "isDisabled": flag("is_disabled"),
        "disabledReason": model.get("disabled_reason").cloned().unwrap_or(JsonValue::Null),
    }))
}

/// Hasil `resolveZedModels` asal. `raw_by_id` adalah padanan `Map` JS.
#[derive(Debug, Clone)]
pub struct ZedModelsCatalog {
    pub expires_at_ms: i64,
    pub models: Vec<JsonValue>,
    pub raw_models: Vec<JsonValue>,
    pub raw_by_id: HashMap<String, JsonValue>,
    pub default_model: String,
    pub default_fast_model: String,
    pub recommended_models: Vec<String>,
}

impl ZedModelsCatalog {
    fn from_entry(entry: &ModelCacheEntry) -> Self {
        ZedModelsCatalog {
            expires_at_ms: entry.expires_at_ms,
            models: entry.models.clone(),
            raw_models: entry.raw_models.clone(),
            raw_by_id: entry.raw_by_id.clone(),
            default_model: entry.default_model.clone(),
            default_fast_model: entry.default_fast_model.clone(),
            recommended_models: entry.recommended_models.clone(),
        }
    }
}

/// `resolveZedModels(credentials, options)` asal: katalog live (cache 1 jam),
/// tidak pernah hardcoded. Tanpa inflight-dedup (proxy_fetch/reqwest tidak
/// punya padanan promise bersama yang murah; cache TTL yang sama dipertahankan).
pub async fn resolve_zed_models(
    credentials: &JsonValue,
    options: &ZedFetchOptions,
) -> Result<Option<ZedModelsCatalog>, ZedAuthError> {
    let has_token = credentials
        .get("accessToken")
        .and_then(JsonValue::as_str)
        .is_some_and(|s| !s.is_empty());
    if !has_token {
        return Ok(None);
    }
    let key = zed_model_cache_key(credentials);
    if !options.force_refresh {
        if let Ok(guard) = model_cache().lock() {
            if let Some(cached) = guard.get(&key) {
                if cached.expires_at_ms > now_ms() {
                    return Ok(Some(ZedModelsCatalog::from_entry(cached)));
                }
            }
        }
    }

    let mut headers = Headers::new();
    headers.set("Accept", "application/json");
    headers.set(ZED_HEADERS::CLIENT_SUPPORTS_XAI, "true");
    let fetch_options = ProxyAwareFetchOptions {
        method: Some("GET".to_string()),
        headers,
        ..Default::default()
    };
    let response = zed_llm_fetch(credentials, "/models", options, &fetch_options).await?;
    if !response.status().is_success() {
        let status = response.status().as_u16();
        let text = response.text().await.unwrap_or_default();
        return Err(ZedAuthError::new(format!("Zed models failed: {status} {text}")));
    }
    let data: JsonValue = response.json().await.map_err(|e| ZedAuthError::new(e.to_string()))?;
    let raw_models: Vec<JsonValue> = data
        .get("models")
        .and_then(JsonValue::as_array)
        .cloned()
        .unwrap_or_default();
    let models: Vec<JsonValue> = raw_models
        .iter()
        .filter_map(map_zed_model)
        .filter(|m| m.get("isDisabled").and_then(JsonValue::as_bool) != Some(true))
        .collect();
    let mut raw_by_id: HashMap<String, JsonValue> = HashMap::new();
    for raw in &raw_models {
        let id = normalize_zed_model_id(raw.get("id"));
        if !id.is_empty() {
            raw_by_id.insert(id, raw.clone());
        }
    }
    let entry = ModelCacheEntry {
        expires_at_ms: now_ms() + MODEL_CACHE_TTL_MS,
        models,
        raw_models,
        raw_by_id,
        default_model: normalize_zed_model_id(
            data.get("default_model").or_else(|| data.get("defaultModel")),
        ),
        default_fast_model: normalize_zed_model_id(
            data.get("default_fast_model").or_else(|| data.get("defaultFastModel")),
        ),
        recommended_models: (data
            .get("recommended_models")
            .or_else(|| data.get("recommendedModels")))
        .and_then(JsonValue::as_array)
        .map(|arr| arr.iter().map(|v| normalize_zed_model_id(Some(v))).filter(|s| !s.is_empty()).collect())
        .unwrap_or_default(),
    };
    let catalog = ZedModelsCatalog::from_entry(&entry);
    if let Ok(mut guard) = model_cache().lock() {
        guard.insert(key, entry);
    }
    Ok(Some(catalog))
}

/// `clearZedCaches()` asal.
pub fn clear_zed_caches() {
    if let Ok(mut guard) = llm_token_cache().lock() {
        guard.clear();
    }
    if let Ok(mut guard) = model_cache().lock() {
        guard.clear();
    }
}

pub fn module_name() -> &'static str {
    "open-sse/shared/zedAuth.js"
}
