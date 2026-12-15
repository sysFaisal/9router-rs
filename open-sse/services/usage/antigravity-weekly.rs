//! port dari 9router `open-sse/services/usage/antigravity-weekly.js` — Antigravity
//! weekly quota (`retrieveUserQuotaSummary`).
//!
//! Mapping: `parseWeeklyQuotaSummary -> parse_weekly_quota_summary`,
//! `fetchAntigravityWeeklyQuota -> fetch_antigravity_weekly_quota`,
//! `_clearWeeklyCache -> clear_weekly_cache`.
//! ponytail: konstanta UA/version di-hardcode dari `providers/shared.js` asal
//! (`ANTIGRAVITY_IDE_USER_AGENT` = `antigravity/hub/2.33.0 darwin/arm64`,
//! `ANTIGRAVITY_IDE_VERSION` = `2.33.0`); cache TTL/dedup dipertahankan.

#![allow(dead_code)]

use std::collections::HashMap;
use std::sync::Mutex;
use std::time::{SystemTime, UNIX_EPOCH};

use serde_json::{json, Map, Value as JsonValue};

use crate::open_sse_services_usage_shared::{fetch_with_timeout, parse_reset_time, u};
use crate::open_sse_utils_proxy_fetch::{ProxyAwareFetchOptions, ProxyOptions};
use crate::open_sse_executors::base::Headers;

const WEEKLY_CACHE_TTL_MS: u64 = 180_000;
const ANTIGRAVITY_IDE_USER_AGENT: &str = "antigravity/hub/2.33.0 darwin/arm64";
const ANTIGRAVITY_IDE_VERSION: &str = "2.33.0";

fn now_ms() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0)
}

#[derive(Clone)]
struct CacheEntry {
    result: Option<JsonValue>,
    expires_at: u64,
}

fn weekly_cache() -> &'static Mutex<HashMap<String, CacheEntry>> {
    use std::sync::OnceLock;
    static MAP: OnceLock<Mutex<HashMap<String, CacheEntry>>> = OnceLock::new();
    MAP.get_or_init(|| Mutex::new(HashMap::new()))
}

fn cache_key(access_token: &str, project_id: Option<&str>) -> String {
    format!("{access_token}::{}", project_id.unwrap_or(""))
}

/// `_clearWeeklyCache()` asal (exported for tests only).
pub fn clear_weekly_cache() {
    weekly_cache().lock().unwrap().clear();
}

struct GroupConfig {
    /// substring lowercase yang dicari di displayName group (padanan regex asal).
    pattern: &'static str,
    weekly_key: &'static str,
    weekly_name: &'static str,
    session_key: &'static str,
    session_name: &'static str,
}

const GROUP_CONFIGS: &[GroupConfig] = &[
    GroupConfig {
        pattern: "argon",
        weekly_key: "gemini_argon_weekly",
        weekly_name: "Gemini 4 Argon (Weekly)",
        session_key: "gemini_argon_session",
        session_name: "Gemini 4 Argon (5h)",
    },
    GroupConfig {
        pattern: "gemini",
        weekly_key: "gemini_weekly",
        weekly_name: "Gemini (Weekly)",
        session_key: "gemini_session",
        session_name: "Gemini (5h)",
    },
    GroupConfig {
        pattern: "claude",
        weekly_key: "claude_gpt_weekly",
        weekly_name: "Claude & GPT (Weekly)",
        session_key: "claude_gpt_session",
        session_name: "Claude & GPT (5h)",
    },
];

fn includes(haystack_lower: &str, needle: &str) -> bool {
    haystack_lower.contains(needle)
}

/// `parseWeeklyQuotaSummary(data)` asal (pure).
pub fn parse_weekly_quota_summary(data: Option<&JsonValue>) -> JsonValue {
    let Some(data) = data.filter(|d| d.is_object() || d.is_array()) else {
        return json!({});
    };
    if !data.is_object() && !data.is_array() {
        return json!({});
    }
    let groups: Option<Vec<JsonValue>> = data
        .get("groups")
        .and_then(JsonValue::as_array)
        .cloned()
        .or_else(|| {
            data.get("quotaSummary")
                .and_then(|q| q.get("groups"))
                .and_then(JsonValue::as_array)
                .cloned()
        });
    let Some(groups) = groups else {
        return json!({});
    };
    let mut result = Map::new();
    for group in &groups {
        if !group.is_object() {
            continue;
        }
        let display_name = group.get("displayName").and_then(JsonValue::as_str).unwrap_or("").to_string();
        let display_lower = display_name.to_lowercase();
        let buckets = group.get("buckets").and_then(JsonValue::as_array).cloned().unwrap_or_default();
        for bucket in &buckets {
            if !bucket.is_object() {
                continue;
            }
            let window_type = bucket.get("window").and_then(JsonValue::as_str).unwrap_or("").to_lowercase();
            let bucket_text = format!(
                "{} {}",
                bucket.get("bucketId").and_then(JsonValue::as_str).unwrap_or(""),
                bucket.get("displayName").and_then(JsonValue::as_str).unwrap_or("")
            )
            .to_lowercase();
            let is_weekly = window_type == "weekly" || includes(&bucket_text, "weekly");
            let is_session = window_type == "5h"
                || includes(&bucket_text, "five hour")
                || includes(&bucket_text, "5h")
                || includes(&bucket_text, "daily")
                || window_type == "daily";
            if !is_weekly && !is_session {
                continue;
            }
            let disabled = bucket.get("disabled").and_then(JsonValue::as_bool).unwrap_or(false);
            if disabled && is_weekly {
                continue;
            }
            let remaining_fraction = if disabled {
                0.0
            } else {
                match crate::open_sse_services_usage_shared::js_number(bucket.get("remainingFraction")) {
                    Some(n) if n.is_finite() => n,
                    _ => continue,
                }
            };
            for config in GROUP_CONFIGS {
                let matches = if config.pattern == "claude" {
                    display_lower.contains("claude") || display_lower.contains("gpt")
                } else {
                    display_lower.contains(config.pattern)
                };
                if !matches {
                    continue;
                }
                let (key, name) = if is_weekly {
                    (config.weekly_key, config.weekly_name)
                } else {
                    (config.session_key, config.session_name)
                };
                if result.contains_key(key) {
                    break;
                }
                let total = 1000.0;
                let remaining = (total * remaining_fraction).round();
                let used = (total - remaining).max(0.0);
                result.insert(
                    key.to_string(),
                    json!({
                        "used": used,
                        "total": total,
                        "resetAt": parse_reset_time(bucket.get("resetTime")).map(JsonValue::String).unwrap_or(JsonValue::Null),
                        "remainingPercentage": remaining_fraction * 100.0,
                        "unlimited": false,
                        "displayName": name,
                    }),
                );
                break;
            }
        }
    }
    JsonValue::Object(result)
}

/// `fetchAntigravityWeeklyQuota(accessToken, projectId, proxyOptions)` asal.
/// Tidak pernah melempar (hasil kosong `{}` pada kegagalan apa pun).
pub async fn fetch_antigravity_weekly_quota(
    access_token: &str,
    project_id: Option<&str>,
    proxy_options: Option<&ProxyOptions>,
) -> JsonValue {
    let key = cache_key(access_token, project_id);
    {
        let cache = weekly_cache().lock().unwrap();
        if let Some(entry) = cache.get(&key) {
            if entry.expires_at > now_ms() {
                if let Some(result) = &entry.result {
                    return result.clone();
                }
            }
        }
    }
    let result = fetch_weekly_inner(access_token, project_id, proxy_options).await;
    if result.as_object().map(|o| !o.is_empty()).unwrap_or(false) {
        weekly_cache().lock().unwrap().insert(
            key,
            CacheEntry { result: Some(result.clone()), expires_at: now_ms() + WEEKLY_CACHE_TTL_MS },
        );
    }
    result
}

async fn fetch_weekly_inner(
    access_token: &str,
    project_id: Option<&str>,
    proxy_options: Option<&ProxyOptions>,
) -> JsonValue {
    let url = u("antigravity")
        .get("quotaSummaryApiUrl")
        .and_then(JsonValue::as_str)
        .unwrap_or("")
        .to_string();
    if url.is_empty() {
        return json!({});
    }
    let mut headers = Headers::new();
    headers.set("Authorization", &format!("Bearer {access_token}"));
    headers.set("User-Agent", ANTIGRAVITY_IDE_USER_AGENT);
    headers.set("Content-Type", "application/json");
    headers.set("X-Client-Name", "antigravity");
    headers.set("X-Client-Version", ANTIGRAVITY_IDE_VERSION);
    let body = match project_id.filter(|p| !p.is_empty()) {
        Some(p) => json!({ "project": p }).to_string(),
        None => "{}".to_string(),
    };
    let options = ProxyAwareFetchOptions { method: Some("POST".to_string()), headers, body: Some(body.into_bytes()), ..Default::default() };
    let response = match fetch_with_timeout(&url, &options, 10000, proxy_options).await {
        Ok(r) => r,
        Err(_) => return json!({}),
    };
    if !response.status().is_success() {
        return json!({});
    }
    let data: JsonValue = match response.json().await {
        Ok(v) => v,
        Err(_) => return json!({}),
    };
    parse_weekly_quota_summary(Some(&data))
}

pub fn module_name() -> &'static str {
    "open-sse/services/usage/antigravity-weekly.js"
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn weekly_summary_parsing() {
        let data = json!({
            "groups": [
                {
                    "displayName": "Gemini 4 Argon",
                    "buckets": [
                        {"window": "weekly", "remainingFraction": 0.5, "resetTime": "2026-01-08T00:00:00Z"},
                        {"window": "5h", "remainingFraction": 0.25, "resetTime": "2026-01-01T05:00:00Z"}
                    ]
                },
                {
                    "displayName": "Claude models",
                    "buckets": [
                        {"window": "weekly", "remainingFraction": 0.9, "resetTime": "2026-01-08T00:00:00Z"}
                    ]
                },
                {
                    "displayName": "Gemini",
                    "buckets": [
                        {"bucketId": "x-weekly", "remainingFraction": 0.1, "disabled": true},
                        {"bucketId": "y-five hour", "remainingFraction": 0.8, "disabled": true, "resetTime": "2026-01-01T00:00:00Z"}
                    ]
                }
            ]
        });
        let out = parse_weekly_quota_summary(Some(&data));
        let obj = out.as_object().unwrap();
        // Argon didahulukan atas Gemini generik (urutan GROUP_CONFIGS)
        assert_eq!(obj["gemini_argon_weekly"]["used"], json!(500.0));
        assert_eq!(obj["gemini_argon_weekly"]["remainingPercentage"], json!(50.0));
        assert_eq!(obj["gemini_argon_weekly"]["displayName"], json!("Gemini 4 Argon (Weekly)"));
        assert_eq!(obj["gemini_argon_session"]["remainingPercentage"], json!(25.0));
        assert_eq!(obj["claude_gpt_weekly"]["remainingPercentage"], json!(90.0));
        // disabled weekly di-skip; disabled session tetap ada dengan fraction 0
        assert!(!obj.contains_key("gemini_weekly"));
        assert_eq!(obj["gemini_session"]["remainingPercentage"], json!(0.0));
        // group tak dikenal / sampah
        assert_eq!(parse_weekly_quota_summary(None), json!({}));
        assert_eq!(parse_weekly_quota_summary(Some(&json!({"groups": "x"}))), json!({}));
        let nested = json!({"quotaSummary": {"groups": [{"displayName": "GPT things", "buckets": [{"window": "weekly", "remainingFraction": 1}]}]}});
        let out2 = parse_weekly_quota_summary(Some(&nested));
        assert_eq!(out2["claude_gpt_weekly"]["remainingPercentage"], json!(100.0));
    }

    #[test]
    fn first_bucket_wins() {
        let data = json!({
            "groups": [{
                "displayName": "Gemini",
                "buckets": [
                    {"window": "weekly", "remainingFraction": 0.4},
                    {"window": "weekly", "remainingFraction": 0.9}
                ]
            }]
        });
        let out = parse_weekly_quota_summary(Some(&data));
        assert_eq!(out["gemini_weekly"]["remainingPercentage"], json!(40.0));
    }
}
