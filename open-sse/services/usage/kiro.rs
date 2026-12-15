//! port dari 9router `open-sse/services/usage/kiro.js` — Kiro (AWS CodeWhisperer) usage.
//!
//! Mapping: `getKiroUsage -> get_kiro_usage`,
//! `parseKiroQuotaData -> parse_kiro_quota_data`.
//! ponytail: `buildKiroIdentityHeaders` asal dari
//! `crate::open_sse_shared_kiro_identity` (mengembalikan HashMap); header
//! di-assign ke `Headers`. `resolveDefaultProfileArn` dari
//! `crate::open_sse_config_kiro_constants` (terdaftar di `src/main.rs`).

#![allow(dead_code)]

use serde_json::{json, Map, Value as JsonValue};

use crate::open_sse_services_usage_shared::{parse_reset_time, u};
use crate::open_sse_shared_kiro_identity::build_kiro_identity_headers;
use crate::open_sse_utils_proxy_fetch::{proxy_aware_fetch, ProxyAwareFetchOptions, ProxyOptions};
use crate::open_sse_executors::base::Headers;

fn u_str(key: &str) -> String {
    u("kiro").get(key).and_then(JsonValue::as_str).unwrap_or("").to_string()
}

fn auth_method_of(psd: Option<&JsonValue>) -> String {
    psd.and_then(|p| p.get("authMethod"))
        .and_then(JsonValue::as_str)
        .filter(|s| !s.is_empty())
        .unwrap_or("builder-id")
        .to_string()
}

fn psd_str<'a>(psd: Option<&'a JsonValue>, key: &str) -> Option<&'a str> {
    psd.and_then(|p| p.get(key)).and_then(JsonValue::as_str).filter(|s| !s.is_empty())
}

/// `resolveDefaultProfileArn(authMethod)` asal (`config/kiroConstants.js`).
/// Modul `open_sse_config_kiro_constants` terdaftar di `src/main.rs`.
fn resolve_default_profile_arn(auth_method: &str) -> String {
    // Builder ID vs Social (google/github) — ARN beda per auth method asal.
    if auth_method == "google" || auth_method == "github" {
        crate::open_sse_config_kiro_constants::KIRO_DEFAULT_PROFILE_ARN_SOCIAL.to_string()
    } else {
        crate::open_sse_config_kiro_constants::KIRO_DEFAULT_PROFILE_ARN_BUILDER_ID.to_string()
    }
}

/// `parseKiroQuotaData(data)` asal.
pub fn parse_kiro_quota_data(data: &JsonValue) -> JsonValue {
    let usage_list = data.get("usageBreakdownList").and_then(JsonValue::as_array).cloned().unwrap_or_default();
    let mut quota_info = Map::new();
    let reset_at = parse_reset_time(data.get("nextDateReset")).or_else(|| parse_reset_time(data.get("resetDate")));
    for breakdown in &usage_list {
        if !breakdown.is_object() {
            continue;
        }
        let resource_type = breakdown
            .get("resourceType")
            .and_then(JsonValue::as_str)
            .map(|s| s.to_lowercase())
            .unwrap_or_else(|| "unknown".to_string());
        let used = breakdown.get("currentUsageWithPrecision").and_then(JsonValue::as_f64).unwrap_or(0.0);
        let total = breakdown.get("usageLimitWithPrecision").and_then(JsonValue::as_f64).unwrap_or(0.0);
        quota_info.insert(
            resource_type.clone(),
            json!({
                "used": used,
                "total": total,
                "remaining": total - used,
                "resetAt": reset_at.clone().map(JsonValue::String).unwrap_or(JsonValue::Null),
                "unlimited": false,
            }),
        );
        if let Some(free_trial) = breakdown.get("freeTrialInfo").filter(|f| f.is_object()) {
            let free_used = free_trial.get("currentUsageWithPrecision").and_then(JsonValue::as_f64).unwrap_or(0.0);
            let free_total = free_trial.get("usageLimitWithPrecision").and_then(JsonValue::as_f64).unwrap_or(0.0);
            let free_reset = parse_reset_time(free_trial.get("freeTrialExpiry"))
                .or_else(|| reset_at.clone());
            quota_info.insert(
                format!("{resource_type}_freetrial"),
                json!({
                    "used": free_used,
                    "total": free_total,
                    "remaining": free_total - free_used,
                    "resetAt": free_reset.map(JsonValue::String).unwrap_or(JsonValue::Null),
                    "unlimited": false,
                }),
            );
        }
    }
    let plan = data
        .get("subscriptionInfo")
        .and_then(|s| s.get("subscriptionTitle"))
        .and_then(JsonValue::as_str)
        .filter(|s| !s.is_empty())
        .unwrap_or("Kiro");
    json!({ "plan": plan, "quotas": JsonValue::Object(quota_info) })
}

fn identity_header_map(access_token: &str, psd: Option<&JsonValue>) -> Vec<(String, String)> {
    let mut credentials = json!({ "accessToken": access_token });
    if let Some(psd) = psd {
        credentials["providerSpecificData"] = psd.clone();
    }
    let map = build_kiro_identity_headers(Some(&credentials), None);
    map.into_iter().collect()
}

fn base_headers(access_token: &str, psd: Option<&JsonValue>, extra: &[(&str, &str)]) -> Headers {
    let mut h = Headers::new();
    h.set("Authorization", &format!("Bearer {access_token}"));
    for (k, v) in extra {
        h.set(k, v);
    }
    for (k, v) in identity_header_map(access_token, psd) {
        h.set(&k, &v);
    }
    let auth_method = auth_method_of(psd);
    if auth_method == "api_key" {
        h.set("tokentype", "API_KEY");
    }
    if auth_method == "external_idp" {
        h.set("TokenType", "EXTERNAL_IDP");
    }
    h
}

/// `getKiroUsage(accessToken, providerSpecificData, proxyOptions)` asal.
pub async fn get_kiro_usage(
    access_token: Option<&str>,
    provider_specific_data: Option<&JsonValue>,
    proxy_options: Option<&ProxyOptions>,
) -> JsonValue {
    let token = access_token.unwrap_or("");
    let auth_method = auth_method_of(provider_specific_data);
    let is_api_key = auth_method == "api_key";
    let profile_arn = if is_api_key {
        psd_str(provider_specific_data, "profileArn").unwrap_or("").to_string()
    } else {
        psd_str(provider_specific_data, "profileArn")
            .map(str::to_string)
            .unwrap_or_else(|| resolve_default_profile_arn(&auth_method))
    };

    let cw_host = u_str("cwHost");
    let q_host = u_str("qHost");
    let limits_path = u_str("limitsPath");

    let mut errors: Vec<String> = Vec::new();
    let mut saw_auth_error = false;

    // Attempt 1: codewhisperer-get
    {
        let params = format!("isEmailRequired=true&origin=AI_EDITOR&resourceType=AGENTIC_REQUEST");
        let url = format!("{cw_host}{limits_path}?{params}");
        let headers = base_headers(token, provider_specific_data, &[("Accept", "application/json")]);
        let options = ProxyAwareFetchOptions { method: Some("GET".to_string()), headers, body: None, ..Default::default() };
        match proxy_aware_fetch(&url, &options, proxy_options).await {
            Ok(resp) if resp.status().is_success() => {
                if let Ok(data) = resp.json::<JsonValue>().await {
                    return parse_kiro_quota_data(&data);
                }
                errors.push("codewhisperer-get:parse-error".to_string());
            }
            Ok(resp) => {
                let status = resp.status().as_u16();
                if status == 401 || status == 403 {
                    saw_auth_error = true;
                }
                let text = resp.text().await.unwrap_or_default();
                errors.push(if text.is_empty() {
                    format!("codewhisperer-get:{status}")
                } else {
                    format!("codewhisperer-get:{status}:{text}")
                });
            }
            Err(e) => errors.push(format!("codewhisperer-get:{e}")),
        }
    }

    // Attempt 2: codewhisperer-post
    {
        let mut body_obj = json!({ "origin": "AI_EDITOR" });
        if !profile_arn.is_empty() {
            body_obj["profileArn"] = json!(profile_arn);
        }
        body_obj["resourceType"] = json!("AGENTIC_REQUEST");
        let headers = base_headers(
            token,
            provider_specific_data,
            &[
                ("Content-Type", "application/x-amz-json-1.0"),
                ("x-amz-target", "AmazonCodeWhispererService.GetUsageLimits"),
                ("Accept", "application/json"),
            ],
        );
        let options = ProxyAwareFetchOptions { method: Some("POST".to_string()), headers, body: Some(body_obj.to_string().into_bytes()), ..Default::default() };
        match proxy_aware_fetch(&cw_host, &options, proxy_options).await {
            Ok(resp) if resp.status().is_success() => {
                if let Ok(data) = resp.json::<JsonValue>().await {
                    return parse_kiro_quota_data(&data);
                }
                errors.push("codewhisperer-post:parse-error".to_string());
            }
            Ok(resp) => {
                let status = resp.status().as_u16();
                if status == 401 || status == 403 {
                    saw_auth_error = true;
                }
                let text = resp.text().await.unwrap_or_default();
                errors.push(if text.is_empty() {
                    format!("codewhisperer-post:{status}")
                } else {
                    format!("codewhisperer-post:{status}:{text}")
                });
            }
            Err(e) => errors.push(format!("codewhisperer-post:{e}")),
        }
    }

    // Attempt 3: q-get
    {
        let mut params = String::from("origin=AI_EDITOR");
        if !profile_arn.is_empty() {
            params.push_str(&format!("&profileArn={}", url_encode(&profile_arn)));
        }
        params.push_str("&resourceType=AGENTIC_REQUEST");
        let url = format!("{q_host}{limits_path}?{params}");
        let headers = base_headers(token, provider_specific_data, &[("Accept", "application/json")]);
        let options = ProxyAwareFetchOptions { method: Some("GET".to_string()), headers, body: None, ..Default::default() };
        match proxy_aware_fetch(&url, &options, proxy_options).await {
            Ok(resp) if resp.status().is_success() => {
                if let Ok(data) = resp.json::<JsonValue>().await {
                    return parse_kiro_quota_data(&data);
                }
                errors.push("q-get:parse-error".to_string());
            }
            Ok(resp) => {
                let status = resp.status().as_u16();
                if status == 401 || status == 403 {
                    saw_auth_error = true;
                }
                let text = resp.text().await.unwrap_or_default();
                errors.push(if text.is_empty() {
                    format!("q-get:{status}")
                } else {
                    format!("q-get:{status}:{text}")
                });
            }
            Err(e) => errors.push(format!("q-get:{e}")),
        }
    }

    if saw_auth_error && auth_method == "idc" {
        return json!({
            "message": "Kiro quota API is unavailable for the current AWS IAM Identity Center session. Chat may still work. If this persists after renewing your session, reconnect Kiro.",
            "quotas": {},
        });
    }
    if saw_auth_error && (auth_method == "google" || auth_method == "github") {
        return json!({
            "message": "Kiro quota API authentication expired. Chat may still work.",
            "quotas": {},
        });
    }
    if saw_auth_error {
        return json!({
            "message": "Kiro quota API rejected the current token. Chat may still work.",
            "quotas": {},
        });
    }
    let fallback = match errors.last() {
        Some(last) => format!("Unable to fetch Kiro usage right now. ({last})"),
        None => "Unable to fetch Kiro usage right now.".to_string(),
    };
    json!({ "message": fallback, "quotas": {} })
}

fn url_encode(s: &str) -> String {
    let mut out = String::new();
    for b in s.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => out.push(b as char),
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

pub fn module_name() -> &'static str {
    "open-sse/services/usage/kiro.js"
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quota_data_parsing() {
        let data = json!({
            "nextDateReset": "2026-10-01T00:00:00Z",
            "subscriptionInfo": {"subscriptionTitle": "Kiro Pro"},
            "usageBreakdownList": [
                {
                    "resourceType": "AGENTIC_REQUEST",
                    "currentUsageWithPrecision": 120.5,
                    "usageLimitWithPrecision": 1000,
                    "freeTrialInfo": {
                        "currentUsageWithPrecision": 10,
                        "usageLimitWithPrecision": 50,
                        "freeTrialExpiry": "2026-09-15T00:00:00Z"
                    }
                },
                {"resourceType": null, "currentUsageWithPrecision": 1, "usageLimitWithPrecision": 2}
            ]
        });
        let out = parse_kiro_quota_data(&data);
        assert_eq!(out["plan"], json!("Kiro Pro"));
        let quotas = out["quotas"].as_object().unwrap();
        assert_eq!(quotas["agentic_request"]["used"], json!(120.5));
        assert_eq!(quotas["agentic_request"]["remaining"], json!(879.5));
        assert_eq!(quotas["agentic_request"]["resetAt"], json!("2026-10-01T00:00:00.000Z"));
        assert_eq!(quotas["agentic_request_freetrial"]["total"], json!(50.0));
        assert_eq!(quotas["agentic_request_freetrial"]["resetAt"], json!("2026-09-15T00:00:00.000Z"));
        assert!(quotas.contains_key("unknown"));
        // tanpa subscriptionTitle -> "Kiro"; resetDate cadangan
        let out2 = parse_kiro_quota_data(&json!({"resetDate": "2026-11-01", "usageBreakdownList": [{"resourceType": "X", "currentUsageWithPrecision": 1, "usageLimitWithPrecision": 3}]}));
        assert_eq!(out2["plan"], json!("Kiro"));
        assert_eq!(out2["quotas"]["x"]["resetAt"], json!("2026-11-01T00:00:00.000Z"));
        // data kosong
        let out3 = parse_kiro_quota_data(&json!({}));
        assert_eq!(out3["quotas"], json!({}));
    }
}
