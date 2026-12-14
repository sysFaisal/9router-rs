//! port dari 9router `open-sse/services/usage/google-ai-plan.js` — Google AI Ultra
//! plan usage (`:getUsagePerUserQuota` per model).
//!
//! Mapping: `getGoogleAiPlanUsage -> get_google_ai_plan_usage`,
//! `quotaRows -> quota_rows`, `clampPercent -> clamp_percent`.
//! ponytail: `getModelsByProviderId` asal dibaca dari modul lokal executors
//! (`super::provider_models` private di file itu) — di sini setara registry
//! `crate::registry::by_id("google-ai-plan").models()` (sumber sama,
//! `config/providerModels.js` asal dibangun dari registry).
//! `GOOGLE_AI_PLAN_USER_AGENT` ("opencode/2.5.1") dari registry file asal.

#![allow(dead_code)]

use serde_json::{json, Map, Value as JsonValue};

use crate::open_sse_services_usage_shared::{fetch_with_timeout, parse_reset_time, to_finite_number, u_str};
use crate::open_sse_utils_proxy_fetch::{ProxyAwareFetchOptions, ProxyOptions};
use crate::open_sse_executors::base::Headers;

const PROVIDER: &str = "google-ai-plan";
const PLAN: &str = "Google AI Ultra";
const QUOTA_METHOD: &str = ":getUsagePerUserQuota";
const REQUEST_TIMEOUT_MS: u64 = 10000;
const TOTAL: f64 = 100.0;
const GOOGLE_AI_PLAN_USER_AGENT: &str = "opencode/2.5.1";

fn clamp_percent(value: Option<&JsonValue>) -> f64 {
    to_finite_number(value, 0.0).clamp(0.0, 100.0)
}

/// Satu baris quota (`[key, row]`) dari satu model (asal: `quotaRows`).
pub fn quota_rows(model_id: &str, model_name: &str, body: Option<&JsonValue>) -> Vec<(String, JsonValue)> {
    let items = body
        .and_then(|b| b.get("quotaItems"))
        .and_then(JsonValue::as_array)
        .cloned()
        .unwrap_or_default();
    let mut rows = Vec::new();
    for item in &items {
        if !item.is_object() {
            continue;
        }
        let remaining = clamp_percent(item.get("remainingPercentage"));
        let type_lower = item
            .get("type")
            .and_then(JsonValue::as_str)
            .map(|s| s.to_lowercase())
            .unwrap_or_default();
        let named = !type_lower.is_empty() && type_lower != "tokens";
        let key = if named { format!("{model_id}:{type_lower}") } else { model_id.to_string() };
        let name = if named { format!("{model_name} ({type_lower})") } else { model_name.to_string() };
        rows.push((
            key,
            json!({
                "name": name,
                "used": TOTAL - remaining,
                "total": TOTAL,
                "remaining": remaining,
                "remainingPercentage": remaining,
                "resetAt": parse_reset_time(item.get("resetTime")).map(JsonValue::String).unwrap_or(JsonValue::Null),
                "unlimited": false,
            }),
        ));
    }
    rows
}

struct ModelInfo {
    id: String,
    name: String,
}

fn plan_models() -> Vec<ModelInfo> {
    crate::registry::by_id(PROVIDER)
        .and_then(|d| d.models())
        .map(|models| {
            models
                .iter()
                .filter_map(|m| {
                    let raw = crate::open_sse_services_usage_shared::registry_value_to_json(m);
                    let id = raw.get("id").and_then(JsonValue::as_str)?.to_string();
                    let name = raw
                        .get("name")
                        .and_then(JsonValue::as_str)
                        .map(str::to_string)
                        .unwrap_or_else(|| id.clone());
                    Some(ModelInfo { id, name })
                })
                .collect()
        })
        .unwrap_or_default()
}

fn url_encode_component(s: &str) -> String {
    crate::open_sse_executors::mimo_account::encode_uri_component(s)
}

/// `getGoogleAiPlanUsage(accessToken, proxyOptions)` asal.
pub async fn get_google_ai_plan_usage(access_token: Option<&str>, proxy_options: Option<&ProxyOptions>) -> JsonValue {
    let Some(token) = access_token.filter(|s| !s.is_empty()) else {
        return json!({ "plan": PLAN, "message": "Google AI Ultra access token not available." });
    };
    let quota_base_url = u_str(PROVIDER, "quotaBaseUrl");
    let models = plan_models();
    if quota_base_url.as_deref().map(|s| s.is_empty()).unwrap_or(true) || models.is_empty() {
        return json!({ "plan": PLAN, "message": "Google AI Ultra quota endpoint is not configured." });
    }
    let quota_base_url = quota_base_url.unwrap();

    let mut rows: Vec<(String, JsonValue)> = Vec::new();
    let mut saw_401 = false;
    let mut first_failed_status: Option<u16> = None;
    for model in &models {
        let url = format!(
            "{}/{}{}",
            quota_base_url.trim_end_matches('/'),
            url_encode_component(&model.id),
            QUOTA_METHOD
        );
        let mut headers = Headers::new();
        headers.set("Accept", "application/json");
        headers.set("Authorization", &format!("Bearer {token}"));
        headers.set("User-Agent", GOOGLE_AI_PLAN_USER_AGENT);
        let options = ProxyAwareFetchOptions { method: Some("GET".to_string()), headers, body: None, ..Default::default() };
        match fetch_with_timeout(&url, &options, REQUEST_TIMEOUT_MS, proxy_options).await {
            Ok(response) => {
                let status = response.status().as_u16();
                if !response.status().is_success() {
                    // ponytail: asal `Promise.all` — kegagalan satu model tidak membatalkan yang lain;
                    // perilaku sama (status dicatat, rows kosong).
                    let _ = response.text().await;
                    if status == 401 {
                        saw_401 = true;
                    }
                    if first_failed_status.is_none() && status != 0 {
                        first_failed_status = Some(status);
                    }
                    continue;
                }
                let body: JsonValue = response.json().await.unwrap_or(JsonValue::Null);
                rows.extend(quota_rows(&model.id, &model.name, Some(&body)));
            }
            Err(_) => {
                // asal: catch per model -> { status: 0, rows: [] }
            }
        }
    }

    if !rows.is_empty() {
        let mut quotas = Map::new();
        for (key, row) in rows {
            quotas.insert(key, row);
        }
        return json!({ "plan": PLAN, "quotas": JsonValue::Object(quotas) });
    }
    if saw_401 {
        return json!({ "plan": PLAN, "message": "Google AI Ultra authentication failed. Reconnect the account." });
    }
    if first_failed_status == Some(403) {
        return json!({ "plan": PLAN, "message": "This Google account doesn't have an eligible Google AI Ultra plan." });
    }
    match first_failed_status {
        Some(status) => json!({ "plan": PLAN, "message": format!("Google AI Ultra quota error ({status}).") }),
        None => json!({ "plan": PLAN, "message": "Google AI Ultra returned no quota data." }),
    }
}

pub fn module_name() -> &'static str {
    "open-sse/services/usage/google-ai-plan.js"
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quota_rows_cases() {
        let body = json!({
            "quotaItems": [
                {"type": "tokens", "remainingPercentage": 80, "resetTime": "2026-01-01T00:00:00Z"},
                {"type": "Requests", "remainingPercentage": 120, "resetTime": "2026-01-02T00:00:00Z"},
                {"remainingPercentage": 0},
                "junk",
                null
            ]
        });
        let rows = quota_rows("gemini-2.5-pro", "Gemini 2.5 Pro", Some(&body));
        assert_eq!(rows.len(), 3);
        // tokens -> key polos, name polos
        assert_eq!(rows[0].0, "gemini-2.5-pro");
        assert_eq!(rows[0].1["name"], json!("Gemini 2.5 Pro"));
        assert_eq!(rows[0].1["used"], json!(20.0));
        assert_eq!(rows[0].1["resetAt"], json!("2026-01-01T00:00:00.000Z"));
        // non-token -> key `id:type`, name ber-suffix; remaining ter-clamp 100
        assert_eq!(rows[1].0, "gemini-2.5-pro:requests");
        assert_eq!(rows[1].1["name"], json!("Gemini 2.5 Pro (requests)"));
        assert_eq!(rows[1].1["remaining"], json!(100.0));
        // type absen -> named=false
        assert_eq!(rows[2].0, "gemini-2.5-pro");
        assert_eq!(rows[2].1["used"], json!(100.0));
        // body null / quotaItems bukan array -> []\n
        assert!(quota_rows("m", "M", None).is_empty());
        assert!(quota_rows("m", "M", Some(&json!({"quotaItems": {}}))).is_empty());
    }

    #[test]
    fn clamp_percent_cases() {
        assert_eq!(clamp_percent(Some(&json!(150))), 100.0);
        assert_eq!(clamp_percent(Some(&json!(-5))), 0.0);
        assert_eq!(clamp_percent(Some(&json!("42.5"))), 42.5);
        assert_eq!(clamp_percent(None), 0.0);
    }
}
