//! port dari 9router `open-sse/services/usage/shared.js` (70 baris) — helpers usage bersama.
//!
//! Mapping: `U -> u` (registry `transport.usage` provider), `parseResetTime ->
//! parse_reset_time`, `toFiniteNumber -> to_finite_number`,
//! `normalizeCloudCodeProjectId -> normalize_cloud_code_project_id`,
//! `fetchWithTimeout -> fetch_with_timeout`.
//!
//! Perbedaan yang dipaksa bahasa:
//! - Nilai JS apa pun masuk sebagai `&serde_json::Value` (atau `Option`):
//!   `to_finite_number` mengembalikan `f64` (asal mengembalikan nilai asal apa
//!   adanya bila number finite; pemanggil menaruhnya ke field JSON numerik).
//!   String numerik diparse `f64`. Boolean/object/null -> fallback.
//! - `parse_reset_time`: number = epoch (detik bila < 1e12, ms bila >=);
//!   string digit = epoch sama; string lain = parse tanggal (`Date.parse`:
//!   ISO/RFC3339/RFC2822/fallback format JS umum via chrono); Date JS tidak ada
//!   padanan (nilai selalu Value). Hasil selalu ISO-8601 UTC format JS
//!   (`...Z`, milidetik). Kegagalan -> `None` (asal: catch -> null).
//! - `fetch_with_timeout`: `AbortController` asal dipetakan ke
//!   `tokio::time::timeout` atas `proxy_aware_fetch` (padanan
//!   `utils/proxyFetch.rs` tree ini, module `open_sse_utils_proxy_fetch`).
//! ponytail: dependensi eksternal folder ini (`providers/index.js`,
//! `utils/proxyFetch.js`) diport sebagai `crate::registry` (registry statis
//! terdaftar di `src/main.rs`) dan `crate::open_sse_utils_proxy_fetch`.

#![allow(dead_code)]

use std::time::Duration;

use serde_json::Value as JsonValue;

use crate::open_sse_utils_proxy_fetch::{proxy_aware_fetch, ProxyAwareFetchOptions, ProxyOptions};

/// `U(id)` asal: `PROVIDERS[id]?.usage || {}` — block `transport.usage` registry
/// provider sebagai JSON `serde_json::Value`. Provider tanpa usage/unknown -> `{}`.
pub fn u(id: &str) -> JsonValue {
    crate::registry::by_id(id)
        .and_then(|d| d.jget(&["transport", "usage"]))
        .map(registry_value_to_json)
        .unwrap_or(JsonValue::Object(Default::default()))
}

/// Konversi statis `crate::registry::Value` -> `serde_json::Value` (helper
/// bersama; file usage lain memakai salinan lokal 2 baris bila perlu).
pub fn registry_value_to_json(value: &crate::registry::Value) -> JsonValue {
    use crate::registry::Value as V;
    match value {
        V::Null => JsonValue::Null,
        V::Bool(b) => JsonValue::Bool(*b),
        V::Int(n) => JsonValue::from(*n),
        V::Float(f) => serde_json::Number::from_f64(*f).map(JsonValue::Number).unwrap_or(JsonValue::Null),
        V::Str(s) => JsonValue::String(s.to_string()),
        V::Arr(items) => JsonValue::Array(items.iter().map(registry_value_to_json).collect()),
        V::Obj(pairs) => {
            let mut map = serde_json::Map::new();
            for (k, v) in *pairs {
                map.insert(k.to_string(), registry_value_to_json(v));
            }
            JsonValue::Object(map)
        }
    }
}

/// `u_str(id, key)`: field string dari `U(id)` (shortcut pemanggil).
pub fn u_str(id: &str, key: &str) -> Option<String> {
    u(id).get(key).and_then(JsonValue::as_str).map(str::to_string)
}

/// `toFiniteNumber(value, fallback = 0)` asal.
pub fn to_finite_number(value: Option<&JsonValue>, fallback: f64) -> f64 {
    match value {
        Some(JsonValue::Number(n)) => n.as_f64().filter(|f| f.is_finite()).unwrap_or(fallback),
        Some(JsonValue::String(s)) if !s.trim().is_empty() => {
            s.trim().parse::<f64>().ok().filter(|f| f.is_finite()).unwrap_or(fallback)
        }
        _ => fallback,
    }
}

/// Versi `to_finite_number` atas field object: `toFiniteNumber(obj[key])`
/// dengan fallback bawaan 0 (pemakaian terbanyak di file usage).
pub fn num_field(obj: &JsonValue, key: &str) -> f64 {
    to_finite_number(obj.get(key), 0.0)
}

/// `Number(value)` JS atas `&Value` -> `Option<f64>` (None = NaN):
/// number -> nilai; string -> parse (string kosong -> 0 seperti JS
/// `Number("")`, tapi pemanggil yang butuh presence memeriksa sendiri);
/// bool -> 1/0; null -> 0; object/array -> NaN kecuali array 1-elemen numerik
/// (disederhanakan: NaN — tidak ada pemakai usage untuk bentuk itu).
pub fn js_number(value: Option<&JsonValue>) -> Option<f64> {
    match value {
        Some(JsonValue::Number(n)) => n.as_f64(),
        Some(JsonValue::String(s)) => {
            let t = s.trim();
            if t.is_empty() {
                Some(0.0)
            } else {
                t.parse::<f64>().ok()
            }
        }
        Some(JsonValue::Bool(b)) => Some(if *b { 1.0 } else { 0.0 }),
        Some(JsonValue::Null) => Some(0.0),
        _ => None,
    }
}

/// Format milidetik epoch -> ISO string format JS (`toISOString()`:
/// `YYYY-MM-DDTHH:mm:ss.sssZ`). `None` bila di luar rentang Date JS
/// (±8.64e15 ms) atau bukan finite.
pub fn iso_from_ms(ms: f64) -> Option<String> {
    if !ms.is_finite() || ms.abs() > 8_640_000_000_000_000.0 {
        return None;
    }
    let secs = (ms / 1000.0).floor() as i64;
    let millis = (ms - secs as f64 * 1000.0).round() as i64;
    let (secs, millis) = if millis >= 1000 {
        (secs + 1, millis - 1000)
    } else if millis < 0 {
        (secs - 1, millis + 1000)
    } else {
        (secs, millis)
    };
    chrono::DateTime::from_timestamp(secs, 0).map(|dt| {
        let base = dt.format("%Y-%m-%dT%H:%M:%S").to_string();
        format!("{base}.{millis:03}Z")
    })
}

/// `parseResetTime(resetValue)` asal (lihat header modul).
pub fn parse_reset_time(reset_value: Option<&JsonValue>) -> Option<String> {
    let value = reset_value?;
    if value.is_null() {
        return None;
    }
    match value {
        JsonValue::Number(n) => {
            let v = n.as_f64()?;
            if !v.is_finite() {
                return None;
            }
            iso_from_ms(if v < 1e12 { v * 1000.0 } else { v })
        }
        JsonValue::String(s) => {
            if s.is_empty() {
                return None;
            }
            if s.bytes().all(|b| b.is_ascii_digit()) {
                let v: f64 = s.parse().ok()?;
                return iso_from_ms(if v < 1e12 { v * 1000.0 } else { v });
            }
            parse_date_string(s).map(|ms| iso_from_ms(ms)).unwrap_or(None)
        }
        _ => None,
    }
}

/// `Date.parse` JS untuk format yang relevan dari provider usage:
/// ISO 8601 (dengan/kurang timezone), RFC 2822, dan format tanggal JS umum
/// (`2026-09-16`, `2026-09-16 12:00:00`). Mengembalikan epoch ms.
fn parse_date_string(s: &str) -> Option<f64> {
    let t = s.trim();
    if let Ok(dt) = chrono::DateTime::parse_from_rfc3339(t) {
        return Some(dt.timestamp_millis() as f64);
    }
    if let Ok(dt) = chrono::DateTime::parse_from_rfc2822(t) {
        return Some(dt.timestamp_millis() as f64);
    }
    // ISO tanpa timezone / tanggal saja (JS memperlakukannya sebagai UTC untuk
    // bentuk ISO date-only; bentuk datetime tanpa tz JS perlakukan lokal —
    // usage provider selalu mengirim tz atau date-only).
    for fmt in ["%Y-%m-%dT%H:%M:%S%.f", "%Y-%m-%dT%H:%M:%S", "%Y-%m-%d %H:%M:%S%.f", "%Y-%m-%d %H:%M:%S", "%Y-%m-%d %H:%M", "%Y-%m-%d"] {
        let parsed = if fmt.contains('T') || fmt.contains(' ') && fmt.contains(':') {
            chrono::NaiveDateTime::parse_from_str(t, fmt).ok().map(|n| n.and_utc().timestamp_millis() as f64)
        } else {
            chrono::NaiveDate::parse_from_str(t, fmt).ok().map(|d| d.and_hms_opt(0, 0, 0).unwrap().and_utc().timestamp_millis() as f64)
        };
        if let Some(ms) = parsed {
            return Some(ms);
        }
    }
    // Bentuk dengan offset tanpa colon (`+0000`) atau `Z` di belakang naive.
    let normalized = t.strip_suffix('Z').unwrap_or(t);
    if let Ok(dt) = chrono::DateTime::parse_from_str(normalized, "%Y-%m-%dT%H:%M:%S%.f%:z") {
        return Some(dt.timestamp_millis() as f64);
    }
    None
}

/// `normalizeCloudCodeProjectId(project)` asal.
pub fn normalize_cloud_code_project_id(project: Option<&JsonValue>) -> Option<String> {
    match project {
        Some(JsonValue::String(s)) => {
            let t = s.trim();
            if t.is_empty() { None } else { Some(t.to_string()) }
        }
        Some(JsonValue::Object(_)) => {
            let id = project.and_then(|p| p.get("id")).and_then(JsonValue::as_str)?;
            let t = id.trim();
            if t.is_empty() { None } else { Some(t.to_string()) }
        }
        _ => None,
    }
}

/// `fetchWithTimeout(url, opts, ms = 10000, proxyOptions)` asal.
pub async fn fetch_with_timeout(
    url: &str,
    options: &ProxyAwareFetchOptions,
    ms: u64,
    proxy_options: Option<&ProxyOptions>,
) -> Result<reqwest::Response, String> {
    match tokio::time::timeout(Duration::from_millis(ms), proxy_aware_fetch(url, options, proxy_options)).await {
        Ok(result) => result,
        Err(_) => Err("The operation was aborted due to timeout".to_string()),
    }
}

pub fn module_name() -> &'static str {
    "open-sse/services/usage/shared.js"
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn parse_reset_time_variants() {
        // number detik vs ms
        assert_eq!(parse_reset_time(Some(&json!(1700000000))), Some("2023-11-14T22:13:20.000Z".into()));
        assert_eq!(parse_reset_time(Some(&json!(1700000000000u64))), Some("2023-11-14T22:13:20.000Z".into()));
        // string digit
        assert_eq!(parse_reset_time(Some(&json!("1700000000"))), Some("2023-11-14T22:13:20.000Z".into()));
        // string ISO
        assert_eq!(parse_reset_time(Some(&json!("2026-09-16T00:00:00.000Z"))), Some("2026-09-16T00:00:00.000Z".into()));
        assert_eq!(parse_reset_time(Some(&json!("2026-09-16"))), Some("2026-09-16T00:00:00.000Z".into()));
        // kosong/tak terparse
        assert_eq!(parse_reset_time(None), None);
        assert_eq!(parse_reset_time(Some(&json!(null))), None);
        assert_eq!(parse_reset_time(Some(&json!(""))), None);
        assert_eq!(parse_reset_time(Some(&json!("bukan tanggal"))), None);
        assert_eq!(parse_reset_time(Some(&json!(true))), None);
    }

    #[test]
    fn to_finite_number_variants() {
        assert_eq!(to_finite_number(Some(&json!(3.5)), 0.0), 3.5);
        assert_eq!(to_finite_number(Some(&json!(" 4.25 ")), 0.0), 4.25);
        assert_eq!(to_finite_number(Some(&json!("abc")), 7.0), 7.0);
        assert_eq!(to_finite_number(Some(&json!(null)), 7.0), 7.0);
        assert_eq!(to_finite_number(None, 7.0), 7.0);
        assert_eq!(to_finite_number(Some(&json!(true)), 7.0), 7.0);
    }

    #[test]
    fn normalize_project_id_variants() {
        assert_eq!(normalize_cloud_code_project_id(Some(&json!("  proj "))).unwrap(), "proj");
        assert_eq!(normalize_cloud_code_project_id(Some(&json!({"id": " p2 "}))).unwrap(), "p2");
        assert_eq!(normalize_cloud_code_project_id(Some(&json!({"id": "  "}))), None);
        assert_eq!(normalize_cloud_code_project_id(Some(&json!(42))), None);
        assert_eq!(normalize_cloud_code_project_id(None), None);
    }

    #[test]
    fn js_number_variants() {
        assert_eq!(js_number(Some(&json!(2))), Some(2.0));
        assert_eq!(js_number(Some(&json!("3"))), Some(3.0));
        assert_eq!(js_number(Some(&json!(""))), Some(0.0));
        assert_eq!(js_number(Some(&json!(null))), Some(0.0));
        assert_eq!(js_number(Some(&json!(true))), Some(1.0));
        assert_eq!(js_number(Some(&json!({"a": 1}))), None);
    }
}
