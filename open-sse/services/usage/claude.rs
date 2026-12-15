//! port dari 9router `open-sse/services/usage/claude.js` — Claude usage handler.
//!
//! Mapping: `getClaudeUsage -> get_claude_usage`,
//! `parseClaudeResetGrants -> parse_claude_reset_grants`,
//! `consumeClaudeResetGrant -> consume_claude_reset_grant`.
//! Cache TTL/dedup + cooldown 429 asal dipertahankan.
//! ponytail: `crypto.randomUUID()` asal -> `uuid::Uuid::new_v4()`;
//! `CLAUDE_CONFIG` dibaca dari registry via `u("claude")`.
//! `ANTHROPIC_API_VERSION`/`CLAUDE_CLI_VERSION` di-hardcode dari
//! `providers/shared.js` asal ("2023-06-01" / "2.1.337", terverifikasi).

#![allow(dead_code)]

use std::collections::HashMap;
use std::sync::Mutex;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde_json::{json, Value as JsonValue};

use crate::open_sse_services_usage_shared::{parse_reset_time, u};
use crate::open_sse_utils_proxy_fetch::{proxy_aware_fetch, ProxyAwareFetchOptions, ProxyOptions};
use crate::open_sse_executors::base::Headers;

const OAUTH_429_COOLDOWN_MS: u64 = 180_000;
const USAGE_CACHE_TTL_MS: u64 = 300_000;

fn now_ms() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0)
}

struct ClaudeConfig {
    oauth_usage_url: String,
    usage_url: String,
    settings_url: String,
    profile_url: String,
    reset_url: String,
    api_version: String,
    user_agent: String,
}

fn claude_config() -> ClaudeConfig {
    let c = u("claude");
    let get = |k: &str| c.get(k).and_then(JsonValue::as_str).unwrap_or("").to_string();
    ClaudeConfig {
        oauth_usage_url: get("oauthUrl"),
        usage_url: get("orgUrl"),
        settings_url: get("settingsUrl"),
        profile_url: get("profileUrl"),
        reset_url: get("resetUrl"),
        api_version: "2023-06-01".to_string(),
        user_agent: "claude-cli/2.1.337 (external, cli)".to_string(),
    }
}

#[derive(Clone)]
struct CacheEntry {
    result: Option<JsonValue>,
    expires_at: u64,
}

fn oauth_cooldown() -> &'static Mutex<HashMap<String, u64>> {
    static COOLDOWN: Mutex<Option<HashMap<String, u64>>> = Mutex::new(None);
    // Leak a OnceLock-backed map pattern is overkill here; use a static Mutex via lazy init below.
    let _ = COOLDOWN;
    oauth_cooldown_inner()
}

fn oauth_cooldown_inner() -> &'static Mutex<HashMap<String, u64>> {
    use std::sync::OnceLock;
    static MAP: OnceLock<Mutex<HashMap<String, u64>>> = OnceLock::new();
    MAP.get_or_init(|| Mutex::new(HashMap::new()))
}

fn usage_cache() -> &'static Mutex<HashMap<String, CacheEntry>> {
    use std::sync::OnceLock;
    static MAP: OnceLock<Mutex<HashMap<String, CacheEntry>>> = OnceLock::new();
    MAP.get_or_init(|| Mutex::new(HashMap::new()))
}

fn msg(message: impl Into<String>) -> JsonValue {
    json!({ "message": message.into() })
}

/// `parseClaudeResetGrants(block)` asal.
pub fn parse_claude_reset_grants(block: Option<&JsonValue>) -> JsonValue {
    let Some(block) = block.filter(|b| b.is_object()) else {
        return JsonValue::Null;
    };
    let eligible = block.get("eligible").and_then(JsonValue::as_bool).unwrap_or(false);
    let Some(grants_arr) = block.get("grants").and_then(JsonValue::as_array) else {
        return JsonValue::Null;
    };
    if !eligible {
        return JsonValue::Null;
    }
    let grants: Vec<&JsonValue> = grants_arr
        .iter()
        .filter(|g| {
            g.get("id").and_then(JsonValue::as_str).is_some_and(|s| !s.is_empty())
                && g.get("paused").and_then(JsonValue::as_bool) != Some(true)
                && crate::open_sse_services_usage_shared::js_number(g.get("resets_left")).map(|n| n > 0.0).unwrap_or(false)
        })
        .collect();
    let next_grant_id = block.get("next_grant_id").and_then(JsonValue::as_str);
    let next = grants
        .iter()
        .find(|g| {
            g.get("id").and_then(JsonValue::as_str) == next_grant_id && next_grant_id.is_some()
        })
        .or_else(|| grants.first())
        .copied();
    let available_count: f64 = grants
        .iter()
        .filter_map(|g| crate::open_sse_services_usage_shared::js_number(g.get("resets_left")))
        .sum();
    let mapped: Vec<JsonValue> = grants_arr
        .iter()
        .filter(|g| g.get("id").and_then(JsonValue::as_str).is_some_and(|s| !s.is_empty()))
        .map(|g| {
            json!({
                "id": g.get("id").cloned().unwrap_or(JsonValue::Null),
                "label": g.get("label").and_then(JsonValue::as_str).unwrap_or(""),
                "resetsLeft": crate::open_sse_services_usage_shared::js_number(g.get("resets_left")).map(|n| n as i64).unwrap_or(0),
                "resetsTotal": crate::open_sse_services_usage_shared::js_number(g.get("resets_total")).map(|n| n as i64).unwrap_or(0),
                "startsAt": g.get("starts_at").cloned().unwrap_or(JsonValue::Null),
                "endsAt": g.get("ends_at").cloned().unwrap_or(JsonValue::Null),
                "clears": if g.get("clears").and_then(JsonValue::as_array).is_some() { g.get("clears").cloned().unwrap() } else { json!([]) },
                "paused": g.get("paused").and_then(JsonValue::as_bool).unwrap_or(false),
                "usableNow": g.get("usable_now").and_then(JsonValue::as_bool).unwrap_or(false),
                "useRequiresLimit": g.get("use_requires_limit").and_then(JsonValue::as_bool).unwrap_or(true),
            })
        })
        .collect();
    json!({
        "availableCount": available_count as i64,
        "nextGrantId": next.and_then(|g| g.get("id")).cloned().unwrap_or(JsonValue::Null),
        "expiresAt": next.and_then(|g| g.get("ends_at")).cloned().unwrap_or(JsonValue::Null),
        "clears": next.and_then(|g| g.get("clears")).cloned().unwrap_or_else(|| json!([])),
        "cooldownUntil": block.get("cooldown_until").cloned().unwrap_or(JsonValue::Null),
        "weeklyResetsAt": block.get("weekly_resets_at").cloned().unwrap_or(JsonValue::Null),
        "grants": mapped,
    })
}

/// `getClaudeUsage(accessToken, proxyOptions, options)` asal.
pub async fn get_claude_usage(
    access_token: Option<&str>,
    proxy_options: Option<&ProxyOptions>,
    force: bool,
) -> JsonValue {
    let token = access_token.unwrap_or("");
    if !force && !token.is_empty() {
        if let Some(entry) = usage_cache().lock().unwrap().get(token).cloned() {
            if entry.expires_at > now_ms() {
                if let Some(result) = entry.result {
                    return result;
                }
            }
        }
    }
    let stale: Option<JsonValue> = if !force && !token.is_empty() {
        usage_cache().lock().unwrap().get(token).and_then(|e| e.result.clone())
    } else {
        None
    };
    let result = fetch_claude_usage_raw(access_token, proxy_options).await;
    if !token.is_empty() && result.get("quotas").is_some() {
        usage_cache().lock().unwrap().insert(
            token.to_string(),
            CacheEntry { result: Some(result.clone()), expires_at: now_ms() + USAGE_CACHE_TTL_MS },
        );
        return result;
    }
    if let Some(stale) = stale {
        return stale;
    }
    result
}

async fn fetch_claude_usage_raw(access_token: Option<&str>, proxy_options: Option<&ProxyOptions>) -> JsonValue {
    let token = access_token.unwrap_or("");
    let cfg = claude_config();
    // Cooldown check — guard di-scope agar tidak terbawa lintas .await
    // (future pemanggil harus Send).
    let cooldown_hit = {
        let cooldown = oauth_cooldown().lock().unwrap();
        cooldown.get(token).is_some_and(|until| now_ms() < *until)
    };
    if cooldown_hit {
        return get_claude_usage_legacy(access_token, proxy_options).await;
    }
    let mut headers = Headers::new();
    headers.set("Authorization", &format!("Bearer {token}"));
    headers.set("anthropic-beta", "oauth-2025-04-20");
    headers.set("anthropic-version", &cfg.api_version);
    headers.set("User-Agent", &cfg.user_agent);
    let options = ProxyAwareFetchOptions { method: Some("GET".to_string()), headers, body: None, ..Default::default() };
    let url = format!("{}?cedar_ember=1", cfg.oauth_usage_url);
    let response = match proxy_aware_fetch(&url, &options, proxy_options).await {
        Ok(r) => r,
        Err(e) => return msg(format!("Claude connected. Unable to fetch usage: {e}")),
    };
    let status = response.status().as_u16();
    if response.status().is_success() {
        let data: JsonValue = match response.json().await {
            Ok(v) => v,
            Err(e) => return msg(format!("Claude connected. Unable to fetch usage: {e}")),
        };
        let mut quotas = serde_json::Map::new();
        let has_util = |w: Option<&JsonValue>| -> bool {
            matches!(w, Some(v) if v.is_object() && v.get("utilization").and_then(JsonValue::as_f64).is_some())
        };
        let make_quota = |w: &JsonValue| {
            let used = w.get("utilization").and_then(JsonValue::as_f64).unwrap_or(0.0);
            let remaining = (100.0 - used).max(0.0);
            json!({
                "used": used,
                "total": 100,
                "remaining": remaining,
                "remainingPercentage": remaining,
                "resetAt": parse_reset_time(w.get("resets_at")).map(JsonValue::String).unwrap_or(JsonValue::Null),
                "unlimited": false,
            })
        };
        if has_util(data.get("five_hour")) {
            quotas.insert("session (5h)".to_string(), make_quota(data.get("five_hour").unwrap()));
        }
        if has_util(data.get("seven_day")) {
            quotas.insert("weekly (7d)".to_string(), make_quota(data.get("seven_day").unwrap()));
        }
        if let Some(obj) = data.as_object() {
            for (key, value) in obj {
                if key.starts_with("seven_day_") && key != "seven_day" && has_util(Some(value)) {
                    let model_name = key.strip_prefix("seven_day_").unwrap_or(key);
                    quotas.insert(format!("weekly {model_name} (7d)"), make_quota(value));
                }
            }
        }
        if let Some(limits) = data.get("limits").and_then(JsonValue::as_array) {
            for limit in limits {
                if limit.get("kind").and_then(JsonValue::as_str) != Some("weekly_scoped") {
                    continue;
                }
                let model_name = limit
                    .get("scope")
                    .and_then(|s| s.get("model"))
                    .and_then(|m| m.get("display_name"))
                    .and_then(JsonValue::as_str)
                    .unwrap_or("")
                    .trim()
                    .to_lowercase();
                if model_name.is_empty() {
                    continue;
                }
                let Some(percent) = limit.get("percent").and_then(JsonValue::as_f64) else {
                    continue;
                };
                let used = percent.clamp(0.0, 100.0);
                let remaining = (100.0 - used).max(0.0);
                quotas.insert(
                    format!("weekly {model_name} (7d)"),
                    json!({
                        "used": used,
                        "total": 100,
                        "remaining": remaining,
                        "remainingPercentage": remaining,
                        "resetAt": parse_reset_time(limit.get("resets_at")).map(JsonValue::String).unwrap_or(JsonValue::Null),
                        "unlimited": false,
                    }),
                );
            }
        }
        return json!({
            "plan": "Claude Code",
            "extraUsage": data.get("extra_usage").cloned().unwrap_or(JsonValue::Null),
            "resetCredits": parse_claude_reset_grants(data.get("cedar_ember")),
            "quotas": JsonValue::Object(quotas),
        });
    }
    if status == 429 {
        oauth_cooldown().lock().unwrap().insert(token.to_string(), now_ms() + OAUTH_429_COOLDOWN_MS);
    }
    get_claude_usage_legacy(access_token, proxy_options).await
}

async fn get_claude_usage_legacy(access_token: Option<&str>, proxy_options: Option<&ProxyOptions>) -> JsonValue {
    let token = access_token.unwrap_or("");
    let cfg = claude_config();
    let mut headers = Headers::new();
    headers.set("Authorization", &format!("Bearer {token}"));
    headers.set("anthropic-version", &cfg.api_version);
    let options = ProxyAwareFetchOptions { method: Some("GET".to_string()), headers: headers.clone(), body: None, ..Default::default() };
    let settings_response = match proxy_aware_fetch(&cfg.settings_url, &options, proxy_options).await {
        Ok(r) => r,
        Err(e) => return msg(format!("Claude connected. Unable to fetch usage: {e}")),
    };
    if settings_response.status().is_success() {
        let settings: JsonValue = match settings_response.json().await {
            Ok(v) => v,
            Err(e) => return msg(format!("Claude connected. Unable to fetch usage: {e}")),
        };
        if let Some(org_id) = settings.get("organization_id").and_then(JsonValue::as_str).filter(|s| !s.is_empty()) {
            let url = cfg.usage_url.replace("{org_id}", org_id);
            let options2 = ProxyAwareFetchOptions { method: Some("GET".to_string()), headers, body: None, ..Default::default() };
            if let Ok(usage_response) = proxy_aware_fetch(&url, &options2, proxy_options).await {
                if usage_response.status().is_success() {
                    if let Ok(usage) = usage_response.json::<JsonValue>().await {
                        return json!({
                            "plan": settings.get("plan").and_then(JsonValue::as_str).unwrap_or("Unknown"),
                            "organization": settings.get("organization_name").cloned().unwrap_or(JsonValue::Null),
                            "quotas": usage,
                        });
                    }
                }
            }
        }
        return json!({
            "plan": settings.get("plan").and_then(JsonValue::as_str).unwrap_or("Unknown"),
            "organization": settings.get("organization_name").cloned().unwrap_or(JsonValue::Null),
            "message": "Claude connected. Usage details require admin access.",
        });
    }
    msg("Claude connected. Usage API requires admin permissions.")
}

/// `consumeClaudeResetGrant(accessToken, grantId, proxyOptions)` asal.
/// Melempar (`Err`) persis asal.
pub async fn consume_claude_reset_grant(
    access_token: Option<&str>,
    grant_id: &str,
    proxy_options: Option<&ProxyOptions>,
) -> Result<JsonValue, String> {
    let Some(token) = access_token.filter(|s| !s.is_empty()) else {
        return Err("No Claude access token available. Please re-authorize the connection.".to_string());
    };
    if !is_valid_grant_id(grant_id) {
        return Err("Invalid reset grant id.".to_string());
    }
    let cfg = claude_config();
    let mut headers = Headers::new();
    headers.set("Authorization", &format!("Bearer {token}"));
    headers.set("anthropic-beta", "oauth-2025-04-20");
    headers.set("anthropic-version", &cfg.api_version);
    headers.set("User-Agent", &cfg.user_agent);
    headers.set("Content-Type", "application/json");
    let get_opts = ProxyAwareFetchOptions { method: Some("GET".to_string()), headers: headers.clone(), body: None, ..Default::default() };
    let profile_res = proxy_aware_fetch(&cfg.profile_url, &get_opts, proxy_options).await.map_err(|e| e.to_string())?;
    let profile_status = profile_res.status().as_u16();
    let profile: JsonValue = profile_res.json().await.unwrap_or(JsonValue::Null);
    let org_id = profile.get("organization").and_then(|o| o.get("uuid")).and_then(JsonValue::as_str).map(str::to_string);
    let Some(org_id) = org_id else {
        return Err(format!("Cannot resolve Claude organization ({profile_status})."));
    };
    let url = cfg.reset_url.replace("{org_id}", &org_id);
    let body = json!({
        "program": "cedar_ember",
        "grant_id": grant_id,
        "request_id": uuid::Uuid::new_v4().to_string(),
    })
    .to_string();
    let post_opts = ProxyAwareFetchOptions { method: Some("POST".to_string()), headers, body: Some(body.into_bytes()), ..Default::default() };
    let res = proxy_aware_fetch(&url, &post_opts, proxy_options).await.map_err(|e| e.to_string())?;
    let status = res.status().as_u16();
    let ok = res.status().is_success();
    let data: JsonValue = res.json().await.unwrap_or(JsonValue::Null);
    if !token.is_empty() {
        usage_cache().lock().unwrap().remove(token);
    }
    Ok(json!({
        "ok": ok && data.get("result").and_then(JsonValue::as_str) == Some("reset"),
        "status": status,
        "result": data.get("result").cloned().unwrap_or(JsonValue::Null),
        "reason": data.get("reason").cloned().unwrap_or(JsonValue::Null),
        "resetsLeft": data.get("resets_left").cloned().unwrap_or(JsonValue::Null),
        "message": data.get("error").and_then(|e| e.get("message")).cloned().unwrap_or(JsonValue::Null),
    }))
}

fn is_valid_grant_id(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 40
        && s.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-' || (b >= b'a' && b <= b'z'))
}

pub fn module_name() -> &'static str {
    "open-sse/services/usage/claude.js"
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_reset_grants_cases() {
        // tidak eligible / grants bukan array -> null
        assert_eq!(parse_claude_reset_grants(None), JsonValue::Null);
        assert_eq!(parse_claude_reset_grants(Some(&json!(null))), JsonValue::Null);
        assert_eq!(
            parse_claude_reset_grants(Some(&json!({"eligible": false, "grants": []}))),
            JsonValue::Null
        );
        assert_eq!(
            parse_claude_reset_grants(Some(&json!({"eligible": true}))),
            JsonValue::Null
        );
        // eligible dengan grants campuran: paused & resets_left 0 terfilter dari availableCount/next,
        // tapi daftar grants ter-mapping hanya yang punya id.
        let block = json!({
            "eligible": true,
            "next_grant_id": "g2",
            "cooldown_until": "2026-01-01T00:00:00Z",
            "weekly_resets_at": "2026-01-05T00:00:00Z",
            "grants": [
                {"id": "g1", "label": "Reset", "resets_left": 1, "resets_total": 3, "starts_at": "2026-01-01", "ends_at": "2026-01-02", "clears": ["five_hour"], "paused": false, "usable_now": true},
                {"id": "g2", "label": "", "resets_left": "2", "resets_total": 3, "ends_at": "2026-02-01", "clears": ["seven_day"], "paused": false},
                {"id": "g3", "resets_left": 5, "paused": true},
                {"id": "g4", "resets_left": 0},
                {"label": "no-id", "resets_left": 9}
            ]
        });
        let out = parse_claude_reset_grants(Some(&block));
        assert_eq!(out["availableCount"], json!(3));
        assert_eq!(out["nextGrantId"], json!("g2"));
        assert_eq!(out["expiresAt"], json!("2026-02-01"));
        assert_eq!(out["clears"], json!(["seven_day"]));
        assert_eq!(out["cooldownUntil"], json!("2026-01-01T00:00:00Z"));
        assert_eq!(out["weeklyResetsAt"], json!("2026-01-05T00:00:00Z"));
        let grants = out["grants"].as_array().unwrap();
        assert_eq!(grants.len(), 4);
        assert_eq!(grants[1]["resetsLeft"], json!(2));
        assert_eq!(grants[1]["useRequiresLimit"], json!(true));
        assert_eq!(grants[2]["paused"], json!(true));
    }

    #[test]
    fn grant_id_validation() {
        assert!(is_valid_grant_id("abc-123_X"));
        assert!(!is_valid_grant_id(""));
        assert!(!is_valid_grant_id("has space"));
        assert!(!is_valid_grant_id(&"a".repeat(41)));
    }
}
