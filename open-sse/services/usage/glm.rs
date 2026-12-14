//! port dari 9router `open-sse/services/usage/glm.js` (97 baris) — GLM Coding Plan
//! usage (internasional + China), monitor quota endpoint dari registry.
//!
//! Mapping: `parseGlmQuotaResponse -> parse_glm_quota_response`,
//! `getGlmUsage -> get_glm_usage`.

#![allow(dead_code)]

use serde_json::{json, Map, Value as JsonValue};

use crate::open_sse_services_usage_shared::u_str;
use crate::open_sse_utils_proxy_fetch::{proxy_aware_fetch, ProxyAwareFetchOptions, ProxyOptions};
use crate::open_sse_executors::base::Headers;

fn msg(message: impl Into<String>) -> JsonValue {
    json!({ "message": message.into() })
}

/// `parseGlmQuotaResponse(json)` asal -> `{plan, quotas}`.
/// limit `TOKENS_LIMIT`/`CREDIT_LIMIT`; key dari `unit` (3 -> `Session (Nh)`,
/// 6 -> `Weekly (7d)`), selain itu `Tokens` / `Limit (n)`.
pub fn parse_glm_quota_response(json_value: &JsonValue) -> JsonValue {
    let empty = JsonValue::Null;
    let data = json_value.get("data").filter(|v| v.is_object()).unwrap_or(&empty);
    let limits = data.get("limits").and_then(JsonValue::as_array).cloned().unwrap_or_default();
    let mut quotas = Map::new();
    for limit in &limits {
        let limit_type = limit.get("type").and_then(JsonValue::as_str);
        if !matches!(limit_type, Some("TOKENS_LIMIT") | Some("CREDIT_LIMIT")) {
            continue;
        }
        let used_percent = limit.get("percentage").and_then(JsonValue::as_f64).unwrap_or(0.0);
        let reset_ms = limit.get("nextResetTime").and_then(JsonValue::as_f64).unwrap_or(0.0);
        let remaining = (100.0 - used_percent).max(0.0);
        let unit = limit.get("unit").and_then(JsonValue::as_i64);
        let number = limit.get("number").cloned().unwrap_or(JsonValue::Null);
        let key = if unit == Some(3) {
            format!("Session ({}h)", number)
        } else if unit == Some(6) {
            "Weekly (7d)".to_string()
        } else if limit_type == Some("TOKENS_LIMIT") {
            "Tokens".to_string()
        } else {
            format!("Limit ({number})")
        };
        let reset_at: JsonValue = if reset_ms > 0.0 {
            crate::open_sse_services_usage_shared::iso_from_ms(reset_ms)
                .map(JsonValue::String)
                .unwrap_or(JsonValue::Null)
        } else {
            JsonValue::Null
        };
        quotas.insert(
            key,
            json!({
                "used": used_percent,
                "total": 100,
                "remaining": remaining,
                "remainingPercentage": remaining,
                "resetAt": reset_at,
                "unlimited": false,
            }),
        );
    }
    let level_raw = data.get("level").and_then(JsonValue::as_str).unwrap_or("");
    let plan = if level_raw.is_empty() {
        "Unknown".to_string()
    } else {
        let mut chars = level_raw.chars();
        match chars.next() {
            Some(c) => c.to_uppercase().collect::<String>() + &chars.as_str().to_lowercase(),
            None => "Unknown".to_string(),
        }
    };
    json!({ "plan": plan, "quotas": JsonValue::Object(quotas) })
}

/// `getGlmUsage(apiKey, provider, proxyOptions)` asal.
pub async fn get_glm_usage(
    api_key: Option<&str>,
    provider: Option<&str>,
    proxy_options: Option<&ProxyOptions>,
) -> JsonValue {
    let Some(api_key) = api_key.filter(|s| !s.is_empty()) else {
        return msg("GLM API key not available.");
    };
    let quota_url = if provider == Some("glm-cn") {
        u_str("glm-cn", "url").unwrap_or_default()
    } else {
        u_str("glm", "url").unwrap_or_default()
    };
    let mut headers = Headers::new();
    headers.set("Authorization", &format!("Bearer {api_key}"));
    headers.set("Accept", "application/json");
    let options = ProxyAwareFetchOptions { method: Some("GET".to_string()), headers, body: None, ..Default::default() };
    let response = match proxy_aware_fetch(&quota_url, &options, proxy_options).await {
        Ok(r) => r,
        Err(e) => return msg(format!("GLM error: {e}")),
    };
    let status = response.status().as_u16();
    if !response.status().is_success() {
        if status == 401 {
            return msg("GLM API key invalid or expired.");
        }
        return msg(format!("GLM quota API error ({status})."));
    }
    let body: JsonValue = match response.json().await {
        Ok(v) => v,
        Err(e) => return msg(format!("GLM error: {e}")),
    };
    parse_glm_quota_response(&body)
}

pub fn module_name() -> &'static str {
    "open-sse/services/usage/glm.js"
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_quota_response_cases() {
        let body = json!({
            "data": {
                "level": "PRO",
                "limits": [
                    {"type": "TOKENS_LIMIT", "percentage": 25, "nextResetTime": 1700000000000.0, "unit": 3, "number": 5},
                    {"type": "CREDIT_LIMIT", "percentage": 10, "nextResetTime": 0, "unit": 6, "number": 7},
                    {"type": "OTHER", "percentage": 99, "unit": 3, "number": 5},
                    {"type": "TOKENS_LIMIT", "percentage": 50, "unit": 1, "number": 1},
                ]
            }
        });
        let out = parse_glm_quota_response(&body);
        assert_eq!(out["plan"], json!("Pro"));
        let quotas = out["quotas"].as_object().unwrap();
        assert_eq!(quotas["Session (5h)"]["used"], json!(25.0));
        assert_eq!(quotas["Session (5h)"]["remaining"], json!(75.0));
        assert_eq!(quotas["Session (5h)"]["resetAt"], json!("2023-11-14T22:13:20.000Z"));
        assert_eq!(quotas["Weekly (7d)"]["used"], json!(10.0));
        assert_eq!(quotas["Weekly (7d)"]["resetAt"], JsonValue::Null);
        assert_eq!(quotas["Tokens"]["used"], json!(50.0));
        assert_eq!(quotas.len(), 3);
        // tanpa data -> plan Unknown, quotas kosong
        let out = parse_glm_quota_response(&json!({}));
        assert_eq!(out["plan"], json!("Unknown"));
        assert_eq!(out["quotas"], json!({}));
    }
}
