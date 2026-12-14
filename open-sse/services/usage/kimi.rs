//! port dari 9router `open-sse/services/usage/kimi.js` — Kimi Coding usage.
//!
//! Mapping: `getKimiUsage -> get_kimi_usage`,
//! `formatKimiUsageError -> format_kimi_usage_error`,
//! `getKimiPlanName -> get_kimi_plan_name`, `makeQuota -> make_quota`.
//! ponytail: `buildKimiHeaders` asal dari modul executors
//! (`crate::open_sse_executors::default_executor::build_kimi_headers`).

#![allow(dead_code)]

use serde_json::{json, Map, Value as JsonValue};

use crate::open_sse_services_usage_shared::{parse_reset_time, to_finite_number};
use crate::open_sse_executors::default_executor::build_kimi_headers;
use crate::open_sse_utils_proxy_fetch::{proxy_aware_fetch, ProxyAwareFetchOptions, ProxyOptions};

const USAGE_URL: &str = "https://api.kimi.com/coding/v1/usages";

const PLAN_LEVELS: &[(&str, &str)] = &[
    ("LEVEL_BASIC", "Moderato"),
    ("LEVEL_INTERMEDIATE", "Allegretto"),
    ("LEVEL_ADVANCED", "Allegro"),
    ("LEVEL_STANDARD", "Vivace"),
];

/// `getKimiPlanName(level)` asal.
pub fn get_kimi_plan_name(level: Option<&JsonValue>) -> String {
    let Some(level_str) = level.and_then(JsonValue::as_str).filter(|s| !s.is_empty()) else {
        // Asal: level non-string truthy (number) -> String(level) -> strip LEVEL_ -> lowercase.
        return match level {
            Some(JsonValue::Number(n)) => n.to_string().to_lowercase(),
            _ => String::new(),
        };
    };
    if let Some((_, name)) = PLAN_LEVELS.iter().find(|(k, _)| *k == level_str) {
        return name.to_string();
    }
    level_str.strip_prefix("LEVEL_").unwrap_or(level_str).to_lowercase()
}

fn str_field<'a>(v: Option<&'a JsonValue>, key: &str) -> Option<&'a str> {
    v.and_then(|o| o.get(key)).and_then(JsonValue::as_str)
}

/// `formatKimiUsageError(status, responseText)` asal.
pub fn format_kimi_usage_error(status: u16, response_text: &str) -> String {
    let parsed: Option<JsonValue> = serde_json::from_str(response_text).ok();
    let detail0 = parsed
        .as_ref()
        .and_then(|p| p.get("details"))
        .and_then(JsonValue::as_array)
        .and_then(|a| a.first());
    let debug = detail0
        .and_then(|d| d.get("debug"))
        .or_else(|| parsed.as_ref().and_then(|p| p.get("debug")));
    let reason = debug
        .and_then(|d| d.get("reason"))
        .and_then(JsonValue::as_str)
        .or_else(|| str_field(parsed.as_ref(), "reason"))
        .unwrap_or("");
    let localized = debug
        .and_then(|d| d.get("localizedMessage"))
        .and_then(|m| m.get("message"))
        .and_then(JsonValue::as_str)
        .or_else(|| {
            detail0
                .and_then(|d| d.get("localizedMessage"))
                .and_then(|m| m.get("message"))
                .and_then(JsonValue::as_str)
        })
        .or_else(|| str_field(parsed.as_ref(), "message"))
        .unwrap_or("");

    if status == 401 {
        return "Kimi authentication expired. Please re-authorize.".to_string();
    }
    let code_str = str_field(parsed.as_ref(), "code").unwrap_or("");
    let haystack = format!("{code_str} {localized} {response_text}");
    let perm_denied = reason == "REASON_FEATURE_NO_PERMISSION"
        || contains_permission_denied(&haystack);
    if status == 403 && perm_denied {
        if !localized.is_empty() {
            return localized.to_string();
        }
        return "Kimi connected, but this account has no permission to view usage. Subscribe to Kimi Code to access quota.".to_string();
    }
    let snippet_source = if !localized.is_empty() { localized } else { response_text };
    let snippet = snippet_source.chars().take(100).collect::<String>();
    if snippet.is_empty() {
        format!("Kimi Coding connected. API Error {status}")
    } else {
        format!("Kimi Coding connected. API Error {status}: {snippet}")
    }
}

fn contains_permission_denied(haystack: &str) -> bool {
    let lower = haystack.to_lowercase();
    lower.contains("permission_denied")
        || lower.contains("do not have permission")
        || lower.contains("subscribe")
}

/// `makeQuota({used, total, remaining, resetAt})` asal.
pub fn make_quota(used: f64, total: f64, remaining: Option<f64>, reset_at: Option<String>) -> JsonValue {
    let safe_total = to_finite_number(Some(&json!(total)), 0.0).max(0.0);
    let safe_used = to_finite_number(Some(&json!(used)), 0.0).max(0.0);
    let remaining_pct = if safe_total > 0.0 {
        match remaining {
            Some(r) if r.is_finite() => (r.max(0.0) / safe_total) * 100.0,
            _ => ((safe_total - safe_used).max(0.0) / safe_total) * 100.0,
        }
    } else {
        0.0
    };
    json!({
        "used": safe_used,
        "total": safe_total,
        "remainingPercentage": remaining_pct,
        "resetAt": reset_at.map(JsonValue::String).unwrap_or(JsonValue::Null),
        "unlimited": false,
    })
}

/// `getKimiUsage(accessToken, apiKey, proxyOptions, providerSpecificData)` asal.
pub async fn get_kimi_usage(
    access_token: Option<&str>,
    api_key: Option<&str>,
    proxy_options: Option<&ProxyOptions>,
    provider_specific_data: Option<&JsonValue>,
) -> JsonValue {
    let use_api_key = matches!(api_key, Some(k) if !k.is_empty());
    let use_oauth = !use_api_key && matches!(access_token, Some(t) if !t.is_empty());
    if !use_api_key && !use_oauth {
        return json!({ "message": "Kimi access token or API key not available." });
    }
    let mut headers = if use_api_key {
        let mut h = crate::open_sse_executors::base::Headers::new();
        h.set("x-api-key", api_key.unwrap());
        h
    } else {
        let device_id = provider_specific_data
            .and_then(|p| p.get("deviceId"))
            .and_then(JsonValue::as_str)
            .filter(|s| !s.is_empty());
        let mut h = build_kimi_headers(device_id);
        h.set("Authorization", &format!("Bearer {}", access_token.unwrap()));
        h
    };
    headers.set("Content-Type", "application/json");
    headers.set("Accept", "application/json");
    let options = ProxyAwareFetchOptions { method: Some("GET".to_string()), headers, body: None, ..Default::default() };
    let response = match proxy_aware_fetch(USAGE_URL, &options, proxy_options).await {
        Ok(r) => r,
        Err(e) => return json!({ "message": format!("Kimi Coding connected. Unable to fetch usage: {e}") }),
    };
    let status = response.status().as_u16();
    let ok = response.status().is_success();
    let response_text = response.text().await.unwrap_or_default();
    if !ok {
        return json!({
            "plan": "Kimi Coding",
            "message": format_kimi_usage_error(status, &response_text),
        });
    }
    let data: JsonValue = match serde_json::from_str(if response_text.trim().is_empty() { "{}" } else { &response_text }) {
        Ok(v) => v,
        Err(_) => {
            return json!({
                "plan": "Kimi Coding",
                "message": "Kimi Coding connected. Invalid JSON response from API.",
            })
        }
    };

    let mut quotas = Map::new();
    let usage_obj = data.get("usage").filter(|u| u.is_object()).cloned().unwrap_or(json!({}));
    let usage_limit = to_finite_number(usage_obj.get("limit").or_else(|| usage_obj.get("Limit")), 0.0);
    let usage_used = to_finite_number(usage_obj.get("used").or_else(|| usage_obj.get("Used")), 0.0);
    let usage_remaining_raw = usage_obj.get("remaining").or_else(|| usage_obj.get("Remaining"));
    let usage_remaining = match usage_remaining_raw {
        Some(v) if !v.is_null() && v.as_str().map(|s| !s.is_empty()).unwrap_or(true) => {
            let n = to_finite_number(Some(v), f64::NAN);
            if n.is_finite() { Some(n) } else { None }
        }
        _ => None,
    };
    let usage_reset_time = usage_obj
        .get("resetTime")
        .or_else(|| usage_obj.get("ResetTime"))
        .or_else(|| usage_obj.get("reset_at"))
        .or_else(|| usage_obj.get("resetAt"))
        .cloned();
    if usage_limit > 0.0 {
        quotas.insert(
            "Weekly".to_string(),
            make_quota(
                usage_used,
                usage_limit,
                usage_remaining,
                usage_reset_time.as_ref().and_then(|v| parse_reset_time(Some(v))),
            ),
        );
    }

    let limits_array = data.get("limits").and_then(JsonValue::as_array).cloned().unwrap_or_default();
    for item in &limits_array {
        if !item.is_object() {
            continue;
        }
        let detail = item.get("detail").filter(|d| d.is_object()).cloned().unwrap_or(json!({}));
        let limit = to_finite_number(detail.get("limit").or_else(|| detail.get("Limit")), 0.0);
        let remaining_raw = detail.get("remaining").or_else(|| detail.get("Remaining"));
        let remaining = remaining_raw
            .map(|v| to_finite_number(Some(v), f64::NAN))
            .filter(|n| n.is_finite());
        let reset_time = detail
            .get("resetTime")
            .or_else(|| detail.get("reset_at"))
            .or_else(|| detail.get("resetAt"))
            .cloned();
        if limit > 0.0 {
            let rem = remaining.unwrap_or_else(|| limit.max(0.0));
            quotas.insert(
                "Ratelimit".to_string(),
                make_quota(
                    (limit - rem).max(0.0),
                    limit,
                    Some(rem),
                    reset_time.as_ref().and_then(|v| parse_reset_time(Some(v))),
                ),
            );
        }
    }

    let membership_level = data.get("user").and_then(|u| u.get("membership")).and_then(|m| m.get("level"));
    let plan_name = {
        let n = get_kimi_plan_name(membership_level);
        if n.is_empty() { "Kimi Coding".to_string() } else { n }
    };
    if !quotas.is_empty() {
        return json!({ "plan": plan_name, "quotas": JsonValue::Object(quotas) });
    }
    json!({
        "plan": plan_name,
        "message": "Kimi Coding connected. Usage tracked per request.",
    })
}

pub fn module_name() -> &'static str {
    "open-sse/services/usage/kimi.js"
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plan_name_cases() {
        assert_eq!(get_kimi_plan_name(Some(&json!("LEVEL_BASIC"))), "Moderato");
        assert_eq!(get_kimi_plan_name(Some(&json!("LEVEL_ADVANCED"))), "Allegro");
        assert_eq!(get_kimi_plan_name(Some(&json!("LEVEL_CUSTOM_X"))), "custom_x");
        assert_eq!(get_kimi_plan_name(Some(&json!(""))), "");
        assert_eq!(get_kimi_plan_name(None), "");
    }

    #[test]
    fn error_formatting() {
        // 401 selalu expired
        assert_eq!(
            format_kimi_usage_error(401, "{}"),
            "Kimi authentication expired. Please re-authorize."
        );
        // 403 permission_denied via reason
        let body = r#"{"details":[{"debug":{"reason":"REASON_FEATURE_NO_PERMISSION","localizedMessage":{"message":"Subscribe to Kimi Code"}}}]}"#;
        assert_eq!(format_kimi_usage_error(403, body), "Subscribe to Kimi Code");
        // 403 tanpa localized -> pesan default
        let body2 = r#"{"code":"permission_denied"}"#;
        assert_eq!(
            format_kimi_usage_error(403, body2),
            "Kimi connected, but this account has no permission to view usage. Subscribe to Kimi Code to access quota."
        );
        // 500 dengan message
        let body3 = r#"{"message":"boom"}"#;
        assert_eq!(
            format_kimi_usage_error(500, body3),
            "Kimi Coding connected. API Error 500: boom"
        );
        // 404 body kosong -> tanpa snippet
        assert_eq!(
            format_kimi_usage_error(404, ""),
            "Kimi Coding connected. API Error 404"
        );
        // body non-JSON -> snippet dari teks mentah (maks 100 char)
        let long = "x".repeat(150);
        let out = format_kimi_usage_error(502, &long);
        assert!(out.starts_with("Kimi Coding connected. API Error 502: "));
        assert_eq!(out.len(), "Kimi Coding connected. API Error 502: ".len() + 100);
    }

    #[test]
    fn quota_math() {
        // remaining provider menang
        let q = make_quota(30.0, 100.0, Some(50.0), None);
        assert_eq!(q["remainingPercentage"], json!(50.0));
        // tanpa remaining -> hitung dari used
        let q = make_quota(30.0, 100.0, None, None);
        assert_eq!(q["remainingPercentage"], json!(70.0));
        // total 0 -> 0
        let q = make_quota(0.0, 0.0, None, None);
        assert_eq!(q["remainingPercentage"], json!(0.0));
        // absolut `remaining` TIDAK pernah ditulis (trap QuotaTable)
        assert!(q.get("remaining").is_none());
    }
}
