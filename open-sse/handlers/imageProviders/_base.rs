//! Port dari 9router `open-sse/handlers/imageProviders/_base.js` — 1:1.
//!
//! Nama JS->Rust: `POLL_INTERVAL_MS`/`POLL_TIMEOUT_MS` tetap,
//! `sleep -> sleep`, `sizeToAspectRatio -> size_to_aspect_ratio`,
//! `urlToBase64 -> url_to_base64`, `nowSec -> now_sec`.
//!
//! Bagian "helper port" di bawah `url_to_base64`: accessor kecil yang
//! dipakai adapter-adapter di folder ini karena JS object/dynamic tidak ada
//! padanan langsung di Rust (`creds?.apiKey || creds?.accessToken`,
//! `Number.isFinite(Number(body.width))`, dst.). Nilai dan urutan cek
//! persis cabang JS asalnya. Akses `PROVIDER_MEDIA[id].imageConfig` asal
//! dibaca dari registry crate-root (`crate::registry::by_id(id)`) — sumber
//! data yang sama: `providers/index.js` membangun `PROVIDER_MEDIA` dari
//! field top-level registry tiap provider.

#![allow(dead_code)]

use std::time::{Duration, SystemTime, UNIX_EPOCH};

use base64::{engine::general_purpose::STANDARD as BASE64_STANDARD, Engine as _};
use serde_json::Value as JsonValue;

/// `POLL_INTERVAL_MS` asal.
pub const POLL_INTERVAL_MS: u64 = 1500;
/// `POLL_TIMEOUT_MS` asal.
pub const POLL_TIMEOUT_MS: u64 = 120_000;

/// `sleep = (ms) => new Promise((r) => setTimeout(r, ms))` asal.
pub async fn sleep(ms: u64) {
    tokio::time::sleep(Duration::from_millis(ms)).await;
}

/// `sizeToAspectRatio(size)` asal — map persis, default `"1:1"`.
pub fn size_to_aspect_ratio(size: Option<&str>) -> &'static str {
    match size {
        None => "1:1",
        Some(s) => match s {
            "1024x1024" => "1:1",
            "1024x1792" => "9:16",
            "1792x1024" => "16:9",
            "1024x1536" => "2:3",
            "1536x1024" => "3:2",
            _ => "1:1",
        },
    }
}

/// `urlToBase64(url)` asal: fetch, `!res.ok` -> `Error("Failed to fetch
/// image: {status}")`, selain itu base64 dari bytes.
pub async fn url_to_base64(url: &str) -> Result<String, String> {
    let res = reqwest::Client::new()
        .get(url)
        .send()
        .await
        .map_err(|e| e.to_string())?;
    let status = res.status().as_u16();
    if !res.status().is_success() {
        return Err(format!("Failed to fetch image: {status}"));
    }
    let buf = res.bytes().await.map_err(|e| e.to_string())?;
    Ok(BASE64_STANDARD.encode(&buf))
}

/// `nowSec()` asal: `Math.floor(Date.now() / 1000)`.
pub fn now_sec() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

/// `Date.now()` asal (ms) — dipakai loop polling adapter.
pub fn now_ms() -> u128 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0)
}

// --- helper port (padanan akses dinamis JS) ---

/// `creds?.apiKey || creds?.accessToken` asal (string truthiness JS:
/// undefined/null/""/0/false lewati; di sini kredensial selalu object JSON,
/// jadi: string non-kosong apiKey, lalu string accessToken).
pub fn cred_key(creds: &JsonValue) -> Option<String> {
    cred_str(creds, "apiKey")
        .filter(|s| !s.is_empty())
        .or_else(|| cred_str(creds, "accessToken").filter(|s| !s.is_empty()))
}

/// `creds?.<key>` sebagai string bila bertipe string.
pub fn cred_str(creds: &JsonValue, key: &str) -> Option<String> {
    creds.get(key).and_then(JsonValue::as_str).map(str::to_string)
}

/// `body?.<key>` sebagai string bila bertipe string non-kosong — padanan
/// `body.image` dsb. untuk cabang `if (body.image)`.
pub fn str_field(body: &JsonValue, key: &str) -> Option<String> {
    body.get(key)
        .and_then(JsonValue::as_str)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
}

/// `body.<key>` mentah sebagai string (`String(value)` JS untuk
/// number/string) — dipakai tempat JS mengasumsikan string.
pub fn str_field_raw(body: &JsonValue, key: &str) -> Option<String> {
    match body.get(key) {
        Some(JsonValue::String(s)) => Some(s.clone()),
        Some(JsonValue::Number(n)) => Some(n.to_string()),
        Some(JsonValue::Bool(b)) => Some(b.to_string()),
        _ => None,
    }
}

/// `Number.isFinite(Number(body.width))` asal -> dimensi number bila finite.
pub fn num_field(body: &JsonValue, key: &str) -> Option<f64> {
    match body.get(key) {
        Some(v) => pg_num(v),
        None => None,
    }
}

/// `Number(v)` JS untuk nilai JSON yang relevan: number -> dirinya,
/// string numerik -> parse, selain itu NaN -> None.
fn pg_num(v: &JsonValue) -> Option<f64> {
    match v {
        JsonValue::Number(n) => n.as_f64(),
        JsonValue::String(s) => {
            let t = s.trim();
            if t.is_empty() {
                Some(0.0) // Number("") === 0 di JS
            } else {
                t.parse::<f64>().ok().filter(|n: &f64| n.is_finite())
            }
        }
        JsonValue::Bool(b) => Some(if *b { 1.0 } else { 0.0 }),
        _ => None,
    }
}

/// `body.n || 1` / `Number(body.n) || 1` asal sebagai integer.
pub fn n_or_one(body: &JsonValue) -> i64 {
    match body.get("n") {
        Some(v) => pg_num(v).map(|n| n as i64).filter(|n| *n != 0).unwrap_or(1),
        None => 1,
    }
}

/// `Math.max(1, Math.min(4, Number(body.n) || 1))` asal (media web adapters).
pub fn clamp_n_1_4(body: &JsonValue) -> u32 {
    let n = n_or_one(body);
    n.clamp(1, 4) as u32
}

/// `parseInt`-ish untuk `WxH`: JS `size.split("x").map(Number)` dipakai
/// beberapa adapter; padanan: split `x`, parse tiap sisi (NaN -> 0).
pub fn parse_size_dims(size: &str) -> (f64, f64) {
    let mut it = size.split('x');
    let w = it.next().and_then(|s| s.trim().parse::<f64>().ok()).unwrap_or(f64::NAN);
    let h = it.next().and_then(|s| s.trim().parse::<f64>().ok()).unwrap_or(f64::NAN);
    (w, h)
}

/// `PROVIDER_MEDIA[id].imageConfig` asal via registry crate-root.
pub fn image_config(id: &str) -> Option<&'static crate::registry::Value> {
    crate::registry::by_id(id).and_then(|p| p.get("imageConfig"))
}

/// `PROVIDER_MEDIA[id].imageConfig.baseUrl` asal.
pub fn image_base_url(id: &str) -> Option<&'static str> {
    image_config(id).and_then(|c| c.get("baseUrl")).and_then(|v| v.as_str())
}

/// `PROVIDER_MEDIA[id].videoConfig` asal via registry crate-root.
pub fn video_config(id: &str) -> Option<&'static crate::registry::Value> {
    crate::registry::by_id(id).and_then(|p| p.get("videoConfig"))
}

pub fn module_name() -> &'static str {
    "open-sse/handlers/imageProviders/_base.js"
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn size_to_aspect_ratio_map() {
        assert_eq!(size_to_aspect_ratio(Some("1024x1024")), "1:1");
        assert_eq!(size_to_aspect_ratio(Some("1024x1792")), "9:16");
        assert_eq!(size_to_aspect_ratio(Some("1792x1024")), "16:9");
        assert_eq!(size_to_aspect_ratio(Some("1024x1536")), "2:3");
        assert_eq!(size_to_aspect_ratio(Some("1536x1024")), "3:2");
        assert_eq!(size_to_aspect_ratio(Some("512x512")), "1:1");
        assert_eq!(size_to_aspect_ratio(None), "1:1");
    }

    #[test]
    fn cred_key_fallbacks() {
        let creds = serde_json::json!({"apiKey": "k"});
        assert_eq!(cred_key(&creds).as_deref(), Some("k"));
        let creds = serde_json::json!({"apiKey": "", "accessToken": "t"});
        assert_eq!(cred_key(&creds).as_deref(), Some("t"));
        let creds = serde_json::json!({});
        assert_eq!(cred_key(&creds), None);
    }

    #[test]
    fn media_config_reads_registry() {
        assert_eq!(image_base_url("openai"), Some("https://api.openai.com/v1/images/generations"));
        assert!(video_config("xai").is_some());
        assert!(image_config("tidak-ada-provider").is_none());
    }
}
