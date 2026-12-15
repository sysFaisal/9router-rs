//! ponytail: port dari 9router `open-sse/services/oauthCredentialManager.js`
//!
//! `refreshTokenByProvider` asal kini terport penuh di
//! `crate::sse_services::token_refresh` (app side) dan
//! `open_sse_services_token_refresh_providers` (engine side); file ini
//! tetap menyediakan seam [`TokenRefresher`] untuk pemanggil engine-side
//! plus helper murni 1:1 (`TOKEN_EXPIRY_BUFFER_MS=300000`,
//! `REFRESH_LEAD_MS` dari `PROVIDER_OAUTH[id].refreshLeadMs` registry).
//! Single source untuk `maxRefreshAgeMs`/`trackRefreshAt`/`refreshLeadMs`
//! adalah `crate::registry` (field `oauth`), bukan hardcode baru.
//!
//! ponytail: proxy kini eksplisit — [`TokenRefresher::refresh_token_by_provider`]
//! dan [`refresh_provider_credentials`] menerima
//! `proxy_options: Option<&ProxyOptions>` (pola `refresh_access_token`).
//! Bila pemanggil memberi `None`, `refresh_provider_credentials` menurunkan
//! dari psd credentials via
//! `crate::open_sse_services_token_refresh::proxy_options_from_credentials`
//! (alias `connectionProxyPoolId` ikut; pool-only + strict tetap fail-closed
//! di `proxy_aware_fetch` downstream, tidak didowngrade ke direct di sini).
//! Upstream JS mencapai hal yang sama lewat global patchedFetch; di Rust
//! tidak ada global itu, jadi diteruskan eksplisit.

use crate::open_sse_config_providers::provider_oauth;
use crate::open_sse_utils_proxy_fetch::ProxyOptions;
use chrono::{DateTime, SecondsFormat, TimeZone, Utc};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::future::Future;
use std::pin::Pin;
use std::sync::{Arc, Mutex};

pub const TOKEN_EXPIRY_BUFFER_MS: i64 = 5 * 60 * 1000;

/// `CODEX_MAX_REFRESH_AGE_MS = PROVIDER_OAUTH["codex"]?.maxRefreshAgeMs` (8 hari).
pub fn codex_max_refresh_age_ms() -> Option<i64> {
    provider_oauth("codex").and_then(|o| o.get("maxRefreshAgeMs")).and_then(|v| v.as_i64().or_else(|| v.as_f64().map(|f| f as i64)))
}

/// `getRefreshLeadMs(provider)` asal (tokenRefresh.js): lead per-provider
/// dari registry, fallback kimi-coding -> kimi, lalu TOKEN_EXPIRY_BUFFER_MS.
pub fn get_refresh_lead_ms(provider: &str) -> i64 {
    if let Some(lead) = provider_oauth(provider)
        .and_then(|o| o.get("refreshLeadMs"))
        .and_then(|v| v.as_i64().or_else(|| v.as_f64().map(|f| f as i64)))
    {
        if lead != 0 {
            return lead;
        }
    }
    if provider == "kimi-coding" {
        if let Some(lead) = provider_oauth("kimi")
            .and_then(|o| o.get("refreshLeadMs"))
            .and_then(|v| v.as_i64().or_else(|| v.as_f64().map(|f| f as i64)))
        {
            if lead != 0 {
                return lead;
            }
        }
    }
    TOKEN_EXPIRY_BUFFER_MS
}

/// `isUnrecoverableRefreshError(result)` asal (tokenRefresh.js).
pub fn is_unrecoverable_refresh_error(result: Option<&Value>) -> bool {
    let Some(result) = result else { return false };
    if !result.is_object() {
        return false;
    }
    matches!(
        result.get("error").and_then(|v| v.as_str()),
        Some("unrecoverable_refresh_error")
            | Some("refresh_token_reused")
            | Some("invalid_request")
            | Some("invalid_grant")
    )
}

fn now_ms() -> i64 {
    Utc::now().timestamp_millis()
}

fn parse_time_ms(value: Option<&Value>) -> Option<i64> {
    let value = value?;
    match value {
        Value::Null => None,
        Value::Number(n) => {
            let n = n.as_i64().or_else(|| n.as_f64().map(|f| f as i64))?;
            Some(if n < 1_000_000_000_000 { n * 1000 } else { n })
        }
        Value::String(s) => {
            if s.is_empty() {
                return None;
            }
            parse_iso_ms_str(s)
        }
        _ => None,
    }
}

fn parse_iso_ms_str(s: &str) -> Option<i64> {
    if let Ok(dt) = DateTime::parse_from_rfc3339(s) {
        return Some(dt.timestamp_millis());
    }
    if let Ok(dt) = chrono::NaiveDateTime::parse_from_str(s, "%Y-%m-%dT%H:%M:%S%.f") {
        return Some(Utc.from_utc_datetime(&dt).timestamp_millis());
    }
    if let Ok(dt) = chrono::NaiveDate::parse_from_str(s, "%Y-%m-%d") {
        let naive = dt.and_hms_opt(0, 0, 0)?;
        return Some(naive.and_utc().timestamp_millis());
    }
    None
}

fn iso_ms(ms: i64) -> String {
    DateTime::from_timestamp_millis(ms)
        .unwrap_or_else(|| Utc::now())
        .to_rfc3339_opts(SecondsFormat::Millis, true)
        .replace("+00:00", "Z")
}

fn to_expires_at(expires_in: Option<&Value>, now: i64) -> Option<String> {
    let secs = expires_in.and_then(|v| v.as_i64().or_else(|| v.as_f64().map(|f| f as i64)))?;
    if secs == 0 {
        return None;
    }
    Some(iso_ms(now + secs * 1000))
}

/// `getCredentialExpiryMs(credentials)`.
pub fn get_credential_expiry_ms(credentials: Option<&Value>) -> Option<i64> {
    let c = credentials?;
    parse_time_ms(c.get("expiresAt").or_else(|| c.get("tokenExpiresAt")))
}

/// `getCredentialLastRefreshMs(credentials)`.
pub fn get_credential_last_refresh_ms(credentials: Option<&Value>) -> Option<i64> {
    let c = credentials?;
    parse_time_ms(
        c.get("lastRefreshAt")
            .or_else(|| c.get("lastRefresh"))
            .or_else(|| c.get("providerSpecificData").and_then(|d| d.get("lastRefreshAt"))),
    )
}

/// `isCodexRefreshStale(credentials, nowMs, maxAgeMs)`.
pub fn is_codex_refresh_stale(
    credentials: Option<&Value>,
    now: Option<i64>,
    max_age_ms: Option<i64>,
) -> bool {
    let now = now.unwrap_or_else(now_ms);
    let max_age = max_age_ms.or_else(codex_max_refresh_age_ms).unwrap_or(0);
    match get_credential_last_refresh_ms(credentials) {
        None => true,
        Some(last) => now - last >= max_age,
    }
}

/// `shouldRefreshCredentials(provider, credentials, nowMs)`.
pub fn should_refresh_credentials(provider: &str, credentials: Option<&Value>, now: Option<i64>) -> bool {
    let Some(credentials) = credentials else { return false };
    let now = now.unwrap_or_else(now_ms);
    if let Some(expires_at) = get_credential_expiry_ms(Some(credentials)) {
        if expires_at - now < get_refresh_lead_ms(provider) {
            return true;
        }
    }
    let max_age = provider_oauth(provider)
        .and_then(|o| o.get("maxRefreshAgeMs"))
        .and_then(|v| v.as_i64().or_else(|| v.as_f64().map(|f| f as i64)));
    let has_refresh_token = credentials
        .get("refreshToken")
        .and_then(|v| v.as_str())
        .map(|s| !s.is_empty())
        .unwrap_or(false);
    if max_age.is_some() && has_refresh_token && is_codex_refresh_stale(Some(credentials), Some(now), max_age) {
        return true;
    }
    false
}

/// `mergeProviderSpecificData(existing, next)`.
pub fn merge_provider_specific_data(existing: Option<&Value>, next: Option<&Value>) -> Value {
    let Some(next) = next else {
        return existing.cloned().unwrap_or(Value::Null);
    };
    if !next.is_object() {
        return existing.cloned().unwrap_or(Value::Null);
    }
    let mut out = match existing {
        Some(Value::Object(m)) => m.clone(),
        _ => serde_json::Map::new(),
    };
    if let Some(obj) = next.as_object() {
        for (k, v) in obj {
            out.insert(k.clone(), v.clone());
        }
    }
    Value::Object(out)
}

fn truthy_present(v: Option<&Value>) -> bool {
    match v {
        None | Some(Value::Null) => false,
        Some(Value::Bool(b)) => *b,
        Some(Value::String(s)) => !s.is_empty(),
        Some(Value::Number(n)) => n.as_f64().map(|f| f != 0.0).unwrap_or(false),
        Some(Value::Array(a)) => !a.is_empty(),
        Some(Value::Object(o)) => !o.is_empty(),
    }
}

/// `mergeRefreshedCredentials(provider, current, refreshed, nowMs)`.
pub fn merge_refreshed_credentials(
    provider: &str,
    current_credentials: Option<&Value>,
    refreshed_credentials: Option<&Value>,
    now: Option<i64>,
) -> Option<Value> {
    let refreshed = refreshed_credentials?;
    if is_unrecoverable_refresh_error(Some(refreshed)) {
        return Some(refreshed.clone());
    }
    let now = now.unwrap_or_else(now_ms);
    let now_iso = iso_ms(now);
    let mut next = serde_json::Map::new();

    for key in ["accessToken", "apiKey", "token"] {
        if truthy_present(refreshed.get(key)) {
            next.insert(key.to_string(), refreshed.get(key).cloned().unwrap());
        }
    }

    let refresh_token = refreshed
        .get("refreshToken")
        .filter(|v| !v.is_null())
        .or_else(|| current_credentials.and_then(|c| c.get("refreshToken")));
    if truthy_present(refresh_token) {
        next.insert("refreshToken".to_string(), refresh_token.unwrap().clone());
    }

    let id_token = refreshed
        .get("idToken")
        .filter(|v| !v.is_null())
        .or_else(|| current_credentials.and_then(|c| c.get("idToken")));
    if truthy_present(id_token) {
        next.insert("idToken".to_string(), id_token.unwrap().clone());
    }

    if truthy_present(refreshed.get("expiresIn")) {
        next.insert("expiresIn".to_string(), refreshed.get("expiresIn").cloned().unwrap());
        if let Some(expires_at) = to_expires_at(refreshed.get("expiresIn"), now) {
            next.insert("expiresAt".to_string(), Value::String(expires_at));
        }
    } else if truthy_present(refreshed.get("expiresAt")) {
        next.insert("expiresAt".to_string(), refreshed.get("expiresAt").cloned().unwrap());
    }

    if truthy_present(refreshed.get("projectId")) {
        next.insert("projectId".to_string(), refreshed.get("projectId").cloned().unwrap());
    }

    if truthy_present(refreshed.get("providerSpecificData")) {
        let merged = merge_provider_specific_data(
            current_credentials.and_then(|c| c.get("providerSpecificData")),
            refreshed.get("providerSpecificData"),
        );
        next.insert("providerSpecificData".to_string(), merged);
    }

    if truthy_present(refreshed.get("copilotToken")) {
        next.insert("copilotToken".to_string(), refreshed.get("copilotToken").cloned().unwrap());
    }
    if truthy_present(refreshed.get("copilotTokenExpiresAt")) {
        next.insert(
            "copilotTokenExpiresAt".to_string(),
            refreshed.get("copilotTokenExpiresAt").cloned().unwrap(),
        );
    }

    let track_refresh_at = provider_oauth(provider)
        .and_then(|o| o.get("trackRefreshAt"))
        .and_then(|v| v.as_bool())
        .unwrap_or(false);
    if track_refresh_at
        || truthy_present(next.get("accessToken"))
        || truthy_present(next.get("apiKey"))
        || truthy_present(next.get("token"))
        || truthy_present(next.get("refreshToken"))
        || truthy_present(next.get("copilotToken"))
    {
        let last_refresh = refreshed
            .get("lastRefreshAt")
            .filter(|v| truthy_present(Some(v)))
            .cloned()
            .unwrap_or_else(|| Value::String(now_iso));
        next.insert("lastRefreshAt".to_string(), last_refresh);
    }

    Some(Value::Object(next))
}

fn get_refresh_lock_key(provider: &str, credentials: Option<&Value>) -> String {
    let stable_id = credentials
        .and_then(|c| {
            c.get("connectionId")
                .or_else(|| c.get("id"))
                .or_else(|| c.get("email"))
                .or_else(|| c.get("name"))
                .and_then(|v| v.as_str())
                .map(str::to_string)
        })
        .or_else(|| {
            credentials
                .and_then(|c| c.get("refreshToken"))
                .and_then(|v| v.as_str())
                .map(|s| {
                    let chars: Vec<char> = s.chars().collect();
                    let start = chars.len().saturating_sub(16);
                    chars[start..].iter().collect::<String>()
                })
        })
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "default".to_string());
    format!("{provider}:{stable_id}")
}

type RefreshFuture = Pin<Box<dyn Future<Output = Option<Value>> + Send>>;

/// Seam eksternal `refreshTokenByProvider(provider, credentials, log)` asal.
/// Implementasi nyata ada di `crate::sse_services::token_refresh`; trait
/// ini dipertahankan untuk pemanggil engine-side yang butuh injeksi.
pub trait TokenRefresher: Send + Sync + 'static {
    fn refresh_token_by_provider(&self, provider: &str, credentials: &Value, proxy_options: Option<&ProxyOptions>) -> RefreshFuture;
}

/// `withCredentialRefreshLock(provider, credentials, refreshFn)` — dedup
/// single-flight per lock key. Closure sinkron `refresh_fn` mengembalikan
/// future hasil refresh; pemanggil async men-await future yang sama.
pub async fn with_credential_refresh_lock<F>(provider: &str, credentials: Option<&Value>, refresh_fn: F) -> Option<Value>
where
    F: FnOnce() -> RefreshFuture,
{
    static LOCKS: Mutex<Option<HashMap<String, Arc<tokio::sync::OnceCell<Option<Value>>>>>> = Mutex::new(None);
    let key = get_refresh_lock_key(provider, credentials);
    let cell = {
        let mut guard = LOCKS.lock().unwrap();
        let map = guard.get_or_insert_with(HashMap::new);
        map.entry(key.clone()).or_insert_with(|| Arc::new(tokio::sync::OnceCell::new())).clone()
    };
    if let Some(existing) = cell.get() {
        return existing.clone();
    }
    let result = refresh_fn().await;
    let _ = cell.set(result.clone());
    {
        let mut guard = LOCKS.lock().unwrap();
        if let Some(map) = guard.as_mut() {
            map.remove(&key);
        }
    }
    result
}

/// `refreshProviderCredentials(provider, credentials, log)` dengan seam refresher.
pub async fn refresh_provider_credentials(
    provider: &str,
    credentials: Option<&Value>,
    refresher: &'static dyn TokenRefresher,
    proxy_options: Option<&ProxyOptions>,
) -> Option<Value> {
    let credentials = credentials?;
    let provider_owned = provider.to_string();
    let credentials_owned = credentials.clone();
    // Teruskan proxy eksplisit pemanggil; bila None turunkan dari psd
    // credentials (semantik sama dengan src wrapper) supaya pemanggil
    // engine-side yang hanya membawa credentials tetap proxy-aware.
    let proxy_owned = proxy_options
        .cloned()
        .or_else(|| crate::open_sse_services_token_refresh::proxy_options_from_credentials(Some(credentials)));
    with_credential_refresh_lock(provider, Some(credentials), || {
        let refresher_ref: &'static dyn TokenRefresher = refresher;
        Box::pin(async move {
            let refreshed = refresher_ref
                .refresh_token_by_provider(&provider_owned, &credentials_owned, proxy_owned.as_ref())
                .await;
            merge_refreshed_credentials(&provider_owned, Some(&credentials_owned), refreshed.as_ref(), None)
        })
    })
    .await
}

pub fn module_name() -> &'static str {
    "open-sse/services/oauthCredentialManager.js"
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn expiry_and_stale() {
        let creds = json!({"expiresAt": 2000000000, "lastRefreshAt": 1000});
        assert_eq!(get_credential_expiry_ms(Some(&creds)), Some(2000000000000));
        assert_eq!(get_credential_last_refresh_ms(Some(&creds)), Some(1000000));
        // codex stale: last refresh 1s epoch vs maxAge 8 hari, now besar
        assert!(is_codex_refresh_stale(Some(&creds), Some(2_000_000_000_000), Some(691200000)));
        assert!(!is_codex_refresh_stale(Some(&creds), Some(1_001_000), Some(691200000)));
        assert!(should_refresh_credentials("codex", Some(&json!({"refreshToken":"r","expiresAt": 1000})), Some(2000)));
        let _ = json!({});
    }

    #[test]
    fn merge_rules() {
        let current = json!({"refreshToken":"old-refresh","idToken":"old-id","providerSpecificData":{"a":1}});
        let refreshed = json!({"accessToken":"new-access","expiresIn":3600,"providerSpecificData":{"b":2}});
        let merged = merge_refreshed_credentials("codex", Some(&current), Some(&refreshed), Some(1_700_000_000_000)).unwrap();
        assert_eq!(merged.get("accessToken").and_then(|v| v.as_str()), Some("new-access"));
        assert_eq!(merged.get("refreshToken").and_then(|v| v.as_str()), Some("old-refresh"));
        assert_eq!(
            merged.get("providerSpecificData"),
            Some(&json!({"a":1,"b":2}))
        );
        assert!(merged.get("expiresAt").and_then(|v| v.as_str()).is_some());
        assert!(merged.get("lastRefreshAt").is_some());
        // unrecoverable passthrough
        let bad = json!({"error":"invalid_grant"});
        assert_eq!(
            merge_refreshed_credentials("codex", Some(&current), Some(&bad), None),
            Some(bad.clone())
        );
        assert!(is_unrecoverable_refresh_error(Some(&bad)));
    }

    #[test]
    fn lead_ms_registry() {
        // claude refreshLeadMs 14400000 di registry; provider tak dikenal -> buffer
        assert_eq!(get_refresh_lead_ms("claude"), 14400000);
        assert_eq!(get_refresh_lead_ms("tidak-ada-xyz"), TOKEN_EXPIRY_BUFFER_MS);
        assert_eq!(codex_max_refresh_age_ms(), Some(691200000));
    }
}
