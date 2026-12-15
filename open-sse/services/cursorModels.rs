//! Port 1:1 dari 9router `open-sse/services/cursorModels.js` (264 baris).
//!
//! Mapping nama: `parseCursorUsableModels -> parse_cursor_usable_models`,
//! `mergeCursorModelFlags -> merge_cursor_model_flags`,
//! `parseCursorAvailableModels -> parse_cursor_available_models`,
//! `resolveAutoModelSelection -> resolve_auto_model_selection`,
//! `resolveCursorModels -> resolve_cursor_models`,
//! `clearCursorModelCache -> clear_cursor_model_cache`.
//!
//! Perbedaan yang dipaksa bahasa (baca sebelum memakai di luar scope):
//! - `decodeMessage` (utils/cursorProtobuf.js) dan `buildCursorHeaders`
//!   (utils/cursorChecksum.js) di repo ini masih stub 5 baris. Port fungsi
//!   parse/`merge`/`resolveAuto` di sini memakai decoder protobuf lokal
//!   (subset wire-format yang sama persis dengan `decodeMessage` asal untuk
//!   field yang dipakai file ini) dan builder header lokal yang meniru
//!   `buildCursorHeaders` (SHA-256 `generateHashed64Hex`, checksum Jyh
//!   cipher, UUID v5 session id lewat SHA-1 lokal pola
//!   `shared/mimoAccount.rs`). Bila util asal terport, ganti helper lokal
//!   dengan pemanggilan modul util tersebut (satu sumber kebenaran) —
//!   koordinator: hoist, jangan duplikasi lagi.
//! - Transport HTTP/2 (`http2PostProto`, `agent.api5.cursor.sh` hanya h2)
//!   diport di `open-sse/utils/http2Client.rs` (h2 + tokio-rustls ALPN h2,
//!   unframed protobuf, timeout 10s).
//! - URL dibaca dari registry `crate::registry["cursor"].oauth`
//!   (`PROVIDER_OAUTH.cursor` asal): `agentEndpoint` + `modelsEndpoint`.

#![allow(dead_code)]

use serde_json::{json, Value as JsonValue};
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};
use std::time::{SystemTime, UNIX_EPOCH};

use crate::open_sse_executors::base::Headers;

/// `FETCH_TIMEOUT_MS` asal.
const FETCH_TIMEOUT_MS: u64 = 10_000;
/// `CACHE_TTL_MS` asal.
const CACHE_TTL_MS: u128 = 5 * 60 * 1000;

// agent.v1.ModelDetails protobuf field numbers (asal).
const MODEL_ID_FIELD: u64 = 1;
const DISPLAY_MODEL_ID_FIELD: u64 = 3;
const DISPLAY_NAME_FIELD: u64 = 4;
const DISPLAY_NAME_SHORT_FIELD: u64 = 5;
const RESPONSE_MODELS_FIELD: u64 = 1;

// agent.v1.AvailableModels flags (asal).
const RESPONSE_AVAILABLE_MODELS_FIELD: u64 = 2;
const AVAILABLE_MODEL_NAME_FIELD: u64 = 1;
const AVAILABLE_MODEL_DEFAULT_ON_FIELD: u64 = 2;
const AVAILABLE_MODEL_IS_CHAT_ONLY_FIELD: u64 = 4;
const AVAILABLE_MODEL_SUPPORTS_AGENT_FIELD: u64 = 5;
const AVAILABLE_MODEL_IS_HIDDEN_FIELD: u64 = 35;

fn catalog_cache() -> &'static Mutex<HashMap<String, (u128, Vec<JsonValue>)>> {
    static CACHE: OnceLock<Mutex<HashMap<String, (u128, Vec<JsonValue>)>>> = OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(HashMap::new()))
}

fn now_ms() -> u128 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0)
}

/// `getCursorModelsUrl()` asal dari registry cursor oauth.
fn get_cursor_models_url() -> Option<String> {
    let def = crate::registry::by_id("cursor")?;
    let agent = def
        .jget(&["oauth", "agentEndpoint"])
        .and_then(|v| v.as_str())?;
    let models = def
        .jget(&["oauth", "modelsEndpoint"])
        .and_then(|v| v.as_str())?;
    if agent.is_empty() || models.is_empty() {
        return None;
    }
    Some(format!("{}{}", agent.trim_end_matches('/'), models))
}

/// `cacheKey(credentials)` asal: sha256("cursor:{seed}").
fn cache_key(credentials: Option<&JsonValue>) -> String {
    let machine_id = credentials
        .and_then(|c| c.get("providerSpecificData"))
        .and_then(|d| d.get("machineId"))
        .and_then(JsonValue::as_str)
        .filter(|s| !s.is_empty());
    let access_token = credentials
        .and_then(|c| c.get("accessToken"))
        .and_then(JsonValue::as_str)
        .filter(|s| !s.is_empty());
    let mut parts: Vec<&str> = Vec::new();
    if let Some(m) = machine_id {
        parts.push(m);
    }
    if let Some(t) = access_token {
        parts.push(t);
    }
    if parts.is_empty() {
        return "cursor-anonymous".to_string();
    }
    sha256_hex(&format!("cursor:{}", parts.join(":")))
}

fn sha256_hex(s: &str) -> String {
    Sha256::digest(s.as_bytes())
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

// --- decoder protobuf lokal (subset decodeMessage asal, lihat header modul) ---

enum FieldValue {
    Varint(u64),
    Bytes(Vec<u8>),
}

fn decode_varint(buf: &[u8], offset: usize) -> (u64, usize) {
    let mut result: u64 = 0;
    let mut shift = 0u32;
    let mut pos = offset;
    while pos < buf.len() {
        let b = buf[pos];
        // JS memakai `|=` 32-bit; untuk field yang dipakai di sini nilai
        // varint kecil — masking 32-bit dipertahankan agar 1:1.
        result |= ((b & 0x7f) as u64) << shift;
        pos += 1;
        if b & 0x80 == 0 {
            break;
        }
        shift += 7;
        if shift >= 64 {
            break;
        }
    }
    (result & 0xffff_ffff, pos)
}

fn decode_field(buf: &[u8], offset: usize) -> Option<(u64, FieldValue, usize)> {
    if offset >= buf.len() {
        return None;
    }
    let (tag, mut pos) = decode_varint(buf, offset);
    let field_num = tag >> 3;
    let wire = tag & 0x07;
    let value = match wire {
        0 => {
            let (v, p) = decode_varint(buf, pos);
            pos = p;
            FieldValue::Varint(v)
        }
        2 => {
            let (len, p2) = decode_varint(buf, pos);
            let start = p2.min(buf.len());
            let end = (p2 + len as usize).min(buf.len());
            let bytes = buf[start..end].to_vec();
            pos = end;
            FieldValue::Bytes(bytes)
        }
        1 => {
            let end = (pos + 8).min(buf.len());
            let bytes = buf[pos..end].to_vec();
            pos = end;
            FieldValue::Bytes(bytes)
        }
        5 => {
            let end = (pos + 4).min(buf.len());
            let bytes = buf[pos..end].to_vec();
            pos = end;
            FieldValue::Bytes(bytes)
        }
        _ => return None,
    };
    Some((field_num, value, pos))
}

/// `decodeMessage(data)` asal (subset): field -> daftar nilai urut.
fn decode_message(data: &[u8]) -> HashMap<u64, Vec<FieldValue>> {
    let mut fields: HashMap<u64, Vec<FieldValue>> = HashMap::new();
    let mut pos = 0usize;
    while pos < data.len() {
        let Some((num, value, new_pos)) = decode_field(data, pos) else {
            break;
        };
        fields.entry(num).or_default().push(value);
        pos = new_pos;
    }
    fields
}

/// `firstString(fields, n)` asal.
fn first_string(fields: &HashMap<u64, Vec<FieldValue>>, n: u64) -> String {
    match fields.get(&n).and_then(|v| v.first()) {
        Some(FieldValue::Bytes(b)) => String::from_utf8_lossy(b).to_string(),
        _ => String::new(),
    }
}

/// `firstBool(fields, n)` asal: nilai pertama === 1.
fn first_bool(fields: &HashMap<u64, Vec<FieldValue>>, n: u64) -> bool {
    matches!(fields.get(&n).and_then(|v| v.first()), Some(FieldValue::Varint(1)))
}

/// `parseCursorUsableModels(payload)` asal.
pub fn parse_cursor_usable_models(payload: &[u8]) -> Vec<JsonValue> {
    let response = decode_message(payload);
    let mut seen: Vec<String> = Vec::new();
    let mut models = Vec::new();
    if let Some(entries) = response.get(&RESPONSE_MODELS_FIELD) {
        for entry in entries {
            let FieldValue::Bytes(bytes) = entry else {
                continue;
            };
            let detail = decode_message(bytes);
            let id = first_string(&detail, MODEL_ID_FIELD).trim().to_string();
            if id.is_empty() || seen.contains(&id) {
                continue;
            }
            seen.push(id.clone());
            let mut name = first_string(&detail, DISPLAY_NAME_FIELD);
            if name.is_empty() {
                name = first_string(&detail, DISPLAY_NAME_SHORT_FIELD);
            }
            if name.is_empty() {
                name = first_string(&detail, DISPLAY_MODEL_ID_FIELD);
            }
            if name.is_empty() {
                name = id.clone();
            }
            models.push(json!({ "id": id, "name": name.trim() }));
        }
    }
    models
}

/// `parseCursorAvailableModels(payload)` asal.
pub fn parse_cursor_available_models(payload: &[u8]) -> Vec<JsonValue> {
    let response = decode_message(payload);
    let mut seen: Vec<String> = Vec::new();
    let mut models = Vec::new();
    if let Some(entries) = response.get(&RESPONSE_AVAILABLE_MODELS_FIELD) {
        for entry in entries {
            let FieldValue::Bytes(bytes) = entry else {
                continue;
            };
            let fields = decode_message(bytes);
            let id = first_string(&fields, AVAILABLE_MODEL_NAME_FIELD)
                .trim()
                .to_string();
            if id.is_empty() || seen.contains(&id) {
                continue;
            }
            seen.push(id.clone());
            models.push(json!({
                "id": id,
                "defaultOn": first_bool(&fields, AVAILABLE_MODEL_DEFAULT_ON_FIELD),
                "isChatOnly": first_bool(&fields, AVAILABLE_MODEL_IS_CHAT_ONLY_FIELD),
                "supportsAgent": first_bool(&fields, AVAILABLE_MODEL_SUPPORTS_AGENT_FIELD),
                "isHidden": first_bool(&fields, AVAILABLE_MODEL_IS_HIDDEN_FIELD),
            }));
        }
    }
    models
}

/// `mergeCursorModelFlags(models, payload)` asal.
pub fn merge_cursor_model_flags(models: &JsonValue, payload: &[u8]) -> JsonValue {
    let available = parse_cursor_available_models(payload);
    let list = match models.as_array() {
        Some(l) => l,
        None => return models.clone(),
    };
    if available.is_empty() {
        return models.clone();
    }
    let mut flags: HashMap<String, JsonValue> = HashMap::new();
    for m in &available {
        if let Some(id) = m.get("id").and_then(JsonValue::as_str) {
            flags.insert(id.to_string(), m.clone());
        }
    }
    let merged: Vec<JsonValue> = list
        .iter()
        .map(|model| {
            let id = model.get("id").and_then(JsonValue::as_str).unwrap_or("");
            match flags.get(id) {
                Some(f) => {
                    let mut obj = model.as_object().cloned().unwrap_or_default();
                    if let Some(fobj) = f.as_object() {
                        for (k, v) in fobj {
                            obj.insert(k.clone(), v.clone());
                        }
                    }
                    JsonValue::Object(obj)
                }
                None => model.clone(),
            }
        })
        .collect();
    JsonValue::Array(merged)
}

/// `resolveAutoModelSelection(models)` asal.
pub fn resolve_auto_model_selection(models: Option<&JsonValue>) -> Option<JsonValue> {
    let list = models.and_then(JsonValue::as_array)?;
    if list.is_empty() {
        return None;
    }
    let usable: Vec<&JsonValue> = list
        .iter()
        .filter(|m| {
            m.get("supportsAgent").and_then(JsonValue::as_bool) == Some(true)
                && m.get("isChatOnly").and_then(JsonValue::as_bool) != Some(true)
                && m.get("isHidden").and_then(JsonValue::as_bool) != Some(true)
        })
        .collect();
    if usable.is_empty() {
        return None;
    }
    let preferred = usable
        .iter()
        .find(|m| m.get("defaultOn").and_then(JsonValue::as_bool) == Some(true))
        .copied()
        .unwrap_or(usable[0]);
    Some(json!({
        "modelId": preferred.get("id").cloned().unwrap_or(JsonValue::Null),
        "matchedBy": "auto-default",
    }))
}

// --- header lokal meniru buildCursorHeaders (lihat header modul) ---

fn generate_hashed64_hex(input: &str, salt: &str) -> String {
    sha256_hex(&format!("{input}{salt}"))
}

fn generate_cursor_checksum(machine_id: &str) -> String {
    let timestamp = (now_ms() / 1_000_000) as u64;
    let mut byte_array = [
        ((timestamp >> 40) & 0xff) as u8,
        ((timestamp >> 32) & 0xff) as u8,
        ((timestamp >> 24) & 0xff) as u8,
        ((timestamp >> 16) & 0xff) as u8,
        ((timestamp >> 8) & 0xff) as u8,
        (timestamp & 0xff) as u8,
    ];
    let mut t: u16 = 165;
    for (i, b) in byte_array.iter_mut().enumerate() {
        *b = (((*b as u16) ^ t) + (i as u16 % 256)) as u8;
        t = *b as u16;
    }
    const ALPHABET: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
    let mut encoded = String::new();
    let mut i = 0;
    while i < byte_array.len() {
        let a = byte_array[i] as usize;
        let b = byte_array.get(i + 1).copied().unwrap_or(0) as usize;
        let c = byte_array.get(i + 2).copied().unwrap_or(0) as usize;
        encoded.push(ALPHABET[a >> 2] as char);
        encoded.push(ALPHABET[((a & 3) << 4) | (b >> 4)] as char);
        if i + 1 < byte_array.len() {
            encoded.push(ALPHABET[((b & 15) << 2) | (c >> 6)] as char);
        }
        if i + 2 < byte_array.len() {
            encoded.push(ALPHABET[c & 63] as char);
        }
        i += 3;
    }
    format!("{encoded}{machine_id}")
}

/// SHA-1 lokal (FIPS 180-1) untuk UUID v5 — pola `shared/mimoAccount.rs`.
fn sha1_digest(data: &[u8]) -> [u8; 20] {
    let mut h: [u32; 5] = [0x67452301, 0xEFCDAB89, 0x98BADCFE, 0x10325476, 0xC3D2E1F0];
    let bit_len = (data.len() as u64) * 8;
    let mut msg = data.to_vec();
    msg.push(0x80);
    while msg.len() % 64 != 56 {
        msg.push(0);
    }
    msg.extend_from_slice(&bit_len.to_be_bytes());
    for block in msg.chunks(64) {
        let mut w = [0u32; 80];
        for i in 0..16 {
            w[i] = u32::from_be_bytes([
                block[i * 4],
                block[i * 4 + 1],
                block[i * 4 + 2],
                block[i * 4 + 3],
            ]);
        }
        for i in 16..80 {
            w[i] = (w[i - 3] ^ w[i - 8] ^ w[i - 14] ^ w[i - 16]).rotate_left(1);
        }
        let (mut a, mut b, mut c, mut d, mut e) = (h[0], h[1], h[2], h[3], h[4]);
        for i in 0..80 {
            let (f, k) = match i {
                0..=19 => ((b & c) | (!b & d), 0x5A827999u32),
                20..=39 => (b ^ c ^ d, 0x6ED9EBA1),
                40..=59 => ((b & c) | (b & d) | (c & d), 0x8F1BBCDC),
                _ => (b ^ c ^ d, 0xCA62C1D6),
            };
            let tmp = a
                .rotate_left(5)
                .wrapping_add(f)
                .wrapping_add(e)
                .wrapping_add(k)
                .wrapping_add(w[i]);
            e = d;
            d = c;
            c = b.rotate_left(30);
            b = a;
            a = tmp;
        }
        h[0] = h[0].wrapping_add(a);
        h[1] = h[1].wrapping_add(b);
        h[2] = h[2].wrapping_add(c);
        h[3] = h[3].wrapping_add(d);
        h[4] = h[4].wrapping_add(e);
    }
    let mut out = [0u8; 20];
    for (i, word) in h.iter().enumerate() {
        out[i * 4..i * 4 + 4].copy_from_slice(&word.to_be_bytes());
    }
    out
}

/// `generateSessionId(authToken)` asal: UUID v5 namespace DNS.
fn generate_session_id(auth_token: &str) -> String {
    // UUIDv5 DNS namespace: 6ba7b810-9dad-11d1-80b4-00c04fd430c8
    let ns: [u8; 16] = [
        0x6b, 0xa7, 0xb8, 0x10, 0x9d, 0xad, 0x11, 0xd1, 0x80, 0xb4, 0x00, 0xc0, 0x4f, 0xd4,
        0x30, 0xc8,
    ];
    let mut input = ns.to_vec();
    input.extend_from_slice(auth_token.as_bytes());
    let mut digest = sha1_digest(&input);
    digest[6] = (digest[6] & 0x0f) | 0x50;
    digest[8] = (digest[8] & 0x3f) | 0x80;
    format!(
        "{:02x}{:02x}{:02x}{:02x}-{:02x}{:02x}-{:02x}{:02x}-{:02x}{:02x}-{:02x}{:02x}{:02x}{:02x}{:02x}{:02x}",
        digest[0], digest[1], digest[2], digest[3], digest[4], digest[5], digest[6], digest[7],
        digest[8], digest[9], digest[10], digest[11], digest[12], digest[13], digest[14],
        digest[15]
    )
}

fn cursor_os() -> &'static str {
    match std::env::consts::OS {
        "windows" => "windows",
        "macos" => "macos",
        _ => "linux",
    }
}

fn cursor_arch() -> &'static str {
    if std::env::consts::ARCH == "aarch64" {
        "aarch64"
    } else {
        "x64"
    }
}

/// `buildCursorHeaders(accessToken, machineId, ghostMode)` asal (subset
/// yang dipakai `fetchCursorCatalog`: semua header, lalu penghapus
/// connect-* dilakukan pemanggil sama seperti asal).
fn build_cursor_headers(access_token: &str, machine_id: Option<&str>, ghost_mode: bool) -> Headers {
    let clean = access_token
        .split_once("::")
        .map(|(_, rest)| rest)
        .unwrap_or(access_token);
    let effective_machine_id: String = match machine_id.filter(|s| !s.is_empty()) {
        Some(m) => m.to_string(),
        None => generate_hashed64_hex(clean, "machineId"),
    };
    let session_id = generate_session_id(clean);
    let client_key = generate_hashed64_hex(clean, "");
    let checksum = generate_cursor_checksum(&effective_machine_id);
    let timezone = std::env::var("TZ").unwrap_or_else(|_| "UTC".to_string());
    let mut h = Headers::new();
    h.set("authorization", &format!("Bearer {clean}"));
    h.set("connect-accept-encoding", "gzip");
    h.set("connect-protocol-version", "1");
    h.set("content-type", "application/connect+proto");
    h.set("user-agent", "connect-es/1.6.1");
    h.set("x-amzn-trace-id", &format!("Root={}", uuid::Uuid::new_v4()));
    h.set("x-client-key", &client_key);
    h.set("x-cursor-checksum", &checksum);
    h.set("x-cursor-client-version", "3.12.17");
    h.set("x-cursor-client-commit", "0fb762053c34788bb7760d5673f8a6d4c8589d50");
    h.set("x-cursor-client-type", "ide");
    h.set("x-cursor-client-os", cursor_os());
    h.set("x-cursor-client-arch", cursor_arch());
    h.set("x-cursor-client-device-type", "desktop");
    h.set("x-cursor-config-version", &uuid::Uuid::new_v4().to_string());
    h.set("x-cursor-timezone", &timezone);
    h.set("x-ghost-mode", if ghost_mode { "true" } else { "false" });
    h.set("x-request-id", &uuid::Uuid::new_v4().to_string());
    h.set("x-session-id", &session_id);
    h
}

/// `fetchCursorCatalog(credentials, signal)` asal: unary POST protobuf
/// kosong via h2; status != 200 / transport error -> `None` (asal throw
/// ditangkap `resolveCursorModels` -> `null`).
pub async fn fetch_cursor_catalog(credentials: Option<&JsonValue>) -> Option<JsonValue> {
    let access_token = credentials.and_then(|c| c.get("accessToken")).and_then(JsonValue::as_str)?;
    let machine_id = credentials.and_then(|c| c.get("providerSpecificData")).and_then(|d| d.get("machineId")).and_then(JsonValue::as_str)?;
    let url = get_cursor_models_url()?;
    if access_token.is_empty() || machine_id.is_empty() {
        return None;
    }
    let ghost_mode = credentials
        .and_then(|c| c.get("providerSpecificData"))
        .and_then(|d| d.get("ghostMode"))
        .and_then(JsonValue::as_bool)
        .map(|b| b)
        .unwrap_or(true);
    let built = build_cursor_headers(access_token, Some(machine_id), ghost_mode);
    let mut hdrs: Vec<(String, String)> = built.0.clone();
    hdrs.retain(|(k, _)| !k.eq_ignore_ascii_case("connect-accept-encoding") && !k.eq_ignore_ascii_case("connect-protocol-version"));
    for (k, v) in hdrs.iter_mut() {
        if k.eq_ignore_ascii_case("content-type") {
            *v = "application/proto".to_string();
        }
    }
    hdrs.push(("accept".into(), "application/proto".into()));
    let (status, _resp_hdrs, body) = crate::open_sse_utils_http2_client::http2_post_proto(&url, &hdrs, &[], FETCH_TIMEOUT_MS).await.ok()?;
    if status != 200 {
        tracing::warn!(target: "CURSOR_MODELS", "Cursor GetUsableModels returned {status}");
        return None;
    }
    let models = parse_cursor_usable_models(&body);
    Some(merge_cursor_model_flags(&JsonValue::Array(models), &body))
}

/// `resolveCursorModels(credentials, options)` asal (cache + fail-null).
pub async fn resolve_cursor_models(
    credentials: Option<&JsonValue>,
    force_refresh: bool,
) -> Option<JsonValue> {
    let access_token_ok = credentials
        .and_then(|c| c.get("accessToken"))
        .and_then(JsonValue::as_str)
        .map(|s| !s.is_empty())
        .unwrap_or(false);
    let machine_ok = credentials
        .and_then(|c| c.get("providerSpecificData"))
        .and_then(|d| d.get("machineId"))
        .and_then(JsonValue::as_str)
        .map(|s| !s.is_empty())
        .unwrap_or(false);
    if !access_token_ok || !machine_ok {
        tracing::debug!(target: "CURSOR_MODELS", "No Cursor access token or machine ID; skipping live fetch");
        return None;
    }
    let key = cache_key(credentials);
    let now = now_ms();
    if !force_refresh {
        let guard = catalog_cache().lock().unwrap_or_else(|e| e.into_inner());
        if let Some((expires_at, models)) = guard.get(&key) {
            if *expires_at > now {
                return Some(json!({ "models": models }));
            }
        }
    }
    let models = fetch_cursor_catalog(credentials).await?;
    let list = models.as_array().cloned().unwrap_or_default();
    if list.is_empty() {
        return None;
    }
    catalog_cache()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .insert(key, (now + CACHE_TTL_MS, list.clone()));
    Some(json!({ "models": list }))
}

/// `clearCursorModelCache()` asal.
pub fn clear_cursor_model_cache() {
    catalog_cache().lock().unwrap_or_else(|e| e.into_inner()).clear();
}

pub fn module_name() -> &'static str {
    "open-sse/services/cursorModels.js"
}

#[cfg(test)]
mod tests {
    use super::*;

    fn len_field(field: u64, bytes: &[u8]) -> Vec<u8> {
        let mut v = vec![((field << 3) | 2) as u8];
        v.push(bytes.len() as u8);
        v.extend_from_slice(bytes);
        v
    }
    fn str_field(field: u64, s: &str) -> Vec<u8> {
        len_field(field, s.as_bytes())
    }
    fn bool_field(field: u64, val: u8) -> Vec<u8> {
        vec![((field << 3) | 0) as u8, val]
    }

    #[test]
    fn parse_usable_models_dedups_and_names() {
        let mut detail = str_field(1, "gpt-5");
        detail.extend(str_field(4, "GPT 5"));
        let mut payload = len_field(1, &detail);
        payload.extend(len_field(1, &detail)); // dup id
        let mut detail2 = str_field(1, "claude-x");
        detail2.extend(str_field(5, "Short"));
        payload.extend(len_field(1, &detail2));
        let models = parse_cursor_usable_models(&payload);
        assert_eq!(models.len(), 2);
        assert_eq!(models[0]["name"], "GPT 5");
        assert_eq!(models[1]["name"], "Short");
    }

    #[test]
    fn parse_available_and_merge_flags() {
        let mut avail = str_field(1, "gpt-5");
        avail.extend(bool_field(2, 1)); // defaultOn
        avail.extend(bool_field(5, 1)); // supportsAgent
        let mut payload = len_field(2, &avail);
        let models = vec![json!({"id": "gpt-5", "name": "GPT 5"})];
        let merged = merge_cursor_model_flags(&JsonValue::Array(models), &payload);
        assert_eq!(merged[0]["supportsAgent"], true);
        assert_eq!(merged[0]["defaultOn"], true);
        assert_eq!(merged[0]["isChatOnly"], false);
    }

    #[test]
    fn resolve_auto_prefers_default_on_agent_model() {
        let models = json!([
            {"id": "chat-only", "supportsAgent": true, "isChatOnly": true},
            {"id": "hidden", "supportsAgent": true, "isHidden": true},
            {"id": "agent-a", "supportsAgent": true},
            {"id": "agent-b", "supportsAgent": true, "defaultOn": true},
        ]);
        let sel = resolve_auto_model_selection(Some(&models)).expect("sel");
        assert_eq!(sel["modelId"], "agent-b");
        assert_eq!(sel["matchedBy"], "auto-default");
        assert!(resolve_auto_model_selection(Some(&json!([]))).is_none());
        assert!(resolve_auto_model_selection(None).is_none());
    }

    #[test]
    fn models_url_from_registry() {
        assert_eq!(
            get_cursor_models_url().as_deref(),
            Some("https://agent.api5.cursor.sh/agent.v1.AgentService/GetUsableModels")
        );
    }

    #[test]
    fn checksum_and_headers_shape() {
        let h = build_cursor_headers("tok123", Some("machine-1"), true);
        assert_eq!(h.get("authorization"), Some("Bearer tok123"));
        assert!(h.get("x-cursor-checksum").unwrap().ends_with("machine-1"));
        assert_eq!(h.get("x-ghost-mode"), Some("true"));
    }
}
