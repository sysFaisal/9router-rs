//! port dari 9router `open-sse/services/usage/minimax.js` — MiniMax Token/Coding Plan usage.
//!
//! Mapping: `getMiniMaxUsage -> get_mini_max_usage`,
//! `formatMiniMaxQuotaName -> format_mini_max_quota_name`,
//! `getMiniMaxProvidedPercent -> get_mini_max_provided_percent`,
//! `buildMiniMaxQuota -> build_mini_max_quota`,
//! `addMiniMaxQuota -> add_mini_max_quota`.
//! ponytail: regex `authLike` asal diimplementasikan manual (substring
//! case-insensitive); `urls` per provider dari registry `U(id).urls`.

#![allow(dead_code)]

use serde_json::{json, Map, Value as JsonValue};

use crate::open_sse_services_usage_shared::{parse_reset_time, u};
use crate::open_sse_utils_proxy_fetch::{proxy_aware_fetch, ProxyAwareFetchOptions, ProxyOptions};
use crate::open_sse_executors::base::Headers;
use chrono::{DateTime, Utc};

fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

/// Field snake_case atau camelCase (`model[snake] ?? model[camel]` asal).
fn field<'a>(model: &'a JsonValue, snake: &str, camel: &str) -> Option<&'a JsonValue> {
    if !model.is_object() {
        return None;
    }
    model.get(snake).filter(|v| !v.is_null()).or_else(|| model.get(camel).filter(|v| !v.is_null()))
}

fn model_name(model: &JsonValue) -> String {
    field(model, "model_name", "modelName")
        .and_then(JsonValue::as_str)
        .map(|s| s.trim().to_string())
        .unwrap_or_default()
}

/// `formatMiniMaxQuotaName(model)` asal.
pub fn format_mini_max_quota_name(model: &JsonValue) -> String {
    let raw = model_name(model);
    if raw.is_empty() {
        return "MiniMax".to_string();
    }
    if raw == "MiniMax-M*" || raw == "general" {
        return "M-series".to_string();
    }
    // replace /[_-]+/g -> " ", collapse \s+, trim, title-case \b\w, lalu patch
    // \bTo\b -> "to", \bTts\b -> "TTS", \bHd\b -> "HD" (urutan persis asal).
    let dashed: String = raw.chars().map(|c| if c == '_' || c == '-' { ' ' } else { c }).collect();
    let collapsed = dashed.split_whitespace().collect::<Vec<_>>().join(" ");
    let mut titled = String::new();
    let mut at_word_start = true;
    for ch in collapsed.chars() {
        if ch.is_alphanumeric() {
            if at_word_start {
                titled.extend(ch.to_uppercase());
            } else {
                titled.push(ch);
            }
            at_word_start = false;
        } else {
            titled.push(ch);
            at_word_start = true;
        }
    }
    // `\bTo\b`/`\bTts\b`/`\bHd\b` asal: kata utuh di mana pun (termasuk ujung
    // string) — bukan hanya diapit spasi; terapkan per kata.
    titled
        .split(' ')
        .map(|word| match word {
            "To" => "to",
            "Tts" => "TTS",
            "Hd" => "HD",
            other => other,
        })
        .collect::<Vec<_>>()
        .join(" ")
}

/// `getMiniMaxProvidedPercent(model, snake, camel)` asal (clamp 0..100).
pub fn get_mini_max_provided_percent(model: &JsonValue, snake: &str, camel: &str) -> Option<f64> {
    let raw = field(model, snake, camel)?;
    let n = crate::open_sse_services_usage_shared::js_number(Some(raw))?;
    if !n.is_finite() {
        return None;
    }
    Some(n.clamp(0.0, 100.0))
}

fn session_total(model: &JsonValue) -> f64 {
    let v = field(model, "current_interval_total_count", "currentIntervalTotalCount")
        .and_then(|v| crate::open_sse_services_usage_shared::js_number(Some(v)))
        .unwrap_or(0.0);
    v.max(0.0)
}

fn weekly_total(model: &JsonValue) -> f64 {
    let v = field(model, "current_weekly_total_count", "currentWeeklyTotalCount")
        .and_then(|v| crate::open_sse_services_usage_shared::js_number(Some(v)))
        .unwrap_or(0.0);
    v.max(0.0)
}

/// `hasMiniMaxQuota(model)` asal.
pub fn has_mini_max_quota(model: &JsonValue) -> bool {
    if session_total(model) > 0.0 || weekly_total(model) > 0.0 {
        return true;
    }
    if get_mini_max_provided_percent(model, "current_interval_remaining_percent", "currentIntervalRemainingPercent").is_some() {
        return true;
    }
    if get_mini_max_provided_percent(model, "current_weekly_remaining_percent", "currentWeeklyRemainingPercent").is_some() {
        return true;
    }
    false
}

fn get_reset_at(model: &JsonValue, captured_at_ms: i64, remains_snake: &str, remains_camel: &str, end_snake: &str, end_camel: &str) -> Option<String> {
    let remains_ms = field(model, remains_snake, remains_camel)
        .and_then(|v| crate::open_sse_services_usage_shared::js_number(Some(v)))
        .unwrap_or(0.0);
    if remains_ms > 0.0 {
        let ms = captured_at_ms as f64 + remains_ms;
        return crate::open_sse_services_usage_shared::iso_from_ms(ms);
    }
    let end_value = field(model, end_snake, end_camel).cloned();
    end_value.as_ref().and_then(|v| parse_reset_time(Some(v)))
}

fn provided_percentage(provided: Option<f64>, remaining: f64, total: f64) -> f64 {
    if let Some(p) = provided {
        if p.is_finite() {
            return p.clamp(0.0, 100.0);
        }
    }
    if total > 0.0 {
        (remaining / total * 100.0).clamp(0.0, 100.0)
    } else {
        0.0
    }
}

/// `buildMiniMaxQuota(total, count, resetAt, countMeansRemaining, providedPercent)` asal.
pub fn build_mini_max_quota(total: f64, count: f64, reset_at: Option<String>, count_means_remaining: bool, provided_percent: Option<f64>) -> JsonValue {
    let safe_total = total.max(0.0);
    let used = if count_means_remaining {
        (safe_total - count).max(0.0)
    } else {
        count.max(0.0).min(safe_total)
    };
    let remaining = (safe_total - used).max(0.0);
    let remaining_percentage = provided_percentage(provided_percent, remaining, safe_total);
    json!({
        "used": used,
        "total": safe_total,
        "remaining": remaining,
        "remainingPercentage": remaining_percentage,
        "resetAt": reset_at.map(JsonValue::String).unwrap_or(JsonValue::Null),
        "unlimited": false,
    })
}

#[allow(clippy::too_many_arguments)]
fn add_mini_max_quota(
    quotas: &mut Map<String, JsonValue>,
    key: &str,
    model: &JsonValue,
    get_total: fn(&JsonValue) -> f64,
    count_snake: &str,
    count_camel: &str,
    percent_snake: &str,
    percent_camel: &str,
    reset_args: (i64, &'static str, &'static str, &'static str, &'static str),
    count_means_remaining: bool,
) {
    let total = get_total(model);
    let provided_percent = get_mini_max_provided_percent(model, percent_snake, percent_camel);
    if total <= 0.0 && provided_percent.is_none() {
        return;
    }
    let count = field(model, count_snake, count_camel)
        .and_then(|v| crate::open_sse_services_usage_shared::js_number(Some(v)))
        .unwrap_or(0.0)
        .max(0.0);
    let (effective_total, effective_count) = if total <= 0.0 {
        let pct = provided_percent.unwrap_or(0.0);
        let eff_count = if count_means_remaining {
            (100.0 * (pct / 100.0)).round()
        } else {
            (100.0 * (1.0 - pct / 100.0)).round()
        };
        (100.0, eff_count)
    } else {
        (total, count)
    };
    let (captured_at_ms, rs, rc, es, ec) = reset_args;
    let reset_at = get_reset_at(model, captured_at_ms, rs, rc, es, ec);
    quotas.insert(
        key.to_string(),
        build_mini_max_quota(effective_total, effective_count, reset_at, count_means_remaining, provided_percent),
    );
}

fn usage_urls(provider: &str) -> Vec<String> {
    u(provider)
        .get("urls")
        .and_then(JsonValue::as_array)
        .map(|a| a.iter().filter_map(|v| v.as_str().map(str::to_string)).collect())
        .unwrap_or_default()
}

fn is_auth_like(text: &str) -> bool {
    let lower = text.to_lowercase();
    ["token plan", "coding plan", "invalid api key", "invalid key", "unauthorized", "inactive"]
        .iter()
        .any(|needle| lower.contains(needle))
}

/// `getMiniMaxUsage(apiKey, provider, proxyOptions)` asal.
pub async fn get_mini_max_usage(
    api_key: Option<&str>,
    provider: &str,
    proxy_options: Option<&ProxyOptions>,
) -> JsonValue {
    let Some(api_key) = api_key.filter(|s| !s.is_empty()) else {
        return json!({ "message": "MiniMax API key not available." });
    };
    let urls = usage_urls(provider);
    let mut last_error_message = String::new();
    for (index, usage_url) in urls.iter().enumerate() {
        let can_fallback = index + 1 < urls.len();
        let mut headers = Headers::new();
        headers.set("Authorization", &format!("Bearer {api_key}"));
        headers.set("Accept", "application/json");
        headers.set("Content-Type", "application/json");
        let options = ProxyAwareFetchOptions { method: Some("GET".to_string()), headers, body: None, ..Default::default() };
        let response = match proxy_aware_fetch(usage_url, &options, proxy_options).await {
            Ok(r) => r,
            Err(e) => {
                last_error_message = e;
                if can_fallback {
                    continue;
                }
                break;
            }
        };
        let status = response.status().as_u16();
        let raw_text = response.text().await.unwrap_or_default();
        let payload: JsonValue = if raw_text.is_empty() {
            json!({})
        } else {
            serde_json::from_str(&raw_text).unwrap_or(json!({}))
        };
        let base_resp = payload
            .get("base_resp")
            .or_else(|| payload.get("baseResp"))
            .filter(|v| v.is_object())
            .cloned()
            .unwrap_or(json!({}));
        let api_status_code = base_resp
            .get("status_code")
            .or_else(|| base_resp.get("statusCode"))
            .and_then(|v| crate::open_sse_services_usage_shared::js_number(Some(v)))
            .unwrap_or(0.0) as i64;
        let api_status_message = base_resp
            .get("status_msg")
            .or_else(|| base_resp.get("statusMsg"))
            .and_then(JsonValue::as_str)
            .unwrap_or("")
            .trim()
            .to_string();
        let combined = format!("{api_status_message} {raw_text}").trim().to_string();
        let auth_like = is_auth_like(&combined);
        if status == 401 || status == 403 || api_status_code == 1004 || auth_like {
            return json!({ "message": "MiniMax API key invalid or inactive. Use an active Token/Coding Plan key." });
        }
        if !(200..300).contains(&status) {
            last_error_message = format!("MiniMax usage endpoint error ({status})");
            if (status == 404 || status == 405 || status >= 500) && can_fallback {
                continue;
            }
            return json!({ "message": format!("MiniMax connected. {last_error_message}") });
        }
        if api_status_code != 0 {
            let m = if api_status_message.is_empty() {
                "Upstream quota API error".to_string()
            } else {
                api_status_message
            };
            return json!({ "message": format!("MiniMax connected. {m}") });
        }
        let model_remains = payload.get("model_remains").or_else(|| payload.get("modelRemains"));
        let all_models = model_remains.and_then(JsonValue::as_array).cloned().unwrap_or_default();
        let quota_models: Vec<JsonValue> = all_models.into_iter().filter(|m| has_mini_max_quota(m)).collect();
        if quota_models.is_empty() {
            return json!({ "message": "MiniMax connected. No quota data was returned." });
        }
        let captured_at_ms = now_ms();
        let count_means_remaining = usage_url.contains("/coding_plan/remains");
        let mut quotas = Map::new();
        for model in &quota_models {
            let display_name = format_mini_max_quota_name(model);
            add_mini_max_quota(
                &mut quotas,
                &format!("{display_name} (5h)"),
                model,
                session_total,
                "current_interval_usage_count",
                "currentIntervalUsageCount",
                "current_interval_remaining_percent",
                "currentIntervalRemainingPercent",
                (captured_at_ms, "remains_time", "remainsTime", "end_time", "endTime"),
                count_means_remaining,
            );
            add_mini_max_quota(
                &mut quotas,
                &format!("{display_name} (7d)"),
                model,
                weekly_total,
                "current_weekly_usage_count",
                "currentWeeklyUsageCount",
                "current_weekly_remaining_percent",
                "currentWeeklyRemainingPercent",
                (captured_at_ms, "weekly_remains_time", "weeklyRemainsTime", "weekly_end_time", "weeklyEndTime"),
                count_means_remaining,
            );
        }
        if quotas.is_empty() {
            return json!({ "message": "MiniMax connected. Unable to extract quota usage." });
        }
        return json!({ "quotas": JsonValue::Object(quotas) });
    }
    if last_error_message.is_empty() {
        json!({ "message": "MiniMax connected. Unable to fetch usage." })
    } else {
        json!({ "message": format!("MiniMax connected. Unable to fetch usage: {last_error_message}") })
    }
}

#[allow(dead_code)]
fn _unused(_dt: DateTime<Utc>) {}

pub fn module_name() -> &'static str {
    "open-sse/services/usage/minimax.js"
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quota_name_formatting() {
        assert_eq!(format_mini_max_quota_name(&json!({})), "MiniMax");
        assert_eq!(format_mini_max_quota_name(&json!({"model_name": "MiniMax-M*"})), "M-series");
        assert_eq!(format_mini_max_quota_name(&json!({"modelName": "general"})), "M-series");
        assert_eq!(format_mini_max_quota_name(&json!({"model_name": "minimax-m2"})), "Minimax M2");
        assert_eq!(format_mini_max_quota_name(&json!({"model_name": "image_to_hd"})), "Image to HD");
    }

    #[test]
    fn percent_only_bucket() {
        // M-series: count=0, percent saja -> total dinormalisasi 100 (asal)
        let model = json!({
            "model_name": "MiniMax-M*",
            "current_interval_remaining_percent": 75,
            "current_weekly_remaining_percent": 50,
            "remains_time": 1800000,
            "weekly_remains_time": 86400000
        });
        assert!(has_mini_max_quota(&model));
        // countMeansRemaining=true (coding_plan/remains)
        let mut quotas = Map::new();
        add_mini_max_quota(
            &mut quotas,
            "M-series (5h)",
            &model,
            session_total,
            "current_interval_usage_count",
            "currentIntervalUsageCount",
            "current_interval_remaining_percent",
            "currentIntervalRemainingPercent",
            (1700000000000, "remains_time", "remainsTime", "end_time", "endTime"),
            true,
        );
        let q = &quotas["M-series (5h)"];
        assert_eq!(q["total"], json!(100.0));
        assert_eq!(q["used"], json!(25.0));
        assert_eq!(q["remaining"], json!(75.0));
        assert_eq!(q["remainingPercentage"], json!(75.0));
        // remains_time > 0 -> resetAt dari captured + remains
        assert_eq!(q["resetAt"], json!("2023-11-14T22:43:20.000Z"));
        // countMeansRemaining=false (token-plan lane): used sintetik = 100 - pct
        let mut quotas2 = Map::new();
        add_mini_max_quota(
            &mut quotas2,
            "M-series (5h)",
            &model,
            session_total,
            "current_interval_usage_count",
            "currentIntervalUsageCount",
            "current_interval_remaining_percent",
            "currentIntervalRemainingPercent",
            (1700000000000, "remains_time", "remainsTime", "end_time", "endTime"),
            false,
        );
        assert_eq!(quotas2["M-series (5h)"]["used"], json!(25.0));
    }

    #[test]
    fn count_based_bucket() {
        let model = json!({
            "model_name": "MiniMax-M2",
            "current_interval_total_count": 1000,
            "current_interval_usage_count": 300,
            "current_weekly_total_count": 5000,
            "current_weekly_usage_count": 1000,
            "end_time": "2026-01-01T00:00:00Z"
        });
        assert!(has_mini_max_quota(&model));
        let mut quotas = Map::new();
        add_mini_max_quota(
            &mut quotas,
            "X (5h)",
            &model,
            session_total,
            "current_interval_usage_count",
            "currentIntervalUsageCount",
            "current_interval_remaining_percent",
            "currentIntervalRemainingPercent",
            (1700000000000, "remains_time", "remainsTime", "end_time", "endTime"),
            false,
        );
        assert_eq!(quotas["X (5h)"]["used"], json!(300.0));
        assert_eq!(quotas["X (5h)"]["remainingPercentage"], json!(70.0));
        assert_eq!(quotas["X (5h)"]["resetAt"], json!("2026-01-01T00:00:00.000Z"));
        // tanpa percent & total 0 -> tidak ada baris
        let mut empty = Map::new();
        add_mini_max_quota(
            &mut empty,
            "Y (5h)",
            &json!({"model_name": "z"}),
            session_total,
            "current_interval_usage_count",
            "currentIntervalUsageCount",
            "current_interval_remaining_percent",
            "currentIntervalRemainingPercent",
            (1700000000000, "remains_time", "remainsTime", "end_time", "endTime"),
            false,
        );
        assert!(empty.is_empty());
    }

    #[test]
    fn auth_like_detection() {
        assert!(is_auth_like("Invalid API Key"));
        assert!(is_auth_like("token plan expired"));
        assert!(!is_auth_like("quota exceeded"));
    }
}
