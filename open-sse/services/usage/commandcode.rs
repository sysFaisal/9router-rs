//! port dari 9router `open-sse/services/usage/commandcode.js` — Command Code usage.
//!
//! Mapping: `getCommandCodeUsage -> get_command_code_usage`,
//! `normalizePlanId -> normalize_plan_id`, `windowQuota -> window_quota`.
//! ponytail: `buildCommandCodeHeaders` asal dari
//! `crate::open_sse_shared_command_code_headers` (registered di `src/main.rs`).

#![allow(dead_code)]

use serde_json::{json, Map, Value as JsonValue};

use crate::open_sse_services_usage_shared::{parse_reset_time, to_finite_number};
use crate::open_sse_utils_proxy_fetch::{proxy_aware_fetch, ProxyAwareFetchOptions, ProxyOptions};
use crate::open_sse_shared_command_code_headers::build_command_code_headers;

fn base_url() -> String {
    std::env::var("COMMAND_CODE_API_BASE_URL")
        .ok()
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "https://api.commandcode.ai".to_string())
        .trim_end_matches('/')
        .to_string()
}

const PLAN_NAMES: &[(&str, &str)] = &[
    ("individual-go", "Go"),
    ("individual-go-v1", "Go"),
    ("individual-goat", "GOAT"),
    ("individual-pro", "Pro"),
    ("individual-pro-v1", "Pro"),
    ("individual-provider", "Provider"),
    ("individual-max", "Max"),
    ("individual-ultra", "Ultra"),
    ("teams-pro", "Teams Pro"),
];

const PLAN_CAPS: &[(&str, f64)] = &[
    ("individual-go", 10.0),
    ("individual-go-v1", 10.0),
    ("individual-goat", 70.0),
    ("individual-pro", 30.0),
    ("individual-pro-v1", 80.0),
    ("individual-provider", 15.0),
    ("individual-max", 150.0),
    ("individual-ultra", 300.0),
    ("teams-pro", 40.0),
];

/// `normalizePlanId(planId)` asal.
pub fn normalize_plan_id(plan_id: Option<&JsonValue>) -> Option<String> {
    let plan_id = plan_id?.as_str()?;
    let normalized = plan_id.trim().to_lowercase();
    if normalized.is_empty() {
        return None;
    }
    let alias = match normalized.as_str() {
        "go" => Some("individual-go"),
        "go-v1" => Some("individual-go-v1"),
        "goat" => Some("individual-goat"),
        "pro" => Some("individual-pro"),
        "provider" => Some("individual-provider"),
        "max" => Some("individual-max"),
        "ultra" => Some("individual-ultra"),
        _ => None,
    };
    Some(alias.unwrap_or(&normalized).to_string())
}

/// `windowQuota(win)` asal.
pub fn window_quota(win: Option<&JsonValue>) -> Option<JsonValue> {
    let win = win?.as_object()?;
    let used = to_finite_number(win.get("used"), 0.0);
    let total = to_finite_number(win.get("cap"), 0.0);
    if total <= 0.0 && used <= 0.0 {
        return None;
    }
    let percentage = if total > 0.0 { (used / total * 100.0).round() } else { 0.0 };
    let color_percentage = if total > 0.0 { ((total - used) / total * 100.0).round() } else { 100.0 };
    let reset_raw = win.get("resetAt").filter(|v| !v.is_null());
    let empty_message = if used == 0.0 && reset_raw.is_none() {
        "No usage in this window"
    } else {
        ""
    };
    Some(json!({
        "used": used,
        "total": total,
        "percentage": percentage,
        "colorPercentage": color_percentage,
        "percentageIsUsed": true,
        "remaining": (total - used).max(0.0),
        "unlimited": false,
        "resetAt": parse_reset_time(win.get("resetAt")).map(JsonValue::String).unwrap_or(JsonValue::Null),
        "emptyMessage": if empty_message.is_empty() { JsonValue::Null } else { json!(empty_message) },
    }))
}

fn qs(route: &str, params: &[(&str, Option<&str>)]) -> String {
    let parts: Vec<String> = params
        .iter()
        .filter_map(|(k, v)| v.map(|v| format!("{}={}", url_encode(k), url_encode(v))))
        .collect();
    if parts.is_empty() {
        route.to_string()
    } else {
        format!("{route}?{}", parts.join("&"))
    }
}

fn url_encode(s: &str) -> String {
    let mut out = String::new();
    for b in s.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => out.push(b as char),
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

/// `getCommandCodeUsage(apiKey, proxyOptions)` asal.
pub async fn get_command_code_usage(api_key: Option<&str>, proxy_options: Option<&ProxyOptions>) -> JsonValue {
    let Some(api_key) = api_key.filter(|s| !s.trim().is_empty()) else {
        return json!({ "message": "Command Code API key not available. Add a key to view usage." });
    };
    let headers = build_command_code_headers(Some(api_key.trim()), None, Some("application/json"));
    let base = base_url();
    let get = |route: String| {
        let headers = headers.clone();
        async move {
            proxy_aware_fetch(
                &route,
                &ProxyAwareFetchOptions { method: Some("GET".to_string()), headers, body: None, ..Default::default() },
                proxy_options,
            )
            .await
        }
    };

    let whoami_res = match get(qs(&format!("{base}/alpha/whoami"), &[("limits", Some("1"))])).await {
        Ok(r) => r,
        Err(e) => return json!({ "message": format!("Command Code error: {e}") }),
    };
    let whoami_status = whoami_res.status().as_u16();
    if whoami_status == 401 || whoami_status == 403 {
        return json!({ "plan": "Command Code", "message": "Command Code authentication failed. Check the API key." });
    }
    if !whoami_res.status().is_success() {
        return json!({ "plan": "Command Code", "message": format!("Command Code usage API error ({whoami_status})") });
    }
    let whoami: JsonValue = whoami_res.json().await.unwrap_or(json!({}));
    let org_id = whoami.get("org").and_then(|o| o.get("id")).and_then(JsonValue::as_str).map(str::to_string);

    let credits_path = qs(&format!("{base}/alpha/billing/credits"), &[("orgId", org_id.as_deref())]);
    let subs_path = qs(&format!("{base}/alpha/billing/subscriptions"), &[("orgId", org_id.as_deref())]);
    let (credits_res, subs_res) = match tokio::try_join!(
        get(credits_path),
        get(subs_path),
    ) {
        Ok(pair) => pair,
        Err(e) => return json!({ "message": format!("Command Code error: {e}") }),
    };
    let credits_status = credits_res.status().as_u16();
    let subs_status = subs_res.status().as_u16();
    if credits_status == 401 || credits_status == 403 || subs_status == 401 || subs_status == 403 {
        return json!({ "plan": "Command Code", "message": "Command Code authentication failed. Check the API key." });
    }
    if !credits_res.status().is_success() {
        return json!({ "plan": "Command Code", "message": format!("Command Code credits API error ({credits_status})") });
    }
    if !subs_res.status().is_success() {
        return json!({ "plan": "Command Code", "message": format!("Command Code subscriptions API error ({subs_status})") });
    }
    let credits_body: JsonValue = credits_res.json().await.unwrap_or(json!({}));
    let subs_body: JsonValue = subs_res.json().await.unwrap_or(json!({}));

    let raw_plan_id = subs_body.get("data").and_then(|d| d.get("planId")).cloned().unwrap_or(JsonValue::Null);
    let plan_id = normalize_plan_id(Some(&raw_plan_id));
    let plan = plan_id
        .as_deref()
        .and_then(|id| PLAN_NAMES.iter().find(|(k, _)| *k == id).map(|(_, v)| *v))
        .or_else(|| raw_plan_id.as_str())
        .unwrap_or("Command Code")
        .to_string();
    let cap = plan_id
        .as_deref()
        .and_then(|id| PLAN_CAPS.iter().find(|(k, _)| *k == id).map(|(_, v)| *v))
        .unwrap_or(0.0);
    let c = credits_body.get("credits").cloned().unwrap_or(json!({}));
    let remaining = to_finite_number(c.get("monthlyCredits"), 0.0)
        + to_finite_number(c.get("purchasedCredits"), 0.0)
        + to_finite_number(c.get("freeCredits"), 0.0);
    let used = if cap > 0.0 { (cap - remaining).max(0.0) } else { 0.0 };
    let total = if cap > 0.0 { cap } else { remaining };

    let mut quotas = Map::new();
    quotas.insert(
        "Credits".to_string(),
        json!({
            "name": "Monthly",
            "used": used,
            "total": total,
            "percentage": if cap > 0.0 { (used / cap * 100.0).round() } else { 0.0 },
            "colorPercentage": if cap > 0.0 { (remaining / cap * 100.0).round() } else { 100.0 },
            "percentageIsUsed": true,
            "remaining": remaining,
            "unlimited": cap <= 0.0,
            "resetAt": parse_reset_time(subs_body.get("data").and_then(|d| d.get("currentPeriodEnd"))).map(JsonValue::String).unwrap_or(JsonValue::Null),
        }),
    );
    if let Some(five_hour) = window_quota(credits_body.get("windowLimits").and_then(|w| w.get("fiveHour"))) {
        let mut obj = five_hour.as_object().cloned().unwrap_or_default();
        obj.insert("name".to_string(), json!("5-hour limit"));
        quotas.insert("Session (5h)".to_string(), JsonValue::Object(obj));
    }
    if let Some(weekly) = window_quota(credits_body.get("windowLimits").and_then(|w| w.get("weekly"))) {
        let mut obj = weekly.as_object().cloned().unwrap_or_default();
        obj.insert("name".to_string(), json!("Weekly limit"));
        quotas.insert("Weekly".to_string(), JsonValue::Object(obj));
    }
    json!({ "plan": plan, "quotas": JsonValue::Object(quotas) })
}

pub fn module_name() -> &'static str {
    "open-sse/services/usage/commandcode.js"
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plan_id_normalization() {
        assert_eq!(normalize_plan_id(Some(&json!("  GO "))).unwrap(), "individual-go");
        assert_eq!(normalize_plan_id(Some(&json!("individual-pro-v1"))).unwrap(), "individual-pro-v1");
        assert_eq!(normalize_plan_id(Some(&json!("Teams-Pro"))).unwrap(), "teams-pro");
        assert_eq!(normalize_plan_id(Some(&json!(""))), None);
        assert_eq!(normalize_plan_id(Some(&json!(42))), None);
        assert_eq!(normalize_plan_id(None), None);
    }

    #[test]
    fn window_quota_cases() {
        assert!(window_quota(None).is_none());
        assert!(window_quota(Some(&json!("x"))).is_none());
        assert!(window_quota(Some(&json!({"used": 0, "cap": 0}))).is_none());
        let q = window_quota(Some(&json!({"used": 5, "cap": 10, "resetAt": "2026-01-01T00:00:00Z"}))).unwrap();
        assert_eq!(q["used"], json!(5.0));
        assert_eq!(q["percentage"], json!(50.0));
        assert_eq!(q["colorPercentage"], json!(50.0));
        assert_eq!(q["remaining"], json!(5.0));
        assert_eq!(q["emptyMessage"], JsonValue::Null);
        // used 0 tanpa resetAt -> emptyMessage (asal)
        let q = window_quota(Some(&json!({"used": 0, "cap": 10}))).unwrap();
        assert_eq!(q["emptyMessage"], json!("No usage in this window"));
    }
}
