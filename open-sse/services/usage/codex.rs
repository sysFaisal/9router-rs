//! port dari 9router `open-sse/services/usage/codex.js` (228 baris) — Codex (OpenAI)
//! usage: `wham/usage`, reset credits list/consume (URL registry `U("codex")`).
//!
//! Mapping: `getCodexUsage -> get_codex_usage`,
//! `getCodexRateLimitResetCredits -> get_codex_rate_limit_reset_credits`,
//! `consumeCodexRateLimitResetCredit -> consume_codex_rate_limit_reset_credit`,
//! helper `toIsoDate/errorMessage/getCodexAccountId/getCodexRateLimitBody/
//! formatCodexWindow/appendCodexQuotaWindows/getCodexReviewRateLimit/
//! getCodexSparkRateLimit` -> snake_case padanannya.
//! Asal melempar pada kegagalan fetch utama — dipertahankan (`Result<_, String>`,
//! pesan persis asal, tanpa wrapping tambahan).
//! ponytail: request-id consume asal `redeemRequestId` dari pemanggil — di sini
//! parameter eksplisit; tidak ada UUID baru yang dibuat di file ini.

#![allow(dead_code)]

use serde_json::{json, Map, Value as JsonValue};

use crate::open_sse_services_usage_shared::{iso_from_ms, parse_reset_time, to_finite_number, u};
use crate::open_sse_utils_proxy_fetch::{proxy_aware_fetch, ProxyAwareFetchOptions, ProxyOptions};
use crate::open_sse_executors::base::Headers;

fn config() -> (String, String, String) {
    let c = u("codex");
    let get = |k: &str| c.get(k).and_then(JsonValue::as_str).unwrap_or("").to_string();
    (get("url"), get("resetCreditsUrl"), get("resetCreditsConsumeUrl"))
}

/// `toIsoDate(value)` asal: Date/number/string -> ISO atau None.
pub fn to_iso_date(value: Option<&JsonValue>) -> Option<String> {
    let value = value?;
    if value.is_null() {
        return None;
    }
    match value {
        JsonValue::Number(n) => {
            let v = n.as_f64()?;
            iso_from_ms(if v < 1e12 { v * 1000.0 } else { v })
        }
        JsonValue::String(_) => parse_reset_time(Some(value)),
        _ => None,
    }
}

/// `errorMessage(value, fallback)` asal.
pub fn error_message(value: Option<&JsonValue>, fallback: &str) -> String {
    match value {
        None | Some(JsonValue::Null) => fallback.to_string(),
        Some(JsonValue::String(s)) => s.clone(),
        Some(v) => match v.get("message").and_then(JsonValue::as_str) {
            Some(m) => m.to_string(),
            None => v.to_string(),
        },
    }
}

/// `getCodexAccountId(providerSpecificData)` asal.
pub fn get_codex_account_id(provider_specific_data: Option<&JsonValue>) -> Option<String> {
    let psd = provider_specific_data?;
    for key in ["workspaceId", "accountId", "chatgptAccountId"] {
        if let Some(v) = psd.get(key).filter(|v| !v.is_null() && *v != &JsonValue::Bool(false)) {
            return Some(match v {
                JsonValue::String(s) => s.clone(),
                other => other.to_string(),
            });
        }
    }
    None
}

/// `getCodexRateLimitBody(snapshot)` asal.
pub fn get_codex_rate_limit_body(snapshot: Option<&JsonValue>) -> Option<JsonValue> {
    let snapshot = snapshot?;
    if !snapshot.is_object() {
        return None;
    }
    match snapshot.get("rate_limit") {
        Some(rl) if rl.is_object() => Some(rl.clone()),
        _ => Some(snapshot.clone()),
    }
}

fn first_present<'a>(values: &[Option<&'a JsonValue>]) -> Option<&'a JsonValue> {
    values.iter().filter_map(|v| *v).find(|v| !v.is_null() && !matches!(v, JsonValue::Bool(false)))
}

/// `formatCodexWindow(window)` asal.
pub fn format_codex_window(window: Option<&JsonValue>) -> JsonValue {
    let used = match window {
        Some(w) => {
            let raw = w.get("used_percent").or_else(|| w.get("percent_used"));
            to_finite_number(raw, 0.0).clamp(0.0, 100.0)
        }
        None => 0.0,
    };
    let reset = window.and_then(|w| {
        w.get("reset_at")
            .or_else(|| w.get("resets_at"))
            .or_else(|| w.get("resetAt"))
    });
    json!({
        "used": used,
        "total": 100,
        "remaining": (100.0 - used).max(0.0),
        "resetAt": parse_reset_time(reset).map(JsonValue::String).unwrap_or(JsonValue::Null),
        "unlimited": false,
    })
}

/// `appendCodexQuotaWindows(quotas, prefix, snapshot)` asal -> bool added.
pub fn append_codex_quota_windows(quotas: &mut Map<String, JsonValue>, prefix: &str, snapshot: Option<&JsonValue>) -> bool {
    let Some(rate_limit) = get_codex_rate_limit_body(snapshot) else {
        return false;
    };
    let snapshot_obj = snapshot;
    let primary = first_present(&[
        rate_limit.get("primary_window"),
        rate_limit.get("primary"),
        snapshot_obj.and_then(|s| s.get("primary_window")),
        snapshot_obj.and_then(|s| s.get("primary")),
    ]);
    let secondary = first_present(&[
        rate_limit.get("secondary_window"),
        rate_limit.get("secondary"),
        snapshot_obj.and_then(|s| s.get("secondary_window")),
        snapshot_obj.and_then(|s| s.get("secondary")),
    ]);
    let mut added = false;
    if let Some(primary) = primary {
        let key = if prefix.is_empty() { "session".to_string() } else { format!("{prefix}_session") };
        quotas.insert(key, format_codex_window(Some(primary)));
        added = true;
    }
    if let Some(secondary) = secondary {
        let key = if prefix.is_empty() { "weekly".to_string() } else { format!("{prefix}_weekly") };
        quotas.insert(key, format_codex_window(Some(secondary)));
        added = true;
    }
    added
}

/// `getCodexReviewRateLimit(data)` asal.
pub fn get_codex_review_rate_limit(data: &JsonValue) -> Option<JsonValue> {
    if let Some(v) = first_present(&[data.get("code_review_rate_limit"), data.get("review_rate_limit")]) {
        return Some(v.clone());
    }
    if let Some(by_id) = data.get("rate_limits_by_limit_id").filter(|v| v.is_object()) {
        if let Some(v) = first_present(&[by_id.get("code_review"), by_id.get("codex_review"), by_id.get("review")]) {
            return Some(v.clone());
        }
    }
    let additional = data.get("additional_rate_limits").and_then(JsonValue::as_array).cloned().unwrap_or_default();
    additional
        .iter()
        .find(|entry| {
            let id = entry
                .get("limit_name")
                .or_else(|| entry.get("metered_feature"))
                .or_else(|| entry.get("id"))
                .map(|v| match v {
                    JsonValue::String(s) => s.to_lowercase(),
                    other => other.to_string().to_lowercase(),
                })
                .unwrap_or_default();
            id == "code_review" || id == "codex_review" || id == "review" || id.contains("review")
        })
        .cloned()
}

/// `getCodexSparkRateLimit(data)` asal.
pub fn get_codex_spark_rate_limit(data: &JsonValue) -> Option<JsonValue> {
    if let Some(v) = first_present(&[data.get("spark_rate_limit"), data.get("gpt_5_3_codex_spark_rate_limit")]) {
        return Some(v.clone());
    }
    if let Some(by_id) = data.get("rate_limits_by_limit_id").filter(|v| v.is_object()) {
        if let Some(v) = first_present(&[by_id.get("gpt-5.3-codex-spark"), by_id.get("gpt_5_3_codex_spark"), by_id.get("spark")]) {
            return Some(v.clone());
        }
    }
    let additional = data.get("additional_rate_limits").and_then(JsonValue::as_array).cloned().unwrap_or_default();
    additional
        .iter()
        .find(|entry| {
            let id = entry
                .get("limit_name")
                .or_else(|| entry.get("metered_feature"))
                .or_else(|| entry.get("id"))
                .map(|v| match v {
                    JsonValue::String(s) => s.to_lowercase(),
                    other => other.to_string().to_lowercase(),
                })
                .unwrap_or_default();
            id.contains("spark") || id.contains("5.3-codex-spark")
        })
        .cloned()
}

fn limit_reached(snapshot: Option<&JsonValue>) -> bool {
    get_codex_rate_limit_body(snapshot)
        .and_then(|body| body.get("limit_reached").and_then(JsonValue::as_bool))
        .unwrap_or(false)
}

/// `getCodexUsage(accessToken, proxyOptions)` asal (melempar pada fetch gagal).
pub async fn get_codex_usage(access_token: &str, proxy_options: Option<&ProxyOptions>) -> Result<JsonValue, String> {
    let (usage_url, _, _) = config();
    let mut headers = Headers::new();
    headers.set("Authorization", &format!("Bearer {access_token}"));
    headers.set("Accept", "application/json");
    let options = ProxyAwareFetchOptions { method: Some("GET".to_string()), headers, body: None, ..Default::default() };
    let response = proxy_aware_fetch(&usage_url, &options, proxy_options)
        .await
        .map_err(|e| format!("Failed to fetch Codex usage: {e}"))?;
    let status = response.status().as_u16();
    if !response.status().is_success() {
        return Ok(json!({
            "message": format!("Codex connected. Usage API temporarily unavailable ({status})."),
        }));
    }
    let data: JsonValue = response
        .json()
        .await
        .map_err(|e| format!("Failed to fetch Codex usage: {e}"))?;
    let empty_obj = json!({});
    let normal = data
        .get("rate_limit")
        .or_else(|| data.get("rate_limits"))
        .or_else(|| data.get("rate_limits_by_limit_id").and_then(|m| m.get("codex")))
        .unwrap_or(&empty_obj);
    let review = get_codex_review_rate_limit(&data);
    let spark = get_codex_spark_rate_limit(&data);
    let available = to_finite_number(
        data.get("rate_limit_reset_credits").and_then(|c| c.get("available_count")),
        0.0,
    )
    .max(0.0);
    let mut quotas = Map::new();
    append_codex_quota_windows(&mut quotas, "", Some(normal));
    append_codex_quota_windows(&mut quotas, "review", review.as_ref());
    append_codex_quota_windows(&mut quotas, "spark", spark.as_ref());
    Ok(json!({
        "plan": data.get("plan_type").and_then(JsonValue::as_str)
            .or_else(|| data.get("summary").and_then(|s| s.get("plan")).and_then(JsonValue::as_str))
            .unwrap_or("unknown"),
        "limitReached": limit_reached(Some(normal)),
        "reviewLimitReached": limit_reached(review.as_ref()),
        "sparkLimitReached": limit_reached(spark.as_ref()),
        "resetCredits": { "availableCount": available },
        "quotas": JsonValue::Object(quotas),
    }))
}

/// `getCodexRateLimitResetCredits(accessToken, proxyOptions, providerSpecificData)` asal.
pub async fn get_codex_rate_limit_reset_credits(
    access_token: Option<&str>,
    proxy_options: Option<&ProxyOptions>,
    provider_specific_data: Option<&JsonValue>,
) -> Result<JsonValue, String> {
    let Some(access_token) = access_token.filter(|s| !s.is_empty()) else {
        return Err("No Codex access token available. Please re-authorize the connection.".to_string());
    };
    let (_, reset_credits_url, _) = config();
    let mut headers = Headers::new();
    headers.set("Authorization", &format!("Bearer {access_token}"));
    headers.set("Accept", "application/json");
    headers.set("OpenAI-Beta", "codex-1");
    headers.set("originator", "codex_cli_rs");
    if let Some(account_id) = get_codex_account_id(provider_specific_data) {
        headers.set("ChatGPT-Account-ID", &account_id);
    }
    let options = ProxyAwareFetchOptions { method: Some("GET".to_string()), headers, body: None, ..Default::default() };
    let response = proxy_aware_fetch(&reset_credits_url, &options, proxy_options)
        .await
        .map_err(|e| e)?;
    let status = response.status().as_u16();
    let text = response.text().await.unwrap_or_default();
    let data: JsonValue = serde_json::from_str(&text).unwrap_or(JsonValue::Null);
    if !(200..300).contains(&status) {
        let raw = data.get("message").or_else(|| data.get("error")).or_else(|| data.get("detail"));
        return Err(error_message(raw, &format!("Codex reset credits API unavailable ({status}).")));
    }
    let credits = data.get("credits").and_then(JsonValue::as_array).cloned().unwrap_or_default();
    let mapped: Vec<JsonValue> = credits
        .iter()
        .map(|credit| {
            json!({
                "status": credit.get("status").and_then(JsonValue::as_str).unwrap_or("unknown"),
                "grantedAt": to_iso_date(credit.get("granted_at").or_else(|| credit.get("grantedAt"))),
                "expiresAt": to_iso_date(credit.get("expires_at").or_else(|| credit.get("expiresAt"))),
            })
        })
        .collect();
    let available = to_finite_number(
        data.get("available_count").or_else(|| data.get("availableCount")),
        0.0,
    )
    .max(0.0);
    Ok(json!({ "availableCount": available, "credits": mapped }))
}

/// `consumeCodexRateLimitResetCredit(accessToken, redeemRequestId, proxyOptions)` asal.
pub async fn consume_codex_rate_limit_reset_credit(
    access_token: Option<&str>,
    redeem_request_id: Option<&str>,
    proxy_options: Option<&ProxyOptions>,
) -> Result<JsonValue, String> {
    let Some(access_token) = access_token.filter(|s| !s.is_empty()) else {
        return Err("No Codex access token available. Please re-authorize the connection.".to_string());
    };
    let Some(redeem_request_id) = redeem_request_id.filter(|s| !s.is_empty()) else {
        return Err("A redeem request id is required to consume a Codex reset credit.".to_string());
    };
    let (_, _, consume_url) = config();
    let mut headers = Headers::new();
    headers.set("Authorization", &format!("Bearer {access_token}"));
    headers.set("Accept", "application/json");
    headers.set("Content-Type", "application/json");
    let body = json!({ "redeem_request_id": redeem_request_id }).to_string();
    let options = ProxyAwareFetchOptions { method: Some("POST".to_string()), headers, body: Some(body.into_bytes()), ..Default::default() };
    let response = proxy_aware_fetch(&consume_url, &options, proxy_options)
        .await
        .map_err(|e| format!("Failed to consume Codex reset credit: {e}"))?;
    let status = response.status().as_u16();
    let text = response.text().await.map_err(|e| format!("Failed to consume Codex reset credit: {e}"))?;
    let data: JsonValue = if text.is_empty() {
        JsonValue::Null
    } else {
        serde_json::from_str(&text).map_err(|e| format!("Failed to consume Codex reset credit: {e}"))?
    };
    let code = data.get("code").cloned().unwrap_or(JsonValue::Null);
    let windows_reset = to_finite_number(data.get("windows_reset"), 0.0);
    let ok = (200..300).contains(&status) && (code == json!("reset") || windows_reset > 0.0);
    Ok(json!({
        "ok": ok,
        "noCredit": (200..300).contains(&status) && code == json!("no_credit"),
        "status": status,
        "code": code,
        "windowsReset": windows_reset,
        "message": data.get("message").cloned().unwrap_or(JsonValue::Null),
        "raw": data,
    }))
}

pub fn module_name() -> &'static str {
    "open-sse/services/usage/codex.js"
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quota_window_parsing() {
        let mut quotas = Map::new();
        let snapshot = json!({
            "rate_limit": {
                "primary_window": {"used_percent": 30, "reset_at": 1700000000},
                "secondary_window": {"percent_used": 80, "resets_at": "2026-10-01T00:00:00Z"},
                "limit_reached": false
            }
        });
        assert!(append_codex_quota_windows(&mut quotas, "", Some(&snapshot)));
        assert_eq!(quotas["session"]["used"], json!(30.0));
        assert_eq!(quotas["session"]["remaining"], json!(70.0));
        assert_eq!(quotas["session"]["resetAt"], json!("2023-11-14T22:13:20.000Z"));
        assert_eq!(quotas["weekly"]["used"], json!(80.0));

        // prefix review; used_percent di-clamp 0..100
        assert!(append_codex_quota_windows(&mut quotas, "review", Some(&json!({"primary_window": {"used_percent": 150}}))));
        assert_eq!(quotas["review_session"]["used"], json!(100.0));
        assert_eq!(quotas["review_session"]["remaining"], json!(0.0));

        // snapshot non-object / tanpa window -> tidak ditambah
        assert!(!append_codex_quota_windows(&mut quotas, "", Some(&json!("x"))));
        assert!(!append_codex_quota_windows(&mut quotas, "", None));
        assert!(!append_codex_quota_windows(&mut quotas, "", Some(&json!({}))));
    }

    #[test]
    fn review_and_spark_lookup() {
        let data = json!({
            "rate_limits_by_limit_id": {
                "code_review": {"primary_window": {"used_percent": 5}},
                "gpt-5.3-codex-spark": {"primary_window": {"used_percent": 7}}
            },
            "additional_rate_limits": [
                {"limit_name": "something-else"},
                {"id": "Codex_Review_Extra"}
            ]
        });
        assert_eq!(get_codex_review_rate_limit(&data).unwrap()["primary_window"]["used_percent"], json!(5));
        assert_eq!(get_codex_spark_rate_limit(&data).unwrap()["primary_window"]["used_percent"], json!(7));

        let data2 = json!({"additional_rate_limits": [{"limit_name": "gpt-5.3-codex-spark"}, {"id": "my-review"}]});
        assert_eq!(get_codex_spark_rate_limit(&data2).unwrap()["limit_name"], json!("gpt-5.3-codex-spark"));
        assert_eq!(get_codex_review_rate_limit(&data2).unwrap()["id"], json!("my-review"));

        // field langsung menang atas by-limit-id
        let data3 = json!({"spark_rate_limit": {"a": 1}, "rate_limits_by_limit_id": {"spark": {"a": 2}}});
        assert_eq!(get_codex_spark_rate_limit(&data3).unwrap()["a"], json!(1));
    }

    #[test]
    fn account_id_and_iso() {
        assert_eq!(get_codex_account_id(Some(&json!({"accountId": "acc-1"}))).unwrap(), "acc-1");
        assert_eq!(get_codex_account_id(Some(&json!({"workspaceId": null, "chatgptAccountId": "ws"}))).unwrap(), "ws");
        assert_eq!(get_codex_account_id(None), None);
        assert_eq!(to_iso_date(Some(&json!(1700000000))).unwrap(), "2023-11-14T22:13:20.000Z");
        assert_eq!(to_iso_date(Some(&json!("2026-01-01T00:00:00Z"))).unwrap(), "2026-01-01T00:00:00.000Z");
        assert_eq!(to_iso_date(Some(&json!(null))), None);
        assert_eq!(to_iso_date(None), None);
    }
}
