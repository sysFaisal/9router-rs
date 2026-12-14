//! port dari 9router `open-sse/services/usage/deepseek.js` (113 baris) —
//! `GET https://api.deepseek.com/user/balance`, Bearer apiKey.
//!
//! Mapping: `getDeepseekUsage -> get_deepseek_usage`,
//! `parseBalanceInfos -> parse_balance_infos`.
//! Hasil `serde_json::Value` bentuk object JS asal (soft-failure `{message}`).

#![allow(dead_code)]

use serde_json::{json, Value as JsonValue};

use crate::open_sse_services_usage_shared::to_finite_number;
use crate::open_sse_utils_proxy_fetch::{proxy_aware_fetch, ProxyAwareFetchOptions, ProxyOptions};
use crate::open_sse_executors::base::Headers;

const BALANCE_URL: &str = "https://api.deepseek.com/user/balance";

fn msg(message: impl Into<String>) -> JsonValue {
    json!({ "message": message.into() })
}

/// `parseBalanceInfos(data)` asal -> array `{currency, totalBalance,
/// grantedBalance, toppedUpBalance}` (field hilang -> 0; currency kosong -> skip).
pub fn parse_balance_infos(data: &JsonValue) -> JsonValue {
    let list = data
        .get("balance_infos")
        .and_then(JsonValue::as_array)
        .cloned()
        .unwrap_or_default();
    let mut results = Vec::new();
    for item in &list {
        if !item.is_object() {
            continue;
        }
        let currency = item
            .get("currency")
            .and_then(JsonValue::as_str)
            .map(|s| s.to_uppercase())
            .unwrap_or_default();
        if currency.is_empty() {
            continue;
        }
        let pick = |snake: &str, camel: &str| {
            to_finite_number(item.get(snake).or_else(|| item.get(camel)), 0.0)
        };
        results.push(json!({
            "currency": currency,
            "totalBalance": pick("total_balance", "totalBalance"),
            "grantedBalance": pick("granted_balance", "grantedBalance"),
            "toppedUpBalance": pick("topped_up_balance", "toppedUpBalance"),
        }));
    }
    JsonValue::Array(results)
}

/// `getDeepseekUsage(apiKey, proxyOptions)` asal.
pub async fn get_deepseek_usage(api_key: Option<&str>, proxy_options: Option<&ProxyOptions>) -> JsonValue {
    let Some(api_key) = api_key.filter(|s| !s.trim().is_empty()) else {
        return msg("DeepSeek API key not available. Add a key to view usage.");
    };
    let mut headers = Headers::new();
    headers.set("Authorization", &format!("Bearer {}", api_key.trim()));
    headers.set("Content-Type", "application/json");
    headers.set("Accept", "application/json");
    let options = ProxyAwareFetchOptions {
        method: Some("GET".to_string()),
        headers,
        body: None,
        ..Default::default()
    };
    try_fetch(&options, proxy_options).await
}

async fn try_fetch(options: &ProxyAwareFetchOptions, proxy_options: Option<&ProxyOptions>) -> JsonValue {
    let response = match proxy_aware_fetch(BALANCE_URL, options, proxy_options).await {
        Ok(r) => r,
        Err(e) => return msg(format!("DeepSeek error: {e}")),
    };
    let status = response.status().as_u16();
    if status == 401 || status == 403 {
        return json!({
            "plan": "DeepSeek",
            "message": "DeepSeek authentication failed. Check the API key.",
        });
    }
    if !response.status().is_success() {
        let err_text = response.text().await.unwrap_or_default();
        let trimmed = err_text.trim();
        return json!({
            "plan": "DeepSeek",
            "message": if trimmed.is_empty() {
                format!("DeepSeek balance API error ({status}): ")
            } else {
                format!("DeepSeek balance API error ({status}): {trimmed}")
            },
        });
    }
    let data: JsonValue = match response.json().await {
        Ok(v) => v,
        Err(_) => return msg("DeepSeek balance response was not JSON."),
    };
    if !data.is_object() {
        return msg("DeepSeek balance response was not JSON.");
    }
    let balances = parse_balance_infos(&data);
    let balances = balances.as_array().cloned().unwrap_or_default();
    if balances.is_empty() {
        return json!({
            "plan": "DeepSeek",
            "message": "DeepSeek connected. No balance data returned.",
        });
    }
    let is_available = data.get("is_available").and_then(JsonValue::as_bool).unwrap_or(false)
        || data.get("isAvailable").and_then(JsonValue::as_bool).unwrap_or(false);
    let mut quotas = serde_json::Map::new();
    for b in &balances {
        let currency = b.get("currency").and_then(JsonValue::as_str).unwrap_or("");
        let total = b.get("totalBalance").and_then(JsonValue::as_f64).unwrap_or(0.0).max(0.0);
        quotas.insert(
            format!("Balance ({currency})"),
            json!({
                "used": 0,
                "total": total,
                "remainingPercentage": if total > 0.0 { 100 } else { 0 },
                "resetAt": JsonValue::Null,
                "unlimited": false,
                "isCreditBalance": true,
                "currency": currency,
            }),
        );
    }
    json!({
        "plan": if is_available { "DeepSeek" } else { "DeepSeek (Insufficient Balance)" },
        "quotas": JsonValue::Object(quotas),
    })
}

pub fn module_name() -> &'static str {
    "open-sse/services/usage/deepseek.js"
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_balance_infos_cases() {
        let data = json!({
            "is_available": true,
            "balance_infos": [
                {"currency": "usd", "total_balance": "10.5", "granted_balance": 2, "topped_up_balance": 8.5},
                {"currency": "", "total_balance": 5},
                {"totalBalance": 9},
                "bukan-object",
                {"currency": "CNY", "totalBalance": 100, "grantedBalance": 10, "toppedUpBalance": 90},
            ]
        });
        let parsed = parse_balance_infos(&data);
        let arr = parsed.as_array().unwrap();
        assert_eq!(arr.len(), 2);
        assert_eq!(arr[0]["currency"], json!("USD"));
        assert_eq!(arr[0]["totalBalance"], json!(10.5));
        assert_eq!(arr[0]["grantedBalance"], json!(2.0));
        assert_eq!(arr[1]["currency"], json!("CNY"));
        // data bukan object / balance_infos bukan array -> [] (asal: `?.` -> [])
        assert_eq!(parse_balance_infos(&json!(null)), json!([]));
        assert_eq!(parse_balance_infos(&json!({"balance_infos": {}})), json!([]));
    }
}
