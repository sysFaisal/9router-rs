//! port dari 9router `open-sse/services/usage/codebuddy-cn.js` — CodeBuddy usage.
//!
//! Mapping: `getCodeBuddyCnUsage -> get_codebuddy_cn_usage`,
//! `getCodeBuddyIntlUsage -> get_codebuddy_intl_usage`,
//! `getCodeBuddyUsage -> get_codebuddy_usage` (internal),
//! `refillCadence -> refill_cadence`.
//! ponytail: header registry `PROVIDERS[id].headers` (transport.headers) dibaca
//! dari `crate::registry`; `headers_from_json` dari executors/base.

#![allow(dead_code)]

use serde_json::{json, Map, Value as JsonValue};

use crate::open_sse_services_usage_shared::{parse_reset_time, u};
use crate::open_sse_utils_proxy_fetch::{proxy_aware_fetch, ProxyAwareFetchOptions, ProxyOptions};
use crate::open_sse_executors::base::headers_from_json;

const PROVIDER_ID: &str = "codebuddy-cn";
const REFILL_GAP_MS: f64 = 2.0 * 24.0 * 60.0 * 60.0 * 1000.0;

/// `num(precise, plain)` asal: `Number(precise ?? plain)`, non-finite -> 0.
pub fn num(precise: Option<&JsonValue>, plain: Option<&JsonValue>) -> f64 {
    crate::open_sse_services_usage_shared::js_number(precise.or(plain)).unwrap_or(0.0)
}

fn iso_to_ms(iso: &str) -> Option<f64> {
    chrono::DateTime::parse_from_rfc3339(iso).ok().map(|d| d.timestamp_millis() as f64)
}

/// `refillCadence(acc)` asal.
pub fn refill_cadence(acc: &JsonValue) -> String {
    let start = parse_reset_time(acc.get("CycleStartTime"));
    let end = parse_reset_time(acc.get("CycleEndTime"));
    if let (Some(start_s), Some(end_s)) = (&start, &end) {
        if let (Some(s), Some(e)) = (iso_to_ms(start_s), iso_to_ms(end_s)) {
            let days = (e - s) / 86_400_000.0;
            if days <= 1.5 {
                return "Daily".to_string();
            }
            if days <= 10.0 {
                return "Weekly".to_string();
            }
        }
    }
    "Monthly".to_string()
}

fn cycle_end_ms(acc: &JsonValue) -> f64 {
    match parse_reset_time(acc.get("CycleEndTime")) {
        Some(r) => iso_to_ms(&r).unwrap_or(f64::INFINITY),
        None => f64::INFINITY,
    }
}

fn is_refill(acc: &JsonValue) -> bool {
    let ce = cycle_end_ms(acc);
    let de = crate::open_sse_services_usage_shared::js_number(acc.get("DeductionEndTime"));
    match de {
        Some(de) => ce.is_finite() && de.is_finite() && de - ce > REFILL_GAP_MS,
        None => false,
    }
}

/// Parse accounts -> quotas (pure; dipakai handler + self-check).
pub fn quotas_from_accounts(accounts: &[JsonValue]) -> (Map<String, JsonValue>, JsonValue) {
    let mut refills: Vec<&JsonValue> = accounts.iter().filter(|a| is_refill(a)).collect();
    let mut bonuses: Vec<&JsonValue> = accounts.iter().filter(|a| !is_refill(a)).collect();
    refills.sort_by(|a, b| cycle_end_ms(a).partial_cmp(&cycle_end_ms(b)).unwrap_or(std::cmp::Ordering::Equal));
    bonuses.sort_by(|a, b| cycle_end_ms(a).partial_cmp(&cycle_end_ms(b)).unwrap_or(std::cmp::Ordering::Equal));

    let mut quotas = Map::new();
    let mut seen_refill: Map<String, JsonValue> = Map::new();
    for acc in &refills {
        let base = refill_cadence(acc);
        let count = seen_refill.get(&base).and_then(JsonValue::as_i64).unwrap_or(0) + 1;
        seen_refill.insert(base.clone(), json!(count));
        let name = if count > 1 { format!("{base} {count}") } else { base };
        quotas.insert(
            name,
            json!({
                "used": num(acc.get("CycleCapacityUsedPrecise"), acc.get("CycleCapacityUsed")),
                "total": num(acc.get("CycleCapacitySizePrecise"), acc.get("CycleCapacitySize")),
                "resetAt": parse_reset_time(acc.get("CycleEndTime")).map(JsonValue::String).unwrap_or(JsonValue::Null),
                "unlimited": false,
                "recurring": true,
            }),
        );
    }
    for (i, acc) in bonuses.iter().enumerate() {
        quotas.insert(
            format!("Bonus Pack {}", i + 1),
            json!({
                "used": num(acc.get("CapacityUsedPrecise"), acc.get("CapacityUsed")),
                "total": num(acc.get("CapacitySizePrecise"), acc.get("CapacitySize")),
                "resetAt": parse_reset_time(acc.get("CycleEndTime")).map(JsonValue::String).unwrap_or(JsonValue::Null),
                "unlimited": false,
                "recurring": false,
            }),
        );
    }
    let base_pkg = refills.first().copied().or_else(|| accounts.first());
    let plan = base_pkg
        .and_then(|p| p.get("PackageName").or_else(|| p.get("SubProductName")))
        .and_then(JsonValue::as_str)
        .map(str::to_string)
        .unwrap_or_else(|| "CodeBuddy".to_string());
    (quotas, json!(plan))
}

async fn get_codebuddy_usage(
    provider_id: &str,
    access_token: Option<&str>,
    api_key: Option<&str>,
    _provider_specific_data: Option<&JsonValue>,
    proxy_options: Option<&ProxyOptions>,
) -> JsonValue {
    let token = access_token.filter(|s| !s.is_empty()).or_else(|| api_key.filter(|s| !s.is_empty()));
    let Some(token) = token else {
        return json!({ "message": format!("CodeBuddy ({provider_id}) credential not available.") });
    };
    let url = u(provider_id).get("url").and_then(JsonValue::as_str).unwrap_or("").to_string();
    let mut headers = crate::registry::by_id(provider_id)
        .and_then(|d| d.jget(&["transport", "headers"]))
        .map(|v| headers_from_json(Some(&crate::open_sse_services_usage_shared::registry_value_to_json(v))))
        .unwrap_or_default();
    headers.set("Authorization", &format!("Bearer {token}"));
    headers.set("Content-Type", "application/json");
    headers.set("Accept", "application/json");
    let options = ProxyAwareFetchOptions {
        method: Some("POST".to_string()),
        headers,
        body: Some("{}".to_string()),
        ..Default::default()
    };
    let response = match proxy_aware_fetch(&url, &options, proxy_options).await {
        Ok(r) => r,
        Err(e) => return json!({ "message": format!("CodeBuddy ({provider_id}) error: {e}") }),
    };
    let status = response.status().as_u16();
    if status == 401 || status == 403 {
        return json!({ "message": "CodeBuddy CN credential invalid or expired." });
    }
    if !response.status().is_success() {
        return json!({ "message": format!("CodeBuddy CN quota API error ({status}).") });
    }
    let body: JsonValue = match response.json().await {
        Ok(v) => v,
        Err(e) => return json!({ "message": format!("CodeBuddy ({provider_id}) error: {e}") }),
    };
    if body.get("code").and_then(JsonValue::as_i64) != Some(0) {
        let m = body.get("msg").and_then(JsonValue::as_str).unwrap_or("unknown");
        return json!({ "message": format!("CodeBuddy CN quota error: {m}") });
    }
    let accounts = body
        .get("data")
        .and_then(|d| d.get("Response"))
        .and_then(|r| r.get("Data"))
        .and_then(|d| d.get("Accounts"))
        .and_then(JsonValue::as_array)
        .cloned()
        .unwrap_or_default();
    if accounts.is_empty() {
        return json!({ "message": "CodeBuddy CN connected. No credit package found." });
    }
    let (quotas, plan) = quotas_from_accounts(&accounts);
    json!({ "plan": plan, "quotas": JsonValue::Object(quotas) })
}

/// `getCodeBuddyCnUsage(...)` asal.
pub async fn get_codebuddy_cn_usage(
    access_token: Option<&str>,
    api_key: Option<&str>,
    provider_specific_data: Option<&JsonValue>,
    proxy_options: Option<&ProxyOptions>,
) -> JsonValue {
    get_codebuddy_usage(PROVIDER_ID, access_token, api_key, provider_specific_data, proxy_options).await
}

/// `getCodeBuddyIntlUsage(...)` asal.
pub async fn get_codebuddy_intl_usage(
    access_token: Option<&str>,
    api_key: Option<&str>,
    provider_specific_data: Option<&JsonValue>,
    proxy_options: Option<&ProxyOptions>,
) -> JsonValue {
    get_codebuddy_usage("codebuddy-intl", access_token, api_key, provider_specific_data, proxy_options).await
}

pub fn module_name() -> &'static str {
    "open-sse/services/usage/codebuddy-cn.js"
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cadence_and_refill_classification() {
        // Refill: CycleEnd << DeductionEnd (>2 hari) -> "Monthly" (siklus ~30 hari)
        let refill = json!({
            "CycleStartTime": "2026-01-01T00:00:00Z",
            "CycleEndTime": "2026-01-31T00:00:00Z",
            // CycleEnd + 30d (gap nyata) — bukan 2026-01-01 + 30d yang == CycleEnd (gap 0).
            "DeductionEndTime": 1769817600000i64 + 30 * 86400000,
            "CycleCapacityUsedPrecise": "6.54",
            "CycleCapacitySizePrecise": "500",
            "PackageName": "CodeBuddy Pro"
        });
        assert_eq!(refill_cadence(&refill), "Monthly");
        assert!(is_refill(&refill));
        // Bonus: CycleEnd == DeductionEnd
        let bonus = json!({
            "CycleEndTime": "2026-02-01T00:00:00Z",
            // DeductionEnd == CycleEnd (2026-02-01) -> gap 0 -> bukan refill.
            "DeductionEndTime": 1769904000000i64,
            "CapacityUsed": 10,
            "CapacitySize": 100
        });
        assert!(!is_refill(&bonus));
        // Daily cadence: siklus 1 hari
        let daily = json!({"CycleStartTime": "2026-01-01T00:00:00Z", "CycleEndTime": "2026-01-02T00:00:00Z"});
        assert_eq!(refill_cadence(&daily), "Daily");
        // Weekly: 7 hari
        let weekly = json!({"CycleStartTime": "2026-01-01T00:00:00Z", "CycleEndTime": "2026-01-08T00:00:00Z"});
        assert_eq!(refill_cadence(&weekly), "Weekly");
    }

    #[test]
    fn quotas_from_accounts_cases() {
        let accounts = vec![
            json!({
                "CycleStartTime": "2026-01-01T00:00:00Z",
                "CycleEndTime": "2026-01-31T00:00:00Z",
                "DeductionEndTime": 1767225600000i64 + 60 * 86400000,
                "CycleCapacityUsedPrecise": "6.5",
                "CycleCapacitySize": 500,
                "PackageName": "Pro Pack"
            }),
            json!({
                "CycleEndTime": "2026-02-15T00:00:00Z",
                "DeductionEndTime": 1767225600000i64 + 45 * 86400000,
                "CapacityUsedPrecise": "25",
                "CapacitySize": 100
            }),
        ];
        let (quotas, plan) = quotas_from_accounts(&accounts);
        assert_eq!(plan, json!("Pro Pack"));
        assert_eq!(quotas["Monthly"]["used"], json!(6.5));
        assert_eq!(quotas["Monthly"]["total"], json!(500.0));
        assert_eq!(quotas["Monthly"]["recurring"], json!(true));
        assert_eq!(quotas["Bonus Pack 1"]["used"], json!(25.0));
        assert_eq!(quotas["Bonus Pack 1"]["recurring"], json!(false));
        // precise hilang -> plain; precise non-numerik -> 0 (asal: Number(...)||0 — via js_number... num() memakai js_number(precise??plain): precise "abc" -> None -> 0, BUKAN fallback ke plain. Pertahankan.)
        assert_eq!(num(Some(&json!("abc")), Some(&json!(7))), 0.0);
        assert_eq!(num(None, Some(&json!("7.25"))), 7.25);
    }
}
