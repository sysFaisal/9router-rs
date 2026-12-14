//! port dari 9router `open-sse/services/usage/xiaomi-mimo.js` — Xiaomi MiMo usage.
//!
//! Mapping: `getXiaomiMimoUsage -> get_xiaomi_mimo_usage`.
//! ponytail: `getMimoAccountUsage` asal dari
//! `crate::open_sse_executors::mimo_account` (deklarasi tunggal di
//! `executors/index.rs`); hasil `{percent, resetDate, resetAt}` atau `{error}`.

#![allow(dead_code)]

use serde_json::{json, Value as JsonValue};

use crate::open_sse_services_usage_shared::{fetch_with_timeout, parse_reset_time};
use crate::open_sse_utils_proxy_fetch::{ProxyAwareFetchOptions, ProxyOptions};
use crate::open_sse_executors::base::Headers;

const USAGE_URL: &str = "https://aistudio.xiaomimimo.com/open-apis/v1/user/usage";
const PLAN: &str = "Xiaomi MiMo Desktop";

fn weekly_quota(percent: f64, reset_at: Option<String>) -> JsonValue {
    let remaining = percent.round().clamp(0.0, 100.0) as i64;
    json!({
        "Weekly": {
            "used": 100 - remaining,
            "total": 100,
            "remainingPercentage": remaining,
            "resetAt": reset_at.map(JsonValue::String).unwrap_or(JsonValue::Null),
            "unlimited": false,
        }
    })
}

/// Reset dari jalur akun asal: `resetAt` (epoch detik) menang atas `resetDate`.
/// `resetDate` "YYYY-MM-DD" -> midnight UTC ISO (pakai parse_reset_time agar
/// bentuk sama persis ISO asal; asal: `new Date(`${d}T00:00:00Z`).toISOString()`).
pub fn account_reset_at(account: &JsonValue) -> Option<String> {
    if let Some(secs) = account.get("resetAt").and_then(JsonValue::as_f64).filter(|n| *n > 0.0 && n.is_finite()) {
        return crate::open_sse_services_usage_shared::iso_from_ms(secs * 1000.0);
    }
    if let Some(date) = account.get("resetDate").and_then(JsonValue::as_str) {
        let combined = format!("{date}T00:00:00Z");
        return parse_reset_time(Some(&JsonValue::String(combined)));
    }
    None
}

/// `getXiaomiMimoUsage(accessToken, providerSpecificData, proxyOptions)` asal.
pub async fn get_xiaomi_mimo_usage(
    access_token: Option<&str>,
    provider_specific_data: Option<&JsonValue>,
    proxy_options: Option<&ProxyOptions>,
) -> JsonValue {
    // Jalur utama: kuota mingguan dari sesi akun (asli `{error}` bila tak ada).
    let account = crate::open_sse_executors::mimo_account::get_mimo_account_usage(
        provider_specific_data,
        proxy_options,
    )
    .await;
    if let Some(percent) = account
        .get("percent")
        .and_then(JsonValue::as_f64)
        .filter(|n| n.is_finite())
    {
        return json!({
            "plan": PLAN,
            "quotas": weekly_quota(percent, account_reset_at(&account)),
        });
    }

    // Fallback: sk- key tidak bisa membaca kuota; tetapi jalur fallback asal
    // tetap dicoba (endpoint lain) sebelum menyerah dengan pesan jelas.
    let key = access_token
        .filter(|s| !s.is_empty())
        .or_else(|| {
            provider_specific_data
                .and_then(|p| p.get("apiKey"))
                .and_then(JsonValue::as_str)
                .filter(|s| !s.is_empty())
        });
    let Some(key) = key.filter(|s| !s.trim().is_empty()) else {
        return json!({ "message": "Xiaomi MiMo Desktop not connected. Add credentials to view usage." });
    };

    let mut headers = Headers::new();
    headers.set("Authorization", &format!("Bearer {}", key.trim()));
    headers.set("X-Mimo-Source", "mimocode-cli");
    headers.set("Accept", "application/json");
    let options = ProxyAwareFetchOptions {
        method: Some("GET".to_string()),
        headers,
        body: None,
        ..Default::default()
    };
    let response = match fetch_with_timeout(USAGE_URL, &options, 10000, proxy_options).await {
        Ok(r) => r,
        Err(e) => return json!({ "message": format!("Xiaomi MiMo Desktop usage error: {e}") }),
    };
    let status = response.status().as_u16();
    if status == 401 {
        return json!({
            "plan": PLAN,
            "message": "Weekly quota requires Xiaomi account session. API key alone is insufficient.",
        });
    }
    if !response.status().is_success() {
        return json!({
            "plan": PLAN,
            "message": format!("Usage API error ({status})"),
        });
    }
    let data: Option<JsonValue> = response.json().await.ok();
    let Some(data) = data.filter(|d| d.is_object()) else {
        return json!({ "plan": PLAN, "message": "Usage endpoint returned unexpected response." });
    };
    if data.get("code").and_then(JsonValue::as_i64) != Some(0)
        || data.get("data").is_none_or(|d| d.is_null())
    {
        return json!({ "plan": PLAN, "message": "Usage endpoint returned unexpected response." });
    }
    let inner = data.get("data").cloned().unwrap_or(JsonValue::Null);
    let Some(percent) = inner
        .get("percent")
        .and_then(JsonValue::as_f64)
        .filter(|n| n.is_finite())
    else {
        return json!({ "plan": PLAN, "message": "Usage data missing percent field." });
    };
    // ponytail: asal hanya resetDate di jalur fallback (bukan resetAt epoch) —
    // dipertahankan: account_reset_at hanya dipakai jalur akun di atas.
    let reset_at = inner
        .get("resetDate")
        .and_then(JsonValue::as_str)
        .and_then(|date| parse_reset_time(Some(&JsonValue::String(format!("{date}T00:00:00Z")))));
    json!({ "plan": PLAN, "quotas": weekly_quota(percent, reset_at) })
}

pub fn module_name() -> &'static str {
    "open-sse/services/usage/xiaomi-mimo.js"
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn weekly_quota_math() {
        let q = weekly_quota(94.4, None);
        assert_eq!(q["Weekly"]["used"], json!(6));
        assert_eq!(q["Weekly"]["remainingPercentage"], json!(94));
        // rounding JS: 93.5 -> 94 (round-half-up), clamp 0..100
        assert_eq!(weekly_quota(93.5, None)["Weekly"]["remainingPercentage"], json!(94));
        assert_eq!(weekly_quota(150.0, None)["Weekly"]["remainingPercentage"], json!(100));
        assert_eq!(weekly_quota(-5.0, None)["Weekly"]["remainingPercentage"], json!(0));
    }

    #[test]
    fn account_reset_cases() {
        // resetAt epoch detik menang (asal)
        let acct = json!({"percent": 80, "resetAt": 1767225600, "resetDate": "2026-01-01"});
        assert_eq!(account_reset_at(&acct), Some("2026-01-01T00:00:00.000Z".to_string()));
        // hanya resetDate
        let acct2 = json!({"percent": 80, "resetDate": "2026-09-16"});
        assert_eq!(account_reset_at(&acct2), Some("2026-09-16T00:00:00.000Z".to_string()));
        // resetAt 0 -> jatuh ke resetDate (asal: > 0)
        let acct3 = json!({"resetAt": 0, "resetDate": "2026-09-16"});
        assert_eq!(account_reset_at(&acct3), Some("2026-09-16T00:00:00.000Z".to_string()));
        assert_eq!(account_reset_at(&json!({"percent": 1})), None);
    }
}
