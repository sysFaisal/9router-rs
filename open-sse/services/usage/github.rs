//! port dari 9router `open-sse/services/usage/github.js` (100 baris) — GitHub Copilot
//! usage via `copilot_internal/user` (token GitHub OAuth, bukan copilotToken).
//!
//! Mapping: `getGitHubUsage -> get_github_usage`,
//! `formatGitHubQuotaSnapshot -> format_github_quota_snapshot`.
//! Asal melempar error pada kondisi gagal (bukan soft `{message}`) — dipertahankan:
//! fungsi mengembalikan `Result<JsonValue, String>` dengan pesan persis asal
//! (`Failed to fetch GitHub usage: ...` membungkus semua kegagalan).
//! ponytail: `PROVIDER_OAUTH.github.{apiVersion,userAgent}` asal dibaca dari
//! registry statis `crate::registry` (block `oauth` provider github).

#![allow(dead_code)]

use serde_json::{json, Value as JsonValue};

use crate::open_sse_services_usage_shared::{parse_reset_time, u_str};
use crate::open_sse_utils_proxy_fetch::{proxy_aware_fetch, ProxyAwareFetchOptions, ProxyOptions};
use crate::open_sse_executors::base::Headers;

/// `formatGitHubQuotaSnapshot(quota)` asal.
pub fn format_github_quota_snapshot(quota: Option<&JsonValue>) -> JsonValue {
    let Some(quota) = quota.filter(|q| !q.is_null()) else {
        return json!({ "used": 0, "total": 0, "unlimited": true });
    };
    let entitlement = quota.get("entitlement").and_then(JsonValue::as_f64).unwrap_or(0.0);
    let remaining = quota.get("remaining").and_then(JsonValue::as_f64).unwrap_or(0.0);
    json!({
        "used": entitlement - remaining,
        "total": entitlement,
        "remaining": remaining,
        "unlimited": quota.get("unlimited").and_then(JsonValue::as_bool).unwrap_or(false),
    })
}

fn oauth_str(key: &str) -> Option<String> {
    crate::registry::by_id("github")
        .and_then(|d| d.jget(&["oauth", key]))
        .and_then(|v| v.as_str())
        .map(str::to_string)
}

/// Parse body `copilot_internal/user` -> hasil sukses (`{plan, resetDate, quotas}`),
/// `None` bila format tak dikenal (asal: `{message: "Unable to parse quota data"}`).
pub fn parse_github_usage_body(data: &JsonValue) -> Option<JsonValue> {
    if let Some(snapshots) = data.get("quota_snapshots").filter(|v| !v.is_null()) {
        let reset_at = parse_reset_time(data.get("quota_reset_date"));
        let with_reset = |mut quota: JsonValue| {
            if let Some(obj) = quota.as_object_mut() {
                obj.insert("resetAt".to_string(), reset_at.clone().map(JsonValue::String).unwrap_or(JsonValue::Null));
            }
            quota
        };
        return Some(json!({
            "plan": data.get("copilot_plan").cloned().unwrap_or(JsonValue::Null),
            "resetDate": data.get("quota_reset_date").cloned().unwrap_or(JsonValue::Null),
            "quotas": {
                "chat": with_reset(format_github_quota_snapshot(snapshots.get("chat"))),
                "completions": with_reset(format_github_quota_snapshot(snapshots.get("completions"))),
                "premium_interactions": with_reset(format_github_quota_snapshot(snapshots.get("premium_interactions"))),
            },
        }));
    }
    if data.get("monthly_quotas").is_some() || data.get("limited_user_quotas").is_some() {
        let empty = JsonValue::Null;
        let monthly = data.get("monthly_quotas").unwrap_or(&empty);
        let used_quotas = data.get("limited_user_quotas").unwrap_or(&empty);
        let reset_at = parse_reset_time(data.get("limited_user_reset_date"));
        let row = |kind: &str| {
            json!({
                "used": used_quotas.get(kind).and_then(JsonValue::as_f64).unwrap_or(0.0),
                "total": monthly.get(kind).and_then(JsonValue::as_f64).unwrap_or(0.0),
                "unlimited": false,
                "resetAt": reset_at.clone().map(JsonValue::String).unwrap_or(JsonValue::Null),
            })
        };
        return Some(json!({
            "plan": data.get("copilot_plan").cloned()
                .or_else(|| data.get("access_type_sku").cloned())
                .unwrap_or(JsonValue::Null),
            "resetDate": data.get("limited_user_reset_date").cloned().unwrap_or(JsonValue::Null),
            "quotas": {
                "chat": row("chat"),
                "completions": row("completions"),
            },
        }));
    }
    None
}

/// `getGitHubUsage(accessToken, providerSpecificData, proxyOptions)` asal.
/// Melempar (`Err`) persis asal: token kosong / HTTP error / fetch error /
/// body tak dikenal — semua dibungkus `Failed to fetch GitHub usage: ...`.
pub async fn get_github_usage(
    access_token: Option<&str>,
    _provider_specific_data: Option<&JsonValue>,
    proxy_options: Option<&ProxyOptions>,
) -> Result<JsonValue, String> {
    let inner = async {
        let Some(access_token) = access_token.filter(|s| !s.is_empty()) else {
            return Err("No GitHub access token available. Please re-authorize the connection.".to_string());
        };
        let url = u_str("github", "url").unwrap_or_default();
        let mut headers = Headers::new();
        headers.set("Authorization", &format!("token {access_token}"));
        headers.set("Accept", "application/json");
        if let Some(v) = oauth_str("apiVersion") {
            headers.set("X-GitHub-Api-Version", &v);
        }
        if let Some(v) = oauth_str("userAgent") {
            headers.set("User-Agent", &v);
        }
        headers.set("Editor-Version", "vscode/1.100.0");
        headers.set("Editor-Plugin-Version", "copilot-chat/0.26.7");
        let options = ProxyAwareFetchOptions { method: Some("GET".to_string()), headers, body: None, ..Default::default() };
        let response = proxy_aware_fetch(&url, &options, proxy_options).await.map_err(|e| e)?;
        if !response.status().is_success() {
            let error = response.text().await.unwrap_or_default();
            return Err(format!("GitHub API error: {error}"));
        }
        let data: JsonValue = response.json().await.map_err(|e| e.to_string())?;
        match parse_github_usage_body(&data) {
            Some(out) => Ok(out),
            None => Ok(json!({ "message": "GitHub Copilot connected. Unable to parse quota data." })),
        }
    }
    .await;
    // Asal membungkus seluruh badan dengan try/catch yang melempar ulang
    // `Failed to fetch GitHub usage: <pesan>` — termasuk cabang message di atas
    // (yang bukan error, hanya return). Hanya Err yang dibungkus.
    match inner {
        Ok(v) => Ok(v),
        Err(e) => Err(format!("Failed to fetch GitHub usage: {e}")),
    }
}

pub fn module_name() -> &'static str {
    "open-sse/services/usage/github.js"
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn snapshot_formatting() {
        assert_eq!(
            format_github_quota_snapshot(Some(&json!({"entitlement": 300, "remaining": 120, "unlimited": false}))),
            json!({"used": 180.0, "total": 300.0, "remaining": 120.0, "unlimited": false})
        );
        assert_eq!(format_github_quota_snapshot(None), json!({"used": 0, "total": 0, "unlimited": true}));
        assert_eq!(format_github_quota_snapshot(Some(&JsonValue::Null)), json!({"used": 0, "total": 0, "unlimited": true}));
    }

    #[test]
    fn paid_vs_free_bodies() {
        let paid = json!({
            "copilot_plan": "individual",
            "quota_reset_date": "2026-10-01",
            "quota_snapshots": {
                "chat": {"entitlement": 500, "remaining": 400},
                "completions": {"entitlement": 2000, "remaining": 2000},
                "premium_interactions": null
            }
        });
        let out = parse_github_usage_body(&paid).unwrap();
        assert_eq!(out["plan"], json!("individual"));
        assert_eq!(out["resetDate"], json!("2026-10-01"));
        assert_eq!(out["quotas"]["chat"]["used"], json!(100.0));
        assert_eq!(out["quotas"]["chat"]["resetAt"], json!("2026-10-01T00:00:00.000Z"));
        assert_eq!(out["quotas"]["premium_interactions"]["unlimited"], json!(true));

        let free = json!({
            "access_type_sku": "free_limited_copilot",
            "limited_user_reset_date": "2026-10-15",
            "monthly_quotas": {"chat": 50, "completions": 2000},
            "limited_user_quotas": {"chat": 5, "completions": 100}
        });
        let out = parse_github_usage_body(&free).unwrap();
        assert_eq!(out["plan"], json!("free_limited_copilot"));
        assert_eq!(out["quotas"]["completions"]["used"], json!(100.0));
        assert_eq!(out["quotas"]["completions"]["total"], json!(2000.0));

        assert!(parse_github_usage_body(&json!({"foo": 1})).is_none());
    }
}
