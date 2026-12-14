//! port dari 9router `open-sse/services/usage/opendesign.js` — OpenDesign Go usage.
//!
//! Mapping: `getOpenDesignUsage -> get_opendesign_usage` (ctx membawa
//! providerSpecificData/proxyOptions), `resolveWorkspaceId -> resolve_workspace_id`,
//! `getJson -> get_json`, `parseCredits -> parse_credits`,
//! `remainingPercentOf -> remaining_percent_of`, `windowQuota -> window_quota`,
//! `planQuotas -> plan_quotas`, `balanceQuota -> balance_quota`,
//! `workspaceMatches -> workspace_matches`, `authHeaders -> auth_headers`.
//! ponytail: BigInt asal -> `u128` (string integer non-negatif aman);

// ponytail: fixed stub constants (credential-derived workspace resolution is
// implemented via pinned IDs / workspace listing below; kept minimal)

#![allow(dead_code)]

use serde_json::{json, Map, Value as JsonValue};

use crate::open_sse_services_usage_shared::{fetch_with_timeout, parse_reset_time, to_finite_number};
use crate::open_sse_utils_proxy_fetch::{ProxyAwareFetchOptions, ProxyOptions};
use crate::open_sse_executors::base::Headers;

const API_BASE: &str = "https://amr-api.open-design.ai/api/v1";
const PLAN: &str = "OpenDesign Go";
const REQUEST_TIMEOUT_MS: u64 = 10000;
const WINDOW_NAMES: &[(i64, &str)] = &[(18000, "Session (5h)"), (604800, "Weekly (7d)")];

const MISSING_CONTROL_KEY_MESSAGE: &str = "OpenDesign Go: control key not configured. Add the Control Key (vela_ctrl_...) from the quota card, or reconnect the provider with OpenDesign Sign-in; the runtime key sk-amr cannot read quota.";

fn auth_headers(control_key: &str, workspace_id: Option<&str>) -> Headers {
    let mut h = Headers::new();
    h.set("Authorization", &format!("Bearer {}", control_key.trim()));
    h.set("accept", "application/json");
    if let Some(ws) = workspace_id.filter(|s| !s.is_empty()) {
        h.set("x-vela-workspace-id", ws);
    }
    h
}

#[derive(Clone)]
struct GetJsonResult {
    ok: bool,
    status: u16,
    body: Option<JsonValue>,
    error: Option<String>,
}

impl GetJsonResult {
    fn err(status: u16, error: impl Into<String>) -> Self {
        GetJsonResult { ok: false, status, body: None, error: Some(error.into()) }
    }
}

async fn get_json(
    url: &str,
    control_key: &str,
    workspace_id: Option<&str>,
    proxy_options: Option<&ProxyOptions>,
) -> GetJsonResult {
    let headers = auth_headers(control_key, workspace_id);
    let options = ProxyAwareFetchOptions {
        method: Some("GET".to_string()),
        headers,
        body: None,
        ..Default::default()
    };
    let response = match fetch_with_timeout(url, &options, REQUEST_TIMEOUT_MS, proxy_options).await {
        Ok(r) => r,
        Err(e) => return GetJsonResult::err(0, e),
    };
    let status = response.status().as_u16();
    if !response.status().is_success() {
        let err_text = response.text().await.unwrap_or_default();
        let error = if err_text.is_empty() {
            format!("HTTP {status}")
        } else {
            format!("HTTP {status}: {}", &err_text[..err_text.len().min(120)])
        };
        return GetJsonResult::err(status, error);
    }
    let body: Option<JsonValue> = response.json().await.ok();
    match body.filter(|b| b.is_object()) {
        Some(body) => GetJsonResult { ok: true, status, body: Some(body), error: None },
        None => GetJsonResult::err(status, "response was not JSON"),
    }
}

/// `resolveWorkspaceId(controlKey, providerSpecificData, proxyOptions)` asal.
/// Mengembalikan `(workspace_id, error)`.
async fn resolve_workspace_id(
    control_key: &str,
    provider_specific_data: Option<&JsonValue>,
    proxy_options: Option<&ProxyOptions>,
) -> (Option<String>, Option<String>) {
    if let Some(pinned) = provider_specific_data
        .and_then(|p| p.get("opendesignWorkspaceId"))
        .and_then(JsonValue::as_str)
        .filter(|s| !s.trim().is_empty())
    {
        return (Some(pinned.trim().to_string()), None);
    }
    let url = format!("{API_BASE}/workspaces");
    let result = get_json(&url, control_key, None, proxy_options).await;
    if !result.ok {
        return (None, result.error.or_else(|| Some("request failed".to_string())));
    }
    let mut ids: Vec<String> = Vec::new();
    if let Some(items) = result.body.as_ref().and_then(|b| b.get("items")).and_then(JsonValue::as_array) {
        for item in items {
            if item.is_object() {
                if let Some(id) = item.get("workspaceId").and_then(JsonValue::as_str).filter(|s| !s.trim().is_empty()) {
                    ids.push(id.trim().to_string());
                }
            }
        }
    }
    if ids.is_empty() {
        return (None, Some("no workspace found for this Control Key".to_string()));
    }
    if ids.len() > 1 {
        return (
            None,
            Some(format!(
                "This Control Key sees {} workspaces ({}). Pick the account's workspace in the provider settings (providerSpecificData.opendesignWorkspaceId) so another workspace's quota is not shown here.",
                ids.len(),
                ids.join(", ")
            )),
        );
    }
    (Some(ids[0].clone()), None)
}

/// `workspaceMatches(body, workspaceId)` asal.
pub fn workspace_matches(body: Option<&JsonValue>, workspace_id: &str) -> bool {
    match body {
        Some(b) if b.is_object() => match b.get("workspaceId").and_then(JsonValue::as_str) {
            Some(id) => id.trim() == workspace_id,
            None => false,
        },
        _ => false,
    }
}

/// `parseCredits(value)` asal: BigInt JS -> u128; hanya integer non-negatif.
pub fn parse_credits(value: Option<&JsonValue>) -> Option<u128> {
    match value? {
        // Asal: typeof bigint — tidak ada di JSON; number aman integer saja.
        JsonValue::Number(n) => {
            let n = n.as_i64()?;
            if n >= 0 && (n as u128) <= (i64::MAX as u128) {
                Some(n as u128)
            } else {
                None
            }
        }
        JsonValue::String(s) => {
            let trimmed = s.trim();
            if trimmed.is_empty() || !trimmed.bytes().all(|b| b.is_ascii_digit()) {
                return None;
            }
            trimmed.parse::<u128>().ok()
        }
        _ => None,
    }
}

/// `remainingPercentOf(used, limit)` asal (BigInt -> u128).
pub fn remaining_percent_of(used: u128, limit: u128) -> Option<f64> {
    if limit == 0 {
        return None;
    }
    let used_clamped = used.min(limit);
    let remaining = limit - used_clamped;
    // Skala 1e9 persis asal; hasil < 1e9 untuk remaining<=limit, aman u128.
    let ratio = ((remaining * 1_000_000_000u128) / limit) as f64 / 10_000_000.0;
    Some(ratio.clamp(0.0, 100.0))
}

/// `windowQuota(window)` asal.
pub fn window_quota(window: Option<&JsonValue>) -> Option<JsonValue> {
    let window = window.filter(|w| w.is_object())?;
    let used = parse_credits(window.get("usedCredits"))?;
    let limit = parse_credits(window.get("limitCredits"))?;
    if limit == 0 {
        return None;
    }
    let remaining_percent = remaining_percent_of(used, limit)?;
    Some(json!({
        "used": used as f64,
        "total": limit as f64,
        "remainingPercentage": (remaining_percent * 100.0).round() / 100.0,
        "resetAt": parse_reset_time(window.get("resetsAt")).map(JsonValue::String).unwrap_or(JsonValue::Null),
        "unlimited": false,
    }))
}

/// `planQuotas(preflight)` asal.
pub fn plan_quotas(preflight: Option<&JsonValue>) -> Map<String, JsonValue> {
    let mut quotas = Map::new();
    let coding_plan = preflight.and_then(|p| p.get("codingPlan"));
    let windows = coding_plan
        .and_then(|c| c.get("windows"))
        .and_then(JsonValue::as_array)
        .cloned()
        .unwrap_or_default();
    if coding_plan.and_then(|c| c.get("eligible")).and_then(JsonValue::as_bool) == Some(false) || windows.is_empty() {
        return quotas;
    }
    for (duration, name) in WINDOW_NAMES {
        let window = windows.iter().find(|w| {
            w.is_object()
                && to_finite_number(w.get("durationSeconds"), -1.0) == *duration as f64
        });
        if let Some(q) = window_quota(window) {
            quotas.insert(name.to_string(), q);
        }
    }
    quotas
}

/// `balanceQuota(body)` asal.
pub fn balance_quota(body: Option<&JsonValue>) -> Option<JsonValue> {
    let raw = body.and_then(|b| b.get("balanceUsd")).and_then(JsonValue::as_str)?;
    if raw.trim().is_empty() {
        return None;
    }
    let dollars = to_finite_number(Some(&JsonValue::String(raw.trim().to_string())), f64::NAN);
    if !dollars.is_finite() || dollars < 0.0 {
        return None;
    }
    Some(json!({
        "used": 0,
        "total": (dollars * 100.0).round() / 100.0,
        "remainingPercentage": 100,
        "resetAt": JsonValue::Null,
        "unlimited": false,
        "unit": "USD",
    }))
}

/// `getOpenDesignUsage(ctx)` asal: `{ providerSpecificData, proxyOptions }`.
pub async fn get_opendesign_usage(
    provider_specific_data: Option<&JsonValue>,
    proxy_options: Option<&ProxyOptions>,
) -> JsonValue {
    let control_key = provider_specific_data
        .and_then(|p| p.get("opendesignControlKey"))
        .and_then(JsonValue::as_str)
        .filter(|s| !s.trim().is_empty());
    let Some(control_key) = control_key else {
        return json!({ "plan": PLAN, "message": MISSING_CONTROL_KEY_MESSAGE });
    };

    let (workspace_id, resolve_error) =
        resolve_workspace_id(control_key, provider_specific_data, proxy_options).await;
    let Some(workspace_id) = workspace_id else {
        return json!({
            "plan": PLAN,
            "message": format!(
                "Unable to resolve the OpenDesign workspace: {}. Check the Control Key (vela_ctrl_...) or set workspaceId manually.",
                resolve_error.unwrap_or_else(|| "request failed".to_string())
            ),
        });
    };

    let encoded = crate::open_sse_executors::mimo_account::encode_uri_component(&workspace_id);
    let preflight_url = format!("{API_BASE}/workspaces/{encoded}/billing/preflight");
    let balance_url = format!("{API_BASE}/workspaces/{encoded}/wallet/balance");

    // ponytail: asal Promise.all — di-fetch berurutan; hasil identik, latensi bertambah.
    let preflight = get_json(&preflight_url, control_key, Some(&workspace_id), proxy_options).await;
    let balance = get_json(&balance_url, control_key, Some(&workspace_id), proxy_options).await;

    let mut quotas = Map::new();
    let mut errors: Vec<String> = Vec::new();
    if !preflight.ok {
        errors.push(format!(
            "preflight: {}",
            preflight.error.clone().unwrap_or_else(|| "request failed".to_string())
        ));
    } else if !workspace_matches(preflight.body.as_ref(), &workspace_id) {
        errors.push("preflight: workspaceId mismatch".to_string());
    } else {
        quotas.extend(plan_quotas(preflight.body.as_ref()));
    }
    if !balance.ok {
        errors.push(format!(
            "wallet: {}",
            balance.error.clone().unwrap_or_else(|| "request failed".to_string())
        ));
    } else if !workspace_matches(balance.body.as_ref(), &workspace_id) {
        errors.push("wallet: workspaceId mismatch".to_string());
    } else if let Some(quota) = balance_quota(balance.body.as_ref()) {
        quotas.insert("Balance ($)".to_string(), quota);
    }

    if quotas.is_empty() && errors.len() >= 2 {
        return json!({
            "plan": PLAN,
            "message": format!("Could not read OpenDesign Go quota — {}", errors.join("; ")),
        });
    }
    if quotas.is_empty() {
        let tail = if errors.is_empty() {
            String::new()
        } else {
            format!(" ({})", errors.join("; "))
        };
        return json!({
            "plan": PLAN,
            "message": format!("OpenDesign Go is connected but this account reports no quota{tail}."),
            "quotas": {},
        });
    }
    json!({ "plan": PLAN, "quotas": JsonValue::Object(quotas) })
}

pub fn module_name() -> &'static str {
    "open-sse/services/usage/opendesign.js"
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn credits_parsing() {
        assert_eq!(parse_credits(Some(&json!("32210"))), Some(32210u128));
        assert_eq!(parse_credits(Some(&json!(" 50000 "))), Some(50000u128));
        assert_eq!(parse_credits(Some(&json!(50000))), Some(50000u128));
        // melebihi f64 safe integer tapi tetap integer string -> BigInt asal
        assert_eq!(parse_credits(Some(&json!("9007199254740993"))), Some(9007199254740993u128));
        assert_eq!(parse_credits(Some(&json!("12.5"))), None);
        assert_eq!(parse_credits(Some(&json!(""))), None);
        assert_eq!(parse_credits(Some(&json!(-5))), None);
        assert_eq!(parse_credits(Some(&json!(12.5))), None);
        assert_eq!(parse_credits(None), None);
    }

    #[test]
    fn remaining_percent_cases() {
        // 1 credit tersisa dari pool 2^53+1 — presisi integer dipertahankan
        assert_eq!(remaining_percent_of(0, 100), Some(100.0));
        assert_eq!(remaining_percent_of(100, 100), Some(0.0));
        assert_eq!(remaining_percent_of(50, 100), Some(50.0));
        assert_eq!(remaining_percent_of(10, 0), None);
        // Asal (terverifikasi node): (1*1e9)/9007199254740993 = 0 -> ratio 0.
        let p = remaining_percent_of(9007199254740992, 9007199254740993).unwrap();
        assert_eq!(p, 0.0);
        // used > limit ter-clamp ke limit (asal)
        assert_eq!(remaining_percent_of(200, 100), Some(0.0));
    }

    #[test]
    fn window_and_balance_quotas() {
        let w = json!({
            "durationSeconds": 18000, "usedCredits": "32210", "limitCredits": "50000",
            "remainingCredits": "17790", "resetsAt": "2026-11-12T00:00:00Z"
        });
        let q = window_quota(Some(&w)).unwrap();
        assert_eq!(q["total"], json!(50000.0));
        assert_eq!(q["remainingPercentage"], json!(35.58));
        assert_eq!(q["unlimited"], json!(false));
        // limit 0 / used hilang -> null (asal: 0/0 = noise)
        assert!(window_quota(Some(&json!({"usedCredits": "1", "limitCredits": "0"}))).is_none());
        assert!(window_quota(Some(&json!({"limitCredits": "10"}))).is_none());

        let b = balance_quota(Some(&json!({"balanceUsd": "1.1000"}))).unwrap();
        assert_eq!(b["total"], json!(1.1));
        assert_eq!(b["unit"], json!("USD"));
        assert!(balance_quota(Some(&json!({"balanceUsd": "  "}))).is_none());
        assert!(balance_quota(Some(&json!({"balanceUsd": -1}))).is_none());
    }

    #[test]
    fn plan_quotas_parsing() {
        let preflight = json!({
            "codingPlan": {
                "eligible": true, "tier": "go",
                "windows": [
                    {"durationSeconds": 18000, "usedCredits": "32210", "limitCredits": "50000", "resetsAt": "2026-11-12T00:00:00Z"},
                    {"durationSeconds": 604800, "usedCredits": "74282", "limitCredits": "150000"},
                    {"durationSeconds": 999, "usedCredits": "1", "limitCredits": "10"}
                ]
            }
        });
        let quotas = plan_quotas(Some(&preflight));
        assert!(quotas.contains_key("Session (5h)"));
        assert!(quotas.contains_key("Weekly (7d)"));
        assert_eq!(quotas.len(), 2);
        // eligible false -> {}
        let ineligible = json!({"codingPlan": {"eligible": false, "windows": [{"durationSeconds": 18000, "usedCredits": "1", "limitCredits": "10"}]}});
        assert!(plan_quotas(Some(&ineligible)).is_empty());
        assert!(plan_quotas(None).is_empty());
    }

    #[test]
    fn workspace_match_guard() {
        assert!(workspace_matches(Some(&json!({"workspaceId": " ws1 "})), "ws1"));
        assert!(!workspace_matches(Some(&json!({"workspaceId": "ws2"})), "ws1"));
        assert!(!workspace_matches(Some(&json!({})), "ws1"));
        assert!(!workspace_matches(None, "ws1"));
    }
}
