//! ponytail: port dari 9router `open-sse/services/accountFallback.js`

use crate::open_sse_config_error_config::{BACKOFF_CONFIG, ERROR_RULES, TRANSIENT_COOLDOWN_MS};
use chrono::{DateTime, SecondsFormat, Utc};
use serde_json::{Map, Value};
use std::sync::LazyLock;

/// BACKOFF_CONFIG asal berupa array `[base, max, maxLevel]` (config crate).
fn backoff_base() -> u64 {
    BACKOFF_CONFIG[0] as u64
}
fn backoff_max() -> u64 {
    BACKOFF_CONFIG[1] as u64
}
fn backoff_max_level() -> i64 {
    BACKOFF_CONFIG[2] as i64
}

fn iso_from_ms(ms: i64) -> String {
    DateTime::from_timestamp_millis(ms)
        .unwrap_or_else(|| Utc::now())
        .to_rfc3339_opts(SecondsFormat::Millis, true)
        .replace("+00:00", "Z")
}

fn parse_iso_ms(s: &str) -> Option<i64> {
    if s.is_empty() {
        return None;
    }
    // Date.parse JS menerima ISO + tanggal; chrono parse RFC3339 dulu.
    if let Ok(dt) = DateTime::parse_from_rfc3339(s) {
        return Some(dt.timestamp_millis());
    }
    // Format tanggal saja / tanpa timezone (Date.parse menganggap lokal untuk
    // "YYYY-MM-DD"); di Rust pakai naive UTC sebagai pendekatan jujur.
    if let Ok(dt) = chrono::NaiveDate::parse_from_str(s, "%Y-%m-%d") {
        let naive = dt.and_hms_opt(0, 0, 0)?;
        return Some(naive.and_utc().timestamp_millis());
    }
    None
}

fn now_ms() -> i64 {
    Utc::now().timestamp_millis()
}

/**
 * Calculate exponential backoff cooldown for rate limits (429)
 * Level 1: 1s, Level 2: 2s, Level 3: 4s... → max 4 min
 */
pub fn get_quota_cooldown(backoff_level: i64) -> u64 {
    let level = (backoff_level - 1).max(0) as u32;
    // Math.pow(2, level) — level besar tetap aman via saturating.
    let factor = 2u64.checked_pow(level).unwrap_or(u64::MAX);
    backoff_base().saturating_mul(factor).min(backoff_max())
}

/// Hasil `checkFallbackError` asal.
#[derive(Debug, Clone, PartialEq)]
pub struct FallbackDecision {
    pub should_fallback: bool,
    pub cooldown_ms: u64,
    pub new_backoff_level: Option<i64>,
    pub request_scoped: bool,
    pub model_scoped: bool,
}

fn error_text_lower(error_text: Option<&Value>) -> String {
    match error_text {
        None | Some(Value::Null) => String::new(),
        Some(v) => match v.as_str() {
            Some(s) => s.to_lowercase(),
            None => serde_json::to_string(v)
                .unwrap_or_default()
                .to_lowercase(),
        },
    }
}

/**
 * Check if error should trigger account fallback (switch to next account)
 * Config-driven: matches ERROR_RULES top-to-bottom (text rules first, then status)
 *
 * `shouldFallback` answers "is the CREDENTIAL at fault?" (account rotation).
 * `requestScoped` answers "is the REQUEST itself what this member rejected?"
 * (combo rotation). They are different questions: a context overflow or a
 * validation 400 means the credential is healthy but this member cannot serve
 * this request, so combo rotation must still try the next member.
 */
pub fn check_fallback_error(
    status: u16,
    error_text: Option<&Value>,
    backoff_level: i64,
    provider: Option<&str>,
) -> FallbackDecision {
    let lower = error_text_lower(error_text);

    for rule in ERROR_RULES {
        if rule.provider.is_some() && rule.provider != provider {
            continue;
        }
        // Text-based rule: match substring in error message
        if let Some(text) = rule.text {
            if !lower.is_empty() && lower.contains(text) {
                if rule.backoff {
                    let new_level = (backoff_level + 1).min(backoff_max_level());
                    return FallbackDecision {
                        should_fallback: true,
                        cooldown_ms: get_quota_cooldown(new_level),
                        new_backoff_level: Some(new_level),
                        request_scoped: false,
                        model_scoped: false,
                    };
                }
                return FallbackDecision {
                    should_fallback: true,
                    cooldown_ms: rule.cooldownMs.unwrap_or(0),
                    new_backoff_level: None,
                    request_scoped: false,
                    model_scoped: rule.modelScoped,
                };
            }
        }

        // Status-based rule: match HTTP status code
        if rule.status == Some(status) {
            if rule.backoff {
                let new_level = (backoff_level + 1).min(backoff_max_level());
                return FallbackDecision {
                    should_fallback: true,
                    cooldown_ms: get_quota_cooldown(new_level),
                    new_backoff_level: Some(new_level),
                    request_scoped: false,
                    model_scoped: false,
                };
            }
            return FallbackDecision {
                should_fallback: true,
                cooldown_ms: rule.cooldownMs.unwrap_or(0),
                new_backoff_level: None,
                request_scoped: false,
                model_scoped: false,
            };
        }
    }

    // Request-scoped client errors that matched no rule above: a 400 caused by the
    // request itself (context overflow, malformed body, unsupported parameter) says
    // nothing about the credential, so cooling the account down only removes a
    // healthy connection from rotation. With a single connection it is worse: every
    // later request in the window fails with a copy of this very error
    // ("all 1 accounts locked for <model> | lastError=[400]: ..."), which hides the
    // real cause from the caller and makes unrelated sessions look like they hit the
    // same limit. Hand the upstream error back for this request instead.
    // Account-scoped statuses keep their rules above (401/402/403/404/429), and the
    // text rules still win for rate-limit / quota / capacity wording.
    if (400..500).contains(&status) && status != 401 && status != 402 && status != 403 && status != 429 {
        return FallbackDecision {
            should_fallback: false,
            cooldown_ms: 0,
            new_backoff_level: None,
            request_scoped: true,
            model_scoped: false,
        };
    }

    // Default: transient cooldown for any unmatched error
    FallbackDecision {
        should_fallback: true,
        cooldown_ms: TRANSIENT_COOLDOWN_MS,
        new_backoff_level: None,
        request_scoped: false,
        model_scoped: false,
    }
}

/**
 * Check if account is currently unavailable (cooldown not expired)
 */
pub fn is_account_unavailable(unavailable_until: Option<&str>) -> bool {
    let Some(unavailable_until) = unavailable_until else {
        return false;
    };
    if unavailable_until.is_empty() {
        return false;
    }
    parse_iso_ms(unavailable_until).map(|t| t > now_ms()).unwrap_or(false)
}

/**
 * Calculate unavailable until timestamp
 */
pub fn get_unavailable_until(cooldown_ms: u64) -> String {
    iso_from_ms(now_ms() + cooldown_ms as i64)
}

/**
 * Get the earliest rateLimitedUntil from a list of accounts
 */
pub fn get_earliest_rate_limited_until(accounts: &[Value]) -> Option<String> {
    let mut earliest: Option<i64> = None;
    let now = now_ms();
    for acc in accounts {
        let Some(until_s) = acc.get("rateLimitedUntil").and_then(|v| v.as_str()) else {
            continue;
        };
        if until_s.is_empty() {
            continue;
        }
        let Some(until) = parse_iso_ms(until_s) else {
            continue;
        };
        if until <= now {
            continue;
        }
        if earliest.map(|e| until < e).unwrap_or(true) {
            earliest = Some(until);
        }
    }
    earliest.map(iso_from_ms)
}

/**
 * Format rateLimitedUntil to human-readable "reset after Xm Ys"
 */
pub fn format_retry_after(rate_limited_until: Option<&str>) -> String {
    let Some(rate_limited_until) = rate_limited_until else {
        return String::new();
    };
    if rate_limited_until.is_empty() {
        return String::new();
    }
    let Some(until) = parse_iso_ms(rate_limited_until) else {
        return String::new();
    };
    let diff_ms = until - now_ms();
    if diff_ms <= 0 {
        return "reset after 0s".to_string();
    }
    let total_sec = (diff_ms as f64 / 1000.0).ceil() as i64;
    let h = total_sec / 3600;
    let m = (total_sec % 3600) / 60;
    let s = total_sec % 60;
    let mut parts: Vec<String> = Vec::new();
    if h > 0 {
        parts.push(format!("{h}h"));
    }
    if m > 0 {
        parts.push(format!("{m}m"));
    }
    if s > 0 || parts.is_empty() {
        parts.push(format!("{s}s"));
    }
    format!("reset after {}", parts.join(" "))
}

/// Prefix for model lock flat fields on connection record
pub const MODEL_LOCK_PREFIX: &str = "modelLock_";

/// Special key used when no model is known (account-level lock)
pub const MODEL_LOCK_ALL: &str = "modelLock___all";

/** Build the flat field key for a model lock */
pub fn get_model_lock_key(model: Option<&str>) -> String {
    match model {
        Some(m) if !m.is_empty() => format!("{MODEL_LOCK_PREFIX}{m}"),
        _ => MODEL_LOCK_ALL.to_string(),
    }
}

/**
 * Check if a model lock on a connection is still active.
 * Reads flat field `modelLock_${model}` (or `modelLock___all` when model=null).
 */
pub fn is_model_lock_active(connection: &Value, model: Option<&str>) -> bool {
    let key = get_model_lock_key(model);
    let expiry = connection
        .get(&key)
        .and_then(|v| v.as_str())
        .or_else(|| connection.get(MODEL_LOCK_ALL).and_then(|v| v.as_str()));
    let Some(expiry) = expiry else {
        return false;
    };
    parse_iso_ms(expiry).map(|t| t > now_ms()).unwrap_or(false)
}

/**
 * Get earliest active model lock expiry across all modelLock_* fields.
 * Used for UI cooldown display.
 */
pub fn get_earliest_model_lock_until(connection: Option<&Value>) -> Option<String> {
    let connection = connection?;
    let obj = connection.as_object()?;
    let mut earliest: Option<i64> = None;
    let now = now_ms();
    for (key, val) in obj {
        if !key.starts_with(MODEL_LOCK_PREFIX) {
            continue;
        }
        let Some(s) = val.as_str() else { continue };
        let Some(t) = parse_iso_ms(s) else { continue };
        if t <= now {
            continue;
        }
        if earliest.map(|e| t < e).unwrap_or(true) {
            earliest = Some(t);
        }
    }
    earliest.map(iso_from_ms)
}

/**
 * Build update object to set a model lock on a connection.
 */
pub fn build_model_lock_update(model: Option<&str>, cooldown_ms: u64) -> Map<String, Value> {
    let mut map = Map::new();
    map.insert(
        get_model_lock_key(model),
        Value::String(get_unavailable_until(cooldown_ms)),
    );
    map
}

/**
 * Build update object to clear all model locks on a connection.
 */
pub fn build_clear_model_locks_update(connection: &Value) -> Map<String, Value> {
    let mut cleared = Map::new();
    if let Some(obj) = connection.as_object() {
        for key in obj.keys() {
            if key.starts_with(MODEL_LOCK_PREFIX) {
                cleared.insert(key.clone(), Value::Null);
            }
        }
    }
    cleared
}

/**
 * Filter available accounts (not in cooldown)
 */
pub fn filter_available_accounts(accounts: &[Value], exclude_id: Option<&str>) -> Vec<Value> {
    let now = now_ms();
    accounts
        .iter()
        .filter(|acc| {
            if let (Some(exclude), Some(id)) = (exclude_id, acc.get("id").and_then(|v| v.as_str())) {
                if !exclude.is_empty() && id == exclude {
                    return false;
                }
            }
            if let Some(until_s) = acc.get("rateLimitedUntil").and_then(|v| v.as_str()) {
                if let Some(until) = parse_iso_ms(until_s) {
                    if until > now {
                        return false;
                    }
                }
            }
            true
        })
        .cloned()
        .collect()
}

/**
 * Reset account state when request succeeds
 * Clears cooldown and resets backoff level to 0
 */
pub fn reset_account_state(account: &Value) -> Value {
    if account.is_null() {
        return account.clone();
    }
    let mut out = match account.as_object() {
        Some(obj) => obj.clone(),
        None => return account.clone(),
    };
    out.insert("rateLimitedUntil".to_string(), Value::Null);
    out.insert("backoffLevel".to_string(), Value::Number(0.into()));
    out.insert("lastError".to_string(), Value::Null);
    out.insert("status".to_string(), Value::String("active".to_string()));
    Value::Object(out)
}

/**
 * Apply error state to account
 */
pub fn apply_error_state(account: &Value, status: u16, error_text: &Value) -> Value {
    if account.is_null() {
        return account.clone();
    }
    let backoff_level = account
        .get("backoffLevel")
        .and_then(|v| v.as_i64())
        .unwrap_or(0);
    let decision = check_fallback_error(status, Some(error_text), backoff_level, None);
    let cooldown_ms = decision.cooldown_ms;
    let new_level = decision.new_backoff_level.unwrap_or(backoff_level);

    let mut out = match account.as_object() {
        Some(obj) => obj.clone(),
        None => return account.clone(),
    };
    out.insert(
        "rateLimitedUntil".to_string(),
        if cooldown_ms > 0 {
            Value::String(get_unavailable_until(cooldown_ms))
        } else {
            Value::Null
        },
    );
    out.insert(
        "backoffLevel".to_string(),
        Value::Number(new_level.into()),
    );
    let mut last_error = Map::new();
    last_error.insert("status".to_string(), Value::Number(status.into()));
    last_error.insert("message".to_string(), error_text.clone());
    last_error.insert(
        "timestamp".to_string(),
        Value::String(iso_from_ms(now_ms())),
    );
    out.insert("lastError".to_string(), Value::Object(last_error));
    out.insert("status".to_string(), Value::String("error".to_string()));
    Value::Object(out)
}

pub fn module_name() -> &'static str {
    "open-sse/services/accountFallback.js"
}

// Dipakai ONLY sebagai penanda konfigurasi ter-load (hindari unused warning
// bila pemanggil belum memakai LazyLock di atas).
#[allow(dead_code)]
fn _ensure_cfg_loaded() {
    let _ = LazyLock::new(|| backoff_base());
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn cooldown_levels() {
        // BACKOFF_CONFIG asal: base 2000, max 300000, maxLevel 15.
        assert_eq!(get_quota_cooldown(0), 2000);
        assert_eq!(get_quota_cooldown(1), 2000);
        assert_eq!(get_quota_cooldown(2), 4000);
        assert_eq!(get_quota_cooldown(3), 8000);
        assert_eq!(get_quota_cooldown(100), backoff_max());
    }

    #[test]
    fn fallback_classification() {
        // teks rate limit → backoff
        let d = check_fallback_error(429, Some(&json!("Rate limit exceeded")), 0, None);
        assert!(d.should_fallback);
        assert_eq!(d.new_backoff_level, Some(1));
        assert_eq!(d.cooldown_ms, 2000);
        // 401 → cooldown long (2 menit)
        let d = check_fallback_error(401, Some(&json!("unauthorized")), 0, None);
        assert!(d.should_fallback);
        assert_eq!(d.cooldown_ms, 2 * 60 * 1000);
        // 400 tanpa rule → request scoped, no fallback
        let d = check_fallback_error(400, Some(&json!("bad param")), 0, None);
        assert!(!d.should_fallback);
        assert!(d.request_scoped);
        assert_eq!(d.cooldown_ms, 0);
        // provider-scoped: codex text hanya untuk codex
        let msg = json!("model is not supported when using codex with a chatgpt account");
        let d = check_fallback_error(400, Some(&msg), 0, Some("codex"));
        assert_eq!(d.cooldown_ms, 30 * 60 * 1000);
        let d = check_fallback_error(400, Some(&msg), 0, Some("openai"));
        assert!(d.request_scoped);
        // 500 tak dikenal → transient 30s
        let d = check_fallback_error(500, Some(&json!("oops")), 0, None);
        assert!(d.should_fallback);
        assert_eq!(d.cooldown_ms, TRANSIENT_COOLDOWN_MS);
        // nvidia degraded → model scoped
        let d = check_fallback_error(400, Some(&json!("model degraded")), 0, Some("nvidia"));
        assert!(d.model_scoped);
        assert_eq!(d.cooldown_ms, 15 * 60 * 1000);
    }

    #[test]
    fn locks_and_filters() {
        assert_eq!(get_model_lock_key(Some("m1")), "modelLock_m1");
        assert_eq!(get_model_lock_key(None), MODEL_LOCK_ALL);
        let future = get_unavailable_until(60_000);
        let conn = json!({"modelLock_m1": future, "other": 1});
        assert!(is_model_lock_active(&conn, Some("m1")));
        assert!(is_account_unavailable(Some(&future)));
        assert!(!is_account_unavailable(None));
        let cleared = build_clear_model_locks_update(&conn);
        assert_eq!(cleared.get("modelLock_m1"), Some(&Value::Null));
        assert!(get_earliest_model_lock_until(Some(&conn)).is_some());

        let accounts = vec![
            json!({"id": "a"}),
            json!({"id": "b", "rateLimitedUntil": future}),
        ];
        let avail = filter_available_accounts(&accounts, Some("a"));
        assert!(avail.is_empty());
        let avail = filter_available_accounts(&accounts, None);
        assert_eq!(avail.len(), 1);
    }

    #[test]
    fn reset_and_apply() {
        let acc = json!({"id":"x","backoffLevel":3,"status":"error"});
        let r = reset_account_state(&acc);
        assert_eq!(r.get("status").and_then(|v| v.as_str()), Some("active"));
        assert_eq!(r.get("backoffLevel").and_then(|v| v.as_i64()), Some(0));
        let e = apply_error_state(&acc, 429, &json!("rate limit"));
        assert_eq!(e.get("backoffLevel").and_then(|v| v.as_i64()), Some(4));
        assert_eq!(e.get("status").and_then(|v| v.as_str()), Some("error"));
        assert!(e.get("rateLimitedUntil").and_then(|v| v.as_str()).is_some());
    }
}
