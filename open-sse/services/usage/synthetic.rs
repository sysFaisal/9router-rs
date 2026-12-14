//! port dari 9router `open-sse/services/usage/synthetic.js` (130 baris) —
//! `GET https://api.synthetic.new/v2/quotas` (URL dari registry `U`).
//!
//! Mapping: `countQuota -> count_quota`, `weeklyQuota -> weekly_quota`,
//! `pick -> pick`, `getSyntheticUsage -> get_synthetic_usage`.

#![allow(dead_code)]

use serde_json::{json, Map, Value as JsonValue};

use crate::open_sse_services_usage_shared::{fetch_with_timeout, parse_reset_time, to_finite_number, u_str};
use crate::open_sse_utils_proxy_fetch::{ProxyAwareFetchOptions, ProxyOptions};
use crate::open_sse_executors::base::Headers;

const PLAN: &str = "Synthetic";
const REQUEST_BUCKETS: &[(&str, &str)] = &[
    ("Subscription", "subscription"),
    ("Search (hourly)", "search.hourly"),
];

fn pick<'a>(obj: &'a JsonValue, path: &str) -> Option<&'a JsonValue> {
    let mut cur = Some(obj);
    for key in path.split('.') {
        cur = cur.and_then(|v| v.get(key));
    }
    cur
}

/// `countQuota(bucket)` asal: limit <= 0 -> skip (bukan row 0/0).
pub fn count_quota(bucket: Option<&JsonValue>) -> Option<JsonValue> {
    let bucket = bucket?.as_object()?;
    let total = to_finite_number(bucket.get("limit"), 0.0);
    if total <= 0.0 {
        return None;
    }
    let used = to_finite_number(bucket.get("requests"), 0.0).clamp(0.0, total);
    let remaining_percentage = (((total - used) / total) * 100.0).round();
    Some(json!({
        "used": used,
        "total": total,
        "remainingPercentage": remaining_percentage,
        "resetAt": parse_reset_time(bucket.get("renewsAt")).map(JsonValue::String).unwrap_or(JsonValue::Null),
        "unlimited": false,
    }))
}

/// `weeklyQuota(weekly)` asal: `percentRemaining` absen -> skip baris.
pub fn weekly_quota(weekly: Option<&JsonValue>) -> Option<JsonValue> {
    let weekly = weekly?.as_object()?;
    let raw = weekly.get("percentRemaining")?;
    if raw.is_null() || raw.as_str().map(|s| s.is_empty()).unwrap_or(false) {
        return None;
    }
    let remaining_percentage = to_finite_number(Some(raw), 0.0).clamp(0.0, 100.0);
    Some(json!({
        "used": ((100.0 - remaining_percentage) * 100.0).round() / 100.0,
        "total": 100,
        "remainingPercentage": remaining_percentage,
        "resetAt": parse_reset_time(weekly.get("nextRegenAt")).map(JsonValue::String).unwrap_or(JsonValue::Null),
        "unlimited": false,
    }))
}

fn msg(message: impl Into<String>) -> JsonValue {
    json!({ "message": message.into() })
}

/// `getSyntheticUsage(apiKey, proxyOptions)` asal.
pub async fn get_synthetic_usage(api_key: Option<&str>, proxy_options: Option<&ProxyOptions>) -> JsonValue {
    let Some(api_key) = api_key.filter(|s| !s.trim().is_empty()) else {
        return msg("Synthetic API key not available. Add a key to view usage.");
    };
    let url = u_str("synthetic", "url").unwrap_or_default();
    let mut headers = Headers::new();
    headers.set("Authorization", &format!("Bearer {}", api_key.trim()));
    headers.set("Accept", "application/json");
    let options = ProxyAwareFetchOptions { method: Some("GET".to_string()), headers, body: None, ..Default::default() };
    let response = match fetch_with_timeout(&url, &options, 10000, proxy_options).await {
        Ok(r) => r,
        Err(e) => return json!({ "plan": PLAN, "message": format!("Synthetic error: {e}") }),
    };
    let status = response.status().as_u16();
    if status == 401 || status == 403 {
        return json!({ "plan": PLAN, "message": "Synthetic authentication failed. Check the API key." });
    }
    if !response.status().is_success() {
        let err_text = response.text().await.unwrap_or_default();
        let trimmed = err_text.trim();
        return json!({
            "plan": PLAN,
            "message": if trimmed.is_empty() {
                format!("Synthetic quotas API error ({status})")
            } else {
                format!("Synthetic quotas API error ({status}): {}", &trimmed[..trimmed.len().min(120)])
            },
        });
    }
    let data: JsonValue = match response.json().await {
        Ok(v) => v,
        Err(_) => return json!({ "plan": PLAN, "message": "Synthetic quotas response was not JSON." }),
    };
    if !data.is_object() {
        return json!({ "plan": PLAN, "message": "Synthetic quotas response was not JSON." });
    }
    let mut quotas = Map::new();
    for (name, path) in REQUEST_BUCKETS {
        if let Some(quota) = count_quota(pick(&data, path)) {
            quotas.insert(name.to_string(), quota);
        }
    }
    if let Some(weekly) = weekly_quota(data.get("planWeeklyLimit")) {
        quotas.insert("Weekly".to_string(), weekly);
    }
    if quotas.is_empty() {
        return json!({
            "plan": PLAN,
            "message": "Synthetic connected. No quota data reported for this key.",
            "quotas": {},
        });
    }
    json!({ "plan": PLAN, "quotas": JsonValue::Object(quotas) })
}

pub fn module_name() -> &'static str {
    "open-sse/services/usage/synthetic.js"
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quota_parsing() {
        let sub = json!({"limit": 500, "requests": 125, "renewsAt": "2026-12-01T00:00:00Z"});
        let q = count_quota(Some(&sub)).unwrap();
        assert_eq!(q["used"], json!(125.0));
        assert_eq!(q["total"], json!(500.0));
        assert_eq!(q["remainingPercentage"], json!(75.0));
        assert_eq!(q["resetAt"], json!("2026-12-01T00:00:00.000Z"));
        // limit 0/absen -> None; used di-clamp ke total
        assert!(count_quota(Some(&json!({"limit": 0, "requests": 0}))).is_none());
        assert!(count_quota(Some(&json!({"requests": 5}))).is_none());
        assert_eq!(count_quota(Some(&json!({"limit": 10, "requests": 99}))).unwrap()["used"], json!(10.0));

        let weekly = json!({"percentRemaining": 84.23, "nextRegenAt": "2026-11-20T00:00:00Z"});
        let w = weekly_quota(Some(&weekly)).unwrap();
        assert_eq!(w["used"], json!(15.77));
        assert_eq!(w["total"], json!(100));
        assert!((w["remainingPercentage"].as_f64().unwrap() - 84.23).abs() < 1e-9);
        assert!(weekly_quota(Some(&json!({}))).is_none());
        assert!(weekly_quota(Some(&json!({"percentRemaining": ""}))).is_none());
        assert!(weekly_quota(Some(&json!({"percentRemaining": null}))).is_none());
        assert!(weekly_quota(None).is_none());
    }
}
