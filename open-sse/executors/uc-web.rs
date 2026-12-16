//! Port dari 9router `open-sse/executors/uc-web.js` (458 baris).
//!
//! `UcWebExecutor extends BaseExecutor("uc-web", { id: "uc-web", baseUrl:
//! "https://internal.chatuncensored.ai" })` — config konstruktor ditulis
//! literal di asal (bukan registry), dipertahankan di sini. Registry
//! `providers/registry/uc-web.js` memiliki `transport.baseUrl` yang sama.
//!
//! - Credential: full Cookie header uncensored.com (wajib berisi durable Clerk
//!   `__client`); `__session` JWT pendek di-mint per request dari Clerk fapi;
//!   account uid dari claims token yang di-mint (`decodeJwt(jwt).uid`).
//! - Image: POST `UC_IMAGE_URL` (`model_version` dari katalog, aspect ->
//!   pixel size), polling HEAD sampai timeout, lalu download base64.
//! - Video: text-to-video langsung; image-to-video via signed-url -> PUT
//!   bytes -> `media_blob_name`, polling sama.
//! - `execute()` asal mengembalikan error 400 media-provider (chat tidak
//!   didukung); dipertahankan 1:1 lewat [`UcWebExecutor::execute_response`].
//!
//! ponytail (fetch): asal memakai `fetch` global (proxyFetch patch hanya di
//! jalur chatCore). Di port ini semua request memakai `reqwest::Client` polos
//! persis pola `base.rs` — file ini hanya butuh `BaseExecutor`, tanpa util
//! baru. Upgrade path: bila proxy-aware fetch wajib untuk provider web,
//! ganti helper fetch di file ini dengan `proxy_aware_fetch` dari
//! `open-sse/utils/proxyFetch.rs`.
//!
//! ponytail (abort signal): `AbortSignal` JS kini dibawa sebagai
//! `Option<CancellationToken>` masuk `generate_media` (dari pemanggil
//! media) dan dipoll di kepala `mint_session`/`resolve_clerk_session_id`,
//! di-race dengan sleep pada loop `poll_result_url`, dan dipoll di kepala
//! `download_binary` + `generate_image`/`generate_video`; `None` =
//! perilaku lama. Abort menghasilkan error konstan values-free
//! `"Request aborted"`. Fetch signed-url/PUT di dalam `generate_video`
//! dan isi `resolve_image_bytes` tidak di-race (token tidak dipoll di
//! dalamnya) — abort terlihat pada cek sebelum/sesudahnya.
//! Tidak ada panic keluar; credential/token (`__client`, `__session` JWT)
//! tidak pernah masuk log/tracing maupun error text selain detail
//! upstream yang sudah di-slice 200 char oleh asal.

#![allow(dead_code)]

use std::time::{Duration, Instant};

use base64::{engine::general_purpose::STANDARD as BASE64_STANDARD, Engine as _};
use serde_json::{json, Map, Value as JsonValue};

use super::base::{BaseExecutor, Headers};

/// `UC_ORIGIN` (uc-web.js).
pub const UC_ORIGIN: &str = "https://uncensored.com";
/// `UC_CLERK_FAPI`.
pub const UC_CLERK_FAPI: &str = "https://clerk.uncensored.com";
/// `UC_CLERK_JS_VERSION`.
pub const UC_CLERK_JS_VERSION: &str = "5.127.1";
/// `UC_IMAGE_URL`.
pub const UC_IMAGE_URL: &str = "https://internal.chatuncensored.ai/v2/image-gen";
/// `UC_VIDEO_URL`.
pub const UC_VIDEO_URL: &str = "https://internal.chatuncensored.ai/image_to_video";
/// `UC_SIGNED_URL`.
pub const UC_SIGNED_URL: &str = "https://internal-6.pubyar.com/generate-signed-url";
/// `POLL_INTERVAL_MS`.
pub const POLL_INTERVAL_MS: u64 = 5000;
/// `POLL_TIMEOUT_MS`.
pub const POLL_TIMEOUT_MS: u64 = 300_000;

pub const UC_IMAGE_MODE: &str = "dev";
pub const UC_MODERATION_MODE: &str = "SUPER_LIGHT";
pub const UC_COUNTRY: &str = "US";
pub const UC_DEFAULT_IMAGE_MODEL: &str = "seedream-v4.5";
pub const UC_DEFAULT_VIDEO_MODEL: &str = "default";

/// `UC_ASPECT_SIZES` (uc-web.js) — aspect_ratio -> (imageWidth, imageHeight).
pub const UC_ASPECT_SIZES: &[(&str, &str, &str)] = &[
    ("1:1", "1024", "1024"),
    ("16:9", "1024", "576"),
    ("9:16", "576", "1024"),
    ("4:3", "1024", "768"),
    ("3:4", "768", "1024"),
    ("3:2", "1152", "768"),
    ("2:3", "768", "1152"),
    ("4:5", "896", "1120"),
    ("5:4", "1120", "896"),
    ("21:9", "1344", "576"),
];

fn aspect_dims(aspect: &str) -> Option<(&'static str, &'static str)> {
    UC_ASPECT_SIZES
        .iter()
        .find(|(a, _, _)| *a == aspect)
        .map(|(_, w, h)| (*w, *h))
}

/// Spec katalog image (`UC_IMAGE_MODELS`), field `upstream`/`resolutions`/
/// `qualities` opsional persis asal.
#[derive(Debug, Clone)]
pub struct UcImageModelSpec {
    pub id: &'static str,
    pub name: &'static str,
    pub upstream: Option<&'static str>,
    pub aspects: &'static [&'static str],
    pub resolutions: &'static [&'static str],
    pub qualities: &'static [&'static str],
}

/// `UC_IMAGE_MODELS` (uc-web.js) — tabel persis asal, urutan dipertahankan.
pub const UC_IMAGE_MODELS: &[UcImageModelSpec] = &[
    UcImageModelSpec { id: "seedream-v4.5", name: "Seedream v4.5", upstream: None, aspects: &["1:1", "16:9", "9:16", "4:3", "3:4"], resolutions: &[], qualities: &[] },
    UcImageModelSpec { id: "seedream-v5", name: "Seedream v5", upstream: None, aspects: &["1:1", "16:9", "9:16", "4:3", "3:4", "3:2", "2:3"], resolutions: &[], qualities: &[] },
    UcImageModelSpec { id: "seedream-v5-flash", name: "Seedream v5 Flash", upstream: None, aspects: &["1:1", "16:9", "9:16", "4:3", "3:4", "3:2", "2:3", "4:5", "5:4", "21:9"], resolutions: &["1k", "1.5k", "2k"], qualities: &[] },
    UcImageModelSpec { id: "nano-banana-pro-ultra", name: "Nano Banana Pro Ultra", upstream: None, aspects: &["1:1", "3:2", "2:3", "3:4", "4:3", "4:5", "5:4", "9:16", "16:9", "21:9"], resolutions: &["4k", "8k"], qualities: &[] },
    UcImageModelSpec { id: "nano-banana-pro", name: "Nano Banana Pro", upstream: None, aspects: &["1:1", "2:3", "3:2", "3:4", "4:3", "4:5", "5:4", "9:16", "16:9", "21:9"], resolutions: &["1k", "2k", "4k"], qualities: &[] },
    UcImageModelSpec { id: "nano-banana", name: "Nano Banana", upstream: None, aspects: &["1:1", "9:16", "16:9", "3:4", "4:3", "3:2", "2:3", "5:4", "4:5", "21:9"], resolutions: &[], qualities: &[] },
    UcImageModelSpec { id: "nano-banana-2", name: "Nano Banana 2", upstream: None, aspects: &["1:1", "3:2", "2:3", "3:4", "4:3", "4:5", "5:4", "9:16", "16:9", "21:9"], resolutions: &["1k", "2k", "4k"], qualities: &[] },
    UcImageModelSpec { id: "gpt-image", name: "GPT Image 1.5", upstream: None, aspects: &["1:1", "2:3", "3:2"], resolutions: &[], qualities: &["medium", "high"] },
    UcImageModelSpec { id: "gpt-image-2", name: "GPT Image 2", upstream: None, aspects: &["1:1", "3:2", "2:3", "3:4", "4:3", "4:5", "5:4", "9:16", "16:9", "21:9"], resolutions: &[], qualities: &[] },
    UcImageModelSpec { id: "gpt-image-2.5-flare", name: "GPT Image 2.5 Flare", upstream: None, aspects: &["1:1", "3:2", "2:3", "3:4", "4:3", "4:5", "5:4", "9:16", "16:9", "21:9", "2:1", "1:2", "3:1", "1:3", "9:21"], resolutions: &[], qualities: &[] },
    UcImageModelSpec { id: "gpt-image-2.5-sunburst", name: "GPT Image 2.5 Sunburst", upstream: None, aspects: &["1:1", "3:2", "2:3", "3:4", "4:3", "4:5", "5:4", "9:16", "16:9", "21:9", "2:1", "1:2", "3:1", "1:3", "9:21"], resolutions: &[], qualities: &[] },
    UcImageModelSpec { id: "wan-2.6", name: "Wan 2.6", upstream: None, aspects: &["1:1", "4:3", "3:4", "3:2", "2:3"], resolutions: &[], qualities: &[] },
    // Registry id is disambiguated from the video model of the same upstream name.
    UcImageModelSpec { id: "wan-2.6-image", name: "Wan 2.6", upstream: Some("wan-2.6"), aspects: &["1:1", "4:3", "3:4", "3:2", "2:3"], resolutions: &[], qualities: &[] },
    UcImageModelSpec { id: "wan-2.7-text-to-image", name: "Wan 2.7", upstream: None, aspects: &["1:1", "16:9", "9:16", "4:3", "3:4", "3:2", "2:3"], resolutions: &[], qualities: &[] },
    UcImageModelSpec { id: "wan-2.7-text-to-image-pro", name: "Wan 2.7 Pro", upstream: None, aspects: &["1:1", "16:9", "9:16", "4:3", "3:4", "3:2", "2:3"], resolutions: &[], qualities: &[] },
    UcImageModelSpec { id: "prefect-pony-xl", name: "Prefect Pony XL", upstream: None, aspects: &["1:1", "16:9", "9:16", "4:3", "3:4", "3:2", "2:3"], resolutions: &[], qualities: &[] },
    UcImageModelSpec { id: "1.0", name: "Flux.1", upstream: None, aspects: &[], resolutions: &[], qualities: &[] },
    UcImageModelSpec { id: "1.1", name: "Flux.1.1", upstream: None, aspects: &[], resolutions: &[], qualities: &[] },
    UcImageModelSpec { id: "1.2", name: "Wan 2.6 (Flux tier)", upstream: None, aspects: &[], resolutions: &[], qualities: &[] },
    UcImageModelSpec { id: "2.0", name: "Flux.2", upstream: None, aspects: &[], resolutions: &[], qualities: &[] },
    UcImageModelSpec { id: "flux-2-max", name: "Flux 2 Max", upstream: None, aspects: &[], resolutions: &[], qualities: &[] },
    UcImageModelSpec { id: "SDXL", name: "SDXL uncensored", upstream: None, aspects: &[], resolutions: &[], qualities: &[] },
    UcImageModelSpec { id: "realism", name: "Realism", upstream: None, aspects: &[], resolutions: &[], qualities: &[] },
    UcImageModelSpec { id: "realism-2", name: "Realism 2", upstream: None, aspects: &[], resolutions: &[], qualities: &[] },
    UcImageModelSpec { id: "z-image-turbo", name: "Z Image Turbo", upstream: None, aspects: &[], resolutions: &[], qualities: &[] },
];

/// Spec katalog video (`UC_VIDEO_MODELS`); `aspects`/`resolutions`/`seconds`
/// kosong = field absen di asal (bukan `[]` eksplisit).
#[derive(Debug, Clone)]
pub struct UcVideoModelSpec {
    pub id: &'static str,
    pub name: &'static str,
    pub t2v: bool,
    pub i2v: bool,
    pub audio: bool,
    pub aspects: &'static [&'static str],
    pub resolutions: &'static [&'static str],
    pub seconds: &'static [u32],
}

/// `UC_VIDEO_MODELS` (uc-web.js) — tabel persis asal, urutan dipertahankan.
pub const UC_VIDEO_MODELS: &[UcVideoModelSpec] = &[
    UcVideoModelSpec { id: "default", name: "Standard", t2v: true, i2v: true, audio: false, aspects: &["auto", "16:9", "9:16", "1:1"], resolutions: &["480p", "720p"], seconds: &[5, 8] },
    UcVideoModelSpec { id: "turbo", name: "Turbo", t2v: true, i2v: true, audio: false, aspects: &["auto", "16:9", "9:16", "1:1"], resolutions: &["480p", "720p"], seconds: &[5, 8] },
    UcVideoModelSpec { id: "wan-2.2-uncensored-v2", name: "Wan Ultra Uncensored v2", t2v: true, i2v: true, audio: false, aspects: &["auto", "16:9", "9:16", "1:1"], resolutions: &["480p", "720p"], seconds: &[5, 8] },
    UcVideoModelSpec { id: "wan-2.2-uncensored", name: "Wan Ultra Uncensored", t2v: true, i2v: true, audio: false, aspects: &["auto", "16:9", "9:16", "1:1"], resolutions: &["480p", "720p"], seconds: &[5, 8] },
    UcVideoModelSpec { id: "wan-2.6", name: "Wan v2.6", t2v: true, i2v: true, audio: false, aspects: &["auto", "16:9", "9:16", "1:1"], resolutions: &[], seconds: &[5, 8] },
    UcVideoModelSpec { id: "wan-2.6-ultra", name: "Wan 2.6 Ultra Uncensored", t2v: true, i2v: true, audio: false, aspects: &[], resolutions: &[], seconds: &[] },
    UcVideoModelSpec { id: "wan-2.7", name: "Wan 2.7", t2v: true, i2v: true, audio: false, aspects: &[], resolutions: &[], seconds: &[] },
    UcVideoModelSpec { id: "wan-2.7-pro", name: "Wan 2.7 Pro", t2v: true, i2v: true, audio: false, aspects: &[], resolutions: &[], seconds: &[] },
    UcVideoModelSpec { id: "wan-2.7-uncensored", name: "Wan 2.7 Uncensored", t2v: true, i2v: true, audio: false, aspects: &[], resolutions: &[], seconds: &[] },
    UcVideoModelSpec { id: "wan-2.7-uncensored-v2", name: "Wan 2.7 Uncensored v2", t2v: true, i2v: true, audio: false, aspects: &[], resolutions: &[], seconds: &[] },
    UcVideoModelSpec { id: "wan-3.0", name: "Wan 3.0", t2v: true, i2v: true, audio: true, aspects: &[], resolutions: &[], seconds: &[] },
    UcVideoModelSpec { id: "wan-3.0-uncensored", name: "Wan 3.0 Uncensored", t2v: true, i2v: true, audio: true, aspects: &[], resolutions: &[], seconds: &[] },
    UcVideoModelSpec { id: "wan-3.0-uncensored-pro", name: "Wan 3.0 Uncensored Pro", t2v: true, i2v: true, audio: true, aspects: &[], resolutions: &[], seconds: &[] },
    UcVideoModelSpec { id: "sora-2", name: "Sora 2", t2v: true, i2v: true, audio: false, aspects: &[], resolutions: &[], seconds: &[4, 8, 12] },
    UcVideoModelSpec { id: "sora-2-pro", name: "Sora 2 Pro", t2v: true, i2v: true, audio: false, aspects: &[], resolutions: &[], seconds: &[4, 8, 12] },
    UcVideoModelSpec { id: "grok-imagine-video", name: "Grok Imagine Video", t2v: true, i2v: true, audio: false, aspects: &[], resolutions: &[], seconds: &[] },
    UcVideoModelSpec { id: "bytedance-seedance-2.0", name: "Seedance 2.0", t2v: true, i2v: true, audio: false, aspects: &[], resolutions: &[], seconds: &[] },
    UcVideoModelSpec { id: "seedance-2.0-fast", name: "Seedance 2.0 Fast", t2v: true, i2v: true, audio: false, aspects: &[], resolutions: &[], seconds: &[] },
    UcVideoModelSpec { id: "seedance-2.0-uncensored", name: "Seedance 2.0 Uncensored", t2v: true, i2v: true, audio: true, aspects: &[], resolutions: &[], seconds: &[] },
    UcVideoModelSpec { id: "seedance-2.0-fast-uncensored", name: "Seedance 2.0 Fast Uncensored", t2v: true, i2v: true, audio: true, aspects: &[], resolutions: &[], seconds: &[] },
    UcVideoModelSpec { id: "seedance-2.0-mini-uncensored", name: "Seedance 2.0 Mini Uncensored", t2v: true, i2v: true, audio: true, aspects: &[], resolutions: &[], seconds: &[] },
    UcVideoModelSpec { id: "seedance-2.0-mini-turbo", name: "Seedance 2.0 Mini Turbo Uncensored", t2v: true, i2v: true, audio: true, aspects: &[], resolutions: &[], seconds: &[] },
    UcVideoModelSpec { id: "seedance-v1.5-pro-uncensored", name: "Seedance v1.5 Pro Uncensored", t2v: true, i2v: true, audio: true, aspects: &[], resolutions: &[], seconds: &[] },
    UcVideoModelSpec { id: "seedance-2.5-uncensored", name: "Seedance 2.5 Uncensored", t2v: true, i2v: true, audio: true, aspects: &[], resolutions: &[], seconds: &[] },
    UcVideoModelSpec { id: "seedance-2.5", name: "Seedance 2.5", t2v: true, i2v: true, audio: true, aspects: &[], resolutions: &[], seconds: &[] },
    UcVideoModelSpec { id: "vidu-q3-uncensored", name: "Vidu Q3 Uncensored", t2v: true, i2v: true, audio: false, aspects: &[], resolutions: &[], seconds: &[] },
    UcVideoModelSpec { id: "av-gen-v2", name: "AV-Gen v2 with audio", t2v: true, i2v: true, audio: true, aspects: &[], resolutions: &[], seconds: &[] },
    UcVideoModelSpec { id: "cosmos-predict", name: "Cosmos Predict 2.5", t2v: true, i2v: true, audio: false, aspects: &[], resolutions: &[], seconds: &[] },
    UcVideoModelSpec { id: "minimax-h3", name: "MiniMax H3", t2v: true, i2v: true, audio: false, aspects: &[], resolutions: &[], seconds: &[] },
    UcVideoModelSpec { id: "happyhorse-1.0", name: "Happy Horse 1.0", t2v: true, i2v: true, audio: false, aspects: &[], resolutions: &[], seconds: &[] },
    UcVideoModelSpec { id: "wan/v2.2-a14b", name: "Wan v2.2-a14b", t2v: true, i2v: true, audio: false, aspects: &[], resolutions: &[], seconds: &[] },
];

/// `listUcImageModels()`: `[{id, ...spec}]` per entri katalog.
pub fn list_uc_image_models() -> Vec<JsonValue> {
    UC_IMAGE_MODELS
        .iter()
        .map(|spec| {
            let mut obj = Map::new();
            obj.insert("id".to_string(), JsonValue::String(spec.id.to_string()));
            obj.insert("name".to_string(), JsonValue::String(spec.name.to_string()));
            if let Some(upstream) = spec.upstream {
                obj.insert("upstream".to_string(), JsonValue::String(upstream.to_string()));
            }
            obj.insert(
                "aspects".to_string(),
                JsonValue::Array(spec.aspects.iter().map(|a| JsonValue::String(a.to_string())).collect()),
            );
            if !spec.resolutions.is_empty() {
                obj.insert(
                    "resolutions".to_string(),
                    JsonValue::Array(spec.resolutions.iter().map(|r| JsonValue::String(r.to_string())).collect()),
                );
            }
            if !spec.qualities.is_empty() {
                obj.insert(
                    "qualities".to_string(),
                    JsonValue::Array(spec.qualities.iter().map(|q| JsonValue::String(q.to_string())).collect()),
                );
            }
            JsonValue::Object(obj)
        })
        .collect()
}

/// `listUcVideoModels()`: `[{id, ...spec}]` per entri katalog.
pub fn list_uc_video_models() -> Vec<JsonValue> {
    UC_VIDEO_MODELS
        .iter()
        .map(|spec| {
            let mut obj = Map::new();
            obj.insert("id".to_string(), JsonValue::String(spec.id.to_string()));
            obj.insert("name".to_string(), JsonValue::String(spec.name.to_string()));
            obj.insert("t2v".to_string(), JsonValue::Bool(spec.t2v));
            obj.insert("i2v".to_string(), JsonValue::Bool(spec.i2v));
            if !spec.aspects.is_empty() {
                obj.insert(
                    "aspects".to_string(),
                    JsonValue::Array(spec.aspects.iter().map(|a| JsonValue::String(a.to_string())).collect()),
                );
            }
            if !spec.resolutions.is_empty() {
                obj.insert(
                    "resolutions".to_string(),
                    JsonValue::Array(spec.resolutions.iter().map(|r| JsonValue::String(r.to_string())).collect()),
                );
            }
            if !spec.seconds.is_empty() {
                obj.insert(
                    "seconds".to_string(),
                    JsonValue::Array(spec.seconds.iter().map(|s| json!(*s)).collect()),
                );
            }
            if spec.audio {
                obj.insert("audio".to_string(), JsonValue::Bool(true));
            }
            JsonValue::Object(obj)
        })
        .collect()
}

/// Lookup katalog image (`UC_IMAGE_MODELS[model]`).
pub fn uc_image_model(model: &str) -> Option<&'static UcImageModelSpec> {
    UC_IMAGE_MODELS.iter().find(|spec| spec.id == model)
}

/// Lookup katalog video (`UC_VIDEO_MODELS[model]`).
pub fn uc_video_model(model: &str) -> Option<&'static UcVideoModelSpec> {
    UC_VIDEO_MODELS.iter().find(|spec| spec.id == model)
}

/// `parseCookieJar(header)` asal — Map terurut sisip (urutan dipertahankan):
/// split `;`, ambil sebelum `=` pertama (trim), nilai sesudahnya (trim);
/// bagian tanpa `=` atau nama kosong dilewati; nama duplikat ditimpa di
/// posisi pertama (semantik Map JS).
pub fn parse_cookie_jar(header: &str) -> Vec<(String, String)> {
    let mut jar: Vec<(String, String)> = Vec::new();
    for part in header.split(';') {
        let Some(eq) = part.find('=') else { continue };
        let name = part[..eq].trim();
        if name.is_empty() {
            continue;
        }
        let value = part[eq + 1..].trim().to_string();
        if let Some((_, v)) = jar.iter_mut().find(|(n, _)| n == name) {
            *v = value;
        } else {
            jar.push((name.to_string(), value));
        }
    }
    jar
}

/// Baca cookie dari jar hasil [`parse_cookie_jar`].
pub fn cookie_jar_get<'a>(jar: &'a [(String, String)], name: &str) -> Option<&'a str> {
    jar.iter().find(|(n, _)| n == name).map(|(_, v)| v.as_str())
}

/// `buildCookieHeader(jar)` asal.
pub fn build_cookie_header(jar: &[(String, String)]) -> String {
    jar.iter()
        .map(|(name, value)| format!("{name}={value}"))
        .collect::<Vec<_>>()
        .join("; ")
}

/// Tulis cookie ke jar (Map JS `set`: posisi pertama dipertahankan).
fn cookie_jar_set(jar: &mut Vec<(String, String)>, name: &str, value: &str) {
    if let Some((_, v)) = jar.iter_mut().find(|(n, _)| n == name) {
        *v = value.to_string();
    } else {
        jar.push((name.to_string(), value.to_string()));
    }
}

/// `decodeJwt(token)` asal: decode base64url payload -> JSON, gagal -> null.
/// Tanpa verifikasi signature (persis asal; hanya claims yang dibaca).
pub fn decode_jwt(token: &str) -> Option<JsonValue> {
    let b64 = token.split('.').nth(1)?;
    b64_decode_lenient(b64)
        .ok()
        .and_then(|bytes| serde_json::from_slice::<JsonValue>(&bytes).ok())
}

/// Decode base64 toleran (`Buffer.from(s, "base64")` asal: `-`/`_` dinormalisasi
/// ke `+`/`/` persis `decodeJwt`, karakter di luar alphabet dibuang, padding
/// hilang ditambah). `Err` untuk input yang tidak valid (padanan catch ->
/// null di asal).
fn b64_decode_lenient(input: &str) -> Result<Vec<u8>, ()> {
    let s: String = input
        .chars()
        .map(|c| match c {
            '-' => '+',
            '_' => '/',
            other => other,
        })
        .filter(|c| c.is_ascii_alphanumeric() || *c == '+' || *c == '/' || *c == '=')
        .collect();
    let rem = s.len() % 4;
    if rem == 1 {
        return Err(());
    }
    let padded = if rem == 0 {
        s
    } else {
        format!("{s}{}", "=".repeat(4 - rem))
    };
    BASE64_STANDARD.decode(padded.as_bytes()).map_err(|_| ())
}

/// Semua nilai `Set-Cookie` (dipisah per header; reqwest tidak menggabungkan
/// `get_all` untuk header ini).
fn set_cookie_values(headers: &reqwest::header::HeaderMap) -> Vec<String> {
    headers
        .get_all(reqwest::header::SET_COOKIE)
        .iter()
        .filter_map(|v| v.to_str().ok().map(str::to_string))
        .collect()
}

/// `readSetCookie` versi daftar header (persis asal: iterasi `getSetCookie()`).
fn read_set_cookie_from_list(values: &[String], name: &str) -> String {
    for entry in values {
        let pair = entry.split(';').next().unwrap_or("");
        if let Some(eq) = pair.find('=') {
            if eq > 0 && pair[..eq].trim() == name {
                return pair[eq + 1..].trim().to_string();
            }
        }
    }
    String::new()
}

/// Hasil `resolveClerkSessionId` asal.
struct ClerkSessionResolved {
    sid: String,
    rotated_client: String,
}

/// Hasil `mintSession` asal: `{ jwt, uid, rotatedClient }`.
struct MintedSession {
    jwt: String,
    uid: String,
    rotated_client: String,
}

/// Error executor dengan status HTTP opsional (`Object.assign(new Error(...),
/// { status })` asal) — status dipakai pemanggil (videoCore/image handler).
#[derive(Debug, Clone)]
pub struct UcWebError {
    pub message: String,
    pub status: Option<u16>,
}

impl std::fmt::Display for UcWebError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.message)
    }
}

impl std::error::Error for UcWebError {}

/// Pesan abort konstan values-free (SECURITY: tanpa URL/token/cookie).
const REQUEST_ABORTED: &str = "Request aborted";

fn uc_err(message: impl Into<String>) -> UcWebError {
    let message = message.into();
    // Abort klien persis pesan konstan -> 499; pesan lain tetap `None`.
    let status = if message == REQUEST_ABORTED { Some(499) } else { None };
    UcWebError { message, status }
}

fn uc_err_status(message: impl Into<String>, status: u16) -> UcWebError {
    UcWebError {
        message: message.into(),
        status: Some(status),
    }
}

/// `true` bila token abort klien sudah ter-cancel; `None` = tidak pernah
/// abort (perilaku lama persis).
fn is_aborted(abort: &Option<tokio_util::sync::CancellationToken>) -> bool {
    abort.as_ref().is_some_and(|t| t.is_cancelled())
}

/// `String(header || "")` asal: `None`/non-string -> `""`.
fn cookie_header_of(credentials: &JsonValue) -> String {
    credentials
        .get("apiKey")
        .and_then(JsonValue::as_str)
        .unwrap_or("")
        .to_string()
}

/// `resolveClerkSessionId(clientJwt, clerkHeaders, signal)` asal.
///
/// ponytail (header `Cookie`): reqwest mengirim `Cookie` header apa adanya;
/// tidak ada jar otomatis yang menimpa (Client polos per panggilan).
async fn resolve_clerk_session_id(
    client: &reqwest::Client,
    client_jwt: &str,
    clerk_headers: &Headers,
    abort: &Option<tokio_util::sync::CancellationToken>,
) -> Result<ClerkSessionResolved, UcWebError> {
    if is_aborted(abort) {
        return Err(uc_err("Request aborted"));
    }
    if let Some(sid) = decode_jwt(client_jwt)
        .and_then(|claims| claims.get("sid").and_then(JsonValue::as_str).map(str::to_string))
        .filter(|s| !s.is_empty())
    {
        return Ok(ClerkSessionResolved {
            sid,
            rotated_client: String::new(),
        });
    }

    let url = format!("{UC_CLERK_FAPI}/v1/client?_clerk_js_version={UC_CLERK_JS_VERSION}");
    let res = client
        .get(&url)
        .headers(clerk_headers.to_header_map().map_err(uc_err)?)
        .send()
        .await
        .map_err(|e| uc_err(format!("UC Clerk session resolve failed: {e}")))?;
    if !res.status().is_success() {
        return Ok(ClerkSessionResolved {
            sid: String::new(),
            rotated_client: String::new(),
        });
    }
    let rotated_client = read_set_cookie_from_list(&set_cookie_values(res.headers()), "__client");
    let body: Option<JsonValue> = res.json().await.ok();
    // JS `body?.response ?? body?.client ?? body`: null ikut jatuh (bukan
    // hanya undefined) — saring Null di tiap hop.
    let payload = body.as_ref().and_then(|b| {
        b.get("response")
            .filter(|v| !v.is_null())
            .or_else(|| b.get("client").filter(|v| !v.is_null()))
            .or(Some(b))
    });
    let sessions: Vec<&JsonValue> = payload
        .and_then(|p| p.get("sessions"))
        .and_then(JsonValue::as_array)
        .map(|arr| arr.iter().collect())
        .unwrap_or_default();
    let active = sessions
        .iter()
        .find(|s| s.get("status").and_then(JsonValue::as_str) == Some("active"))
        .or_else(|| sessions.first());
    let sid = active
        .and_then(|s| s.get("id"))
        .and_then(JsonValue::as_str)
        .unwrap_or("")
        .to_string();
    Ok(ClerkSessionResolved {
        sid,
        rotated_client,
    })
}

/// `mintSession(cookieHeader, signal)` asal — mint `__session` JWT 60 detik
/// dari cookie `__client` durable. Token tidak pernah di-log.
async fn mint_session(
    client: &reqwest::Client,
    cookie_header: &str,
    abort: &Option<tokio_util::sync::CancellationToken>,
) -> Result<MintedSession, UcWebError> {
    if is_aborted(abort) {
        return Err(uc_err("Request aborted"));
    }
    let jar = parse_cookie_jar(cookie_header);
    let client_cookie = cookie_jar_get(&jar, "__client").unwrap_or("");
    if client_cookie.is_empty() {
        return Err(uc_err_status(
            "UC credential missing the __client cookie — paste the full uncensored.com Cookie header from a logged-in session",
            401,
        ));
    }
    let rebuilt = build_cookie_header(&jar);
    let mut clerk_headers = Headers::new();
    clerk_headers.set("Cookie", &rebuilt);
    clerk_headers.set("Origin", UC_ORIGIN);
    clerk_headers.set("Referer", &format!("{UC_ORIGIN}/"));
    clerk_headers.set("Accept", "application/json");

    let resolved = resolve_clerk_session_id(client, client_cookie, &clerk_headers, abort).await?;
    if resolved.sid.is_empty() {
        return Err(uc_err_status(
            "UC Clerk session not found — the __client cookie has no active session. Log in again via Login via Browser",
            401,
        ));
    }
    // encodeURIComponent(sid): Clerk sid adalah token aman-url, encode JS
    // hanya mengubah karakter di luar himpunan unreserved — pakai helper
    // yang sama dengan azure.rs.
    let sid_enc = encode_uri_component(&resolved.sid);
    let url = format!(
        "{UC_CLERK_FAPI}/v1/client/sessions/{sid_enc}/tokens?_clerk_js_version={UC_CLERK_JS_VERSION}"
    );
    let mut mint_headers = Headers::new();
    mint_headers.set("Content-Type", "application/x-www-form-urlencoded");
    mint_headers.set("Origin", UC_ORIGIN);
    mint_headers.set("Referer", &format!("{UC_ORIGIN}/"));
    mint_headers.set("Cookie", &rebuilt);
    let res = client
        .post(&url)
        .headers(mint_headers.to_header_map().map_err(uc_err)?)
        .body("")
        .send()
        .await
        .map_err(|e| uc_err(format!("UC Clerk token mint failed: {e}")))?;
    let status = res.status().as_u16();
    if !res.status().is_success() {
        let detail = res.text().await.unwrap_or_default();
        let detail: String = detail.chars().take(200).collect();
        return Err(uc_err_status(
            format!("UC Clerk token mint failed (HTTP {status}) {detail}"),
            status,
        ));
    }
    let from_mint = read_set_cookie_from_list(&set_cookie_values(res.headers()), "__client");
    let rotated_client = if !from_mint.is_empty() {
        from_mint
    } else {
        resolved.rotated_client.clone()
    };
    let body: Option<JsonValue> = res.json().await.ok();
    let jwt = body
        .as_ref()
        .and_then(|b| b.get("jwt"))
        .and_then(JsonValue::as_str)
        .filter(|s| !s.is_empty())
        .map(str::to_string);
    let Some(jwt) = jwt else {
        return Err(uc_err_status("UC Clerk token mint returned no jwt", 502));
    };
    let uid = decode_jwt(&jwt)
        .and_then(|claims| claims.get("uid").and_then(JsonValue::as_str).map(str::to_string))
        .filter(|s| !s.is_empty())
        .unwrap_or_default();
    Ok(MintedSession {
        jwt,
        uid,
        rotated_client,
    })
}

fn encode_uri_component(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for byte in value.bytes() {
        let unescaped = matches!(
            byte,
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'!' | b'~' | b'*' | b'\'' | b'(' | b')'
        );
        if unescaped {
            out.push(byte as char);
        } else {
            out.push_str(&format!("%{byte:02X}"));
        }
    }
    out
}

/// `withRotatedClient(cookieHeader, rotatedClient)` asal.
pub fn with_rotated_client(cookie_header: &str, rotated_client: &str) -> String {
    if rotated_client.is_empty() {
        return String::new();
    }
    let mut jar = parse_cookie_jar(cookie_header);
    if cookie_jar_get(&jar, "__client") == Some(rotated_client) {
        return String::new();
    }
    cookie_jar_set(&mut jar, "__client", rotated_client);
    build_cookie_header(&jar)
}

/// `authHeaders(jwt)` asal.
fn auth_headers(jwt: &str) -> Headers {
    let mut headers = Headers::new();
    headers.set("Authorization", &format!("Bearer {jwt}"));
    headers.set("Origin", UC_ORIGIN);
    headers.set("Referer", &format!("{UC_ORIGIN}/"));
    headers.set("Content-Type", "application/json");
    headers
}

/// `aspectFor(size, allowedAspects)` asal: direct -> nearest-ratio (WxH) ->
/// fallback `allowed[0]`/`"1:1"`. Mengembalikan
/// `{aspect_ratio, imageWidth, imageHeight}`.
pub fn aspect_for(size: &str, allowed_aspects: &[&str]) -> (String, &'static str, &'static str) {
    let raw = size.trim();
    let allowed: Option<&[&str]> = if allowed_aspects.is_empty() {
        None
    } else {
        Some(allowed_aspects)
    };
    let pick = |candidate: &str| -> Option<(String, &'static str, &'static str)> {
        let (w, h) = aspect_dims(candidate)?;
        if let Some(allowed) = allowed {
            if !allowed.contains(&candidate) {
                return None;
            }
        }
        Some((candidate.to_string(), w, h))
    };

    if let Some(direct) = pick(raw) {
        return direct;
    }
    if raw.contains('x') {
        let mut parts = raw.split('x');
        let w: f64 = parts.next().and_then(|s| s.parse().ok()).unwrap_or(f64::NAN);
        let h: f64 = parts.next().and_then(|s| s.parse().ok()).unwrap_or(f64::NAN);
        if w.is_finite() && h.is_finite() && w > 0.0 && h > 0.0 {
            let target = w / h;
            let mut best: Option<&str> = None;
            let mut best_delta = f64::INFINITY;
            for (aspect, iw, ih) in UC_ASPECT_SIZES {
                if let Some(allowed) = allowed {
                    if !allowed.contains(aspect) {
                        continue;
                    }
                }
                let iw_num: f64 = iw.parse().unwrap_or(0.0);
                let ih_num: f64 = ih.parse().unwrap_or(0.0);
                let delta = (iw_num / ih_num - target).abs();
                if delta < best_delta {
                    best_delta = delta;
                    best = Some(aspect);
                }
            }
            if let Some(best) = best {
                let (iw, ih) = aspect_dims(best).expect("aspect tabel");
                return (best.to_string(), iw, ih);
            }
        }
    }
    let fallback = allowed.and_then(|a| a.first()).copied().unwrap_or("1:1");
    // Asal: `{ aspect_ratio: fallback, ...UC_ASPECT_SIZES[fallback] }` —
    // fallback selalu ada di tabel untuk katalog saat ini (allowed[0] adalah
    // aspek tabel, atau "1:1"). Bila allowed[0] non-tabel (mis. video "auto"
    // tidak lewat fungsi ini), asal melempar TypeError; di sini fallback ke
    // 1:1 agar tidak panic (ponytail: pertahankan perilaku untuk katalog
    // image saat ini, semua allowed[0] ada di tabel).
    match aspect_dims(fallback) {
        Some((w, h)) => (fallback.to_string(), w, h),
        None => {
            let (w, h) = aspect_dims("1:1").expect("1:1 tabel");
            ("1:1".to_string(), w, h)
        }
    }
}

/// `pollResultUrl(url, { signal, log, intervalMs, timeoutMs })` asal:
/// HEAD-poll URL hasil sampai 200 atau deadline; error 4xx (selain 429)
/// hanya di-log warn dan polling dilanjutkan (persis asal).
async fn poll_result_url(
    client: &reqwest::Client,
    url: &str,
    interval_ms: u64,
    timeout_ms: u64,
    abort: &Option<tokio_util::sync::CancellationToken>,
) -> Result<(), UcWebError> {
    let deadline = Instant::now() + Duration::from_millis(timeout_ms);
    while Instant::now() < deadline {
        if is_aborted(abort) {
            return Err(uc_err("Request aborted"));
        }
        match abort {
            Some(token) => tokio::select! {
                biased;
                _ = token.cancelled() => return Err(uc_err("Request aborted")),
                _ = tokio::time::sleep(Duration::from_millis(interval_ms)) => {}
            },
            None => tokio::time::sleep(Duration::from_millis(interval_ms)).await,
        }
        let status: u16 = match client
            .head(url)
            .header(reqwest::header::REFERER, format!("{UC_ORIGIN}/"))
            .send()
            .await
        {
            Ok(res) => res.status().as_u16(),
            Err(_) => 0,
        };
        if status == 200 {
            return Ok(());
        }
        if (400..500).contains(&status) && status != 429 {
            tracing::warn!(target: "UC-WEB", "result poll got HTTP {status} — continuing until timeout");
        }
    }
    Err(uc_err("UC result did not become available in time"))
}

/// Hasil `downloadBinary(url, { signal })` asal: `{ b64, mime }`.
#[derive(Debug, Clone)]
pub struct DownloadedMedia {
    pub b64: String,
    pub mime: String,
}

/// `downloadBinary(url, { signal })` asal.
async fn download_binary(
    client: &reqwest::Client,
    url: &str,
    abort: &Option<tokio_util::sync::CancellationToken>,
) -> Result<DownloadedMedia, UcWebError> {
    if is_aborted(abort) {
        return Err(uc_err("Request aborted"));
    }
    let res = client
        .get(url)
        .header(reqwest::header::REFERER, format!("{UC_ORIGIN}/"))
        .send()
        .await
        .map_err(|e| uc_err(format!("UC result download failed: {e}")))?;
    let status = res.status().as_u16();
    // ponytail: reqwest error text tidak pernah memuat cookie/JWT (URL hasil
    // adalah URL pre-determined upstream, bukan kredensial).
    if !res.status().is_success() {
        return Err(uc_err(format!("UC result download failed (HTTP {status})")));
    }
    let mime = res
        .headers()
        .get(reqwest::header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .map(|v| v.split(';').next().unwrap_or("").trim().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "application/octet-stream".to_string());
    let bytes = res
        .bytes()
        .await
        .map_err(|e| uc_err(format!("UC result download failed: {e}")))?;
    Ok(DownloadedMedia {
        b64: BASE64_STANDARD.encode(&bytes),
        mime,
    })
}

/// `resolveImageBytes(ref, signal, log)` asal: data URI -> decode base64;
/// http(s) -> download; selain itu coba decode base64 langsung (Buffer.from
/// tidak pernah throw di JS untuk string — di Rust decode lenient).
async fn resolve_image_bytes(
    client: &reqwest::Client,
    reference: &str,
) -> Result<Option<Vec<u8>>, UcWebError> {
    if reference.starts_with("data:") {
        if let Some((_, b64)) = reference.split_once(';') {
            if let Some(payload) = b64.strip_prefix("base64,") {
                return Ok(b64_decode_lenient(payload).ok());
            }
        }
        // Asal regex `^data:[^;]*;base64,(.*)$`: tanpa match jatuh ke
        // percobaan base64 terakhir (Buffer.from seluruh string).
    }
    let lower = reference.to_ascii_lowercase();
    if lower.starts_with("http://") || lower.starts_with("https://") {
        let res = client
            .get(reference)
            .header(reqwest::header::ACCEPT, "image/*")
            .header(
                reqwest::header::USER_AGENT,
                "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/155.0.0.0 Safari/537.36",
            )
            .send()
            .await
            .map_err(|e| uc_err(format!("input image download failed: {e}")))?;
        if !res.status().is_success() {
            return Err(uc_err(format!(
                "input image download failed (HTTP {})",
                res.status().as_u16()
            )));
        }
        let bytes = res
            .bytes()
            .await
            .map_err(|e| uc_err(format!("input image download failed: {e}")))?;
        return Ok(Some(bytes.to_vec()));
    }
    match b64_decode_lenient(reference) {
        Ok(bytes) => Ok(Some(bytes)),
        Err(()) => {
            tracing::error!(target: "UC-WEB", "could not decode input image");
            Ok(None)
        }
    }
}

/// Argumen `generateMedia({...})` asal.
///
/// ponytail (credentials mutable): JS memutasi `credentials.apiKey` in-place
/// bila `__client` berotasi; pemanggil Rust meneruskan `&mut JsonValue`
/// credentials dan nilai baru ditulis kembali di sini (identik semantik JS).
#[derive(Debug, Clone)]
pub struct GenerateMediaArgs {
    pub prompt: String,
    /// `"image"` (default asal) atau `"video"`.
    pub kind: String,
    pub size: Option<String>,
    pub model: Option<String>,
    /// `duration` JS (number/string); `None` = tidak dikirim.
    pub duration: Option<JsonValue>,
    pub resolution: Option<String>,
    /// `images` JS: array ref (atau single value); diratakan di pemanggil.
    pub images: Vec<String>,
}

impl Default for GenerateMediaArgs {
    fn default() -> Self {
        GenerateMediaArgs {
            prompt: String::new(),
            kind: "image".to_string(),
            size: None,
            model: None,
            duration: None,
            resolution: None,
            images: Vec::new(),
        }
    }
}

/// Satu media hasil `generateMedia` (`[{ b64, mime }]` asal).
#[derive(Debug, Clone)]
pub struct GeneratedMedia {
    pub b64: String,
    pub mime: String,
}

/// Konversi `DownloadedMedia` -> `GeneratedMedia`.
fn to_generated(media: DownloadedMedia) -> GeneratedMedia {
    GeneratedMedia {
        b64: media.b64,
        mime: media.mime,
    }
}

/// Body `/v2/image-gen` asal (urutan key persis JS object literal + spread
/// `aspectFor` + `resolution` opsional).
///
/// ponytail: dipisah sebagai fungsi murni agar bisa diuji tanpa network
/// (scratch harness); `generate_media` memakai fungsi ini. Urutan sisip
/// `serde_json::Map::insert` dipertahankan = urutan JS.
pub fn build_image_body(
    prompt: &str,
    spec: &UcImageModelSpec,
    model: &str,
    size: Option<&str>,
    resolution: Option<&str>,
) -> JsonValue {
    let (aspect_ratio, image_width, image_height) = aspect_for(size.unwrap_or(""), spec.aspects);
    let mut body = Map::new();
    body.insert("prompt".to_string(), JsonValue::String(prompt.to_string()));
    body.insert("mode".to_string(), JsonValue::String(UC_IMAGE_MODE.to_string()));
    body.insert(
        "model_version".to_string(),
        JsonValue::String(spec.upstream.unwrap_or(model).to_string()),
    );
    body.insert("m_n_user".to_string(), JsonValue::Bool(true));
    body.insert(
        "moderationMode".to_string(),
        JsonValue::String(UC_MODERATION_MODE.to_string()),
    );
    body.insert("country".to_string(), JsonValue::String(UC_COUNTRY.to_string()));
    body.insert("vdiscount".to_string(), JsonValue::Bool(false));
    body.insert(
        "aspect_ratio".to_string(),
        JsonValue::String(aspect_ratio),
    );
    body.insert(
        "imageWidth".to_string(),
        JsonValue::String(image_width.to_string()),
    );
    body.insert(
        "imageHeight".to_string(),
        JsonValue::String(image_height.to_string()),
    );
    if !spec.resolutions.is_empty() {
        let want = resolution.unwrap_or("").to_ascii_lowercase();
        let resolved = if spec.resolutions.contains(&want.as_str()) {
            want
        } else {
            spec.resolutions[0].to_string()
        };
        body.insert("resolution".to_string(), JsonValue::String(resolved));
    }
    JsonValue::Object(body)
}

/// Body awal `/image_to_video` asal (sebelum `media_blob_name` diisi jalur
/// i2v; urutan key persis JS). Fungsi murni untuk pengujian.
pub fn build_video_body(
    prompt: &str,
    spec: &UcVideoModelSpec,
    model: &str,
    duration: Option<&JsonValue>,
    resolution: Option<&str>,
) -> JsonValue {
    let seconds = match duration {
        Some(v) => {
            let n = value_as_f64(v).unwrap_or(f64::NAN);
            if n > 0.0 {
                n
            } else {
                spec.seconds.first().copied().unwrap_or(5) as f64
            }
        }
        None => spec.seconds.first().copied().unwrap_or(5) as f64,
    };
    let video_resolution = if !spec.resolutions.is_empty() {
        let want = resolution.unwrap_or("");
        if spec.resolutions.contains(&want) {
            want.to_string()
        } else {
            spec.resolutions[0].to_string()
        }
    } else {
        "480p".to_string()
    };
    let mut body = Map::new();
    body.insert("prompt".to_string(), JsonValue::String(prompt.to_string()));
    body.insert("media_blob_name".to_string(), JsonValue::Null);
    body.insert(
        "num_frames".to_string(),
        json!((seconds * 16.0).round() as i64 + 1),
    );
    body.insert("frames_per_second".to_string(), json!(16));
    body.insert("num_inference_steps".to_string(), json!(30));
    body.insert("guide_scale".to_string(), json!(5));
    body.insert("shift".to_string(), json!(5));
    body.insert(
        "aspect_ratio".to_string(),
        JsonValue::String(
            if spec.aspects.contains(&"auto") {
                "auto"
            } else {
                "9:16"
            }
            .to_string(),
        ),
    );
    body.insert(
        "pro_mode".to_string(),
        JsonValue::Bool(model == "wan-3.0-uncensored-pro"),
    );
    body.insert("turbo".to_string(), JsonValue::Bool(model == "turbo"));
    body.insert(
        "resolution".to_string(),
        JsonValue::String(video_resolution.clone()),
    );
    body.insert(
        "sora_resolution".to_string(),
        JsonValue::String(video_resolution),
    );
    body.insert("end_frame_blob_name".to_string(), JsonValue::Null);
    body.insert("model".to_string(), JsonValue::String(model.to_string()));
    body.insert("seconds".to_string(), number_json(seconds));
    body.insert("video_to_video_duration".to_string(), number_json(seconds));
    body.insert("vdiscount".to_string(), JsonValue::Bool(false));
    JsonValue::Object(body)
}

/// `Number(value)` untuk duration/timeout JS: number -> f64, string parse,
/// boolean -> 1/0, null -> 0, lainnya NaN.
fn value_as_f64(value: &JsonValue) -> Option<f64> {
    match value {
        JsonValue::Number(n) => n.as_f64(),
        JsonValue::String(s) => s.trim().parse::<f64>().ok(),
        JsonValue::Bool(b) => Some(if *b { 1.0 } else { 0.0 }),
        JsonValue::Null => Some(0.0),
        _ => None,
    }
}

/// Angka JSON tanpa trailing `.0` untuk integer (JS `JSON.stringify(5.0)` ->
/// `5`); non-integer dipertahankan.
fn number_json(n: f64) -> JsonValue {
    if n.is_finite() && n.fract() == 0.0 && n.abs() <= 9_007_199_254_740_992.0 {
        json!(n as i64)
    } else {
        json!(n)
    }
}

/// `UcWebExecutor` (uc-web.js).
#[derive(Clone)]
pub struct UcWebExecutor {
    pub base: BaseExecutor,
}

impl Default for UcWebExecutor {
    fn default() -> Self {
        Self::new()
    }
}

impl UcWebExecutor {
    /// `constructor()`: `super("uc-web", { id: "uc-web", baseUrl:
    /// "https://internal.chatuncensored.ai" })` — literal asal.
    pub fn new() -> Self {
        let config = json!({
            "id": "uc-web",
            "baseUrl": "https://internal.chatuncensored.ai",
        });
        UcWebExecutor {
            base: BaseExecutor::new("uc-web", Some(config)),
        }
    }

    pub fn get_provider(&self) -> &str {
        &self.base.provider
    }

    /// `execute()` asal: media provider menolak chat dengan 400.
    /// Mengembalikan `(response-built-body, status, url, headers, transformedBody)`
    /// yang setara tuple JS `{ response, url, headers, transformedBody }`.
    pub fn execute_response(&self) -> (reqwest::Response, String, Headers, JsonValue) {
        let body = json!({
            "error": {
                "message": "uc-web is a media provider — use /v1/images/generations or /v1/videos/generations",
                "type": "invalid_request",
            }
        });
        let text = serde_json::to_string(&body).unwrap_or_default();
        let http_response = axum::http::Response::builder()
            .status(400)
            .header("Content-Type", "application/json")
            .body(text)
            .expect("valid response builder");
        (
            reqwest::Response::from(http_response),
            UC_IMAGE_URL.to_string(),
            Headers::new(),
            json!({}),
        )
    }

    /// `generateMedia({...})` asal.
    ///
    /// ponytail (signal/log): `AbortSignal` dibawa sebagai `abort`
    /// (cek awal + diteruskan ke mint/poll/download); `log` JS diganti
    /// `tracing` dengan target `"UC-WEB"` persis asal
    /// (`log?.warn?.("UC-WEB", ...)` / `log?.error?.(...)`).
    pub async fn generate_media(
        &self,
        args: &GenerateMediaArgs,
        credentials: &mut JsonValue,
        abort: Option<tokio_util::sync::CancellationToken>,
    ) -> Result<Vec<GeneratedMedia>, UcWebError> {
        if abort.as_ref().is_some_and(|t| t.is_cancelled()) {
            return Err(uc_err("Request aborted"));
        }
        if args.kind != "image" && args.kind != "video" {
            return Err(uc_err("uc-web supports image and video generation only"));
        }
        if args.prompt.trim().is_empty() {
            return Err(uc_err("prompt is required"));
        }

        let client = reqwest::Client::new();
        let cookie_header = cookie_header_of(credentials);
        let minted = mint_session(&client, &cookie_header, &abort).await?;
        // Clerk rotates `__client` per call; hand the new value back so the
        // caller can persist it (JS: `credentials.apiKey = nextCookieHeader`).
        let next_cookie_header = with_rotated_client(&cookie_header, &minted.rotated_client);
        if !next_cookie_header.is_empty() {
            if let Some(obj) = credentials.as_object_mut() {
                obj.insert("apiKey".to_string(), JsonValue::String(next_cookie_header));
            }
        }
        let headers = auth_headers(&minted.jwt);

        if args.kind == "image" {
            return self.generate_image(&client, &headers, args, abort.clone()).await;
        }
        self.generate_video(&client, &headers, &minted.uid, args, abort.clone())
            .await
    }

    async fn generate_image(
        &self,
        client: &reqwest::Client,
        headers: &Headers,
        args: &GenerateMediaArgs,
        abort: Option<tokio_util::sync::CancellationToken>,
    ) -> Result<Vec<GeneratedMedia>, UcWebError> {
        if is_aborted(&abort) {
            return Err(uc_err("Request aborted"));
        }
        let image_model = args
            .model
            .as_deref()
            .filter(|m| !m.is_empty())
            .unwrap_or(UC_DEFAULT_IMAGE_MODEL);
        let Some(spec) = uc_image_model(image_model) else {
            return Err(uc_err_status(
                format!("Unknown UC image model \"{image_model}\" — see the provider's model list"),
                400,
            ));
        };
        let body = build_image_body(
            &args.prompt,
            spec,
            image_model,
            args.size.as_deref(),
            args.resolution.as_deref(),
        );
        let res = client
            .post(UC_IMAGE_URL)
            .headers(headers.to_header_map().map_err(uc_err)?)
            .body(serde_json::to_string(&body).map_err(|e| uc_err(e.to_string()))?)
            .send()
            .await
            .map_err(|e| uc_err(format!("UC image request failed: {e}")))?;
        let status = res.status().as_u16();
        if !res.status().is_success() {
            let detail = res.text().await.unwrap_or_default();
            let detail: String = detail.chars().take(200).collect();
            return Err(uc_err_status(
                format!("UC image request failed (HTTP {status}) {detail}"),
                status,
            ));
        }
        let json_body: Option<JsonValue> = res.json().await.ok();
        let result_url = json_body
            .as_ref()
            .and_then(|j| j.get("url"))
            .and_then(JsonValue::as_str)
            .unwrap_or("")
            .to_string();
        if result_url.is_empty() {
            return Err(uc_err("UC image response carried no result url"));
        }
        poll_result_url(client, &result_url, POLL_INTERVAL_MS, POLL_TIMEOUT_MS, &abort).await?;
        let media = download_binary(client, &result_url, &abort).await?;
        Ok(vec![to_generated(media)])
    }

    async fn generate_video(
        &self,
        client: &reqwest::Client,
        headers: &Headers,
        uid: &str,
        args: &GenerateMediaArgs,
        abort: Option<tokio_util::sync::CancellationToken>,
    ) -> Result<Vec<GeneratedMedia>, UcWebError> {
        if is_aborted(&abort) {
            return Err(uc_err("Request aborted"));
        }
        let video_model = args
            .model
            .as_deref()
            .filter(|m| !m.is_empty())
            .unwrap_or(UC_DEFAULT_VIDEO_MODEL);
        let Some(spec) = uc_video_model(video_model) else {
            return Err(uc_err_status(
                format!("Unknown UC video model \"{video_model}\" — see the provider's model list"),
                400,
            ));
        };
        let input_image = args.images.first().cloned();
        if input_image.is_some() && !spec.i2v {
            return Err(uc_err(format!(
                "UC video model \"{video_model}\" does not accept an input image"
            )));
        }
        if input_image.is_none() && !spec.t2v {
            return Err(uc_err(format!(
                "UC video model \"{video_model}\" requires an input image"
            )));
        }

        let mut video_body = build_video_body(
            &args.prompt,
            spec,
            video_model,
            args.duration.as_ref(),
            args.resolution.as_deref(),
        );

        if let Some(input_ref) = input_image.as_deref() {
            // Image-to-video: signed URL → PUT bytes → generate with blob name.
            if uid.is_empty() {
                return Err(uc_err_status(
                    "Could not derive the account uid — re-paste the full Cookie header",
                    401,
                ));
            }
            if is_aborted(&abort) {
                return Err(uc_err("Request aborted"));
            }
            let Some(bytes) = resolve_image_bytes(client, input_ref).await? else {
                return Err(uc_err("UC image-to-video could not decode the input image"));
            };
            let signed_body = json!({
                "content_type": "image/png",
                "user_identifier": uid,
            });
            let signed_res = client
                .post(UC_SIGNED_URL)
                .headers(headers.to_header_map().map_err(uc_err)?)
                .body(serde_json::to_string(&signed_body).map_err(|e| uc_err(e.to_string()))?)
                .send()
                .await
                .map_err(|e| uc_err(format!("UC signed-url request failed: {e}")))?;
            let signed_status = signed_res.status().as_u16();
            if !signed_res.status().is_success() {
                let detail = signed_res.text().await.unwrap_or_default();
                let detail: String = detail.chars().take(200).collect();
                return Err(uc_err_status(
                    format!("UC signed-url request failed (HTTP {signed_status}) {detail}"),
                    signed_status,
                ));
            }
            let signed: Option<JsonValue> = signed_res.json().await.ok();
            let signed_url = signed
                .as_ref()
                .and_then(|s| s.get("signed_url"))
                .and_then(JsonValue::as_str)
                .unwrap_or("")
                .to_string();
            let blob_name = signed
                .as_ref()
                .and_then(|s| s.get("blob_name"))
                .and_then(JsonValue::as_str)
                .unwrap_or("")
                .to_string();
            if signed_url.is_empty() || blob_name.is_empty() {
                return Err(uc_err(
                    "UC signed-url response missing signed_url or blob_name",
                ));
            }
            let put_res = client
                .put(&signed_url)
                .header(reqwest::header::CONTENT_TYPE, "image/png")
                .body(bytes)
                .send()
                .await
                .map_err(|e| uc_err(format!("UC input-image upload failed: {e}")))?;
            if !put_res.status().is_success() {
                return Err(uc_err_status(
                    format!(
                        "UC input-image upload failed (HTTP {})",
                        put_res.status().as_u16()
                    ),
                    put_res.status().as_u16(),
                ));
            }
            if let Some(obj) = video_body.as_object_mut() {
                obj.insert(
                    "media_blob_name".to_string(),
                    JsonValue::String(blob_name),
                );
            }
        }

        let gen_res = client
            .post(UC_VIDEO_URL)
            .headers(headers.to_header_map().map_err(uc_err)?)
            .body(serde_json::to_string(&video_body).map_err(|e| uc_err(e.to_string()))?)
            .send()
            .await
            .map_err(|e| uc_err(format!("UC video request failed: {e}")))?;
        let gen_status = gen_res.status().as_u16();
        if !gen_res.status().is_success() {
            let detail = gen_res.text().await.unwrap_or_default();
            let detail: String = detail.chars().take(200).collect();
            return Err(uc_err_status(
                format!("UC video request failed (HTTP {gen_status}) {detail}"),
                gen_status,
            ));
        }
        let gen_json: Option<JsonValue> = gen_res.json().await.ok();
        let result_url = gen_json
            .as_ref()
            .and_then(|j| j.get("url"))
            .and_then(JsonValue::as_str)
            .unwrap_or("")
            .to_string();
        if result_url.is_empty() {
            return Err(uc_err("UC video response carried no result url"));
        }
        let timeout_ms = gen_json
            .as_ref()
            .and_then(|j| j.get("timeout_seconds"))
            .and_then(value_as_f64)
            .filter(|n| n.is_finite() && *n > 0.0)
            .map(|n| (n * 1000.0) as u64)
            .unwrap_or(POLL_TIMEOUT_MS);
        poll_result_url(client, &result_url, POLL_INTERVAL_MS, timeout_ms, &abort).await?;
        let media = download_binary(client, &result_url, &abort).await?;
        Ok(vec![to_generated(media)])
    }
}

impl crate::open_sse_handlers::chat_core::ChatExecutor for UcWebExecutor {
    async fn execute_streaming(
        &self,
        _req: crate::open_sse_handlers::chat_core::ExecutorRequest,
    ) -> Result<reqwest::Response, String> {
        // `execute()` asal selalu mengembalikan Response 400 media-provider
        // (tanpa network call) — bentuk tuple JS dipertahankan lewat
        // `execute_response`; di sini hanya Response-nya yang diteruskan.
        Ok(self.execute_response().0)
    }

    async fn execute_json(
        &self,
        _req: crate::open_sse_handlers::chat_core::ExecutorRequest,
    ) -> Result<reqwest::Response, String> {
        Ok(self.execute_response().0)
    }
}

pub fn module_name() -> &'static str {
    "open-sse/executors/uc-web.js"
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn abort_error_carries_499_other_errors_stay_none() {
        let err = uc_err("Request aborted");
        assert_eq!(err.status, Some(499));
        assert_eq!(err.message, "Request aborted");
        assert_eq!(uc_err("UC image request failed").status, None);
        assert_eq!(uc_err("failed: Request aborted").status, None);
    }
}
