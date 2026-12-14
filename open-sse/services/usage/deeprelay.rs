//! port dari 9router `open-sse/services/usage/deeprelay.js` — DeepRelay usage.
//!
//! Mapping: `getDeepRelayUsage -> get_deep_relay_usage`,
//! `spendQuota -> spend_quota`, `centsToUsd -> cents_to_usd`,
//! `readErrorCode -> read_error_code`.

#![allow(dead_code)]

use serde_json::{json, Value as JsonValue};

use crate::open_sse_services_usage_shared::{fetch_with_timeout, parse_reset_time, to_finite_number};
use crate::open_sse_utils_proxy_fetch::{proxy_aware_fetch, ProxyAwareFetchOptions, ProxyOptions};
use crate::open_sse_executors::base::Headers;

const BALANCE_URL: &str = "https://api.deeprelay.ai/v1/billing/balance";
const USAGE_URL: &str = "https://api.deeprelay.ai/v1/usage?bucket=day";
const PLAN: &str = "DeepRelay";
const USAGE_TIMEOUT_MS: u64 = 5000;

fn cents_to_usd(cents: Option<&JsonValue>) -> f64 {
    (to_finite_number(cents, 0.0).round()) / 100.0
}

fn auth_headers(api_key: &str) -> Headers {
    let mut h = Headers::new();
    h.set("Authorization", &format!("Bearer {}", api_key.trim()));
    h.set("Accept", "application/json");
    h
}

fn read_error_code(body: Option<&JsonValue>) -> Option<String> {
    let body = body?;
    body.get("error")
        .and_then(|e| e.get("code").or_else(|| e.get("type")))
        .and_then(JsonValue::as_str)
        .map(str::to_string)
        .or_else(|| body.get("code").and_then(JsonValue::as_str).map(str::to_string))
}

/// `spendQuota(usageBody)` asal.
pub fn spend_quota(usage_body: Option<&JsonValue>) -> Option<JsonValue> {
    let rows = usage_body
        .and_then(|b| b.get("data"))
        .and_then(JsonValue::as_array)
        .cloned()
        .unwrap_or_default();
    if rows.is_empty() {
        return None;
    }
    let mut total_cents = 0.0;
    let mut earliest: Option<String> = None;
    for row in &rows {
        if !row.is_object() {
            continue;
        }
        total_cents += to_finite_number(row.get("cost_cents"), 0.0);
        if let Some(bucket_start) = parse_reset_time(row.get("bucket_start")) {
            if earliest.as_ref().is_none_or(|e| bucket_start < *e) {
                earliest = Some(bucket_start);
            }
        }
    }
    Some(json!({
        "used": (total_cents.round()) / 100.0,
        "total": 0,
        "remainingPercentage": 100,
        "resetAt": JsonValue::Null,
        "unlimited": true,
        "unit": "USD",
        "windowStart": earliest.map(JsonValue::String).unwrap_or(JsonValue::Null),
    }))
}

async fn fetch_usage_spend(api_key: &str, proxy_options: Option<&ProxyOptions>) -> Option<JsonValue> {
    let options = ProxyAwareFetchOptions {
        method: Some("GET".to_string()),
        headers: auth_headers(api_key),
        ..Default::default()
    };
    let response = crate::open_sse_services_usage_shared::fetch_with_timeout(USAGE_URL, &options, USAGE_TIMEOUT_MS, proxy_options)
        .await
        .ok()?;
    if !response.status().is_success() {
        return None;
    }
    let body: JsonValue = response.json::<JsonValue>().await.ok()?;
    spend_quota(Some(&body))
}

/// `getDeepRelayUsage(apiKey, proxyOptions)` asal.
pub async fn get_deep_relay_usage(api_key: Option<&str>, proxy_options: Option<&ProxyOptions>) -> JsonValue {
    let Some(api_key) = api_key.filter(|s| !s.trim().is_empty()) else {
        return json!({ "message": "DeepRelay API key not available. Add a key to view usage." });
    };
    let api_key = api_key.trim();
    let options = ProxyAwareFetchOptions {
        method: Some("GET".to_string()),
        headers: auth_headers(api_key),
        ..Default::default()
    };
    let response = match fetch_with_timeout(BALANCE_URL, &options, 10000, proxy_options).await {
        Ok(r) => r,
        Err(e) => return json!({ "message": format!("DeepRelay error: {e}") }),
    };
    let status = response.status().as_u16();
    if status == 401 {
        return json!({ "plan": PLAN, "message": "DeepRelay authentication failed. Check the API key." });
    }
    if status == 403 {
        let body: JsonValue = response.json::<JsonValue>().await.unwrap_or(JsonValue::Null);
        let code = read_error_code(Some(&body));
        return json!({
            "plan": PLAN,
            "message": if code.as_deref() == Some("insufficient_scope") {
                "DeepRelay key is missing the billing:read scope needed to read the wallet."
            } else {
                "DeepRelay access forbidden for this API key."
            },
        });
    }
    if !response.status().is_success() {
        let err_text = response.text().await.unwrap_or_default();
        return json!({
            "plan": PLAN,
            "message": if err_text.is_empty() {
                format!("DeepRelay balance API error ({status})")
            } else {
                format!("DeepRelay balance API error ({status}): {}", &err_text[..err_text.len().min(120)])
            },
        });
    }
    let balance: JsonValue = match response.json::<JsonValue>().await {
        Ok(v) if v.is_object() => v,
        _ => return json!({ "plan": PLAN, "message": "DeepRelay balance response was not JSON." }),
    };
    let dollars = if balance.get("balance_dollars").is_some() {
        to_finite_number(balance.get("balance_dollars"), 0.0)
    } else {
        cents_to_usd(balance.get("balance_cents"))
    };
    let mut quotas = serde_json::Map::new();
    quotas.insert(
        "Balance ($)".to_string(),
        json!({
            "used": 0,
            "total": (dollars * 100.0).round() / 100.0,
            "remainingPercentage": if dollars > 0.0 { 100 } else { 0 },
            "resetAt": JsonValue::Null,
            "unlimited": false,
            "unit": "USD",
        }),
    );
    let burn_per_hour = cents_to_usd(balance.get("burn_cents_per_hour"));
    if burn_per_hour > 0.0 {
        quotas.insert(
            "Burn rate ($/h)".to_string(),
            json!({
                "used": burn_per_hour,
                "total": 0,
                "remainingPercentage": 100,
                "resetAt": JsonValue::Null,
                "unlimited": true,
                "unit": "USD",
            }),
        );
    }
    let _ = proxy_aware_fetch; // (dipakai jalur spend via fetch_with_timeout)
    if let Some(spend) = fetch_usage_spend(api_key, proxy_options).await {
        quotas.insert("Spend (30d)".to_string(), spend);
    }
    json!({ "plan": PLAN, "quotas": JsonValue::Object(quotas) })
}

pub fn module_name() -> &'static str {
    "open-sse/services/usage/deeprelay.js"
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spend_quota_cases() {
        assert!(spend_quota(None).is_none());
        assert!(spend_quota(Some(&json!({"data": []}))).is_none());
        let body = json!({
            "data": [
                {"cost_cents": 150, "bucket_start": "2026-01-02T00:00:00Z"},
                {"cost_cents": 50, "bucket_start": "2026-01-01T00:00:00Z"},
                "bukan-object",
                {"cost_cents": "abc"}
            ]
        });
        let q = spend_quota(Some(&body)).unwrap();
        assert_eq!(q["used"], json!(2.0));
        assert_eq!(q["windowStart"], json!("2026-01-01T00:00:00.000Z"));
        assert_eq!(q["unlimited"], json!(true));
    }

    #[test]
    fn cents_and_error_code() {
        assert_eq!(cents_to_usd(Some(&json!(445))), 4.45);
        assert_eq!(cents_to_usd(Some(&json!("199"))), 1.99);
        assert_eq!(cents_to_usd(None), 0.0);
        assert_eq!(
            read_error_code(Some(&json!({"error": {"code": "insufficient_scope"}}))),
            Some("insufficient_scope".to_string())
        );
        assert_eq!(
            read_error_code(Some(&json!({"error": {"type": "forbidden"}, "code": "x"}))),
            Some("forbidden".to_string())
        );
        assert_eq!(
            read_error_code(Some(&json!({"code": "top"}))),
            Some("top".to_string())
        );
        assert_eq!(read_error_code(None), None);
    }
}
