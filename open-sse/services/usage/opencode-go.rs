//! port dari 9router `open-sse/services/usage/opencode-go.js` (107 baris) —
//! `GET https://opencode.ai/inference/go/v1/usage` (URL registry `U`), Bearer.
//!
//! Mapping: `parsePercent -> parse_percent`,
//! `getOpenCodeGoUsage -> get_opencode_go_usage`.
//! ponytail: file `opencode-zen.rs` adalah padanan 1:1 dengan beda
//! provider/plan/pesan 403 — dipertahankan sebagai file terpisah persis asal.

#![allow(dead_code)]

use serde_json::{json, Map, Value as JsonValue};

use crate::open_sse_services_usage_shared::{parse_reset_time, to_finite_number, u_str};
use crate::open_sse_utils_proxy_fetch::{proxy_aware_fetch, ProxyAwareFetchOptions, ProxyOptions};
use crate::open_sse_executors::base::Headers;

const QUOTA_NAMES: &[(&str, &str)] = &[
    ("rolling", "Rolling"),
    ("weekly", "Weekly"),
    ("monthly", "Monthly"),
];

fn msg(message: impl Into<String>) -> JsonValue {
    json!({ "message": message.into() })
}

/// `parsePercent(value)` asal: number finite / string numerik -> nilai, else None.
pub fn parse_percent(value: Option<&JsonValue>) -> Option<f64> {
    match value {
        Some(JsonValue::Number(n)) => n.as_f64().filter(|f| f.is_finite()),
        Some(JsonValue::String(s)) if !s.trim().is_empty() => {
            s.trim().parse::<f64>().ok().filter(|f| f.is_finite())
        }
        _ => None,
    }
}

/// `getOpenCodeGoUsage(apiKey, proxyOptions)` asal.
pub async fn get_opencode_go_usage(api_key: Option<&str>, proxy_options: Option<&ProxyOptions>) -> JsonValue {
    let Some(api_key) = api_key.filter(|s| !s.trim().is_empty()) else {
        return msg("OpenCode Go API key not available. Add a key to view usage.");
    };
    let url = u_str("opencode-go", "url").unwrap_or_default();
    let mut headers = Headers::new();
    headers.set("Authorization", &format!("Bearer {}", api_key.trim()));
    headers.set("Accept", "application/json");
    let options = ProxyAwareFetchOptions { method: Some("GET".to_string()), headers, body: None, ..Default::default() };
    let response = match proxy_aware_fetch(&url, &options, proxy_options).await {
        Ok(r) => r,
        Err(e) => return msg(format!("OpenCode Go error: {e}")),
    };
    let status = response.status().as_u16();
    if status == 401 {
        return json!({
            "plan": "OpenCode Go",
            "message": "OpenCode Go authentication failed. Check the API key.",
        });
    }
    if status == 403 {
        let error: JsonValue = response.json().await.unwrap_or(JsonValue::Null);
        let subscription_required = error.get("error").and_then(|e| e.get("type")).and_then(JsonValue::as_str) == Some("EntitlementError");
        return json!({
            "plan": "OpenCode Go",
            "message": if subscription_required {
                "OpenCode Go subscription required for this API key."
            } else {
                "OpenCode Go access forbidden for this API key."
            },
        });
    }
    if !response.status().is_success() {
        return json!({
            "plan": "OpenCode Go",
            "message": format!("OpenCode Go usage API error ({status})."),
        });
    }
    let data: JsonValue = match response.json().await {
        Ok(v) => v,
        Err(_) => JsonValue::Null,
    };
    let usage = data.get("usage").filter(|v| v.is_object());
    let Some(usage) = usage else {
        return json!({
            "plan": "OpenCode Go",
            "message": "OpenCode Go usage response did not contain quota data.",
        });
    };
    let mut quotas = Map::new();
    for (period, name) in QUOTA_NAMES {
        let Some(quota) = usage.get(*period).filter(|v| v.is_object()) else { continue };
        let Some(percent) = parse_percent(quota.get("percent")) else { continue };
        let used = to_finite_number(Some(&json!(percent)), 0.0).clamp(0.0, 100.0);
        quotas.insert(
            name.to_string(),
            json!({
                "used": used,
                "total": 100,
                "remaining": 100.0 - used,
                "remainingPercentage": 100.0 - used,
                "resetAt": parse_reset_time(quota.get("resetsAt")).map(JsonValue::String).unwrap_or(JsonValue::Null),
                "unlimited": false,
            }),
        );
    }
    if quotas.is_empty() {
        return json!({
            "plan": "OpenCode Go",
            "message": "OpenCode Go usage response did not contain valid quota data.",
        });
    }
    json!({ "plan": "OpenCode Go", "quotas": JsonValue::Object(quotas) })
}

pub fn module_name() -> &'static str {
    "open-sse/services/usage/opencode-go.js"
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn percent_parsing() {
        assert_eq!(parse_percent(Some(&json!(42.5))), Some(42.5));
        assert_eq!(parse_percent(Some(&json!("33"))), Some(33.0));
        assert_eq!(parse_percent(Some(&json!(""))), None);
        assert_eq!(parse_percent(Some(&json!("abc"))), None);
        assert_eq!(parse_percent(Some(&json!(null))), None);
        assert_eq!(parse_percent(Some(&json!(true))), None);
    }
}
