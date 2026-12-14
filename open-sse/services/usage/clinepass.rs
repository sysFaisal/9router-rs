//! port dari 9router `open-sse/services/usage/clinepass.js` — ClinePass usage.
//!
//! Mapping: `getClinepassUsage -> get_clinepass_usage`.
//! ponytail: `buildClineHeaders` asal dari `crate::open_sse_shared_cline_auth`.

#![allow(dead_code)]

use serde_json::{json, Value as JsonValue};

use crate::open_sse_services_usage_shared::{parse_reset_time, to_finite_number, u_str};
use crate::open_sse_utils_proxy_fetch::{proxy_aware_fetch, ProxyAwareFetchOptions, ProxyOptions};
use crate::open_sse_executors::base::Headers;
use crate::open_sse_shared_cline_auth::build_cline_headers;

const WINDOW_LABELS: &[(&str, &str)] = &[
    ("five_hour", "Session (5h)"),
    ("weekly", "Weekly (7d)"),
    ("monthly", "Monthly"),
];

fn percent_quota(percent_used: Option<&JsonValue>, resets_at: Option<&JsonValue>) -> JsonValue {
    let used = to_finite_number(percent_used, 0.0).clamp(0.0, 100.0);
    json!({
        "used": used,
        "total": 100,
        "remainingPercentage": (100.0 - used).max(0.0),
        "resetAt": parse_reset_time(resets_at).map(JsonValue::String).unwrap_or(JsonValue::Null),
    })
}

fn build_auth_headers(access_token: Option<&str>, api_key: Option<&str>) -> Option<Headers> {
    if let Some(key) = api_key.filter(|s| !s.trim().is_empty()) {
        let mut h = Headers::new();
        h.set("Accept", "application/json");
        h.set("Authorization", &format!("Bearer {}", key.trim()));
        return Some(h);
    }
    if let Some(token) = access_token.filter(|s| !s.trim().is_empty()) {
        let mut extra = Headers::new();
        extra.set("Accept", "application/json");
        return Some(build_cline_headers(Some(token.trim()), Some(&extra)));
    }
    None
}

/// `getClinepassUsage(accessToken, apiKey, proxyOptions)` asal.
pub async fn get_clinepass_usage(
    access_token: Option<&str>,
    api_key: Option<&str>,
    proxy_options: Option<&ProxyOptions>,
) -> JsonValue {
    let Some(headers) = build_auth_headers(access_token, api_key) else {
        return json!({ "message": "ClinePass access token or API key not available." });
    };
    let Some(usage_url) = u_str("clinepass", "url").filter(|s| !s.is_empty()) else {
        return json!({ "message": "ClinePass usage endpoint is not configured." });
    };
    let options = ProxyAwareFetchOptions { method: Some("GET".to_string()), headers, body: None, ..Default::default() };
    let response = match proxy_aware_fetch(&usage_url, &options, proxy_options).await {
        Ok(r) => r,
        Err(e) => return json!({ "message": format!("ClinePass usage error: {e}") }),
    };
    let status = response.status().as_u16();
    if status == 401 || status == 403 {
        return json!({
            "plan": "ClinePass",
            "message": "ClinePass authentication expired. Please re-authorize.",
        });
    }
    if !response.status().is_success() {
        let err_text = response.text().await.unwrap_or_default();
        return json!({
            "plan": "ClinePass",
            "message": if err_text.is_empty() {
                format!("ClinePass usage API error ({status})")
            } else {
                format!("ClinePass usage API error ({status}): {}", &err_text[..err_text.len().min(120)])
            },
        });
    }
    let body: JsonValue = match response.json::<JsonValue>().await {
        Ok(v) if v.is_object() => v,
        _ => return json!({ "message": "ClinePass usage response was not JSON." }),
    };
    let limits = body
        .get("data")
        .and_then(|d| d.get("limits"))
        .and_then(JsonValue::as_array)
        .cloned()
        .unwrap_or_default();
    let mut quotas = serde_json::Map::new();
    for (type_key, label) in WINDOW_LABELS {
        let Some(item) = limits.iter().find(|item| {
            item.is_object() && item.get("type").and_then(JsonValue::as_str) == Some(*type_key)
        }) else {
            continue;
        };
        quotas.insert(label.to_string(), percent_quota(item.get("percentUsed"), item.get("resetsAt")));
    }
    if quotas.is_empty() {
        return json!({
            "plan": "ClinePass",
            "message": "ClinePass connected. No usage limits reported for this plan.",
            "quotas": {},
        });
    }
    json!({ "plan": "ClinePass", "quotas": JsonValue::Object(quotas) })
}

pub fn module_name() -> &'static str {
    "open-sse/services/usage/clinepass.js"
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn percent_quota_cases() {
        let q = percent_quota(Some(&json!(42.5)), Some(&json!("2026-01-01T00:00:00Z")));
        assert_eq!(q["used"], json!(42.5));
        assert_eq!(q["remainingPercentage"], json!(57.5));
        assert_eq!(q["resetAt"], json!("2026-01-01T00:00:00.000Z"));
        // clamp 0..100
        assert_eq!(percent_quota(Some(&json!(150)), None)["used"], json!(100.0));
        assert_eq!(percent_quota(Some(&json!(-5)), None)["used"], json!(0.0));
        assert_eq!(percent_quota(None, None)["resetAt"], JsonValue::Null);
    }

    #[test]
    fn auth_header_precedence() {
        // apiKey menang atas accessToken (asal: trim non-kosong)
        let h = build_auth_headers(Some("tok"), Some(" key ")).unwrap();
        assert_eq!(h.get("Authorization"), Some("Bearer key"));
        let h = build_auth_headers(Some("tok"), Some("  ")).unwrap();
        assert!(h.get("Authorization").unwrap_or("").contains("tok"));
        assert!(build_auth_headers(None, None).is_none());
        assert!(build_auth_headers(Some(" "), Some("")).is_none());
    }
}
