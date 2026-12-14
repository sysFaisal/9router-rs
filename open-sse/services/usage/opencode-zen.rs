//! port dari 9router `open-sse/services/usage/opencode-zen.js` (107 baris) —
//! `GET https://opencode.ai/zen/v1/usage` (URL registry `U`), Bearer.
//!
//! Mapping: `parsePercent -> parse_percent`,
//! `getOpenCodeZenUsage -> get_opencode_zen_usage`.
//! ponytail: identik `opencode-go.rs` selain provider/plan/pesan 403 —
//! dipertahankan terpisah persis asal; `parse_percent` disalin lokal
//! (asal juga duplikat per file).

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

/// `getOpenCodeZenUsage(apiKey, proxyOptions)` asal.
pub async fn get_opencode_zen_usage(api_key: Option<&str>, proxy_options: Option<&ProxyOptions>) -> JsonValue {
    let Some(api_key) = api_key.filter(|s| !s.trim().is_empty()) else {
        return msg("OpenCode Zen API key not available. Add a key to view usage.");
    };
    let url = u_str("opencode-zen", "url").unwrap_or_default();
    let mut headers = Headers::new();
    headers.set("Authorization", &format!("Bearer {}", api_key.trim()));
    headers.set("Accept", "application/json");
    let options = ProxyAwareFetchOptions { method: Some("GET".to_string()), headers, body: None, ..Default::default() };
    let response = match proxy_aware_fetch(&url, &options, proxy_options).await {
        Ok(r) => r,
        Err(e) => return msg(format!("OpenCode Zen error: {e}")),
    };
    let status = response.status().as_u16();
    if status == 401 {
        return json!({
            "plan": "OpenCode Zen",
            "message": "OpenCode Zen authentication failed. Check the API key.",
        });
    }
    if status == 403 {
        let error: JsonValue = response.json().await.unwrap_or(JsonValue::Null);
        let subscription_required = error.get("error").and_then(|e| e.get("type")).and_then(JsonValue::as_str) == Some("EntitlementError");
        return json!({
            "plan": "OpenCode Zen",
            "message": if subscription_required {
                "OpenCode Zen billing required for this API key."
            } else {
                "OpenCode Zen access forbidden for this API key."
            },
        });
    }
    if !response.status().is_success() {
        return json!({
            "plan": "OpenCode Zen",
            "message": format!("OpenCode Zen usage API error ({status})."),
        });
    }
    let data: JsonValue = match response.json().await {
        Ok(v) => v,
        Err(_) => JsonValue::Null,
    };
    let usage = data.get("usage").filter(|v| v.is_object());
    let Some(usage) = usage else {
        return json!({
            "plan": "OpenCode Zen",
            "message": "OpenCode Zen usage response did not contain quota data.",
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
            "plan": "OpenCode Zen",
            "message": "OpenCode Zen usage response did not contain valid quota data.",
        });
    }
    json!({ "plan": "OpenCode Zen", "quotas": JsonValue::Object(quotas) })
}

pub fn module_name() -> &'static str {
    "open-sse/services/usage/opencode-zen.js"
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn percent_parsing() {
        assert_eq!(parse_percent(Some(&json!(10))), Some(10.0));
        assert_eq!(parse_percent(Some(&json!("77.5"))), Some(77.5));
        assert_eq!(parse_percent(Some(&json!(""))), None);
        assert_eq!(parse_percent(None), None);
    }
}
