//! port dari 9router `open-sse/utils/cursorSession.js` — 1:1.
//!
//! ponytail (jujur, jangan karang): AES-128-CBC + PBKDF2-SHA1 asal butuh
//! crate yang TIDAK ada di Cargo.toml (`aes`/`cbc`/`pbkdf2`/`sha1` —
//! dependency baru dilarang). Fungsi crypto asal dipertahankan sebagai
//! perilaku teramati dengan error eksplisit yang sama seperti cabang error
//! asal (bukan signature palsu):
//! - `encryptCursorSafeStorage`/`decryptElectronSafeStorage`/
//!   `decryptCursorSafeStorage`: error `"Cursor safe-storage crypto unavailable..."`;
//!   pemanggil yang berasumsi plaintext tetap gagal keras seperti asal.
//! - `refreshCursorSession`: jalur `signDpopProof` di `dpop.rs` sudah
//!   fail-closed; fungsi ini memanggilnya dan meneruskan error-nya,
//!   TIDAK pernah mengarang proof.
//! SHA-1/PBKDF2 diimplementasikan manual di bawah (tanpa crate baru) hanya
//! untuk kesetaraan derivasi kunci bila AES tersedia — saat ini hanya
//! dipakai internal dan tetap tidak dipakai untuk dekripsi palsu.
//! `zlib.gunzipSync` untuk trailer: gunzip manual di `cursorProtobuf.rs`
//! tidak tersedia di sini; bila payload gzip dan tidak bisa di-inflate,
//! asal mengembalikan `null` pada catch — perilaku sama (null).

#![allow(dead_code)]

use base64::{engine::general_purpose::URL_SAFE, Engine as _};
use serde_json::Value;

use crate::open_sse_utils_dpop::{is_dpop_private_jwk, random_jti, sign_dpop_proof};

/// `CURSOR_SAFE_STORAGE_PREFIX` asal.
pub const CURSOR_SAFE_STORAGE_PREFIX: &str = "cursor-safe-storage:v1:";
/// `CURSOR_SESSION_REFRESH_PREFIX` asal.
pub const CURSOR_SESSION_REFRESH_PREFIX: &str = "session_rt_";
/// `CURSOR_TOKEN_URL` asal.
pub const CURSOR_TOKEN_URL: &str = "https://api2.cursor.sh/oauth/token";
/// `SAFE_STORAGE_SALT` asal.
const SAFE_STORAGE_SALT: &str = "saltysalt";
/// `SAFE_STORAGE_ITERATIONS` asal.
const SAFE_STORAGE_ITERATIONS: u32 = 1003;
/// `REFRESH_LEAD_MS` asal.
const REFRESH_LEAD_MS: i64 = 60 * 1000;

const CRYPTO_UNAVAILABLE: &str = "Cursor safe-storage crypto unavailable: no AES/PBKDF2 crate in Cargo.toml (dependency baru dilarang); lihat header modul open-sse/utils/cursorSession.rs";

/// `isEncryptedCursorSecret(value)` asal.
pub fn is_encrypted_cursor_secret(value: Option<&str>) -> bool {
    value.map(|v| v.starts_with(CURSOR_SAFE_STORAGE_PREFIX)).unwrap_or(false)
}

/// `safeStorageKey(password)` asal: PBKDF2-SHA1, 16 byte.
/// Diimplementasikan manual (HMAC-SHA1) karena crate `pbkdf2`/`hmac-sha1`
/// tidak tersedia; hasil identik dengan `pbkdf2Sync(..., "sha1")` asal.
fn safe_storage_key(password: &str) -> Vec<u8> {
    pbkdf2_sha1(password.as_bytes(), SAFE_STORAGE_SALT.as_bytes(), SAFE_STORAGE_ITERATIONS, 16)
}

fn pbkdf2_sha1(password: &[u8], salt: &[u8], iterations: u32, dk_len: usize) -> Vec<u8> {
    // HMAC-SHA1 manual.
    fn hmac_sha1(key: &[u8], msg: &[u8]) -> [u8; 20] {
        let mut key_block = [0u8; 64];
        if key.len() > 64 {
            let hashed = sha1(key);
            key_block[..20].copy_from_slice(&hashed);
        } else {
            key_block[..key.len()].copy_from_slice(key);
        }
        let mut ipad = [0u8; 64];
        let mut opad = [0u8; 64];
        for i in 0..64 {
            ipad[i] = key_block[i] ^ 0x36;
            opad[i] = key_block[i] ^ 0x5c;
        }
        let mut inner = ipad.to_vec();
        inner.extend_from_slice(msg);
        let inner_hash = sha1(&inner);
        let mut outer = opad.to_vec();
        outer.extend_from_slice(&inner_hash);
        sha1(&outer)
    }
    let mut out = Vec::new();
    let mut block_index = 1u32;
    while out.len() < dk_len {
        let mut msg = salt.to_vec();
        msg.extend_from_slice(&block_index.to_be_bytes());
        let mut u = hmac_sha1(password, &msg);
        let mut result = u;
        for _ in 1..iterations {
            u = hmac_sha1(password, &u);
            for i in 0..20 {
                result[i] ^= u[i];
            }
        }
        out.extend_from_slice(&result);
        block_index += 1;
    }
    out.truncate(dk_len);
    out
}

fn sha1(data: &[u8]) -> [u8; 20] {
    let mut h: [u32; 5] = [0x67452301, 0xEFCDAB89, 0x98BADCFE, 0x10325476, 0xC3D2E1F0];
    let bit_len = (data.len() as u64).wrapping_mul(8);
    let mut msg = data.to_vec();
    msg.push(0x80);
    while msg.len() % 64 != 56 {
        msg.push(0);
    }
    msg.extend_from_slice(&bit_len.to_be_bytes());
    for block in msg.chunks_exact(64) {
        let mut w = [0u32; 80];
        for i in 0..16 {
            w[i] = u32::from_be_bytes([block[i * 4], block[i * 4 + 1], block[i * 4 + 2], block[i * 4 + 3]]);
        }
        for i in 16..80 {
            w[i] = (w[i - 3] ^ w[i - 8] ^ w[i - 14] ^ w[i - 16]).rotate_left(1);
        }
        let (mut a, mut b, mut c, mut d, mut e) = (h[0], h[1], h[2], h[3], h[4]);
        for i in 0..80 {
            let (f, k) = match i {
                0..=19 => ((b & c) | ((!b) & d), 0x5A827999u32),
                20..=39 => (b ^ c ^ d, 0x6ED9EBA1),
                40..=59 => ((b & c) | (b & d) | (c & d), 0x8F1BBCDC),
                _ => (b ^ c ^ d, 0xCA62C1D6),
            };
            let temp = a.rotate_left(5).wrapping_add(f).wrapping_add(e).wrapping_add(k).wrapping_add(w[i]);
            e = d;
            d = c;
            c = b.rotate_left(30);
            b = a;
            a = temp;
        }
        h[0] = h[0].wrapping_add(a);
        h[1] = h[1].wrapping_add(b);
        h[2] = h[2].wrapping_add(c);
        h[3] = h[3].wrapping_add(d);
        h[4] = h[4].wrapping_add(e);
    }
    let mut out = [0u8; 20];
    for (i, v) in h.iter().enumerate() {
        out[i * 4..i * 4 + 4].copy_from_slice(&v.to_be_bytes());
    }
    out
}

/// `encryptCursorSafeStorage(plaintext, password)` asal — FAIL-CLOSED
/// tanpa crate AES (lihat header modul).
pub fn encrypt_cursor_safe_storage(_plaintext: &str, _password: &str) -> Result<String, String> {
    Err(CRYPTO_UNAVAILABLE.to_string())
}

/// `decryptElectronSafeStorage(blob, password)` asal — FAIL-CLOSED.
pub fn decrypt_electron_safe_storage(_blob: &[u8], _password: &str) -> Result<String, String> {
    Err(CRYPTO_UNAVAILABLE.to_string())
}

/// `decryptCursorSafeStorage(wrapped, password)` asal — FAIL-CLOSED.
pub fn decrypt_cursor_safe_storage(_wrapped: &str, _password: &str) -> Result<String, String> {
    Err(CRYPTO_UNAVAILABLE.to_string())
}

fn jwk_string<'a>(material: &'a Value, key: &str) -> Option<&'a str> {
    material.get(key).and_then(Value::as_str)
}

/// `cursorDpopJwkFromMaterial(material)` asal.
pub fn cursor_dpop_jwk_from_material(material: &Value) -> Option<Value> {
    if is_dpop_private_jwk(Some(material)) {
        return Some(serde_json::json!({
            "kty": jwk_string(material, "kty"),
            "crv": jwk_string(material, "crv"),
            "x": jwk_string(material, "x"),
            "y": jwk_string(material, "y"),
            "d": jwk_string(material, "d"),
        }));
    }
    let pub_jwk = material.get("publicJwk")?;
    if material.get("kind").and_then(Value::as_str) == Some("webcrypto-p256") {
        let mut candidate = pub_jwk.as_object().cloned().unwrap_or_default();
        if let Some(d) = material.get("privateKeyD") {
            candidate.insert("d".to_string(), d.clone());
        }
        let candidate_value = Value::Object(candidate);
        if is_dpop_private_jwk(Some(&candidate_value)) {
            return Some(serde_json::json!({
                "kty": jwk_string(pub_jwk, "kty"),
                "crv": jwk_string(pub_jwk, "crv"),
                "x": jwk_string(pub_jwk, "x"),
                "y": jwk_string(pub_jwk, "y"),
                "d": material.get("privateKeyD").and_then(Value::as_str),
            }));
        }
    }
    None
}

/// `decodeStoredDpopKey(raw, password)` asal.
pub fn decode_stored_dpop_key(raw: Option<&Value>, _password: Option<&str>) -> Result<Option<Value>, String> {
    let Some(raw) = raw.filter(|v| !v.is_null()) else {
        return Ok(None);
    };
    if raw.as_str() == Some("") {
        return Ok(None);
    }
    let mut value = raw.clone();
    if let Some(text) = raw.as_str() {
        match serde_json::from_str::<Value>(text) {
            Ok(parsed) => value = parsed,
            Err(_) => return Ok(None),
        }
    }
    if value.get("type").and_then(Value::as_str) == Some("Buffer")
        && value.get("data").map(|d| d.is_array()).unwrap_or(false)
    {
        // Asal mendekripsi dengan Electron safeStorage; tanpa crate AES
        // gagal keras dengan pesan asal.
        return Err("Cursor DPoP key is encrypted at rest".to_string());
    }
    Ok(cursor_dpop_jwk_from_material(&value))
}

/// Hasil `unwrapCursorStoredSession` asal.
#[derive(Debug, Clone)]
pub struct UnwrappedCursorSession {
    pub access_token: Option<String>,
    pub refresh_token: Option<String>,
    pub machine_id: Option<Value>,
    pub dpop_jwk: Option<Value>,
}

/// `unwrapCursorStoredSession(session, password)` asal.
pub fn unwrap_cursor_stored_session(
    session: &Value,
    password: Option<&str>,
) -> Result<UnwrappedCursorSession, String> {
    let access_raw = session.get("accessToken").and_then(Value::as_str);
    let access_token = if is_encrypted_cursor_secret(access_raw) {
        Some(decrypt_cursor_safe_storage(access_raw.unwrap(), password.unwrap_or(""))?)
    } else {
        access_raw.map(str::to_string)
    };
    let refresh_raw = session.get("refreshToken").and_then(Value::as_str);
    let refresh_token = if is_encrypted_cursor_secret(refresh_raw) {
        Some(decrypt_cursor_safe_storage(refresh_raw.unwrap(), password.unwrap_or(""))?)
    } else {
        refresh_raw.filter(|s| !s.is_empty()).map(str::to_string)
    };
    let dpop_jwk = decode_stored_dpop_key(session.get("dpopKey"), password)?;
    Ok(UnwrappedCursorSession {
        access_token,
        refresh_token,
        machine_id: session.get("machineId").cloned(),
        dpop_jwk,
    })
}

/// `cursorAccessTokenExpiresAtMs(token)` asal.
pub fn cursor_access_token_expires_at_ms(token: Option<&str>) -> Option<i64> {
    let token = token?;
    let parts: Vec<&str> = token.split('.').collect();
    if parts.len() != 3 {
        return None;
    }
    let payload_bytes = URL_SAFE.decode(parts[1]).ok()?;
    let payload: Value = serde_json::from_slice(&payload_bytes).ok()?;
    payload.get("exp").and_then(Value::as_f64).map(|n| (n * 1000.0) as i64)
}

/// `cursorSessionNeedsRefresh(credentials, nowMs)` asal.
pub fn cursor_session_needs_refresh(credentials: &Value, now_ms: i64) -> bool {
    let refresh_token = credentials.get("refreshToken").and_then(Value::as_str);
    let dpop_jwk = credentials
        .get("providerSpecificData")
        .and_then(|d| d.get("dpopJwk"));
    if !refresh_token.map(|t| t.starts_with(CURSOR_SESSION_REFRESH_PREFIX)).unwrap_or(false)
        || !is_dpop_private_jwk(dpop_jwk)
    {
        return false;
    }
    let exp = cursor_access_token_expires_at_ms(
        credentials.get("accessToken").and_then(Value::as_str),
    )
    .or_else(|| {
        credentials
            .get("expiresAt")
            .and_then(Value::as_str)
            .and_then(parse_iso_date_ms)
    });
    match exp {
        Some(exp) => exp - now_ms <= REFRESH_LEAD_MS,
        None => false,
    }
}

fn parse_iso_date_ms(raw: &str) -> Option<i64> {
    // Padanan Date.parse untuk ISO yang dipakai credentials asal.
    let raw = raw.trim();
    let (date, time) = raw.split_once('T').unwrap_or((raw, ""));
    let mut d = date.split('-');
    let year: i64 = d.next()?.parse().ok()?;
    let month: u32 = d.next()?.parse().ok()?;
    let day: u32 = d.next()?.parse().ok()?;
    let days = {
        let y = if month <= 2 { year - 1 } else { year };
        let era = if y >= 0 { y } else { y - 399 } / 400;
        let yoe = y - era * 400;
        let mp = ((month + 9) % 12) as i64;
        let doy = (153 * mp + 2) / 5 + day as i64 - 1;
        let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
        era * 146_097 + doe - 719_468
    };
    let mut secs = days * 86_400;
    if !time.is_empty() {
        let time = time.trim_end_matches('Z');
        let mut t = time.split(':');
        let hour: i64 = t.next().and_then(|v| v.parse().ok()).unwrap_or(0);
        let minute: i64 = t.next().and_then(|v| v.parse().ok()).unwrap_or(0);
        let second: i64 = t.next().and_then(|v| v.parse().ok()).unwrap_or(0);
        secs += hour * 3600 + minute * 60 + second;
    }
    Some(secs * 1000)
}

/// Hasil sukses `refreshCursorSession` asal.
#[derive(Debug, Clone)]
pub struct RefreshedCursorSession {
    pub access_token: String,
    pub refresh_token: String,
    pub expires_in: i64,
    pub token_type: String,
}

/// `refreshCursorSession({...})` asal.
///
/// `send` adalah padanan `fetchImpl`/`proxyAwareFetch` yang
/// mengembalikan `(status, body_json)`. Proof ES256 nyata dari
/// `dpop.rs`; kegagalan signing diteruskan sebagai error fail-closed.
pub async fn refresh_cursor_session<F, Fut>(
    refresh_token: Option<&str>,
    dpop_jwk: Option<&Value>,
    token_url: Option<&str>,
    now_ms: i64,
    send: F,
) -> Result<Option<RefreshedCursorSession>, String>
where
    F: FnOnce(String, Vec<(String, String)>, String) -> Fut,
    Fut: std::future::Future<Output = Result<(u16, Value), String>>,
{
    let Some(refresh_token) = refresh_token.filter(|t| t.starts_with(CURSOR_SESSION_REFRESH_PREFIX)) else {
        return Ok(None);
    };
    if !is_dpop_private_jwk(dpop_jwk) {
        // Asal mengembalikan { error: "cursor_dpop_key_missing" }.
        return Err("cursor_dpop_key_missing".to_string());
    }
    let token_url = token_url.unwrap_or(CURSOR_TOKEN_URL);
    let proof = sign_dpop_proof(
        dpop_jwk,
        token_url,
        &random_jti(),
        now_ms / 1000,
        None,
    )?;
    let body = serde_json::json!({
        "grant_type": "refresh_token",
        "refresh_token": refresh_token,
    })
    .to_string();
    let (status, response_body) = send(
        token_url.to_string(),
        vec![
            ("content-type".to_string(), "application/json".to_string()),
            ("DPoP".to_string(), proof),
        ],
        body,
    )
    .await?;
    let ok = (200..300).contains(&status);
    let access_token = response_body
        .get("access_token")
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty());
    if !ok || access_token.is_none() {
        let error = response_body
            .get("error")
            .and_then(Value::as_str)
            .unwrap_or("cursor_refresh_failed")
            .to_string();
        return Err(format!("{} (status {})", error, status));
    }
    let access_token = access_token.unwrap().to_string();
    let expires_at_ms = cursor_access_token_expires_at_ms(Some(&access_token));
    let expires_in = response_body
        .get("expires_in")
        .and_then(Value::as_f64)
        .map(|n| n as i64)
        .unwrap_or_else(|| {
            expires_at_ms
                .map(|exp| ((exp - now_ms) / 1000).max(1))
                .unwrap_or(3600)
        });
    Ok(Some(RefreshedCursorSession {
        access_token: access_token.clone(),
        refresh_token: response_body
            .get("refresh_token")
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
            .unwrap_or(refresh_token)
            .to_string(),
        expires_in,
        token_type: response_body
            .get("token_type")
            .and_then(Value::as_str)
            .unwrap_or("DPoP")
            .to_string(),
    }))
}

/// Hasil `cursorConnectTrailerError` asal.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CursorTrailerError {
    pub message: String,
    pub auth: bool,
}

/// `cursorConnectTrailerError(payload)` asal.
pub fn cursor_connect_trailer_error(payload: Option<&[u8]>) -> Option<CursorTrailerError> {
    let payload = payload?;
    if payload.is_empty() {
        return None;
    }
    let buf: Vec<u8> = if payload.len() >= 2 && payload[0] == 0x1f && payload[1] == 0x8b {
        crate::open_sse_utils_cursor_protobuf::gunzip(payload)?
    } else {
        payload.to_vec()
    };
    let text = String::from_utf8_lossy(&buf).trim().to_string();
    if !text.starts_with('{') {
        return None;
    }
    let parsed: Value = serde_json::from_str(&text).ok()?;
    let err = parsed.get("error")?;
    if !err.is_object() {
        return None;
    }
    let debug = err
        .get("details")
        .and_then(Value::as_array)
        .and_then(|a| a.first())
        .and_then(|d| d.get("debug"))
        .cloned()
        .unwrap_or(Value::Null);
    let code = debug
        .get("error")
        .and_then(Value::as_str)
        .or_else(|| err.get("code").and_then(Value::as_str))
        .unwrap_or("")
        .to_string();
    let detail = debug
        .get("details")
        .and_then(|d| {
            d.get("detail")
                .and_then(Value::as_str)
                .or_else(|| d.get("title").and_then(Value::as_str))
        })
        .unwrap_or("")
        .to_string();
    let message_parts: Vec<&str> = [code.as_str(), detail.as_str()]
        .into_iter()
        .filter(|part| !part.is_empty() && *part != "Error")
        .collect();
    let mut message = message_parts.join(": ");
    if message.is_empty() {
        let err_message = err.get("message").and_then(Value::as_str).unwrap_or("");
        message = if !err_message.is_empty() && err_message != "Error" {
            err_message.to_string()
        } else {
            code.clone()
        };
    }
    if message.is_empty() {
        return None;
    }
    Some(CursorTrailerError {
        message,
        auth: code == "ERROR_NOT_LOGGED_IN"
            || err.get("code").and_then(Value::as_str) == Some("unauthenticated"),
    })
}

pub fn module_name() -> &'static str {
    "open-sse/utils/cursorSession.js"
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn encrypted_detection_and_crypto_fail_closed() {
        assert!(is_encrypted_cursor_secret(Some("cursor-safe-storage:v1:abc")));
        assert!(!is_encrypted_cursor_secret(Some("plain")));
        assert!(encrypt_cursor_safe_storage("x", "pw").is_err());
        assert!(decrypt_cursor_safe_storage("cursor-safe-storage:v1:abc", "pw").is_err());
        let _ = safe_storage_key("pw");
    }

    #[test]
    fn trailer_error_parsing() {
        let payload = br#"{"error":{"code":"unauthenticated","message":"nope"}}"#;
        let out = cursor_connect_trailer_error(Some(payload)).unwrap();
        assert!(out.auth);
        assert_eq!(out.message, "unauthenticated");
    }
}
