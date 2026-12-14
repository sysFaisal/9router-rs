//! port dari 9router `open-sse/services/usage/grok-cli.js` — Grok CLI usage.
//!
//! Mapping: `parseGrokCliBilling -> parse_grok_cli_billing`,
//! `getGrokCliUsage -> get_grok_cli_usage`,
//! `fetchGrokCliCreditsConfig -> fetch_grok_cli_credits_config`,
//! `makeQuota -> make_quota`, `unwrapVal -> unwrap_val`,
//! `resolvePlan -> resolve_plan`, `planFromAccessToken -> plan_from_access_token`.
//! ponytail: konstanta `GROK_CLI_*` dari modul lokal executors
//! (`crate::open_sse_executors::grok_cli_config`, deklarasi tunggal di
//! `executors/index.rs`); frame decoder dari
//! `crate::open_sse_services_usage_grok_cli_quota_frame`.

#![allow(dead_code)]

use serde_json::{json, Map, Value as JsonValue};

use crate::open_sse_services_usage_grok_cli_quota_frame::decode_grok_credits_frame;
use crate::open_sse_services_usage_shared::{parse_reset_time, to_finite_number, u};
use crate::open_sse_executors::grok_cli_config::{
    grok_cli_user_agent, GROK_CLI_CLIENT_IDENTIFIER, GROK_CLI_VERSION,
};
use crate::open_sse_utils_proxy_fetch::{proxy_aware_fetch, ProxyAwareFetchOptions, ProxyOptions};
use crate::open_sse_executors::base::Headers;

const GRPC_CREDITS_URL: &str = "https://grok.com/grok_api_v2.GrokBuildBilling/GetGrokCreditsConfig";

fn billing_url() -> String {
    u("grok-cli")
        .get("url")
        .and_then(JsonValue::as_str)
        .filter(|s| !s.is_empty())
        .unwrap_or("https://cli-chat-proxy.grok.com/v1/billing?format=credits")
        .to_string()
}

fn user_url() -> String {
    u("grok-cli")
        .get("userUrl")
        .and_then(JsonValue::as_str)
        .filter(|s| !s.is_empty())
        .unwrap_or("https://cli-chat-proxy.grok.com/v1/user?include=subscription")
        .to_string()
}

/// `unwrapVal(value, fallback)` asal: `{val}` -> dalam; selain itu `toFiniteNumber`.
/// `fallback = NaN` asal diteruskan sebagai `f64::NAN` oleh pemanggil.
pub fn unwrap_val(value: Option<&JsonValue>, fallback: f64) -> f64 {
    match value {
        None | Some(JsonValue::Null) => fallback,
        Some(v) if v.is_object() && v.get("val").is_some() => to_finite_number(v.get("val"), fallback),
        Some(v) => to_finite_number(Some(v), fallback),
    }
}

fn build_grok_cli_headers(access_token: &str, provider_specific_data: Option<&JsonValue>) -> Headers {
    let psd = provider_specific_data.cloned().unwrap_or(JsonValue::Null);
    let mut h = Headers::new();
    h.set("Authorization", &format!("Bearer {access_token}"));
    h.set("Accept", "application/json");
    h.set("User-Agent", &grok_cli_user_agent());
    h.set("x-xai-token-auth", "xai-grok-cli");
    h.set("x-grok-client-identifier", GROK_CLI_CLIENT_IDENTIFIER);
    h.set("x-grok-client-version", GROK_CLI_VERSION);
    h.set("x-grok-client-mode", "headless");
    if let Some(email) = psd.get("email").and_then(JsonValue::as_str).filter(|s| !s.is_empty()) {
        h.set("x-email", email);
    }
    let user_id = psd
        .get("userId")
        .or_else(|| psd.get("principalId"))
        .and_then(JsonValue::as_str)
        .filter(|s| !s.is_empty());
    if let Some(user_id) = user_id {
        h.set("x-userid", user_id);
    }
    h
}

fn subscription_tier(user: Option<&JsonValue>, config: &JsonValue) -> String {
    let raw = user
        .and_then(|u| u.get("subscriptionTier").or_else(|| u.get("subscription_tier")).or_else(|| u.get("subscription").and_then(|s| s.get("tier"))))
        .or_else(|| config.get("subscriptionTier").or_else(|| config.get("subscription_tier")));
    raw.and_then(JsonValue::as_str).map(|s| s.trim().to_string()).unwrap_or_default()
}

fn title_case_words(s: &str) -> String {
    // Asal: replace(/[_-]+/g, " ") lalu \b\w -> uppercase (ucapan pertama kata).
    let spaced: String = s.chars().map(|c| if c == '_' || c == '-' { ' ' } else { c }).collect();
    let mut out = String::new();
    let mut at_word_start = true;
    for ch in spaced.chars() {
        if ch.is_alphanumeric() {
            if at_word_start {
                out.extend(ch.to_uppercase());
            } else {
                out.push(ch);
            }
            at_word_start = false;
        } else {
            out.push(ch);
            at_word_start = true;
        }
    }
    out
}

/// `resolvePlan(user, config)` asal.
pub fn resolve_plan(user: Option<&JsonValue>, config: &JsonValue) -> String {
    let tier = subscription_tier(user, config);
    if !tier.is_empty() {
        return title_case_words(&tier);
    }
    if user.and_then(|u| u.get("hasGrokCodeAccess")).and_then(JsonValue::as_bool) == Some(true) {
        return "Grok Code".to_string();
    }
    "Grok Build".to_string()
}

const TIER_LABELS: &[(i64, &str)] = &[
    (0, "Free"),
    (1, "SuperGrok"),
    (2, "X Basic"),
    (3, "X Premium"),
    (4, "X Premium Plus"),
    (5, "SuperGrok Heavy"),
    (6, "SuperGrok Lite"),
];

/// `planFromAccessToken(accessToken)` asal (JWT payload tier) — display only.
pub fn plan_from_access_token(access_token: &str) -> String {
    let Some(payload_b64) = access_token.split('.').nth(1) else {
        return String::new();
    };
    let decoded = match base64_url_decode(payload_b64) {
        Some(b) => b,
        None => return String::new(),
    };
    let payload: JsonValue = match serde_json::from_slice(&decoded) {
        Ok(v) => v,
        Err(_) => return String::new(),
    };
    let tier = match payload.get("tier") {
        Some(JsonValue::Number(n)) => n.as_i64().unwrap_or(-1),
        _ => return String::new(),
    };
    TIER_LABELS.iter().find(|(t, _)| *t == tier).map(|(_, label)| label.to_string()).unwrap_or_default()
}

fn base64_url_decode(s: &str) -> Option<Vec<u8>> {
    use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine as _};
    URL_SAFE_NO_PAD.decode(s).ok()
}

/// `makeQuota({used, total, resetAt, unlimited})` asal.
pub fn make_quota(used: f64, total: f64, reset_at: Option<String>, unlimited: bool) -> JsonValue {
    let safe_total = to_finite_number(Some(&json!(total)), 0.0).max(0.0);
    let safe_used = to_finite_number(Some(&json!(used)), 0.0).max(0.0);
    if unlimited || safe_total == 0.0 {
        return json!({
            "used": safe_used,
            "total": 0,
            "remainingPercentage": if unlimited { 100 } else { 0 },
            "resetAt": reset_at.map(JsonValue::String).unwrap_or(JsonValue::Null),
            "unlimited": true,
        });
    }
    let remaining = (safe_total - safe_used).max(0.0);
    let remaining_percentage = remaining / safe_total * 100.0;
    json!({
        "used": safe_used,
        "total": safe_total,
        "remainingPercentage": remaining_percentage,
        "resetAt": reset_at.map(JsonValue::String).unwrap_or(JsonValue::Null),
        "unlimited": false,
    })
}

fn first_present<'a>(obj: &'a JsonValue, keys: &[&str]) -> Option<&'a JsonValue> {
    keys.iter().filter_map(|k| obj.get(*k)).find(|v| !v.is_null())
}

/// `parseGrokCliBilling(billing, user)` asal.
/// Mengembalikan `{plan, quotas, periodEnd, exhausted, subscriptionAccess, rawConfig}`.
pub fn parse_grok_cli_billing(billing: Option<&JsonValue>, user: Option<&JsonValue>) -> JsonValue {
    let root = billing.filter(|b| b.is_object()).cloned().unwrap_or(json!({}));
    let config = root
        .get("config")
        .filter(|c| c.is_object())
        .cloned()
        .unwrap_or_else(|| root.clone());

    let period_end = first_present(&config, &["billingPeriodEnd", "billing_period_end"])
        .and_then(|v| parse_reset_time(Some(v)))
        .or_else(|| config.get("currentPeriod").and_then(|p| p.get("end")).and_then(|v| parse_reset_time(Some(v))))
        .or_else(|| {
            first_present(&config, &["resetAt", "resetsAt", "periodEnd"])
                .and_then(|v| parse_reset_time(Some(v)))
        })
        .or_else(|| first_present(&root, &["billingPeriodEnd", "billing_period_end"]).and_then(|v| parse_reset_time(Some(v))))
        .or_else(|| {
            first_present(&root, &["resetAt", "resetsAt", "periodEnd"])
                .and_then(|v| parse_reset_time(Some(v)))
        })
        .map(JsonValue::String)
        .unwrap_or(JsonValue::Null);

    let mut quotas = Map::new();
    let tier = subscription_tier(user, &config);
    let tier_lower = tier.to_lowercase();
    let subscription_access = !tier.is_empty() && !matches!(tier_lower.as_str(), "free" | "none" | "null");

    let monthly_limit = unwrap_val(
        config.get("monthlyLimit").or_else(|| config.get("monthly_limit")).or_else(|| root.get("monthlyLimit")).or_else(|| root.get("monthly_limit")),
        f64::NAN,
    );
    let included_used = unwrap_val(
        config.get("includedUsed").or_else(|| config.get("included_used")).or_else(|| root.get("includedUsed")).or_else(|| root.get("included_used")),
        f64::NAN,
    );
    let total_used = unwrap_val(
        config.get("totalUsed").or_else(|| config.get("total_used")).or_else(|| root.get("totalUsed")).or_else(|| root.get("total_used")),
        f64::NAN,
    );
    if monthly_limit.is_finite() && monthly_limit > 0.0 {
        let used = if included_used.is_finite() {
            included_used
        } else if total_used.is_finite() {
            total_used
        } else {
            0.0
        };
        quotas.insert(
            "Monthly included".to_string(),
            make_quota(used, monthly_limit, period_end.as_str().map(str::to_string), false),
        );
    }

    let on_demand_cap = unwrap_val(config.get("onDemandCap").or_else(|| root.get("onDemandCap")), f64::NAN);
    let on_demand_used = unwrap_val(config.get("onDemandUsed").or_else(|| root.get("onDemandUsed")), f64::NAN);
    if on_demand_cap.is_finite() && on_demand_cap > 0.0 {
        let used = if on_demand_used.is_finite() { on_demand_used.max(0.0) } else { 0.0 };
        quotas.insert(
            "On-demand".to_string(),
            make_quota(used, on_demand_cap, period_end.as_str().map(str::to_string), false),
        );
    } else if !subscription_access && on_demand_cap.is_finite() && on_demand_cap == 0.0 && on_demand_used.is_finite() {
        quotas.insert(
            "On-demand".to_string(),
            json!({
                "used": 1,
                "total": 1,
                "remainingPercentage": 0,
                "resetAt": period_end.clone(),
                "unlimited": false,
            }),
        );
    }

    let prepaid = unwrap_val(config.get("prepaidBalance").or_else(|| root.get("prepaidBalance")), f64::NAN);
    if prepaid.is_finite() && prepaid > 0.0 {
        quotas.insert(
            "Prepaid".to_string(),
            json!({
                "used": 0,
                "total": prepaid,
                "remainingPercentage": 100,
                "resetAt": JsonValue::Null,
                "unlimited": false,
            }),
        );
    }

    let used_pct = unwrap_val(
        config.get("creditUsagePercent").or_else(|| config.get("credit_usage_percent")).or_else(|| root.get("creditUsagePercent")),
        f64::NAN,
    );
    if used_pct.is_finite() && used_pct >= 0.0 {
        quotas.insert(
            "Weekly SuperGrok".to_string(),
            make_quota(used_pct.clamp(0.0, 100.0), 100.0, period_end.as_str().map(str::to_string), false),
        );
    }

    let bags: Vec<JsonValue> = [
        root.get("credits").cloned(),
        root.get("creditBalance").cloned(),
        root.get("usage").cloned(),
        config.get("credits").cloned(),
        config.get("includedCredits").cloned(),
        config.get("subscriptionCredits").cloned(),
    ]
    .into_iter()
    .flatten()
    .filter(|b| b.is_object())
    .collect();
    for bag in &bags {
        let total = unwrap_val(
            bag.get("total").or_else(|| bag.get("limit")).or_else(|| bag.get("cap")).or_else(|| bag.get("allocation")).or_else(|| bag.get("amount")),
            f64::NAN,
        );
        let used = unwrap_val(bag.get("used").or_else(|| bag.get("spent")).or_else(|| bag.get("consumed")), f64::NAN);
        let remaining = unwrap_val(bag.get("remaining").or_else(|| bag.get("balance")).or_else(|| bag.get("left")), f64::NAN);
        if total.is_finite() && total > 0.0 {
            let resolved_used = if used.is_finite() {
                used
            } else if remaining.is_finite() {
                (total - remaining).max(0.0)
            } else {
                0.0
            };
            if !quotas.contains_key("Credits") {
                let reset = bag
                    .get("resetAt")
                    .or_else(|| bag.get("resetsAt"))
                    .or_else(|| bag.get("end"))
                    .and_then(|v| parse_reset_time(Some(v)))
                    .map(JsonValue::String)
                    .unwrap_or_else(|| period_end.clone());
                quotas.insert("Credits".to_string(), make_quota(resolved_used, total, reset.as_str().map(str::to_string), false));
            }
        } else if remaining.is_finite() && remaining >= 0.0 && !quotas.contains_key("Credits") {
            quotas.insert(
                "Credits".to_string(),
                json!({
                    "used": 0,
                    "total": if remaining > 0.0 { json!(remaining) } else { json!(1) },
                    "remainingPercentage": if remaining > 0.0 { 100 } else { 0 },
                    "resetAt": period_end.clone(),
                    "unlimited": false,
                }),
            );
        }
    }

    let exhausted = !quotas.is_empty()
        && quotas.values().all(|q| {
            q.get("unlimited").and_then(JsonValue::as_bool) != Some(true)
                && q.get("remainingPercentage").and_then(JsonValue::as_f64).unwrap_or(100.0) <= 0.0
        });

    json!({
        "plan": resolve_plan(user, &config),
        "quotas": JsonValue::Object(quotas),
        "periodEnd": period_end,
        "exhausted": exhausted,
        "subscriptionAccess": subscription_access,
        "rawConfig": config,
    })
}

/// `fetchGrokCliCreditsConfig(accessToken, proxyOptions)` asal (fail-open null).
pub async fn fetch_grok_cli_credits_config(
    access_token: Option<&str>,
    proxy_options: Option<&ProxyOptions>,
) -> Option<JsonValue> {
    let token = access_token.filter(|s| !s.is_empty())?;
    let mut headers = Headers::new();
    headers.set("Authorization", &format!("Bearer {token}"));
    headers.set("Content-Type", "application/grpc-web+proto");
    headers.set("X-Grpc-Web", "1");
    headers.set("Accept", "application/grpc-web+proto");
    let options = ProxyAwareFetchOptions {
        method: Some("POST".to_string()),
        headers,
        body: Some(String::new()),
        ..Default::default()
    };
    let response = proxy_aware_fetch(GRPC_CREDITS_URL, &options, proxy_options).await.ok()?;
    if !response.status().is_success() {
        return None;
    }
    let bytes = response.bytes().await.ok()?;
    decode_grok_credits_frame(&bytes)
}

fn quotas_from_grpc_credits(decoded: Option<&JsonValue>) -> Option<Map<String, JsonValue>> {
    let decoded = decoded?;
    let percent = decoded.get("percentUsed").and_then(JsonValue::as_f64)?;
    if !percent.is_finite() {
        return None;
    }
    let used = percent.clamp(0.0, 100.0).round();
    let reset_at = decoded.get("resetAt").and_then(JsonValue::as_str).map(str::to_string);
    let mut quotas = Map::new();
    quotas.insert("Weekly SuperGrok".to_string(), make_quota(used, 100.0, reset_at, false));
    Some(quotas)
}

/// `getGrokCliUsage(accessToken, providerSpecificData, proxyOptions)` asal.
pub async fn get_grok_cli_usage(
    access_token: Option<&str>,
    provider_specific_data: Option<&JsonValue>,
    proxy_options: Option<&ProxyOptions>,
) -> JsonValue {
    let Some(token) = access_token.filter(|s| !s.is_empty()) else {
        return json!({ "message": "Grok CLI access token not available." });
    };
    let headers = build_grok_cli_headers(token, provider_specific_data);
    let billing_options = ProxyAwareFetchOptions { method: Some("GET".to_string()), headers: headers.clone(), body: None, ..Default::default() };
    let user_options = ProxyAwareFetchOptions { method: Some("GET".to_string()), headers, body: None, ..Default::default() };
    // ponytail: asal Promise.all — di sini di-fetch berurutan GEMINI-style sama
    // seperti file ports lain (hasil identik, latensi bertambah sedikit).
    let billing_res = match proxy_aware_fetch(&billing_url(), &billing_options, proxy_options).await {
        Ok(r) => r,
        Err(e) => return json!({ "message": format!("Grok CLI usage error: {e}") }),
    };
    let billing_status = billing_res.status().as_u16();
    if billing_status == 401 || billing_status == 403 {
        return json!({ "message": "Grok CLI authentication expired. Please re-authorize." });
    }
    if !billing_res.status().is_success() {
        let err_text = billing_res.text().await.unwrap_or_default();
        let trimmed = if err_text.trim().is_empty() {
            String::new()
        } else {
            format!(": {}", &err_text.trim()[..err_text.trim().len().min(200)])
        };
        return json!({ "message": format!("Grok CLI billing API error ({billing_status}){trimmed}") });
    }
    let billing: JsonValue = match billing_res.json::<JsonValue>().await {
        Ok(v) if v.is_object() => v,
        _ => return json!({ "message": "Grok CLI billing response was not JSON." }),
    };

    let user: Option<JsonValue> = match proxy_aware_fetch(&user_url(), &user_options, proxy_options).await {
        Ok(resp) if resp.status().is_success() => resp.json().await.ok(),
        _ => None,
    };

    let mut parsed = parse_grok_cli_billing(Some(&billing), user.as_ref());
    let plan_from_token = plan_from_access_token(token);
    if !plan_from_token.is_empty() {
        parsed["plan"] = json!(plan_from_token);
    }

    let quotas_empty = parsed
        .get("quotas")
        .and_then(JsonValue::as_object)
        .map(|q| q.is_empty())
        .unwrap_or(true);
    let plan = parsed.get("plan").and_then(JsonValue::as_str).unwrap_or("Grok Build").to_string();
    if quotas_empty {
        let grpc = fetch_grok_cli_credits_config(Some(token), proxy_options).await;
        if let Some(grpc_quotas) = quotas_from_grpc_credits(grpc.as_ref()) {
            return json!({ "plan": plan, "quotas": JsonValue::Object(grpc_quotas) });
        }
        let subscription_access = parsed.get("subscriptionAccess").and_then(JsonValue::as_bool).unwrap_or(false);
        return json!({
            "plan": plan,
            "message": if subscription_access {
                "Subscription access is active; Grok does not expose a numeric included quota."
            } else {
                "Grok Build connected, but no credit allotment was returned. Free promo may be exhausted."
            },
            "quotas": {},
        });
    }
    json!({ "plan": plan, "quotas": parsed.get("quotas").cloned().unwrap_or(json!({})) })
}

pub fn module_name() -> &'static str {
    "open-sse/services/usage/grok-cli.js"
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unwrap_val_cases() {
        assert_eq!(unwrap_val(Some(&json!({"val": 12.5})), f64::NAN), 12.5);
        assert_eq!(unwrap_val(Some(&json!("3")), f64::NAN), 3.0);
        assert!(unwrap_val(None, f64::NAN).is_nan());
        assert!(unwrap_val(Some(&json!({"val": "abc"})), f64::NAN).is_nan());
        // Asal: toFiniteNumber([1], 7) -> Number([1])=1 tidak lewat cabang
        // number/string -> fallback 7. shared.rs menyederhanakan array -> NaN,
        // jadi fallback yang sama (7) yang harus keluar.
        assert_eq!(unwrap_val(Some(&json!([1])), 7.0), 7.0);
    }

    #[test]
    fn billing_parsing_exhausted_free() {
        // cap 0 + used 0, tanpa tier -> synthetic 1/1 depleted (asal)
        let billing = json!({
            "config": {
                "onDemandCap": {"val": 0},
                "onDemandUsed": {"val": 0},
                "prepaidBalance": {"val": 0},
                "billingPeriodEnd": "2026-11-01T00:00:00Z"
            }
        });
        let out = parse_grok_cli_billing(Some(&billing), None);
        let quotas = out["quotas"].as_object().unwrap();
        assert_eq!(quotas["On-demand"]["used"], json!(1));
        assert_eq!(quotas["On-demand"]["total"], json!(1));
        assert_eq!(out["exhausted"], json!(true));
        assert_eq!(out["subscriptionAccess"], json!(false));
        assert_eq!(out["plan"], json!("Grok Build"));
    }

    #[test]
    fn billing_parsing_paid_and_monthly() {
        let billing = json!({
            "config": {
                "monthlyLimit": {"val": 100},
                "includedUsed": {"val": 25},
                "onDemandCap": {"val": 50},
                "onDemandUsed": {"val": 10},
                "prepaidBalance": {"val": 5},
                "creditUsagePercent": {"val": 33.3},
                "billingPeriodEnd": "2026-11-30T00:00:00Z",
                "isUnifiedBillingUser": true
            }
        });
        let user = json!({"subscription_tier": "super_grok_heavy"});
        let out = parse_grok_cli_billing(Some(&billing), Some(&user));
        assert_eq!(out["plan"], json!("Super Grok Heavy"));
        let quotas = out["quotas"].as_object().unwrap();
        assert_eq!(quotas["Monthly included"]["used"], json!(25.0));
        assert_eq!(quotas["Monthly included"]["remainingPercentage"], json!(75.0));
        assert_eq!(quotas["On-demand"]["used"], json!(10.0));
        assert_eq!(quotas["Prepaid"]["total"], json!(5.0));
        assert!((quotas["Weekly SuperGrok"]["used"].as_f64().unwrap() - 33.3).abs() < 1e-9);
        assert_eq!(out["subscriptionAccess"], json!(true));
        assert_eq!(out["exhausted"], json!(false));
        // tier "free" -> bukan subscriptionAccess
        let free = parse_grok_cli_billing(Some(&billing), Some(&json!({"subscriptionTier": "free"})));
        assert_eq!(free["subscriptionAccess"], json!(false));
    }

    #[test]
    fn credit_bags_first_wins() {
        let billing = json!({
            "credits": {"total": 100, "used": 30, "resetAt": "2026-12-01T00:00:00Z"},
            "usage": {"total": 999, "used": 1}
        });
        let out = parse_grok_cli_billing(Some(&billing), None);
        assert_eq!(out["quotas"]["Credits"]["used"], json!(30.0));
        assert_eq!(out["quotas"]["Credits"]["resetAt"], json!("2026-12-01T00:00:00.000Z"));
    }

    #[test]
    fn plan_from_jwt() {
        // payload {"tier":1} base64url
        let payload = "eyJ0aWVyIjoxfQ";
        let token = format!("aaa.{payload}.bbb");
        assert_eq!(plan_from_access_token(&token), "SuperGrok");
        assert_eq!(plan_from_access_token("not-a-jwt"), "");
        assert_eq!(plan_from_access_token(""), "");
    }
}
