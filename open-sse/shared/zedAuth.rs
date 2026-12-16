//! Port dari 9router `open-sse/shared/zedAuth.js` (437 baris).
//!
//! Auth + katalog model aggregator hosted Zed (`cloud.zed.dev`): alih-alih
//! OAuth client_id/secret, client membuat keypair RSA ephemeral, mengirim
//! public key ke `zed.dev/native_app_signin`, lalu menerima access token
//! terenkripsi RSA pada callback lokal dan mendekripsinya lokal dengan
//! private key yang tidak pernah meninggalkan host.
//!
//! SECURITY / skema asal (`zedAuth.js:73-99`, `zedAuth.js:141-174`):
//! - `createZedNativeAuthData`: keypair RSA-2048 ephemeral; private key
//!   PKCS#1 PEM (masuk verifier `zed-rsa-pkcs1:<b64url>`), public key PKCS#1
//!   DER base64url-padded pada URL `native_app_signin`.
//! - `decryptZedAccessToken`: ciphertext base64url; RSA OAEP-SHA256 lebih
//!   dulu (`crypto.privateDecrypt` `{oaepHash:"sha256"}`), fallback PKCS#1
//!   v1.5 dengan penolakan output invalid-UTF8 / mengandung U+FFFD — padanan
//!   persis cek replacement-character asal (`zedAuth.js:163-168`): padding
//!   v1.5 tanpa integritas membuat dekripsi wrong-key bisa "sukses" sampah.
//! - Crate `rsa` 0.9 sudah ada di Cargo.toml (`std,pem,u64_digit,sha2`):
//!   `pem` mengaktifkan encoding PEM pkcs1/pkcs8 dan `sha2` mengaktifkan
//!   `Oaep<Sha256>`; modul crate `pkcs1`/`pkcs8` sendiri selalu di-re-export
//!   `rsa` 0.9, jadi tidak perlu feature terpisah untuk keduanya.
//! - Error values-free: pesan kegagalan tidak pernah memuat private key,
//!   ciphertext, atau token hasil dekripsi; jalur ini tidak menulis log.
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
#[derive(Clone)]
pub struct ZedNativeAuthData {
    pub auth_url: String,
    pub private_key_verifier: String,
    pub native_app_port: u64,
    pub system_id: String,
    pub public_key: String,
}

/// `Debug` manual: `private_key_verifier` memegang kunci privat dan
/// tidak boleh tercetak bila struct ini ter-log suatu hari.
impl std::fmt::Debug for ZedNativeAuthData {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ZedNativeAuthData")
            .field("auth_url", &self.auth_url)
            .field("private_key_verifier", &"<redacted>")
            .field("native_app_port", &self.native_app_port)
            .field("system_id", &self.system_id)
            .field("public_key", &self.public_key)
            .finish()
    }
}

/// RNG adapter for the `rsa` crate's `rand_core` (`CryptoRngCore`) over
/// `getrandom` — pola yang sama dengan `src/lib/oauth/providers/zed.rs`.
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
        getrandom::fill(dest).map_err(|_| {
            rand_core::Error::new(std::io::Error::new(
                std::io::ErrorKind::Other,
                "getrandom failed",
            ))
        })
    }
}

impl rand_core::CryptoRng for GetRandomRng {}

/// Percent-encoding `URLSearchParams` asal (`zedAuth.js:85-90`):
/// application/x-www-form-urlencoded — spasi jadi `+`, hanya
/// `[A-Za-z0-9 * - . _]` yang lolos tanpa encoding.
fn form_urlencode_component(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for &b in value.as_bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'*' | b'-' | b'.' | b'_' => {
                out.push(b as char)
            }
            b' ' => out.push('+'),
            _ => out.push_str(&format!("%{:02X}", b)),
        }
    }
    out
}

/// `Number(options.nativeAppPort || config.defaultNativeAppPort || 58443)`
/// asal (`zedAuth.js:80-82`): nilai falsy (0, "", absen) jatuh ke fallback
/// berikutnya; string numerik diterima seperti konversi `Number` JS.
fn json_truthy_port(value: Option<&JsonValue>) -> Option<u64> {
    match value {
        Some(JsonValue::Number(n)) => n
            .as_u64()
            .filter(|&p| p > 0)
            .or_else(|| n.as_f64().and_then(|f| if f > 0.0 { Some(f as u64) } else { None }))
            .filter(|&p| p > 0),
        Some(JsonValue::String(s)) if !s.is_empty() => {
            s.trim().parse::<u64>().ok().filter(|&p| p > 0)
        }
        _ => None,
    }
}

/// Decode base64url ciphertext ala `Buffer.from(value, "base64url")` asal
/// (`zedAuth.js:143`): varian padded/tanpa padding diterima.
fn b64url_decode_bytes(value: &str) -> Option<Vec<u8>> {
    let v = value.trim();
    if let Ok(bytes) = URL_SAFE_NO_PAD.decode(v) {
        return Some(bytes);
    }
    if let Ok(bytes) = URL_SAFE.decode(v) {
        return Some(bytes);
    }
    if let Ok(bytes) = B64_STANDARD.decode(v) {
        return Some(bytes);
    }
    let mut padded = v.replace('-', "+").replace('_', "/");
    while padded.len() % 4 != 0 {
        padded.push('=');
    }
    B64_STANDARD.decode(padded.as_bytes()).ok()
}

/// `createZedNativeAuthData(config, options)` asal (`zedAuth.js:73-99`):
/// keypair RSA-2048 baru — private key PKCS#1 PEM (hanya masuk verifier),
/// public key PKCS#1 DER base64url-padded pada URL signin. Default port
/// 58443; `systemId` dari options atau UUID v4 baru.
pub fn create_zed_native_auth_data(
    config: Option<&JsonValue>,
    options: Option<&JsonValue>,
) -> Result<ZedNativeAuthData, String> {
    use rsa::pkcs1::{EncodeRsaPrivateKey as _, EncodeRsaPublicKey as _};
    use rsa::pkcs8::der::Encode as _;

    // Pesan error tetap (values-free): tidak ada material kunci di pesan.
    const KEYGEN_FAIL: &str = "Failed to generate Zed RSA keypair";
    let mut rng = GetRandomRng;
    let private = rsa::RsaPrivateKey::new(&mut rng, 2048).map_err(|_| KEYGEN_FAIL.to_string())?;
    let public = rsa::RsaPublicKey::from(&private);
    let private_key_pem = private
        .to_pkcs1_pem(rsa::pkcs8::der::pem::LineEnding::LF)
        .map_err(|_| KEYGEN_FAIL.to_string())?
        .to_string();
    let public_der = public
        .to_pkcs1_der()
        .map_err(|_| KEYGEN_FAIL.to_string())?
        .as_bytes()
        .to_vec();
    let public_key = b64url_padded(&public_der);

    let native_app_port = json_truthy_port(
        options
            .and_then(|o| o.get("nativeAppPort").or_else(|| o.get("native_app_port"))),
    )
    .or_else(|| {
        json_truthy_port(
            config.and_then(|c| c.get("defaultNativeAppPort").or_else(|| c.get("default_native_app_port"))),
        )
    })
    .unwrap_or(58443);
    let system_id = options
        .and_then(|o| o.get("systemId").or_else(|| o.get("system_id")))
        .and_then(JsonValue::as_str)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .unwrap_or_else(|| uuid::Uuid::new_v4().to_string());

    let web_base = config
        .and_then(|c| c.get("webBaseUrl").or_else(|| c.get("web_base_url")))
        .and_then(JsonValue::as_str);
    let base = normalize_base_url(web_base, ZED_WEB_BASE_URL);
    let mut auth_url = format!(
        "{base}/native_app_signin?native_app_port={}&native_app_public_key={}",
        form_urlencode_component(&native_app_port.to_string()),
        form_urlencode_component(&public_key),
    );
    if !system_id.is_empty() {
        auth_url.push_str(&format!(
            "&system_id={}",
            form_urlencode_component(&system_id)
        ));
    }

    Ok(ZedNativeAuthData {
        auth_url,
        private_key_verifier: encode_zed_private_key_verifier(&private_key_pem),
        native_app_port,
        system_id,
        public_key,
    })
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

/// `decryptZedAccessToken(encryptedAccessToken, privateKeyVerifier)` asal
/// (`zedAuth.js:141-174`): RSA OAEP-SHA256 lebih dulu, fallback PKCS#1 v1.5.
///
/// SECURITY: verifier hilang ditolak lebih dulu dengan pesan asal persis
/// (kontrak pemanggil: "rejects a missing verifier"). Semua kegagalan
/// dekripsi memakai pesan tetap values-free — tidak ada private key,
/// ciphertext, atau token di pesan, dan tidak ada yang di-log.
pub fn decrypt_zed_access_token(
    encrypted_access_token: &str,
    private_key_verifier: Option<&str>,
) -> Result<String, String> {
    use rsa::pkcs1::DecodeRsaPrivateKey as _;
    use rsa::sha2::Sha256;
    use rsa::traits::PublicKeyParts as _;

    const FAIL: &str = "Failed to decrypt Zed access token: decryption failed";
    // Kontrak asal: verifier hilang/invalid ditolak sebelum decrypt apa pun.
    let private_key_pem = decode_zed_private_key_verifier(private_key_verifier)?;
    let encrypted =
        b64url_decode_bytes(encrypted_access_token).ok_or_else(|| FAIL.to_string())?;
    let private =
        rsa::RsaPrivateKey::from_pkcs1_pem(&private_key_pem).map_err(|_| FAIL.to_string())?;
    if encrypted.is_empty() || encrypted.len() != private.size() {
        return Err(FAIL.to_string());
    }
    match private.decrypt(rsa::Oaep::new::<Sha256>(), &encrypted) {
        // Jalur OAEP terverifikasi integritasnya; `.toString("utf8")` asal
        // bersifat lossy untuk byte non-UTF8 — cerminkan dengan lossy.
        Ok(bytes) => Ok(String::from_utf8_lossy(&bytes).into_owned()),
        Err(_) => match private.decrypt(rsa::Pkcs1v15Encrypt, &encrypted) {
            Ok(bytes) => {
                // PKCS#1 v1.5 tanpa integritas: dekripsi wrong-key bisa
                // "sukses" berisi sampah. Asal menolak teks mengandung
                // U+FFFD (`zedAuth.js:163-168`); strict UTF-8 di Rust
                // menolak sekaligus byte invalid yang di JS menjadi U+FFFD.
                match String::from_utf8(bytes) {
                    Ok(text) if !text.contains('\u{FFFD}') => Ok(text),
                    _ => Err(FAIL.to_string()),
                }
            }
            Err(_) => Err(FAIL.to_string()),
        },
    }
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

#[cfg(test)]
mod tests {
    use super::*;

    fn public_from_b64url_padded(public_key: &str) -> rsa::RsaPublicKey {
        use rsa::pkcs1::DecodeRsaPublicKey as _;
        let der = URL_SAFE.decode(public_key).expect("public key b64url-padded");
        rsa::RsaPublicKey::from_pkcs1_der(&der).expect("public key PKCS#1 DER")
    }

    /// Simulate zed.dev: encrypt a plaintext token against the flow's
    /// public key (upstream test helper, zed-native-auth.test.js:70-79).
    fn encrypt_for_callback(public: &rsa::RsaPublicKey, plaintext: &str, pkcs1v15: bool) -> String {
        use rsa::sha2::Sha256;
        let mut rng = GetRandomRng;
        let ct = if pkcs1v15 {
            public
                .encrypt(&mut rng, rsa::Pkcs1v15Encrypt, plaintext.as_bytes())
                .unwrap()
        } else {
            public
                .encrypt(&mut rng, rsa::Oaep::new::<Sha256>(), plaintext.as_bytes())
                .unwrap()
        };
        b64url(&ct)
    }

    #[test]
    fn create_zed_native_auth_data_shape_and_defaults() {
        let auth = create_zed_native_auth_data(None, None).unwrap();
        assert_eq!(auth.native_app_port, 58443);
        assert_eq!(auth.system_id.len(), 36); // UUID v4
        assert!(auth.auth_url.starts_with("https://zed.dev/native_app_signin?"));
        assert!(auth.auth_url.contains("native_app_port=58443"));
        assert!(auth
            .auth_url
            .contains(&form_urlencode_component(&auth.public_key)));
        assert!(auth.auth_url.contains(&format!("system_id={}", auth.system_id)));
        let pem = decode_zed_private_key_verifier(Some(&auth.private_key_verifier)).unwrap();
        assert!(pem.contains("-----BEGIN RSA PRIVATE KEY-----"));
        assert!(pem.contains("-----END RSA PRIVATE KEY-----"));
        let _ = public_from_b64url_padded(&auth.public_key);
    }

    #[test]
    fn create_zed_native_auth_data_explicit_port_and_system_id() {
        let auth = create_zed_native_auth_data(
            Some(&json!({ "defaultNativeAppPort": 1111 })),
            Some(&json!({ "nativeAppPort": 59999, "systemId": "sys-fixed-1" })),
        )
        .unwrap();
        assert_eq!(auth.native_app_port, 59999);
        assert_eq!(auth.system_id, "sys-fixed-1");
        assert!(auth.auth_url.contains("native_app_port=59999"));
        assert!(auth.auth_url.contains("system_id=sys-fixed-1"));

        // config.defaultNativeAppPort dipakai bila options absen (`||` asal).
        let auth = create_zed_native_auth_data(
            Some(&json!({ "defaultNativeAppPort": 2222 })),
            None,
        )
        .unwrap();
        assert_eq!(auth.native_app_port, 2222);
    }

    #[test]
    fn decrypt_round_trips_oaep_sha256_and_pkcs1v15() {
        // Token yang sama dengan test upstream (zed-native-auth.test.js:92).
        let token = "plaintext-token-abc";
        let auth = create_zed_native_auth_data(
            Some(&json!({})),
            Some(&json!({ "nativeAppPort": 1 })),
        )
        .unwrap();
        let public = public_from_b64url_padded(&auth.public_key);

        let enc_oaep = encrypt_for_callback(&public, token, false);
        assert_eq!(
            decrypt_zed_access_token(&enc_oaep, Some(&auth.private_key_verifier)).unwrap(),
            token
        );
        // Varian base64url padded juga diterima decoder asal.
        let ct = URL_SAFE_NO_PAD.decode(&enc_oaep).unwrap();
        let enc_padded = URL_SAFE.encode(&ct);
        assert_eq!(
            decrypt_zed_access_token(&enc_padded, Some(&auth.private_key_verifier)).unwrap(),
            token
        );

        let enc_pkcs1 = encrypt_for_callback(&public, token, true);
        assert_eq!(
            decrypt_zed_access_token(&enc_pkcs1, Some(&auth.private_key_verifier)).unwrap(),
            token
        );
    }

    #[test]
    fn decrypt_rejects_missing_verifier_wrong_key_and_garbage() {
        use rsa::pkcs1::EncodeRsaPrivateKey as _;
        let token = "plaintext-token-abc";
        let auth = create_zed_native_auth_data(
            Some(&json!({})),
            Some(&json!({ "nativeAppPort": 1 })),
        )
        .unwrap();
        let public = public_from_b64url_padded(&auth.public_key);
        let enc = encrypt_for_callback(&public, token, false);

        // Verifier hilang: kontrak asal, ditolak sebelum dekripsi apa pun.
        let err = decrypt_zed_access_token(&enc, None).unwrap_err();
        assert!(err.contains("private key verifier"));
        let err = decrypt_zed_access_token(&enc, Some("no-prefix")).unwrap_err();
        assert!(err.contains("private key verifier"));

        // Wrong key: gagal values-free (token & private key tidak di pesan).
        let mut rng = GetRandomRng;
        let other = rsa::RsaPrivateKey::new(&mut rng, 1024).unwrap();
        let other_pem = other
            .to_pkcs1_pem(rsa::pkcs8::der::pem::LineEnding::LF)
            .unwrap()
            .to_string();
        let other_verifier = encode_zed_private_key_verifier(&other_pem);
        let err = decrypt_zed_access_token(&enc, Some(&other_verifier)).unwrap_err();
        assert!(err.starts_with("Failed to decrypt Zed access token"));
        assert!(!err.contains(token));
        assert!(!err.contains("PRIVATE KEY"));
        assert!(!err.contains(&other_pem));

        assert!(decrypt_zed_access_token("!!!not-base64!!!", Some(&auth.private_key_verifier)).is_err());
        assert!(decrypt_zed_access_token("", Some(&auth.private_key_verifier)).is_err());
    }
}
