//! port dari 9router `open-sse/services/usage/google.js` — Gemini CLI + Antigravity.
//!
//! Mapping: `getGeminiUsage -> get_gemini_usage`,
//! `getAntigravityUsage -> get_antigravity_usage`,
//! `getGeminiSubscriptionInfo -> get_gemini_subscription_info`,
//! `getAntigravitySubscriptionInfo -> get_antigravity_subscription_info`.
//! ponytail: `CLIENT_METADATA` asal = `{ideType: 9 (ANTIGRAVITY), platform:
//! getPlatformEnum(), pluginType: 2 (GEMINI)}` — platform dihitung dari
//! `std::env::consts` (padanan `getPlatformEnum`, PLATFORM enum). Konstanta
//! Antigravity di-hardcode persis `providers/shared.js` asal.

#![allow(dead_code)]

use serde_json::{json, Map, Value as JsonValue};

use crate::open_sse_services_usage_shared::{
    fetch_with_timeout, normalize_cloud_code_project_id, parse_reset_time, u,
};
use crate::open_sse_services_usage_antigravity_weekly::fetch_antigravity_weekly_quota;
use crate::open_sse_utils_proxy_fetch::{ProxyAwareFetchOptions, ProxyOptions};
use crate::open_sse_executors::base::Headers;

const ANTIGRAVITY_IDE_USER_AGENT: &str = "antigravity/hub/2.33.0 darwin/arm64";
const ANTIGRAVITY_IDE_VERSION: &str = "2.33.0";

/// `CLIENT_METADATA` asal (`config/appConstants.js`): ideType ANTIGRAVITY(9),
/// platform enum OS/arch, pluginType GEMINI(2).
pub fn client_metadata() -> JsonValue {
    json!({
        "ideType": 9,
        "platform": platform_enum(),
        "pluginType": 2,
    })
}

/// `getPlatformEnum()` asal: PLATFORM {UNSPECIFIED:0, DARWIN_AMD64:1,
/// DARWIN_ARM64:2, LINUX_AMD64:3, LINUX_ARM64:4, WINDOWS_AMD64:5}.
fn platform_enum() -> i64 {
    match (std::env::consts::OS, std::env::consts::ARCH) {
        ("macos", "aarch64") => 2,
        ("macos", _) => 1,
        ("linux", "aarch64") => 4,
        ("linux", _) => 3,
        ("windows", _) => 5,
        _ => 0,
    }
}

async fn get_gemini_subscription_info(
    access_token: &str,
    proxy_options: Option<&ProxyOptions>,
) -> Option<JsonValue> {
    let url = u("gemini-cli").get("loadCodeAssistUrl").and_then(JsonValue::as_str)?.to_string();
    let mut headers = Headers::new();
    headers.set("Authorization", &format!("Bearer {access_token}"));
    headers.set("Content-Type", "application/json");
    let body = json!({ "metadata": client_metadata() }).to_string();
    let options = ProxyAwareFetchOptions { method: Some("POST".to_string()), headers, body: Some(body.into_bytes()), ..Default::default() };
    let response = fetch_with_timeout(&url, &options, 10000, proxy_options).await.ok()?;
    if !response.status().is_success() {
        return None;
    }
    response.json().await.ok()
}

/// `getGeminiUsage(accessToken, providerSpecificData, proxyOptions)` asal.
pub async fn get_gemini_usage(
    access_token: Option<&str>,
    provider_specific_data: Option<&JsonValue>,
    proxy_options: Option<&ProxyOptions>,
) -> JsonValue {
    let Some(token) = access_token.filter(|s| !s.is_empty()) else {
        return json!({ "plan": "Free", "message": "Gemini CLI access token not available." });
    };
    let mut project_id = provider_specific_data
        .and_then(|p| p.get("projectId"))
        .and_then(|v| normalize_cloud_code_project_id(Some(v)));
    let mut plan = "Free".to_string();
    if project_id.is_none() {
        if let Some(sub_info) = get_gemini_subscription_info(token, proxy_options).await {
            project_id = sub_info.get("cloudaicompanionProject").and_then(|v| normalize_cloud_code_project_id(Some(v)));
            if let Some(name) = sub_info.get("currentTier").and_then(|t| t.get("name")).and_then(JsonValue::as_str) {
                if !name.is_empty() {
                    plan = name.to_string();
                }
            }
        }
    }
    let Some(project_id) = project_id else {
        return json!({
            "plan": plan,
            "message": "Gemini CLI project ID not available. Reconnect Gemini CLI, or configure a Google Cloud project with Gemini Code Assist access before checking quota.",
        });
    };
    let url = u("gemini-cli").get("quotaUrl").and_then(JsonValue::as_str).unwrap_or("").to_string();
    let mut headers = Headers::new();
    headers.set("Authorization", &format!("Bearer {token}"));
    headers.set("Content-Type", "application/json");
    let body = json!({ "project": project_id }).to_string();
    let options = ProxyAwareFetchOptions { method: Some("POST".to_string()), headers, body: Some(body.into_bytes()), ..Default::default() };
    let response = match fetch_with_timeout(&url, &options, 10000, proxy_options).await {
        Ok(r) => r,
        Err(e) => return json!({ "message": format!("Gemini CLI error: {e}") }),
    };
    let status = response.status().as_u16();
    if !response.status().is_success() {
        return json!({ "plan": plan, "message": format!("Gemini CLI quota error ({status}).") });
    }
    let data: JsonValue = match response.json().await {
        Ok(v) => v,
        Err(e) => return json!({ "message": format!("Gemini CLI error: {e}") }),
    };
    let mut quotas = Map::new();
    if let Some(buckets) = data.get("buckets").and_then(JsonValue::as_array) {
        for bucket in buckets {
            let Some(model_id) = bucket.get("modelId").and_then(JsonValue::as_str).filter(|s| !s.is_empty()) else {
                continue;
            };
            let Some(frac_raw) = bucket.get("remainingFraction").filter(|v| !v.is_null()) else {
                continue;
            };
            let remaining_fraction = crate::open_sse_services_usage_shared::js_number(Some(frac_raw)).unwrap_or(0.0);
            if !remaining_fraction.is_finite() {
                continue;
            }
            let remaining_fraction = if remaining_fraction == 0.0 { 0.0 } else { remaining_fraction };
            let total = 1000.0;
            let remaining = (total * remaining_fraction).round() as i64;
            let used = (total as i64 - remaining).max(0);
            quotas.insert(
                model_id.to_string(),
                json!({
                    "used": used,
                    "total": 1000,
                    "resetAt": parse_reset_time(bucket.get("resetTime")).map(JsonValue::String).unwrap_or(JsonValue::Null),
                    "remainingPercentage": remaining_fraction * 100.0,
                    "unlimited": false,
                }),
            );
        }
    }
    json!({ "plan": plan, "quotas": JsonValue::Object(quotas) })
}

async fn get_antigravity_subscription_info(
    access_token: &str,
    proxy_options: Option<&ProxyOptions>,
) -> Option<JsonValue> {
    let url = u("antigravity").get("loadProjectApiUrl").and_then(JsonValue::as_str)?.to_string();
    let mut headers = Headers::new();
    headers.set("Authorization", &format!("Bearer {access_token}"));
    headers.set("User-Agent", ANTIGRAVITY_IDE_USER_AGENT);
    headers.set("Content-Type", "application/json");
    let body = json!({ "metadata": client_metadata(), "mode": 1 }).to_string();
    let options = ProxyAwareFetchOptions { method: Some("POST".to_string()), headers, body: Some(body.into_bytes()), ..Default::default() };
    let response = fetch_with_timeout(&url, &options, 10000, proxy_options).await.ok()?;
    if !response.status().is_success() {
        return None;
    }
    response.json().await.ok()
}

const IMPORTANT_MODELS: &[&str] = &[
    "gemini-4-hydrogen-xhigh",
    "gemini-4-hydrogen-high",
    "gemini-4-hydrogen-medium",
    "gemini-4-hydrogen-low",
    "gemini-4-carbon-high",
    "gemini-4-carbon-medium",
    "gemini-4-carbon-low",
    "gemini-4-argon-high",
    "gemini-4-argon-medium",
    "gemini-4-argon-low",
    "gemini-4-neon-xhigh",
    "gemini-4-neon-high",
    "gemini-4-neon-medium",
    "gemini-4-neon-low",
    "gemini-3.8-flash-high",
    "gemini-3.8-flash-medium",
    "gemini-3.8-flash-low",
    "gemini-3.7-flash-high",
    "gemini-3.7-flash-medium",
    "gemini-3.7-flash-low",
    "gemini-3.6-flash-high",
    "gemini-3.6-flash-medium",
    "gemini-3.6-flash-low",
    "gemini-3.1-pro-high",
    "gemini-pro-agent",
    "gemini-3.1-pro-low",
    "claude-sonnet-5-5-max",
    "claude-sonnet-5-5-high",
    "claude-sonnet-5-5-medium",
    "claude-sonnet-5-5-low",
    "claude-sonnet-5-5",
    "claude-opus-5-5-max",
    "claude-opus-5-5-high",
    "claude-opus-5-5-medium",
    "claude-opus-5-5-low",
    "claude-opus-5-5",
    "claude-sonnet-4-6",
    "claude-opus-4-6-thinking",
    "gpt-oss-120b-medium",
    "gemini-3.1-flash-image",
];

/// Parse `fetchAvailableModels` response -> quotas (pure; dipakai handler + self-check).
pub fn parse_antigravity_models(data: &JsonValue) -> Map<String, JsonValue> {
    let mut quotas = Map::new();
    let Some(models) = data.get("models").filter(|m| m.is_object()) else {
        return quotas;
    };
    let Some(models_obj) = models.as_object() else {
        return quotas;
    };
    for (model_key, info) in models_obj {
        if !IMPORTANT_MODELS.contains(&model_key.as_str()) {
            continue;
        }
        if info.get("isInternal").and_then(JsonValue::as_bool).unwrap_or(false) {
            continue;
        }
        let Some(quota_info) = info.get("quotaInfo").filter(|q| q.is_object()) else {
            continue;
        };
        let remaining_fraction = quota_info
            .get("remainingFraction")
            .and_then(JsonValue::as_f64)
            .unwrap_or(0.0);
        let remaining_percentage = remaining_fraction * 100.0;
        let total = 1000.0;
        let remaining = (total * remaining_fraction).round() as i64;
        let used = total as i64 - remaining;
        let display_name = info
            .get("displayName")
            .and_then(JsonValue::as_str)
            .filter(|s| !s.is_empty())
            .map(str::to_string)
            .unwrap_or_else(|| model_key.clone());
        quotas.insert(
            model_key.clone(),
            json!({
                "used": used,
                "total": 1000,
                "resetAt": parse_reset_time(quota_info.get("resetTime")).map(JsonValue::String).unwrap_or(JsonValue::Null),
                "remainingPercentage": remaining_percentage,
                "unlimited": false,
                "displayName": display_name,
            }),
        );
    }
    quotas
}

fn entries_starting<'a>(quotas: &'a Map<String, JsonValue>, pred: &dyn Fn(&str) -> bool) -> Vec<(&'a str, &'a JsonValue)> {
    quotas.iter().filter(|(k, _)| pred(k)).map(|(k, v)| (k.as_str(), v)).collect()
}

fn all_exhausted(entries: &[(&str, &JsonValue)]) -> bool {
    entries.iter().all(|(_, q)| {
        q.get("remainingPercentage").and_then(JsonValue::as_f64).unwrap_or(0.0) == 0.0
    })
}

fn max_reset_at(entries: &[(&str, &JsonValue)]) -> Option<String> {
    let mut best: Option<String> = None;
    for (_, q) in entries {
        if let Some(r) = q.get("resetAt").and_then(JsonValue::as_str) {
            let candidate = r.to_string();
            best = Some(match best {
                None => candidate,
                Some(prev) => {
                    if candidate > prev {
                        candidate
                    } else {
                        prev
                    }
                }
            });
        }
    }
    best
}

/// Rekonsiliasi session quota asal (murni, untuk self-check): bila semua model
/// satu family exhausted dan weekly session masih > 0, session row weekly
/// dibalik ke exhausted dengan resetAt maks keluarga.
pub fn reconcile_weekly_session(quotas: &mut Map<String, JsonValue>, weekly_raw: &mut JsonValue) {
    let Some(weekly) = weekly_raw.as_object_mut() else {
        return;
    };
    let argon = entries_starting(quotas, &|k: &str| k.starts_with("gemini-") && k.contains("argon"));
    if !argon.is_empty() && all_exhausted(&argon) {
        if let Some(session) = weekly.get_mut("gemini_argon_session") {
            if session.get("remainingPercentage").and_then(JsonValue::as_f64).unwrap_or(0.0) > 0.0 {
                let max_reset = max_reset_at(&argon);
                let total = session.get("total").and_then(JsonValue::as_f64).unwrap_or(0.0);
                session["used"] = json!(total as i64);
                session["remainingPercentage"] = json!(0);
                if let Some(r) = max_reset {
                    session["resetAt"] = json!(r);
                }
            }
        }
    }
    let gemini = entries_starting(quotas, &|k: &str| {
        k.starts_with("gemini-") && !k.contains("image") && !k.contains("argon")
    });
    if !gemini.is_empty() && all_exhausted(&gemini) {
        if let Some(session) = weekly.get_mut("gemini_session") {
            if session.get("remainingPercentage").and_then(JsonValue::as_f64).unwrap_or(0.0) > 0.0 {
                let max_reset = max_reset_at(&gemini);
                let total = session.get("total").and_then(JsonValue::as_f64).unwrap_or(0.0);
                session["used"] = json!(total as i64);
                session["remainingPercentage"] = json!(0);
                if let Some(r) = max_reset {
                    session["resetAt"] = json!(r);
                }
            }
        }
    }
    let claude_entries = entries_starting(quotas, &|k: &str| k.starts_with("claude-"));
    if !claude_entries.is_empty() && all_exhausted(&claude_entries) {
        if let Some(session) = weekly.get_mut("claude_gpt_session") {
            if session.get("remainingPercentage").and_then(JsonValue::as_f64).unwrap_or(0.0) > 0.0 {
                let max_reset = max_reset_at(&claude_entries);
                let total = session.get("total").and_then(JsonValue::as_f64).unwrap_or(0.0);
                session["used"] = json!(total as i64);
                session["remainingPercentage"] = json!(0);
                if let Some(r) = max_reset {
                    session["resetAt"] = json!(r);
                }
            }
        }
    }
}

/// `getAntigravityUsage(accessToken, providerSpecificData, proxyOptions)` asal.
pub async fn get_antigravity_usage(
    access_token: Option<&str>,
    _provider_specific_data: Option<&JsonValue>,
    proxy_options: Option<&ProxyOptions>,
) -> JsonValue {
    let token = access_token.unwrap_or("");
    // Asal tidak early-return pada token kosong: subscription fetch gagal ->
    // null, quota fetch dengan Bearer kosong tetap dicoba (403/401 branch).
    // Dipertahankan apa adanya.
    let subscription_info = get_antigravity_subscription_info(token, proxy_options).await;
    let project_id = subscription_info
        .as_ref()
        .and_then(|s| s.get("cloudaicompanionProject"))
        .and_then(|v| normalize_cloud_code_project_id(Some(v)));
    let url = u("antigravity").get("quotaApiUrl").and_then(JsonValue::as_str).unwrap_or("").to_string();
    let mut headers = Headers::new();
    headers.set("Authorization", &format!("Bearer {token}"));
    headers.set("User-Agent", ANTIGRAVITY_IDE_USER_AGENT);
    headers.set("Content-Type", "application/json");
    headers.set("X-Client-Name", "antigravity");
    headers.set("X-Client-Version", ANTIGRAVITY_IDE_VERSION);
    let body = match &project_id {
        Some(p) => json!({ "project": p }).to_string(),
        None => "{}".to_string(),
    };
    let options = ProxyAwareFetchOptions { method: Some("POST".to_string()), headers, body: Some(body.into_bytes()), ..Default::default() };
    let response = match fetch_with_timeout(&url, &options, 10000, proxy_options).await {
        Ok(r) => r,
        Err(e) => return json!({ "message": format!("Antigravity error: {e}") }),
    };
    let status = response.status().as_u16();
    if status == 403 {
        return json!({
            "message": "Antigravity quota API access forbidden. Chat may still work.",
            "quotas": {},
        });
    }
    if status == 401 {
        return json!({
            "message": "Antigravity quota API authentication expired. Chat may still work.",
            "quotas": {},
        });
    }
    if !response.status().is_success() {
        return json!({ "message": format!("Antigravity error: Antigravity API error: {status}") });
    }
    let data: JsonValue = match response.json().await {
        Ok(v) => v,
        Err(e) => return json!({ "message": format!("Antigravity error: {e}") }),
    };
    let paid_tier_id = subscription_info.as_ref().and_then(|s| s.get("paidTier")).and_then(|t| t.get("id")).and_then(JsonValue::as_str);
    let is_free_tier = !matches!(paid_tier_id, Some(id) if id != "free-tier");
    let mut quotas = if is_free_tier {
        Map::new()
    } else {
        parse_antigravity_models(&data)
    };

    // Best-effort weekly overlay (asal: try/catch diam).
    let mut weekly_quotas = fetch_antigravity_weekly_quota(token, project_id.as_deref(), proxy_options).await;
    reconcile_weekly_session(&mut quotas, &mut weekly_quotas);
    if let Some(weekly_obj) = weekly_quotas.as_object() {
        for (k, v) in weekly_obj {
            quotas.insert(k.clone(), v.clone());
        }
    }

    let plan = subscription_info
        .as_ref()
        .and_then(|s| s.get("currentTier"))
        .and_then(|t| t.get("name"))
        .and_then(JsonValue::as_str)
        .filter(|s| !s.is_empty())
        .unwrap_or("Unknown");
    json!({
        "plan": plan,
        "quotas": JsonValue::Object(quotas),
        "subscriptionInfo": subscription_info.unwrap_or(JsonValue::Null),
    })
}

pub fn module_name() -> &'static str {
    "open-sse/services/usage/google.js"
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn client_metadata_shape() {
        let m = client_metadata();
        assert_eq!(m["ideType"], json!(9));
        assert_eq!(m["pluginType"], json!(2));
        assert!(m["platform"].as_i64().is_some());
    }

    #[test]
    fn antigravity_models_parsing() {
        let data = json!({
            "models": {
                "gemini-4-argon-high": {
                    "quotaInfo": {"remainingFraction": 0.5, "resetTime": "2026-01-01T00:00:00Z"},
                    "displayName": "Gemini 4 Argon High"
                },
                "gemini-unknown-model": {
                    "quotaInfo": {"remainingFraction": 1}
                },
                "gemini-4-carbon-high": {"isInternal": true, "quotaInfo": {"remainingFraction": 1}},
                "claude-sonnet-5-5": {"quotaInfo": {"remainingFraction": null}},
                "gemini-4-neon-high": {}
            }
        });
        let quotas = parse_antigravity_models(&data);
        assert_eq!(quotas.len(), 2);
        assert_eq!(quotas["gemini-4-argon-high"]["used"], json!(500));
        assert_eq!(quotas["gemini-4-argon-high"]["remainingPercentage"], json!(50.0));
        assert_eq!(quotas["gemini-4-argon-high"]["displayName"], json!("Gemini 4 Argon High"));
        // remainingFraction null -> 0 di asal (`|| 0`); displayName fallback ke key
        assert_eq!(quotas["claude-sonnet-5-5"]["used"], json!(1000));
        assert_eq!(quotas["claude-sonnet-5-5"]["displayName"], json!("claude-sonnet-5-5"));
        assert_eq!(parse_antigravity_models(&json!({})).len(), 0);
    }

    #[test]
    fn weekly_session_reconciliation() {
        let mut quotas = Map::new();
        quotas.insert(
            "gemini-4-argon-high".to_string(),
            json!({"used": 1000, "total": 1000, "remainingPercentage": 0, "resetAt": "2026-01-01T05:00:00Z"}),
        );
        quotas.insert(
            "gemini-4-argon-low".to_string(),
            json!({"used": 1000, "total": 1000, "remainingPercentage": 0, "resetAt": "2026-01-01T03:00:00Z"}),
        );
        let mut weekly = json!({
            "gemini_argon_session": {"used": 10, "total": 1000, "remainingPercentage": 42, "resetAt": "2026-01-09T00:00:00Z"}
        });
        reconcile_weekly_session(&mut quotas, &mut weekly);
        assert_eq!(weekly["gemini_argon_session"]["used"], json!(1000));
        assert_eq!(weekly["gemini_argon_session"]["remainingPercentage"], json!(0));
        // resetAt = maks keluarga (05:00 > 03:00)
        assert_eq!(weekly["gemini_argon_session"]["resetAt"], json!("2026-01-01T05:00:00Z"));
        // tidak exhausted -> tidak diubah
        quotas.get_mut("gemini-4-argon-low").unwrap()["remainingPercentage"] = json!(5.0);
        let mut weekly2 = json!({
            "gemini_argon_session": {"used": 10, "total": 1000, "remainingPercentage": 42}
        });
        reconcile_weekly_session(&mut quotas, &mut weekly2);
        assert_eq!(weekly2["gemini_argon_session"]["remainingPercentage"], json!(42));
    }
}
