//! port dari 9router `open-sse/services/usage/groq.js` (133 baris) — Groq usage
//! dari header `x-ratelimit-*` respons models list (bukan body).
//!
//! Mapping: `parseGroqDurationMs -> parse_groq_duration_ms`,
//! `resetAtFromDuration -> reset_at_from_duration`,
//! `buildRateLimitQuota -> build_rate_limit_quota`,
//! `getGroqUsage -> get_groq_usage`.
//! `resetAtFromDuration` memakai `now()` pemanggil (asal `Date.now()`).

#![allow(dead_code)]

use serde_json::{json, Map, Value as JsonValue};

use crate::open_sse_services_usage_shared::u_str;
use crate::open_sse_utils_proxy_fetch::{proxy_aware_fetch, ProxyAwareFetchOptions, ProxyOptions};
use crate::open_sse_executors::base::Headers;

fn msg(message: impl Into<String>) -> JsonValue {
    json!({ "message": message.into() })
}

/// `parseGroqDurationMs(value)` asal: komponen durasi Go-style
/// (`(\d+(\.\d+)?)(ms|s|m|h)`) dijumlahkan ke total ms; tanpa match -> `None`.
/// Tanpa regex (manual scan setara pola asal).
pub fn parse_groq_duration_ms(value: Option<&str>) -> Option<f64> {
    let value = value?.trim();
    if value.is_empty() {
        return None;
    }
    let bytes = value.as_bytes();
    let mut total_ms = 0.0f64;
    let mut matched = false;
    let mut i = 0;
    while i < bytes.len() {
        // Cari awal angka (digit) — pola butuh angka sebelum unit.
        if !bytes[i].is_ascii_digit() {
            i += 1;
            continue;
        }
        let start = i;
        while i < bytes.len() && bytes[i].is_ascii_digit() {
            i += 1;
        }
        if i < bytes.len() && bytes[i] == b'.' {
            // `\.\d+` butuh minimal satu digit setelah titik.
            let mut j = i + 1;
            if j < bytes.len() && bytes[j].is_ascii_digit() {
                while j < bytes.len() && bytes[j].is_ascii_digit() {
                    j += 1;
                }
                i = j;
            }
        }
        let amount: f64 = value[start..i].parse().ok()?;
        // Unit: "ms" lebih dulu (asal alternasi `ms|s|m|h` — regex engine
        // mencoba berurutan, "ms" menang atas "m" untuk input "ms").
        let (unit_ms, consumed) = if value[i..].starts_with("ms") {
            (1.0, 2)
        } else if value[i..].starts_with('s') {
            (1000.0, 1)
        } else if value[i..].starts_with('m') {
            (60000.0, 1)
        } else if value[i..].starts_with('h') {
            (3600000.0, 1)
        } else {
            // Angka tanpa unit valid: regex tidak match di posisi ini;
            // lanjut scan dari setelah angka (seperti regex global).
            continue;
        };
        total_ms += amount * unit_ms;
        matched = true;
        i += consumed;
    }
    if matched { Some(total_ms) } else { None }
}

/// `resetAtFromDuration(value, nowMs)` asal.
pub fn reset_at_from_duration(value: Option<&str>, now_ms: f64) -> Option<String> {
    let ms = parse_groq_duration_ms(value)?;
    crate::open_sse_services_usage_shared::iso_from_ms(now_ms + ms)
}

/// Lookup header case-insensitive pada `HeaderMap` (reqwest `headers.get` asal).
fn header_get(headers: &reqwest::header::HeaderMap, key: &str) -> Option<String> {
    headers
        .get(key)
        .and_then(|v| v.to_str().ok())
        .map(str::to_string)
}

/// `buildRateLimitQuota(headers, limitKey, remainingKey, resetKey)` asal.
/// Header absen/non-numerik -> `None` (asal memeriksa presence eksplisit).
pub fn build_rate_limit_quota(
    headers: &reqwest::header::HeaderMap,
    limit_key: &str,
    remaining_key: &str,
    reset_key: &str,
    now_ms: f64,
) -> Option<JsonValue> {
    let limit_raw = header_get(headers, limit_key)?;
    let remaining_raw = header_get(headers, remaining_key)?;
    let limit: f64 = limit_raw.trim().parse().ok()?;
    let remaining: f64 = remaining_raw.trim().parse().ok()?;
    if !limit.is_finite() || !remaining.is_finite() {
        return None;
    }
    Some(json!({
        "used": (limit - remaining).max(0.0),
        "total": limit,
        "resetAt": reset_at_from_duration(header_get(headers, reset_key).as_deref(), now_ms)
            .map(JsonValue::String)
            .unwrap_or(JsonValue::Null),
        "unlimited": false,
    }))
}

fn now_ms() -> f64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as f64)
        .unwrap_or(0.0)
}

/// `getGroqUsage(apiKey, proxyOptions)` asal.
pub async fn get_groq_usage(api_key: Option<&str>, proxy_options: Option<&ProxyOptions>) -> JsonValue {
    let Some(api_key) = api_key.filter(|s| !s.trim().is_empty()) else {
        return msg("Groq API key not available. Add a key to view usage.");
    };
    let url = u_str("groq", "url").unwrap_or_default();
    let mut headers = Headers::new();
    headers.set("Authorization", &format!("Bearer {}", api_key.trim()));
    headers.set("Accept", "application/json");
    let options = ProxyAwareFetchOptions { method: Some("GET".to_string()), headers, body: None, ..Default::default() };
    let response = match proxy_aware_fetch(&url, &options, proxy_options).await {
        Ok(r) => r,
        Err(e) => return msg(format!("Groq error: {e}")),
    };
    let status = response.status().as_u16();
    if status == 401 || status == 403 {
        return json!({
            "plan": "Groq",
            "message": "Groq authentication failed. Check the API key.",
        });
    }
    if !response.status().is_success() {
        let err_text = response.text().await.unwrap_or_default();
        let trimmed = err_text.trim();
        return json!({
            "plan": "Groq",
            "message": if trimmed.is_empty() {
                format!("Groq usage API error ({status})")
            } else {
                format!("Groq usage API error ({status}): {}", &trimmed[..trimmed.len().min(120)])
            },
        });
    }
    let headers_map = response.headers().clone();
    // Drain body seperti asal (connection release).
    let _ = response.text().await;
    let now = now_ms();
    let requests = build_rate_limit_quota(
        &headers_map,
        "x-ratelimit-limit-requests",
        "x-ratelimit-remaining-requests",
        "x-ratelimit-reset-requests",
        now,
    );
    let tokens = build_rate_limit_quota(
        &headers_map,
        "x-ratelimit-limit-tokens",
        "x-ratelimit-remaining-tokens",
        "x-ratelimit-reset-tokens",
        now,
    );
    if requests.is_none() && tokens.is_none() {
        return json!({
            "plan": "Groq",
            "message": "Groq connected. No rate-limit data reported for this key yet.",
            "quotas": {},
        });
    }
    let mut quotas = Map::new();
    if let Some(r) = requests {
        quotas.insert("Requests".to_string(), r);
    }
    if let Some(t) = tokens {
        quotas.insert("Tokens".to_string(), t);
    }
    json!({ "plan": "Groq", "quotas": JsonValue::Object(quotas) })
}

pub fn module_name() -> &'static str {
    "open-sse/services/usage/groq.js"
}

#[cfg(test)]
mod tests {
    use super::*;

    fn header_map(pairs: &[(&str, &str)]) -> reqwest::header::HeaderMap {
        let mut map = reqwest::header::HeaderMap::new();
        for (k, v) in pairs {
            map.insert(
                reqwest::header::HeaderName::from_bytes(k.as_bytes()).unwrap(),
                reqwest::header::HeaderValue::from_str(v).unwrap(),
            );
        }
        map
    }

    #[test]
    fn duration_parsing() {
        assert_eq!(parse_groq_duration_ms(Some("2m59.56s")), Some(179560.0));
        assert_eq!(parse_groq_duration_ms(Some("7.66s")), Some(7660.0));
        assert_eq!(parse_groq_duration_ms(Some("1h30m")), Some(5400000.0));
        assert_eq!(parse_groq_duration_ms(Some("500ms")), Some(500.0));
        assert_eq!(parse_groq_duration_ms(Some("2m")), Some(120000.0));
        assert_eq!(parse_groq_duration_ms(Some("")), None);
        assert_eq!(parse_groq_duration_ms(Some("abc")), None);
        assert_eq!(parse_groq_duration_ms(Some("10x")), None);
        assert_eq!(parse_groq_duration_ms(None), None);
    }

    #[test]
    fn quota_from_headers() {
        let now = 1700000000000.0;
        let headers = header_map(&[
            ("x-ratelimit-limit-requests", "100"),
            ("x-ratelimit-remaining-requests", "40"),
            ("x-ratelimit-reset-requests", "1m"),
            ("x-ratelimit-limit-tokens", "1000"),
            ("x-ratelimit-remaining-tokens", "250"),
        ]);
        let q = build_rate_limit_quota(&headers, "x-ratelimit-limit-requests", "x-ratelimit-remaining-requests", "x-ratelimit-reset-requests", now).unwrap();
        assert_eq!(q["used"], json!(60.0));
        assert_eq!(q["total"], json!(100.0));
        assert_eq!(q["resetAt"], json!("2023-11-14T22:14:20.000Z"));
        let t = build_rate_limit_quota(&headers, "x-ratelimit-limit-tokens", "x-ratelimit-remaining-tokens", "x-ratelimit-reset-tokens", now).unwrap();
        assert_eq!(t["used"], json!(750.0));
        assert_eq!(t["resetAt"], JsonValue::Null);
        // header absen -> None (tidak jadi quota 0)
        assert!(build_rate_limit_quota(&headers, "x-absent", "x-absent-2", "x-absent-3", now).is_none());
    }
}
