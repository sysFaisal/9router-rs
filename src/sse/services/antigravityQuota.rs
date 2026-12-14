//! Port dari 9router `src/sse/services/antigravityQuota.js` — cache kuota
//! Antigravity in-memory + strike-based circuit breaker.
//! JS name mapping: getAntigravityModelFamily -> get_antigravity_model_family,
//! getAntigravityModelQuota -> get_antigravity_model_quota,
//! clearAntigravityStrikes -> clear_antigravity_strikes,
//! getAntigravityQuotaCache -> get_antigravity_quota_cache,
//! refreshAntigravityQuota -> refresh_antigravity_quota,
//! handleAntigravityQuotaError -> handle_antigravity_quota_error.
//!
//! ponytail: `resolveConnectionProxyConfig` belum terport — proxy options
//! dibaca dari field legacy `providerSpecificData` apa adanya (pool menyusul).
//! Cache `Map` JS menjadi `Mutex<HashMap>`; `get_antigravity_quota_cache`
//! mengembalikan snapshot clone (bukan reference hidup JS) — pemanggil
//! pre-filter membaca snapshot per request, perilaku sama untuk pembaca.

#![allow(dead_code)]

use std::collections::HashMap;
use std::sync::Mutex;

use serde_json::{json, Map, Value};

use crate::open_sse_services_usage_google::get_antigravity_usage;
use crate::open_sse_utils_proxy_fetch::ProxyOptions;

const MIN_REFRESH_INTERVAL_MS: i64 = 30_000;
const STRIKE_WINDOW_MS: i64 = 60_000;
const STRIKE_THRESHOLD: i64 = 3;
const STRIKE_BLOCK_MS: i64 = 15 * 60_000;

static QUOTA_CACHE: Mutex<Option<HashMap<String, Map<String, Value>>>> = Mutex::new(None);
static LAST_REFRESH_AT: Mutex<Option<HashMap<String, i64>>> = Mutex::new(None);
static STRIKE_COUNTS: Mutex<Option<HashMap<String, (i64, i64)>>> = Mutex::new(None);
static STRIKE_BLOCKS: Mutex<Option<HashMap<String, i64>>> = Mutex::new(None);

fn now_ms() -> i64 {
    chrono::Utc::now().timestamp_millis()
}

fn iso_ms(ms: i64) -> String {
    chrono::DateTime::from_timestamp_millis(ms)
        .map(|d| d.to_rfc3339_opts(chrono::SecondsFormat::Millis, true))
        .unwrap_or_default()
}

fn parse_iso_ms(s: &str) -> Option<i64> {
    chrono::DateTime::parse_from_rfc3339(s).ok().map(|d| d.timestamp_millis())
}

fn quota_cache() -> std::sync::MutexGuard<'static, Option<HashMap<String, Map<String, Value>>>> {
    QUOTA_CACHE.lock().unwrap()
}

fn get_cached(connection_id: &str) -> Option<Map<String, Value>> {
    quota_cache().as_ref().and_then(|m| m.get(connection_id).cloned())
}

fn set_cached(connection_id: &str, quotas: Map<String, Value>) {
    quota_cache()
        .get_or_insert_with(HashMap::new)
        .insert(connection_id.to_string(), quotas);
}

/// `applyActiveStrikeBlocks(connectionId, quotas)` asal.
fn apply_active_strike_blocks(connection_id: &str, quotas: &mut Map<String, Value>) {
    let now = now_ms();
    let prefix = format!("{connection_id}|");
    let mut blocks = STRIKE_BLOCKS.lock().unwrap();
    let blocks = blocks.get_or_insert_with(HashMap::new);
    let expired: Vec<String> = blocks
        .iter()
        .filter(|(_, until)| **until <= now)
        .map(|(k, _)| k.clone())
        .collect();
    for k in &expired {
        blocks.remove(k);
    }
    for (key, until) in blocks.iter() {
        if let Some(model) = key.strip_prefix(&prefix) {
            quotas.insert(
                model.to_string(),
                json!({ "remainingPercentage": 0, "resetAt": iso_ms(*until) }),
            );
        }
    }
}

/// `getAntigravityModelFamily(model)` asal.
pub fn get_antigravity_model_family(model: Option<&str>) -> Option<&'static str> {
    let model = model?;
    let clean_raw = match model.find('/') {
        Some(idx) => &model[idx + 1..],
        None => model,
    };
    let clean = clean_raw.to_lowercase();
    if clean.starts_with("claude-") || clean.starts_with("gpt-") || clean == "claude" {
        return Some("claude_gpt");
    }
    if (clean.starts_with("gemini-") && clean.contains("argon")) || clean == "gemini_argon" {
        return Some("gemini_argon");
    }
    if (clean.starts_with("gemini-") && !clean.contains("image")) || clean == "gemini" {
        return Some("gemini");
    }
    None
}

fn strip_tier_suffix(model: &str) -> String {
    // JS: replace(/\([^()]+\)\s*$/, "") lalu trim.
    let trimmed = model.trim_end();
    if trimmed.ends_with(')') {
        if let Some(open) = trimmed.rfind('(') {
            let inner = &trimmed[open + 1..trimmed.len() - 1];
            if !inner.contains('(') && !inner.contains(')') {
                return trimmed[..open].trim_end().to_string();
            }
        }
    }
    trimmed.to_string()
}

/// `getAntigravityModelQuota(quotas, model)` asal.
pub fn get_antigravity_model_quota(quotas: Option<&Map<String, Value>>, model: &str) -> Option<Value> {
    let quotas = quotas?;
    if model.is_empty() {
        return None;
    }
    let clean_model = strip_tier_suffix(match model.find('/') {
        Some(idx) => &model[idx + 1..],
        None => model,
    });
    let family = get_antigravity_model_family(Some(&clean_model));

    let mut candidates: Vec<Value> = Vec::new();
    if let Some(q) = quotas.get(&clean_model) {
        candidates.push(q.clone());
    }
    let tier_alias = |base: &str, alias: &str, quotas: &Map<String, Value>, out: &mut Vec<Value>| {
        if clean_model == base {
            if let Some(q) = quotas.get(alias) {
                out.push(q.clone());
            }
        }
    };
    tier_alias("gemini-4-carbon", "gemini-4-carbon-high", quotas, &mut candidates);
    tier_alias("gemini-4-argon", "gemini-4-argon-high", quotas, &mut candidates);
    tier_alias("gemini-4-neon", "gemini-4-neon-high", quotas, &mut candidates);
    tier_alias("gemini-4-hydrogen", "gemini-4-hydrogen-high", quotas, &mut candidates);
    if clean_model == "gemini-3.8-flash" {
        if let Some(q) = quotas.get("gemini-3.8-flash-medium") { candidates.push(q.clone()); }
    }
    if clean_model == "gemini-3.7-flash" {
        if let Some(q) = quotas.get("gemini-3.7-flash-medium") { candidates.push(q.clone()); }
    }
    if clean_model == "gemini-3.6-flash" {
        if let Some(q) = quotas.get("gemini-3.6-flash-medium") { candidates.push(q.clone()); }
    }
    if clean_model == "claude-sonnet-5-5" {
        if let Some(q) = quotas.get("claude-sonnet-5-5-medium").or_else(|| quotas.get("claude-sonnet-5-5-high")) {
            candidates.push(q.clone());
        }
    }
    if clean_model == "claude-opus-5-5" {
        if let Some(q) = quotas.get("claude-opus-5-5-medium").or_else(|| quotas.get("claude-opus-5-5-high")) {
            candidates.push(q.clone());
        }
    }

    let push_if = |key: &str, out: &mut Vec<Value>| {
        if let Some(q) = quotas.get(key) {
            out.push(q.clone());
        }
    };
    match family {
        Some("claude_gpt") => {
            push_if("claude_gpt_session", &mut candidates);
            push_if("claude_gpt_weekly", &mut candidates);
        }
        Some("gemini_argon") => {
            push_if("gemini_argon_session", &mut candidates);
            push_if("gemini_argon_weekly", &mut candidates);
            if !quotas.contains_key("gemini_argon_session") && !quotas.contains_key("gemini_argon_weekly") {
                push_if("gemini_session", &mut candidates);
                push_if("gemini_weekly", &mut candidates);
            }
        }
        Some("gemini") => {
            push_if("gemini_session", &mut candidates);
            push_if("gemini_weekly", &mut candidates);
        }
        _ => {}
    }

    if candidates.is_empty() {
        return None;
    }
    let now = now_ms();
    let mut exhausted: Vec<(Value, i64)> = Vec::new();
    for c in &candidates {
        if c.get("remainingPercentage").and_then(Value::as_f64).map(|r| r <= 0.0).unwrap_or(false) {
            let reset_ms = c.get("resetAt").and_then(Value::as_str).and_then(parse_iso_ms);
            match reset_ms {
                Some(r) if r > now => exhausted.push((c.clone(), r)),
                Some(_) => {}
                None => exhausted.push((c.clone(), 0)),
            }
        }
    }
    if !exhausted.is_empty() {
        exhausted.sort_by_key(|(_, ms)| std::cmp::Reverse(*ms));
        let (primary, _) = &exhausted[0];
        let mut out = Map::new();
        out.insert("used".to_string(), primary.get("used").cloned().unwrap_or(json!(1000)));
        out.insert("total".to_string(), primary.get("total").cloned().unwrap_or(json!(1000)));
        out.insert("remainingPercentage".to_string(), json!(0));
        out.insert("resetAt".to_string(), primary.get("resetAt").cloned().unwrap_or(Value::Null));
        out.insert(
            "displayName".to_string(),
            primary.get("displayName").cloned().filter(|v| !v.is_null()).unwrap_or_else(|| Value::String(clean_model.clone())),
        );
        return Some(Value::Object(out));
    }

    let mut valid: Vec<Value> = candidates
        .into_iter()
        .filter(|c| c.get("remainingPercentage").and_then(Value::as_f64).is_some())
        .collect();
    if valid.is_empty() {
        return None;
    }
    valid.sort_by(|a, b| {
        let ra = a.get("remainingPercentage").and_then(Value::as_f64).unwrap_or(f64::MAX);
        let rb = b.get("remainingPercentage").and_then(Value::as_f64).unwrap_or(f64::MAX);
        ra.partial_cmp(&rb).unwrap_or(std::cmp::Ordering::Equal)
    });
    valid.into_iter().next()
}

/// `clearAntigravityStrikes(connectionId, model)` asal.
pub fn clear_antigravity_strikes(connection_id: &str, model: &str) {
    let key = format!("{connection_id}|{model}");
    STRIKE_COUNTS.lock().unwrap().get_or_insert_with(HashMap::new).remove(&key);
    let until = STRIKE_BLOCKS.lock().unwrap().get_or_insert_with(HashMap::new).remove(&key);
    let Some(until) = until else { return };
    let iso = iso_ms(until);
    let Some(mut cached) = get_cached(connection_id) else { return };
    let reset_is = |v: Option<&Value>| v.and_then(|x| x.get("resetAt")).and_then(Value::as_str) == Some(iso.as_str());
    if reset_is(cached.get(model)) {
        cached.remove(model);
    }
    match get_antigravity_model_family(Some(model)) {
        Some("claude_gpt") if reset_is(cached.get("claude_gpt_session")) => {
            cached.remove("claude_gpt_session");
        }
        Some("gemini_argon") if reset_is(cached.get("gemini_argon_session")) => {
            cached.remove("gemini_argon_session");
        }
        Some("gemini") if reset_is(cached.get("gemini_session")) => {
            cached.remove("gemini_session");
        }
        _ => {}
    }
    set_cached(connection_id, cached);
}

/// `getAntigravityQuotaCache()` asal — snapshot (lihat doc modul).
pub fn get_antigravity_quota_cache() -> HashMap<String, Map<String, Value>> {
    quota_cache().as_ref().cloned().unwrap_or_default()
}

/// `refreshAntigravityQuota(connectionId, accessToken, providerSpecificData)` asal.
pub async fn refresh_antigravity_quota(
    connection_id: &str,
    access_token: &str,
    provider_specific_data: Option<&Value>,
) -> Option<Map<String, Value>> {
    let now = now_ms();
    let last_refresh = LAST_REFRESH_AT
        .lock()
        .unwrap()
        .as_ref()
        .and_then(|m| m.get(connection_id).copied())
        .unwrap_or(0);
    if now - last_refresh < MIN_REFRESH_INTERVAL_MS {
        let ago = ((now - last_refresh) / 1000).max(0);
        tracing::debug!("[AG_QUOTA] {} | skip refresh ({}s ago)", &connection_id[..connection_id.len().min(8)], ago);
        return get_cached(connection_id);
    }
    LAST_REFRESH_AT
        .lock()
        .unwrap()
        .get_or_insert_with(HashMap::new)
        .insert(connection_id.to_string(), now);
    do_refresh(connection_id, access_token, provider_specific_data).await
}

async fn do_refresh(
    connection_id: &str,
    access_token: &str,
    provider_specific_data: Option<&Value>,
) -> Option<Map<String, Value>> {
    let psd = provider_specific_data.cloned().unwrap_or(json!({}));
    let proxy_options = ProxyOptions::from_json(Some(&json!({
        "connectionProxyEnabled": psd.get("connectionProxyEnabled").cloned().unwrap_or(Value::Null),
        "connectionProxyUrl": psd.get("connectionProxyUrl").cloned().unwrap_or(Value::Null),
        "connectionNoProxy": psd.get("connectionNoProxy").cloned().unwrap_or(Value::Null),
        "vercelRelayUrl": psd.get("vercelRelayUrl").cloned().unwrap_or(Value::Null),
        "strictProxy": psd.get("strictProxy").cloned().unwrap_or(Value::Null),
    })));

    let usage = get_antigravity_usage(Some(access_token), provider_specific_data, Some(&proxy_options)).await;
    // 401/403 usage bisa membawa quotas kosong + message — pertahankan cache.
    let quotas = usage.as_object()?.get("quotas")?;
    if usage.get("message").map(|m| !m.is_null()).unwrap_or(false) {
        return None;
    }
    let mut quotas_map = quotas.as_object()?.clone();
    apply_active_strike_blocks(connection_id, &mut quotas_map);
    set_cached(connection_id, quotas_map.clone());
    Some(quotas_map)
}

/// `handleAntigravityQuotaError(...)` asal — strike breaker + cache-block.
pub async fn handle_antigravity_quota_error(
    connection_id: &str,
    status: u16,
    model: &str,
    access_token: &str,
    provider_specific_data: Option<&Value>,
) -> Option<i64> {
    tracing::info!(
        "[AG_QUOTA] {} | {} on {} — refreshing quota",
        &connection_id[..connection_id.len().min(8)], status, model
    );
    let quotas = refresh_antigravity_quota(connection_id, access_token, provider_specific_data).await;
    let quota = get_antigravity_model_quota(quotas.as_ref(), model);

    let optimistic = quota
        .as_ref()
        .and_then(|q| q.get("remainingPercentage").and_then(Value::as_f64))
        .map(|r| r > 0.0)
        .unwrap_or(false);
    if quota.is_none() || optimistic {
        let key = format!("{connection_id}|{model}");
        let now = now_ms();
        let (count, window_start) = {
            let mut guard = STRIKE_COUNTS.lock().unwrap();
            let map = guard.get_or_insert_with(HashMap::new);
            let strike = map.get(&key).copied();
            let window_start = strike
                .filter(|(_, ws)| now - *ws <= STRIKE_WINDOW_MS)
                .map(|(_, ws)| ws)
                .unwrap_or(now);
            let count = strike
                .filter(|(_, ws)| *ws == window_start)
                .map(|(c, _)| c + 1)
                .unwrap_or(1);
            map.insert(key.clone(), (count, window_start));
            (count, window_start)
        };
        let _ = window_start;
        if count >= STRIKE_THRESHOLD {
            STRIKE_COUNTS.lock().unwrap().get_or_insert_with(HashMap::new).remove(&key);
            let blocked_until = now + STRIKE_BLOCK_MS;
            let reading = quota
                .as_ref()
                .and_then(|q| q.get("remainingPercentage").and_then(Value::as_f64))
                .map(|r| format!("{}", r.round() as i64))
                .unwrap_or_else(|| "unknown".to_string());
            tracing::warn!(
                "[AG_QUOTA] {} | STRIKE_{} {} — {}x 429 (quota {}); CACHE_BLOCK 15m",
                &connection_id[..connection_id.len().min(8)], status, model, count, reading
            );
            let mut cached = get_cached(connection_id).unwrap_or_default();
            cached.insert(
                model.to_string(),
                json!({ "remainingPercentage": 0, "resetAt": iso_ms(blocked_until) }),
            );
            set_cached(connection_id, cached);
            STRIKE_BLOCKS.lock().unwrap().get_or_insert_with(HashMap::new).insert(key, blocked_until);
            return Some(blocked_until);
        }
        return None;
    }

    STRIKE_COUNTS
        .lock()
        .unwrap()
        .get_or_insert_with(HashMap::new)
        .remove(&format!("{connection_id}|{model}"));
    let quota = quota?;
    let reset_at = quota.get("resetAt").and_then(Value::as_str)?;
    let reset_ms = parse_iso_ms(reset_at)?;
    if reset_ms <= now_ms() {
        return None;
    }
    let mut cached = get_cached(connection_id).unwrap_or_default();
    cached.insert(
        model.to_string(),
        json!({ "remainingPercentage": 0, "resetAt": reset_at }),
    );
    set_cached(connection_id, cached);
    tracing::warn!(
        "[AG_QUOTA] {} | UPSTREAM_{} {} — quota exhausted; CACHE_BLOCK until {}",
        &connection_id[..connection_id.len().min(8)], status, model, reset_at
    );
    Some(reset_ms)
}

pub fn module_name() -> &'static str {
    "src/sse/services/antigravityQuota.js"
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn family_rules() {
        assert_eq!(get_antigravity_model_family(Some("claude-sonnet-4")), Some("claude_gpt"));
        assert_eq!(get_antigravity_model_family(Some("gemini-4-carbon")), Some("gemini"));
        assert_eq!(get_antigravity_model_family(Some("gemini-2.5-flash-image")), None);
        assert_eq!(get_antigravity_model_family(None), None);
    }

    #[test]
    fn exhausted_picks_latest_reset() {
        let mut q = Map::new();
        q.insert("gemini-pro".to_string(), json!({"remainingPercentage": 0, "resetAt": "2999-01-01T00:00:00.000Z"}));
        q.insert("gemini_session".to_string(), json!({"remainingPercentage": 10}));
        let got = get_antigravity_model_quota(Some(&q), "gemini-pro").unwrap();
        assert_eq!(got.get("remainingPercentage").unwrap(), &json!(0));
    }
}
