//! port dari 9router `open-sse/services/usage/zed.js` — Zed usage.
//!
//! Mapping: `formatZedPlanLabel -> format_zed_plan_label`,
//! `parseZedUsageLimit -> parse_zed_usage_limit`,
//! `isZedTokenBillingModelRequestsLimit -> is_zed_token_billing_model_requests_limit`,
//! `parseZedAuthenticatedUserUsage -> parse_zed_authenticated_user_usage`,
//! `getZedUsage -> get_zed_usage`.
//! ponytail: `fetchZedAuthenticatedUser` asal dari
//! `crate::open_sse_shared_zed_auth`; error 401/403 via `ZedAuthError.status`.

#![allow(dead_code)]

use serde_json::{json, Map, Value as JsonValue};

use crate::open_sse_services_usage_shared::{parse_reset_time, to_finite_number};
use crate::open_sse_shared_zed_auth::{fetch_zed_authenticated_user, ZedFetchOptions};

/// `formatZedPlanLabel(rawPlan)` asal (CodexBar-compatible).
pub fn format_zed_plan_label(raw_plan: Option<&JsonValue>) -> String {
    let raw = match raw_plan {
        Some(JsonValue::String(s)) => s.trim().to_string(),
        // Asal: String(rawPlan || "") — number/bool jadi string-nya.
        Some(v) if !v.is_null() => v.to_string().trim().to_string(),
        _ => String::new(),
    };
    if raw.is_empty() {
        return "Zed".to_string();
    }
    match raw.to_lowercase().as_str() {
        "zed_free" => "Zed Free".to_string(),
        "zed_pro" => "Zed Pro".to_string(),
        "zed_pro_trial" => "Zed Pro Trial".to_string(),
        "zed_student" => "Zed Student".to_string(),
        "zed_business" => "Zed Business".to_string(),
        _ => raw
            .replace('_', " ")
            .split_whitespace()
            .map(|word| {
                let mut chars = word.chars();
                match chars.next() {
                    Some(first) => {
                        first.to_uppercase().collect::<String>()
                            + &chars.as_str().to_lowercase()
                    }
                    None => String::new(),
                }
            })
            .collect::<Vec<_>>()
            .join(" "),
    }
}

/// `{ unlimited, total }` — padanan bentuk return `parseZedUsageLimit` asal.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ZedUsageLimit {
    pub unlimited: bool,
    pub total: f64,
}

/// `parseZedUsageLimit(limit)` asal: "unlimited" | number | {limited: N}.
pub fn parse_zed_usage_limit(limit: Option<&JsonValue>) -> ZedUsageLimit {
    let Some(limit) = limit.filter(|v| !v.is_null()) else {
        return ZedUsageLimit { unlimited: false, total: 0.0 };
    };
    if limit.as_str() == Some("unlimited")
        || limit.get("unlimited").and_then(JsonValue::as_bool) == Some(true)
    {
        return ZedUsageLimit { unlimited: true, total: 0.0 };
    }
    if let JsonValue::Number(n) = limit {
        if let Some(v) = n.as_f64().filter(|v| v.is_finite()) {
            return ZedUsageLimit { unlimited: false, total: v.max(0.0) };
        }
    }
    if let Some(s) = limit.as_str() {
        let trimmed = s.trim();
        if trimmed == "unlimited" {
            return ZedUsageLimit { unlimited: true, total: 0.0 };
        }
        if let Ok(parsed) = trimmed.parse::<f64>() {
            if parsed.is_finite() {
                return ZedUsageLimit { unlimited: false, total: parsed.max(0.0) };
            }
        }
    }
    let limited = limit.get("limited").or_else(|| limit.get("Limited"));
    if let Some(v) = limited
        .and_then(JsonValue::as_f64)
        .filter(|v| v.is_finite())
    {
        return ZedUsageLimit { unlimited: false, total: v.max(0.0) };
    }
    ZedUsageLimit { unlimited: false, total: 0.0 }
}

/// `isZedTokenBillingModelRequestsLimit(limitRaw)` asal.
pub fn is_zed_token_billing_model_requests_limit(limit_raw: Option<&JsonValue>) -> bool {
    let info = parse_zed_usage_limit(limit_raw);
    !info.unlimited && info.total == 0.0
}

fn make_zed_quota_row(
    used_raw: Option<&JsonValue>,
    limit_raw: Option<&JsonValue>,
    reset_at: Option<&str>,
) -> JsonValue {
    let used = to_finite_number(used_raw, 0.0).max(0.0);
    let info = parse_zed_usage_limit(limit_raw);
    let reset_json = reset_at.map(|s| JsonValue::String(s.to_string())).unwrap_or(JsonValue::Null);
    if info.unlimited {
        return json!({
            "used": used,
            "total": 0,
            "remainingPercentage": 100,
            "resetAt": reset_json,
            "unlimited": true,
        });
    }
    let total = info.total;
    if total <= 0.0 {
        return json!({
            "used": used,
            "total": 0,
            "remainingPercentage": 0,
            "resetAt": reset_json,
            "unlimited": false,
        });
    }
    let clamped_used = used.min(total);
    let remaining = (total - clamped_used).max(0.0);
    json!({
        "used": clamped_used,
        "total": total,
        "remainingPercentage": remaining / total * 100.0,
        "resetAt": reset_json,
        "unlimited": false,
    })
}

/// `usageBucketLimit(bucket)` asal.
fn usage_bucket_limit(bucket: Option<&JsonValue>) -> Option<JsonValue> {
    let bucket = bucket.filter(|b| b.is_object())?;
    match bucket.get("limit").filter(|v| !v.is_null()) {
        Some(limit) => Some(limit.clone()),
        None => Some(bucket.clone()),
    }
}

fn first_truthy<'a>(values: &[Option<&'a JsonValue>]) -> Option<&'a JsonValue> {
    values.iter().flatten().find(|v| {
        !v.is_null() && !matches!(v, JsonValue::Bool(false)) && !matches!(v.as_str(), Some(""))
    }).copied()
}

/// `parseZedAuthenticatedUserUsage(userInfo)` asal.
pub fn parse_zed_authenticated_user_usage(user_info: Option<&JsonValue>) -> JsonValue {
    let empty = JsonValue::Null;
    let info = user_info.unwrap_or(&empty);
    let plan_owned = info.get("plan").filter(|p| p.is_object()).cloned().unwrap_or_else(|| json!({}));
    let plan: &JsonValue = &plan_owned;
    let plan_id = first_truthy(&[
        plan.get("plan_v3"),
        plan.get("plan_v2"),
        plan.get("plan"),
        info.get("plan_v3"),
    ])
    .cloned();
    let reset_at = parse_reset_time(
        plan.get("subscription_period")
            .and_then(|s| s.get("ended_at")),
    )
    .or_else(|| {
        parse_reset_time(
            plan.get("subscriptionPeriod")
                .and_then(|s| s.get("endedAt")),
        )
    });

    let mut quotas = Map::new();
    let usage = plan.get("usage").filter(|u| u.is_object()).cloned().unwrap_or(json!({}));

    let edit_predictions = usage
        .get("edit_predictions")
        .or_else(|| usage.get("editPredictions"))
        .filter(|v| !v.is_null() && **v != JsonValue::Bool(false));
    if let Some(ep) = edit_predictions {
        quotas.insert(
            "Edit Predictions".to_string(),
            make_zed_quota_row(ep.get("used"), ep.get("limit"), reset_at.as_deref()),
        );
    }

    let model_requests = usage
        .get("model_requests")
        .or_else(|| usage.get("modelRequests"))
        .filter(|v| !v.is_null() && **v != JsonValue::Bool(false))
        .cloned();
    let mut token_billing_note: Option<String> = None;
    if let Some(mr) = &model_requests {
        let limit_value: Option<JsonValue> = match mr.get("limit").filter(|v| !v.is_null()) {
            Some(l) => Some(l.clone()),
            None => usage_bucket_limit(Some(mr))
                .as_ref()
                .and_then(|b| b.get("limit").cloned()),
        };
        let info = parse_zed_usage_limit(limit_value.as_ref());
        if info.unlimited || info.total > 0.0 {
            quotas.insert(
                "Hosted Model Requests".to_string(),
                make_zed_quota_row(
                    mr.get("used"),
                    limit_value.as_ref(),
                    reset_at.as_deref(),
                ),
            );
        }
        let token_limit_raw = match mr.get("limit").filter(|v| !v.is_null()) {
            Some(l) => Some(l.clone()),
            None => usage_bucket_limit(Some(mr))
                .as_ref()
                .and_then(|b| b.get("limit").cloned()),
        };
        if is_zed_token_billing_model_requests_limit(token_limit_raw.as_ref()) {
            token_billing_note = Some(
                "Hosted AI models are billed per token (not request count). Edit Predictions are tracked below. Token spend is on dashboard.zed.dev."
                    .to_string(),
            );
        }
    }

    let trial_started = plan.get("trial_started_at").is_some_and(|v| !v.is_null())
        || plan.get("trialStartedAt").is_some_and(|v| !v.is_null());
    let mut plan_label = format_zed_plan_label(plan_id.as_ref());
    if trial_started && !plan_label.to_lowercase().contains("trial") {
        plan_label = format!("{plan_label} (Trial active)");
    }
    let has_overdue = plan.get("has_overdue_invoices").and_then(JsonValue::as_bool) == Some(true)
        || plan.get("hasOverdueInvoices").and_then(JsonValue::as_bool) == Some(true);
    let message: Option<String> = if has_overdue {
        Some(
            "This Zed account has overdue invoices. Usage may be blocked until billing is resolved."
                .to_string(),
        )
    } else {
        token_billing_note
    };

    json!({
        "plan": plan_label,
        "quotas": JsonValue::Object(quotas),
        "message": message.map(JsonValue::String).unwrap_or(JsonValue::Null),
        "hasOverdueInvoices": has_overdue,
        "trialStarted": trial_started,
        "planId": plan_id.unwrap_or(JsonValue::Null),
        "resetAt": reset_at.map(JsonValue::String).unwrap_or(JsonValue::Null),
    })
}

/// `getZedUsage(accessToken, providerSpecificData, proxyOptions)` asal.
pub async fn get_zed_usage(
    access_token: Option<&str>,
    provider_specific_data: Option<&JsonValue>,
    proxy_json: Option<&JsonValue>,
) -> JsonValue {
    let psd_owned;
    let psd: &JsonValue = match provider_specific_data {
        Some(p) if p.is_object() => p,
        _ => {
            psd_owned = json!({});
            &psd_owned
        }
    };
    let Some(token) = access_token.filter(|s| !s.trim().is_empty()) else {
        return json!({ "message": "Zed access token not available. Re-connect Zed to view quota." });
    };
    let user_id = psd.get("userId").filter(|v| !v.is_null());
    if user_id.is_none() {
        return json!({ "message": "Zed credential is missing user id. Re-connect Zed to view quota." });
    }
    let credentials = json!({
        "accessToken": token.trim(),
        "providerSpecificData": psd.clone(),
    });
    let options = ZedFetchOptions {
        proxy_options: proxy_json.cloned(),
        ..Default::default()
    };
    match fetch_zed_authenticated_user(&credentials, &options).await {
        Ok(user_info) => parse_zed_authenticated_user_usage(Some(&user_info)),
        Err(error) => {
            if matches!(error.status, Some(401) | Some(403)) {
                json!({
                    "message": "Zed authentication failed. Sign in again from the dashboard or Zed editor.",
                })
            } else {
                let message = if error.message.trim().is_empty() {
                    "Failed to fetch quota".to_string()
                } else {
                    error.message.clone()
                };
                json!({ "message": format!("Zed error: {message}") })
            }
        }
    }
}

pub fn module_name() -> &'static str {
    "open-sse/services/usage/zed.js"
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plan_label_cases() {
        assert_eq!(format_zed_plan_label(None), "Zed");
        assert_eq!(format_zed_plan_label(Some(&json!(""))), "Zed");
        assert_eq!(format_zed_plan_label(Some(&json!("zed_free"))), "Zed Free");
        assert_eq!(format_zed_plan_label(Some(&json!("ZED_PRO_TRIAL"))), "Zed Pro Trial");
        // default: underscore->space, title-case per kata
        assert_eq!(format_zed_plan_label(Some(&json!("my_custom_plan"))), "My Custom Plan");
        assert_eq!(format_zed_plan_label(Some(&json!("zed_enterprise_x"))), "Zed Enterprise X");
    }

    #[test]
    fn usage_limit_cases() {
        assert!(!parse_zed_usage_limit(None).unlimited);
        assert_eq!(parse_zed_usage_limit(None).total, 0.0);
        assert!(parse_zed_usage_limit(Some(&json!("unlimited"))).unlimited);
        assert!(parse_zed_usage_limit(Some(&json!({"unlimited": true}))).unlimited);
        assert_eq!(parse_zed_usage_limit(Some(&json!(500))).total, 500.0);
        assert_eq!(parse_zed_usage_limit(Some(&json!(-5))).total, 0.0);
        assert_eq!(parse_zed_usage_limit(Some(&json!("250"))).total, 250.0);
        assert_eq!(parse_zed_usage_limit(Some(&json!({"limited": 0}))).total, 0.0);
        assert_eq!(parse_zed_usage_limit(Some(&json!({"Limited": 42}))).total, 42.0);
        assert_eq!(parse_zed_usage_limit(Some(&json!({"used": 1}))).total, 0.0);
        // token-billing: limit 0 bukan unlimited
        assert!(is_zed_token_billing_model_requests_limit(Some(&json!({"limited": 0}))));
        assert!(!is_zed_token_billing_model_requests_limit(Some(&json!("unlimited"))));
    }

    #[test]
    fn authenticated_user_parsing() {
        let user = json!({
            "plan": {
                "plan_v3": "zed_pro",
                "trial_started_at": "2026-01-01T00:00:00Z",
                "subscription_period": {"ended_at": "2026-02-01T00:00:00Z"},
                "usage": {
                    "edit_predictions": {"used": 100, "limit": {"limited": 500}},
                    "model_requests": {"used": 10, "limit": {"limited": 0}}
                }
            }
        });
        let out = parse_zed_authenticated_user_usage(Some(&user));
        // Asal: trial_started_at tanpa "trial" di label -> suffix "(Trial active)".
        assert_eq!(out["plan"], json!("Zed Pro (Trial active)"));
        assert_eq!(out["quotas"]["Edit Predictions"]["used"], json!(100.0));
        assert_eq!(out["quotas"]["Edit Predictions"]["total"], json!(500.0));
        assert_eq!(out["quotas"]["Edit Predictions"]["remainingPercentage"], json!(80.0));
        assert_eq!(out["quotas"]["Edit Predictions"]["resetAt"], json!("2026-02-01T00:00:00.000Z"));
        // model_requests limit 0 -> token billing: baris tidak dibuat + catatan
        assert!(out["quotas"].get("Hosted Model Requests").is_none());
        assert!(out["message"].as_str().unwrap().contains("billed per token"));
        assert_eq!(out["trialStarted"], json!(true));
        assert_eq!(out["planId"], json!("zed_pro"));
        assert_eq!(out["resetAt"], json!("2026-02-01T00:00:00.000Z"));
    }

    #[test]
    fn hosted_requests_and_overdue() {
        let user = json!({
            "plan": {
                "plan_v3": "zed_business",
                "has_overdue_invoices": true,
                "usage": {
                    "editPredictions": {"used": 0, "limit": "unlimited"},
                    "modelRequests": {"used": 25, "limit": 100}
                }
            }
        });
        let out = parse_zed_authenticated_user_usage(Some(&user));
        assert_eq!(out["plan"], json!("Zed Business"));
        assert_eq!(out["quotas"]["Edit Predictions"]["unlimited"], json!(true));
        assert_eq!(out["quotas"]["Edit Predictions"]["remainingPercentage"], json!(100));
        assert_eq!(out["quotas"]["Hosted Model Requests"]["used"], json!(25.0));
        assert_eq!(out["quotas"]["Hosted Model Requests"]["remainingPercentage"], json!(75.0));
        // overdue menang atas token-billing note (asal)
        assert_eq!(
            out["message"],
            json!("This Zed account has overdue invoices. Usage may be blocked until billing is resolved.")
        );
        assert_eq!(out["hasOverdueInvoices"], json!(true));
        // user kosong -> plan Zed, quotas {}
        let empty = parse_zed_authenticated_user_usage(None);
        assert_eq!(empty["plan"], json!("Zed"));
        assert_eq!(empty["quotas"], json!({}));
    }
}
