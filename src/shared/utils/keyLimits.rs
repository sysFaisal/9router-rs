//! Port 1:1 dari 9router `src/shared/utils/keyLimits.js` (95 baris, master).
//!
//! Per-API-key usage limit + expiry. Pure helpers shared by the /v1 gate, the
//! keys API and the dashboard. Calendar periods follow server local time
//! (same as the usage dashboard's day keys); weeks start Monday.

#![allow(dead_code)]

use chrono::{DateTime, Datelike, Local, NaiveDate, NaiveTime, TimeZone};
use serde_json::{json, Map, Value};

use crate::stub_shared_constants_apiKeys::{
    KEY_LIMIT_MAX_TOKENS, KEY_LIMIT_MAX_USD, KEY_LIMIT_RESETS, KEY_LIMIT_TYPES,
};

/// `[start, end)` of the reset period containing `now`; both null for "never".
/// `now` adalah waktu lokal yang sama seperti JS `new Date()` di server —
/// naive lokal (tanpa offset) sama dengan nilai JS per komponen kalender.
pub fn limit_period_bounds(reset: &str, now: chrono::NaiveDateTime) -> (Option<chrono::NaiveDateTime>, Option<chrono::NaiveDateTime>) {
    let (y, m, d) = (now.year(), now.month(), now.day());
    let at_midnight = |date: NaiveDate| date.and_time(NaiveTime::from_hms_opt(0, 0, 0).unwrap());
    // JS `new Date(y, m, d+1)` / `new Date(y, m, monday+7)` mengizinkan
    // overflow hari — NaiveDate + Duration memberi hasil yang sama.
    let plus_days = |date: NaiveDate, n: i64| date + chrono::Duration::days(n);
    match reset {
        "daily" => {
            let Some(start) = NaiveDate::from_ymd_opt(y, m, d) else { return (None, None) };
            (Some(at_midnight(start)), Some(at_midnight(plus_days(start, 1))))
        }
        "weekly" => {
            // JS: monday = d - ((getDay() + 6) % 7); getDay Sunday=0.
            let dow_sun0 = now.weekday().num_days_from_sunday() as i64;
            let monday = d as i64 - ((dow_sun0 + 6) % 7);
            let Some(start) = NaiveDate::from_ymd_opt(y, m, 1) else { return (None, None) };
            let start = plus_days(start, monday - 1);
            (Some(at_midnight(start)), Some(at_midnight(plus_days(start, 7))))
        }
        "monthly" => {
            let Some(start) = NaiveDate::from_ymd_opt(y, m, 1) else { return (None, None) };
            let (ny, nm) = if m == 12 { (y + 1, 1) } else { (y, m + 1) };
            let end = NaiveDate::from_ymd_opt(ny, nm, 1).unwrap_or_else(|| plus_days(start, 30));
            (Some(at_midnight(start)), Some(at_midnight(end)))
        }
        _ => (None, None),
    }
}

/// Naive lokal `now` untuk pemanggil tanpa argumen waktu eksplisit (JS default).
pub fn local_now_naive() -> chrono::NaiveDateTime {
    Local::now().naive_local()
}

/// Batas periode sebagai tanggal-waktu ber-offset lokal (untuk pemanggil
/// yang butuh `resetsAt`/`start` terformat ISO dengan offset lokal).
pub fn limit_period_bounds_local(reset: &str) -> (Option<DateTime<Local>>, Option<DateTime<Local>>) {
    let now = Local::now().naive_local();
    let (start, end) = limit_period_bounds(reset, now);
    let to_local = |d: Option<chrono::NaiveDateTime>| d.and_then(|nd| Local.from_local_datetime(&nd).earliest());
    (to_local(start), to_local(end))
}

/// JS `new Date(s)` untuk string ISO — terima `Z`, offset, dan tanggal saja.
/// `None` untuk input tak terparse (JS: Invalid Date, perbandingan false).
fn parse_js_date_ms(s: &str) -> Option<i64> {
    let s = s.trim();
    if s.is_empty() {
        return None;
    }
    if let Ok(dt) = DateTime::parse_from_rfc3339(s) {
        return Some(dt.timestamp_millis());
    }
    // Tanggal saja "YYYY-MM-DD" atau datetime naive — JS membacanya sebagai
    // UTC (tanggal) / lokal (datetime). Tanpa zona, Rust gagal parse; di
    // sini datetime naive dibaca sebagai lokal agar konsisten dengan
    // `new Date(str)` JS di server.
    if let Ok(d) = chrono::NaiveDate::parse_from_str(s, "%Y-%m-%d") {
        let nd = d.and_time(NaiveTime::from_hms_opt(0, 0, 0)?);
        return Local.from_local_datetime(&nd).single().map(|dt| dt.timestamp_millis());
    }
    if let Ok(nd) = chrono::NaiveDateTime::parse_from_str(s, "%Y-%m-%dT%H:%M:%S%.f") {
        return Local.from_local_datetime(&nd).single().map(|dt| dt.timestamp_millis());
    }
    None
}

/// `isKeyExpired(key, now)` asal: `!!key?.expiresAt && new Date(key.expiresAt) <= now`.
pub fn is_key_expired(key: &Value, now_ms: i64) -> bool {
    let Some(s) = key.get("expiresAt").and_then(Value::as_str) else { return false };
    if s.is_empty() {
        return false;
    }
    parse_js_date_ms(s).map(|t| t <= now_ms).unwrap_or(false)
}

/// `isKeyExpired(key)` dengan now default (JS `now = new Date()`).
pub fn is_key_expired_now(key: &Value) -> bool {
    is_key_expired(key, Local::now().timestamp_millis())
}

/// Usage figure the limit is measured in, from { cost, tokens }.
pub fn usage_for_limit(limit: Option<&Value>, usage: Option<&Value>) -> f64 {
    let Some(limit) = limit else { return 0.0 };
    if limit.get("type").and_then(Value::as_str) == Some("tokens") {
        usage.and_then(|u| u.get("tokens")).and_then(Value::as_f64).unwrap_or(0.0)
    } else {
        usage.and_then(|u| u.get("cost")).and_then(Value::as_f64).unwrap_or(0.0)
    }
}

fn naive_to_iso_z(nd: chrono::NaiveDateTime) -> String {
    // `nd` adalah waktu dinding LOKAL (komponen `new Date()` JS), bukan UTC.
    // `toISOString()` mengonversi ke instant UTC (mengurangi offset zona),
    // bukan menempelkan "Z" apa adanya. Menempel Z membuat `resetsAt`
    // bergeser sebesar offset (mis. WIB +7 jam).
    match Local.from_local_datetime(&nd).earliest() {
        Some(dt) => dt.with_timezone(&chrono::Utc).to_rfc3339_opts(chrono::SecondsFormat::Millis, true),
        None => String::new(),
    }
}

/// Limit state for one key, or null when it has neither a limit nor an expiry.
/// `usage` = { cost, tokens } spent in the current period.
/// `now_ms` = epoch milidetik (JS `now`); `now_naive` = komponen kalender
/// lokal yang sama seperti JS `new Date(now_ms)`.
pub fn key_limit_status(key: &Value, usage: Option<&Value>, now_ms: i64, now_naive: chrono::NaiveDateTime) -> Value {
    let limit = key.get("limit").filter(|v| !v.is_null()).cloned();
    let expires_at = key.get("expiresAt").and_then(Value::as_str).filter(|s| !s.is_empty()).map(str::to_string);
    if limit.is_none() && expires_at.is_none() {
        return Value::Null;
    }
    let expired = is_key_expired(key, now_ms);
    let expires_value = expires_at.map(Value::String).unwrap_or(Value::Null);
    let Some(limit) = limit else {
        return json!({ "expired": expired, "expiresAt": expires_value, "limit": Value::Null });
    };
    let used = usage_for_limit(Some(&limit), usage);
    let (_, end) = limit_period_bounds(limit.get("reset").and_then(Value::as_str).unwrap_or(""), now_naive);
    let limit_value = limit.get("value").and_then(Value::as_f64).unwrap_or(0.0);
    let ratio = if limit_value == 0.0 { 0.0 } else { used / limit_value };
    json!({
        "expired": expired,
        "expiresAt": expires_value,
        "limit": limit,
        "used": used,
        "ratio": ratio,
        "blocked": used >= limit_value,
        "resetsAt": end.map(naive_to_iso_z).map(Value::String).unwrap_or(Value::Null),
    })
}

/// `keyLimitStatus(key, usage)` dengan now default (JS `now = new Date()`).
pub fn key_limit_status_now(key: &Value, usage: Option<&Value>) -> Value {
    let now = Local::now();
    key_limit_status(key, usage, now.timestamp_millis(), now.naive_local())
}

/// "$3.20" / "1.2M tokens" — ponytail: `Intl.NumberFormat` currency ditiru
/// manual dengan grup ribuan `,` (format en-US); `compact` ditiru manual
/// sama seperti `format_limit_amount` lama. Perbedaan hanya pada tepi
/// pembulatan half-even Intl vs half-up Rust bila nilai tepat di tengah.
pub fn format_limit_amount(typ: &str, n: f64) -> String {
    format_limit_amount_unit(typ, n, true)
}

/// `formatLimitAmount(type, n, { unit })` asal.
pub fn format_limit_amount_unit(typ: &str, n: f64, unit: bool) -> String {
    let value = if n.is_finite() { n } else { 0.0 };
    if typ == "tokens" {
        let compact = compact_number(value);
        if unit { format!("{compact} tokens") } else { compact }
    } else {
        format!("${}", format_usd(value))
    }
}

fn format_usd(v: f64) -> String {
    let negative = v.is_sign_negative() && v != 0.0;
    let s = format!("{:.2}", v.abs());
    let (int_part, frac) = match s.split_once('.') {
        Some((i, f)) => (i, f),
        None => (s.as_str(), "00"),
    };
    let mut grouped = String::new();
    for (i, ch) in int_part.chars().rev().enumerate() {
        if i > 0 && i % 3 == 0 {
            grouped.push(',');
        }
        grouped.push(ch);
    }
    let grouped: String = grouped.chars().rev().collect();
    if negative {
        format!("-{grouped}.{frac}")
    } else {
        format!("{grouped}.{frac}")
    }
}

fn compact_number(n: f64) -> String {
    let abs = n.abs();
    let (v, suffix) = if abs >= 1e9 {
        (n / 1e9, "B")
    } else if abs >= 1e6 {
        (n / 1e6, "M")
    } else if abs >= 1e3 {
        (n / 1e3, "K")
    } else {
        return format_int(n);
    };
    let s = format!("{v:.1}");
    let s = s.trim_end_matches(".0").to_string();
    format!("{s}{suffix}")
}

fn format_int(n: f64) -> String {
    if n.fract() == 0.0 {
        format!("{}", n as i64)
    } else {
        format!("{n:.1}").trim_end_matches('0').trim_end_matches('.').to_string()
    }
}

/// JS `Number(value)` untuk input JSON: string numerik diterima, boolean
/// 1/0, null 0, array/objek NaN (ditolak caller).
fn js_number(v: &Value) -> f64 {
    match v {
        Value::Number(n) => n.as_f64().unwrap_or(f64::NAN),
        Value::String(s) => s.trim().parse::<f64>().unwrap_or(f64::NAN),
        Value::Bool(b) => if *b { 1.0 } else { 0.0 },
        Value::Null => 0.0,
        _ => f64::NAN,
    }
}

/// `parseLimit(input)` asal (privat di JS) — pub di sini hanya agar
/// re-export route keys lama tetap tersedia; bukan API upstream baru.
pub fn parse_limit(input: &Value) -> Result<Value, String> {
    // Input null ditangani caller (validate mengizinkan null → null).
    let Some(obj) = input.as_object() else {
        return Err("limit must be an object or null".to_string());
    };
    let (type_values, reset_values) = (
        KEY_LIMIT_TYPES.map(|(v, _)| v),
        KEY_LIMIT_RESETS.map(|(v, _, _)| v),
    );
    let type_ = obj.get("type").and_then(Value::as_str).unwrap_or("");
    if !type_values.contains(&type_) {
        return Err(format!("limit.type must be one of: {}", type_values.join(", ")));
    }
    let reset = obj.get("reset").and_then(Value::as_str).unwrap_or("");
    if !reset_values.contains(&reset) {
        return Err(format!("limit.reset must be one of: {}", reset_values.join(", ")));
    }
    let value = obj.get("value").cloned().unwrap_or(Value::Null);
    let n = js_number(&value);
    let max = if type_ == "usd" { KEY_LIMIT_MAX_USD } else { KEY_LIMIT_MAX_TOKENS };
    if !n.is_finite() || n <= 0.0 || n > max {
        return Err(format!("Limit must be greater than 0 and at most {}", max as i64));
    }
    if type_ == "tokens" && n.fract() != 0.0 {
        return Err("Token limit must be a whole number".to_string());
    }
    Ok(json!({ "type": type_, "value": n, "reset": reset }))
}

/// Validates the optional `modelLimits` array:
/// `[{ model, type, value, reset }]`. Model names are trimmed, duplicates
/// (case-insensitive) rejected. `null` clears to `[]`.
pub fn parse_model_limits(input: &Value) -> Result<Value, String> {
    if input.is_null() {
        return Ok(Value::Array(vec![]));
    }
    let Some(arr) = input.as_array() else {
        return Err("modelLimits must be an array or null".to_string());
    };
    if arr.len() > 100 {
        return Err("modelLimits must contain at most 100 entries".to_string());
    }
    let mut seen = std::collections::HashSet::new();
    let mut out = Vec::with_capacity(arr.len());
    for (idx, entry) in arr.iter().enumerate() {
        let Some(obj) = entry.as_object() else {
            return Err(format!("modelLimits[{idx}] must be an object"));
        };
        let model = obj.get("model").and_then(Value::as_str).unwrap_or("").trim().to_string();
        if model.is_empty() {
            return Err(format!("modelLimits[{idx}].model is required"));
        }
        if model.chars().count() > 200 {
            return Err(format!("modelLimits[{idx}].model is too long"));
        }
        let key = model.to_lowercase();
        if !seen.insert(key) {
            return Err(format!("Duplicate model limit for \"{model}\""));
        }
        let limit = parse_limit(entry)?;
        let mut out_obj = limit.as_object().cloned().unwrap_or_default();
        out_obj.insert("model".into(), Value::String(model));
        out.push(Value::Object(out_obj));
    }
    Ok(Value::Array(out))
}

/// Validates `limit` / `expiresAt` from a create/update body. Only present
/// fields are returned. Mengembalikan `{ ok, value }` asal dipangkas Rust
/// menjadi `Result` — pola repo (`parse_limit` lama).
pub fn validate_key_limit_input(body: &Value) -> Result<Value, String> {
    let mut value = Map::new();
    if let Some(limit) = body.get("limit") {
        if limit.is_null() {
            value.insert("limit".into(), Value::Null);
        } else {
            value.insert("limit".into(), parse_limit(limit)?);
        }
    }
    if let Some(exp) = body.get("expiresAt") {
        if exp.is_null() || exp == &json!("") {
            value.insert("expiresAt".into(), Value::Null);
        } else {
            let Some(s) = exp.as_str() else {
                return Err("expiresAt must be a valid date".to_string());
            };
            let Some(ms) = parse_js_date_ms(s) else {
                return Err("expiresAt must be a valid date".to_string());
            };
            let dt = DateTime::from_timestamp_millis(ms).unwrap_or_default();
            value.insert("expiresAt".into(), json!(dt.to_rfc3339_opts(chrono::SecondsFormat::Millis, true)));
        }
    }
    if let Some(model_limits) = body.get("modelLimits") {
        value.insert("modelLimits".into(), parse_model_limits(model_limits)?);
    }
    Ok(Value::Object(value))
}

pub fn module_name() -> &'static str {
    "src/shared/utils/keyLimits.js"
}

#[cfg(test)]
mod tests {
    use super::*;

    fn naive(y: i32, m: u32, d: u32) -> chrono::NaiveDateTime {
        chrono::NaiveDate::from_ymd_opt(y, m, d).unwrap().and_hms_opt(0, 0, 0).unwrap()
    }

    #[test]
    fn period_bounds_daily_weekly_monthly() {
        // 2026-12-15 adalah Selasa (getDay=2 → monday offset 1).
        let now = naive(2026, 12, 15);
        let (s, e) = limit_period_bounds("daily", now);
        assert_eq!(s, Some(naive(2026, 12, 15)));
        assert_eq!(e, Some(naive(2026, 12, 16)));
        let (s, e) = limit_period_bounds("weekly", now);
        assert_eq!(s, Some(naive(2026, 12, 14)));
        assert_eq!(e, Some(naive(2026, 12, 21)));
        let (s, e) = limit_period_bounds("monthly", now);
        assert_eq!(s, Some(naive(2026, 12, 1)));
        assert_eq!(e, Some(naive(2027, 1, 1)));
        assert_eq!(limit_period_bounds("never", now), (None, None));
    }

    #[test]
    fn status_expired_and_blocked() {
        let now_ms = naive(2026, 12, 15).and_utc().timestamp_millis();
        let past = json!({ "expiresAt": "2020-01-01T00:00:00.000Z" });
        assert!(is_key_expired(&past, now_ms));
        let key = json!({ "expiresAt": "2999-01-01T00:00:00.000Z", "limit": { "type": "tokens", "value": 100, "reset": "never" } });
        let st = key_limit_status(&key, Some(&json!({ "tokens": 150 })), now_ms, naive(2026, 12, 15));
        assert_eq!(st["blocked"], json!(true));
        assert_eq!(st["used"], json!(150.0));
        assert_eq!(st["resetsAt"], Value::Null);
        assert_eq!(key_limit_status(&json!({}), None, now_ms, naive(2026, 12, 15)), Value::Null);
    }

    #[test]
    fn validate_and_format() {
        assert_eq!(format_limit_amount("tokens", 1_200_000.0), "1.2M tokens");
        assert_eq!(format_limit_amount("usd", 3.2), "$3.20");
        assert_eq!(format_limit_amount("usd", 1234.5), "$1,234.50");
        let ok = validate_key_limit_input(&json!({ "limit": { "type": "usd", "value": 10, "reset": "monthly" }, "expiresAt": "" })).unwrap();
        assert_eq!(ok["expiresAt"], Value::Null);
        assert!(validate_key_limit_input(&json!({ "limit": { "type": "eur", "value": 10, "reset": "monthly" } })).is_err());
        assert!(validate_key_limit_input(&json!({ "limit": { "type": "tokens", "value": 1.5, "reset": "never" } })).is_err());
        assert!(validate_key_limit_input(&json!({ "expiresAt": "not-a-date" })).is_err());
    }
}
