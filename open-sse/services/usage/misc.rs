//! port dari 9router `open-sse/services/usage/misc.js` (399 baris) — handler gabungan:
//! iFlow, Ollama Cloud, Vercel AI Gateway, Qoder (+ re-export `getGlmUsage` dari
//! `glm.js` asal — di wiring final `usage.rs` memanggil `glm.rs` langsung).
//!
//! Mapping: `getIflowUsage -> get_iflow_usage`, `getOllamaUsage -> get_ollama_usage`,
//! `getVercelAiGatewayUsage -> get_vercel_ai_gateway_usage`,
//! `getQoderUsage -> get_qoder_usage`.
//! Hasil selalu `serde_json::Value` bentuk object JS asal (soft-failure
//! `{message}` bukan Err, persis asal) — kecuali catatan di tiap fungsi.
//! `proxyOptions` asal -> `Option<&ProxyOptions>`
//! (`crate::open_sse_utils_proxy_fetch`).

#![allow(dead_code)]

use serde_json::{json, Map, Value as JsonValue};

use crate::open_sse_services_usage_shared::{u, u_str};
use crate::open_sse_utils_proxy_fetch::{proxy_aware_fetch, ProxyAwareFetchOptions, ProxyOptions};
use crate::open_sse_executors::base::Headers;

// Re-export asal: `export { getGlmUsage } from "./glm.js"`.
pub use crate::open_sse_services_usage_glm::get_glm_usage;

fn headers_of(pairs: &[(&str, String)]) -> Headers {
    let mut h = Headers::new();
    for (k, v) in pairs {
        h.set(k, v);
    }
    h
}

fn get_opts(headers: Headers) -> ProxyAwareFetchOptions {
    ProxyAwareFetchOptions { method: Some("GET".to_string()), headers, body: None, ..Default::default() }
}

async fn fetch_json(
    url: &str,
    options: &ProxyAwareFetchOptions,
    proxy_options: Option<&ProxyOptions>,
) -> Result<(u16, JsonValue, String), String> {
    let response = proxy_aware_fetch(url, options, proxy_options).await?;
    let status = response.status().as_u16();
    let text = response.text().await.unwrap_or_default();
    let data: JsonValue = serde_json::from_str(&text).unwrap_or(JsonValue::Null);
    Ok((status, data, text))
}

fn msg(message: impl Into<String>) -> JsonValue {
    json!({ "message": message.into() })
}

/// `getIflowUsage(accessToken)` asal: tidak ada endpoint — pesan statis.
pub async fn get_iflow_usage(_access_token: Option<&str>) -> JsonValue {
    msg("iFlow connected. Usage tracked per request.")
}

const OLLAMA_LIMIT_WINDOWS: &[(&str, &str)] = &[
    ("session", "Session (5h)"),
    ("weekly", "Weekly (7d)"),
    ("monthly", "Monthly"),
];
const OLLAMA_USAGE_URL: &str = "https://ollama.com/api/usage";
const OLLAMA_ME_URL: &str = "https://ollama.com/api/me";
const OLLAMA_BALANCE_URL: &str = "https://ollama.com/api/balance";

/// `addUtcMonths(date, months)` asal pada epoch-ms.
fn add_utc_months_ms(ms: f64, months: i64) -> Option<f64> {
    let dt = chrono::DateTime::from_timestamp_millis(ms as i64)?;
    let naive = dt.naive_utc();
    let total = naive.date().month() as i64 - 1 + months;
    let year = naive.date().year() as i64 + total.div_euclid(12);
    let month = (total.rem_euclid(12) + 1) as u32;
    // Hari terakhir bulan tujuan (asal: Date.UTC(year, month+1, 0).getUTCDate()).
    let last_day = {
        let (ny, nm) = if month == 12 { (year + 1, 1u32) } else { (year, month + 1) };
        let first_next = chrono::NaiveDate::from_ymd_opt(ny as i32, nm, 1)?;
        (first_next - chrono::Duration::days(1)).day()
    };
    let day = naive.date().day().min(last_day);
    let date = chrono::NaiveDate::from_ymd_opt(year as i32, month, day)?;
    let dt = date.and_hms_opt(naive.hour(), naive.minute(), naive.second())?;
    Some(dt.and_utc().timestamp_millis() as f64)
}

/// `nextMonthlyResetFromSignup(createdAt, now)` asal -> ISO string atau None.
pub fn next_monthly_reset_from_signup(created_at: Option<&JsonValue>, now_ms: f64) -> Option<String> {
    let anchor_ms = crate::open_sse_services_usage_shared::parse_reset_time(created_at)
        .and_then(|iso| chrono::DateTime::parse_from_rfc3339(&iso).ok())
        .map(|dt| dt.timestamp_millis() as f64)?;
    let anchor = chrono::DateTime::from_timestamp_millis(anchor_ms as i64)?;
    let now = chrono::DateTime::from_timestamp_millis(now_ms as i64)?;
    let elapsed_months = (now.year() as i64 - anchor.year() as i64) * 12 + (now.month() as i64 - anchor.month() as i64);
    for i in elapsed_months.max(0)..=elapsed_months + 1 {
        if let Some(candidate) = add_utc_months_ms(anchor_ms, i) {
            if candidate > now_ms {
                return crate::open_sse_services_usage_shared::iso_from_ms(candidate);
            }
        }
    }
    None
}

use chrono::Datelike as _;
use chrono::Timelike as _;

/// `getOllamaUsage(apiKey, providerSpecificData, proxyOptions)` asal.
pub async fn get_ollama_usage(
    api_key: Option<&str>,
    _provider_specific_data: Option<&JsonValue>,
    proxy_options: Option<&ProxyOptions>,
) -> JsonValue {
    let Some(api_key) = api_key.filter(|s| !s.is_empty()) else {
        return msg("Ollama Cloud API key not available.");
    };
    let auth = headers_of(&[
        ("Authorization", format!("Bearer {api_key}")),
        ("Accept", "application/json".to_string()),
    ]);

    let (status, data, _text) = match fetch_json(OLLAMA_USAGE_URL, &get_opts(auth.clone()), proxy_options).await {
        Ok(v) => v,
        Err(e) => return msg(format!("Ollama Cloud error: {e}")),
    };
    if status == 401 || status == 403 {
        return msg("Ollama Cloud API key invalid or expired.");
    }
    if !(200..300).contains(&status) {
        return msg(format!("Ollama Cloud usage API error ({status})."));
    }
    if data.is_null() {
        // asal: try/catch parse -> pesan "was not JSON" hanya bila json() throw;
        // reqwest text non-JSON di sini menjadi Null — bedakan lewat text mentah:
        // bila body tidak terparse sama sekali, fetch_json mengembalikan Null
        // untuk body apa pun; cek ulang: body kosong juga Null. Asal json()
        // pada body kosong throw -> pesan yang sama. Jadi Null = pesan ini.
        return msg("Ollama Cloud usage response was not JSON.");
    }

    // Best-effort plan label dari /api/me (POST, Content-Length: 0).
    let mut me_headers = auth.clone();
    me_headers.set("Content-Length", "0");
    let me = match fetch_json(
        OLLAMA_ME_URL,
        &ProxyAwareFetchOptions { method: Some("POST".to_string()), headers: me_headers, body: None, ..Default::default() },
        proxy_options,
    )
    .await
    {
        Ok((ms, body, _)) if (200..300).contains(&ms) => body,
        _ => JsonValue::Null,
    };
    let plan_raw = me.get("Plan").and_then(JsonValue::as_str).unwrap_or("");
    let plan = if !plan_raw.is_empty() {
        let lower = plan_raw.to_lowercase();
        let mut chars = lower.chars();
        match chars.next() {
            Some(c) => c.to_uppercase().collect::<String>() + chars.as_str(),
            None => "Ollama Cloud".to_string(),
        }
    } else {
        "Ollama Cloud".to_string()
    };

    let limits = data.get("limits").filter(|v| v.is_object()).cloned().unwrap_or(JsonValue::Null);
    let monthly_reset_at = if plan_raw.eq_ignore_ascii_case("free") {
        next_monthly_reset_from_signup(me.get("CreatedAt").cloned().as_ref(), now_ms())
    } else {
        None
    };

    let mut quotas = Map::new();
    for (key, label) in OLLAMA_LIMIT_WINDOWS {
        let raw = limits.get(*key).and_then(|w| w.get("usage"));
        let Some(raw) = raw else { continue };
        let Some(ratio) = raw.as_f64() else { continue };
        let reset_at: JsonValue = if *key == "monthly" {
            monthly_reset_at.clone().map(JsonValue::String).unwrap_or(JsonValue::Null)
        } else {
            JsonValue::Null
        };
        let used_pct = (ratio.clamp(0.0, 1.0) * 100.0).round();
        quotas.insert(
            label.to_string(),
            json!({
                "used": used_pct,
                "total": 100,
                "remainingPercentage": 100.0 - used_pct,
                "resetAt": reset_at,
                "unlimited": false,
            }),
        );
    }

    if quotas.is_empty() {
        // Fallback /api/balance (asal).
        if let Ok((bs, balance, _)) = fetch_json(OLLAMA_BALANCE_URL, &get_opts(auth), proxy_options).await {
            if (200..300).contains(&bs) {
                parse_ollama_balance(&balance, &mut quotas);
            }
        }
    }

    if quotas.is_empty() {
        return json!({
            "plan": plan,
            "message": "Ollama Cloud did not report quota data for this connection.",
            "quotas": {},
        });
    }
    json!({ "plan": plan, "quotas": JsonValue::Object(quotas) })
}

fn now_ms() -> f64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as f64)
        .unwrap_or(0.0)
}

/// Cabang `/api/balance` asal (dipisah agar bisa diuji tanpa jaringan).
pub fn parse_ollama_balance(balance: &JsonValue, quotas: &mut Map<String, JsonValue>) {
    let inc = balance.get("included");
    if let Some(inc) = inc {
        if let Some(session) = inc.get("session") {
            if session.is_object() {
                let rem_pct = session
                    .get("remaining_percent")
                    .and_then(JsonValue::as_f64)
                    .map(|v| v.clamp(0.0, 100.0))
                    .unwrap_or(100.0);
                quotas.insert(
                    "Session (5h)".to_string(),
                    json!({
                        "used": ((100.0 - rem_pct) * 100.0).round() / 100.0,
                        "total": 100,
                        "remainingPercentage": rem_pct,
                        "resetAt": session.get("resets_at").cloned().unwrap_or(JsonValue::Null),
                        "unlimited": false,
                    }),
                );
            }
        }
        if let Some(weekly) = inc.get("weekly") {
            if weekly.is_object() {
                let rem_pct = weekly
                    .get("remaining_percent")
                    .and_then(JsonValue::as_f64)
                    .map(|v| v.clamp(0.0, 100.0))
                    .unwrap_or(100.0);
                quotas.insert(
                    "Weekly (7d)".to_string(),
                    json!({
                        "used": ((100.0 - rem_pct) * 100.0).round() / 100.0,
                        "total": 100,
                        "remainingPercentage": rem_pct,
                        "resetAt": weekly.get("resets_at").cloned().unwrap_or(JsonValue::Null),
                        "unlimited": false,
                    }),
                );
            }
        }
        if inc.get("allowance_usd").is_some() && inc.get("balance_usd").is_some() {
            let allowance = inc.get("allowance_usd").and_then(JsonValue::as_f64).unwrap_or(0.0);
            let bal = inc.get("balance_usd").and_then(JsonValue::as_f64).unwrap_or(0.0);
            let used = ((allowance - bal).max(0.0) * 100.0).round() / 100.0;
            let rem_pct = if allowance > 0.0 { (bal / allowance * 10000.0).round() / 100.0 } else { 0.0 };
            quotas.insert(
                "Allowance ($)".to_string(),
                json!({
                    "used": used,
                    "total": allowance,
                    "remainingPercentage": rem_pct,
                    "resetAt": inc.get("period").and_then(|p| p.get("until")).cloned().unwrap_or(JsonValue::Null),
                    "unlimited": false,
                    "unit": "USD",
                }),
            );
        }
    }
    if let Some(purchased) = balance.get("purchased").and_then(|p| p.get("balance_usd")).and_then(JsonValue::as_f64) {
        if purchased > 0.0 {
            quotas.insert(
                "Purchased Credits".to_string(),
                json!({
                    "used": 0,
                    "total": purchased,
                    "remainingPercentage": 100,
                    "isCreditBalance": true,
                    "currency": "$",
                }),
            );
        }
    }
}

/// `getVercelAiGatewayUsage(apiKey, proxyOptions)` asal.
pub async fn get_vercel_ai_gateway_usage(
    api_key: Option<&str>,
    proxy_options: Option<&ProxyOptions>,
) -> JsonValue {
    let Some(api_key) = api_key.filter(|s| !s.is_empty()) else {
        return msg("Vercel AI Gateway API key not available.");
    };
    let url = u_str("vercel-ai-gateway", "url").unwrap_or_default();
    let headers = headers_of(&[
        ("Authorization", format!("Bearer {api_key}")),
        ("Accept", "application/json".to_string()),
    ]);
    let (status, data, text) = match fetch_json(&url, &get_opts(headers), proxy_options).await {
        Ok(v) => v,
        Err(e) => return msg(format!("Vercel AI Gateway error: {e}")),
    };
    if status == 401 || status == 403 {
        return msg("Vercel AI Gateway API key invalid or expired.");
    }
    if !(200..300).contains(&status) {
        let trimmed = if text.is_empty() { String::new() } else { format!(": {}", &text[..text.len().min(200)]) };
        return msg(format!("Vercel AI Gateway credits API error ({status}){trimmed}"));
    }
    let balance = data.get("balance").and_then(JsonValue::as_f64).unwrap_or(0.0);
    let total_used = data.get("total_used").and_then(JsonValue::as_f64).unwrap_or(0.0);
    const MONTHLY_CREDIT: f64 = 5.0;
    if balance <= 0.0 && total_used <= 0.0 {
        return json!({
            "plan": "Pay-as-you-go",
            "message": "Vercel AI Gateway connected. No credit allocation found (BYOK or unfunded account).",
            "quotas": {},
        });
    }
    json!({
        "plan": "Pay-as-you-go",
        "quotas": {
            "Used (USD)": {
                "used": total_used,
                "total": 0,
                "remaining": 0,
                "remainingPercentage": 100,
                "unlimited": true,
            },
            "Remaining (USD)": {
                "used": balance,
                "total": MONTHLY_CREDIT,
                "remaining": balance,
                "remainingPercentage": (balance / MONTHLY_CREDIT) * 100.0,
                "unlimited": false,
            },
        },
    })
}

/// `getQoderUsage(accessToken, proxyOptions, providerId = "qoder")` asal.
/// ponytail: pemanggil `usage.js` asal (`getQoderUsageFor`) me-resolve kredensial
/// via `resolveQoderCredentials` (`services/qoderModels.js`, di luar scope file
/// ini dan masih stub di tree Rust) — resolve itu belum terport; jalur token
/// langsung di sini persis asal `getQoderUsage`-nya.
pub async fn get_qoder_usage(
    access_token: Option<&str>,
    proxy_options: Option<&ProxyOptions>,
    provider_id: &str,
) -> JsonValue {
    let Some(access_token) = access_token.filter(|s| !s.is_empty()) else {
        return msg("Qoder usage unavailable: no access token");
    };
    let url = u(provider_id).get("url").and_then(JsonValue::as_str).unwrap_or("").to_string();
    let headers = headers_of(&[
        ("Authorization", format!("Bearer {access_token}")),
        ("Accept", "application/json".to_string()),
    ]);
    let (status, body, _text) = match fetch_json(&url, &get_opts(headers), proxy_options).await {
        Ok(v) => v,
        Err(e) => return msg(format!("Qoder connected. Unable to fetch usage: {e}")),
    };
    if !(200..300).contains(&status) {
        return msg(format!("Qoder connected. Usage fetch returned {status}."));
    }
    if body.is_null() {
        return msg("Qoder connected. Usage response was not JSON.");
    }
    let user_quota = body.get("userQuota").cloned().unwrap_or(JsonValue::Null);
    let org_quota = body.get("orgResourcePackage").cloned().unwrap_or(JsonValue::Null);
    let add_on_quota = body.get("addOnQuota").cloned().unwrap_or(JsonValue::Null);
    let add_on_total = add_on_quota.get("total").and_then(JsonValue::as_f64).unwrap_or(0.0);
    let expires_at_ms = body
        .get("expiresAt")
        .and_then(JsonValue::as_f64)
        .filter(|v| v.is_finite() && *v > 0.0);
    const NO_RESET_SENTINEL_MS: f64 = 253402214400000.0;
    let never_expires = expires_at_ms == Some(NO_RESET_SENTINEL_MS);
    let reset_at: JsonValue = match expires_at_ms {
        Some(ms) if !never_expires => crate::open_sse_services_usage_shared::iso_from_ms(ms)
            .map(JsonValue::String)
            .unwrap_or(JsonValue::Null),
        _ => JsonValue::Null,
    };
    let mut quotas = json!({
        "user": {
            "total": user_quota.get("total").and_then(JsonValue::as_f64).unwrap_or(0.0),
            "used": user_quota.get("used").and_then(JsonValue::as_f64).unwrap_or(0.0),
            "remaining": user_quota.get("remaining").and_then(JsonValue::as_f64).unwrap_or(0.0),
            "unit": user_quota.get("unit").and_then(JsonValue::as_str).unwrap_or("credits"),
            "resetAt": reset_at.clone(),
            "neverExpires": never_expires,
        },
        "organization": {
            "total": org_quota.get("total").and_then(JsonValue::as_f64).unwrap_or(0.0),
            "used": org_quota.get("used").and_then(JsonValue::as_f64).unwrap_or(0.0),
            "remaining": org_quota.get("remaining").and_then(JsonValue::as_f64).unwrap_or(0.0),
            "unit": org_quota.get("unit").and_then(JsonValue::as_str).unwrap_or("credits"),
            "resetAt": reset_at,
            "neverExpires": never_expires,
        },
    });
    if add_on_total > 0.0 {
        quotas["addOn"] = json!({
            "total": add_on_total,
            "used": add_on_quota.get("used").and_then(JsonValue::as_f64).unwrap_or(0.0),
            "remaining": add_on_quota.get("remaining").and_then(JsonValue::as_f64).unwrap_or(0.0),
            "unit": add_on_quota.get("unit").and_then(JsonValue::as_str).unwrap_or("credits"),
            "resetAt": JsonValue::Null,
            "neverExpires": false,
            "detailUrl": add_on_quota.get("detailUrl").cloned().unwrap_or(JsonValue::Null),
        });
    }
    json!({
        "quotas": quotas,
        "totalUsagePercentage": body.get("totalUsagePercentage").and_then(JsonValue::as_f64).unwrap_or(0.0),
        "isQuotaExceeded": body.get("isQuotaExceeded").and_then(JsonValue::as_bool).unwrap_or(false),
        "expiresAt": expires_at_ms.map(|v| json!(v)).unwrap_or(JsonValue::Null),
    })
}

pub fn module_name() -> &'static str {
    "open-sse/services/usage/misc.js"
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ollama_balance_parsing() {
        let balance = json!({
            "included": {
                "session": {"remaining_percent": 80, "resets_at": "2026-01-01T00:00:00Z"},
                "weekly": {"remaining_percent": 50, "resets_at": null},
                "allowance_usd": 20, "balance_usd": 5,
                "period": {"until": "2026-02-01T00:00:00Z"}
            },
            "purchased": {"balance_usd": 3}
        });
        let mut quotas = Map::new();
        parse_ollama_balance(&balance, &mut quotas);
        assert_eq!(quotas["Session (5h)"]["used"], json!(20.0));
        assert_eq!(quotas["Session (5h)"]["remainingPercentage"], json!(80.0));
        assert_eq!(quotas["Weekly (7d)"]["used"], json!(50.0));
        assert_eq!(quotas["Allowance ($)"]["used"], json!(15.0));
        assert_eq!(quotas["Allowance ($)"]["remainingPercentage"], json!(25.0));
        assert_eq!(quotas["Purchased Credits"]["total"], json!(3.0));
        assert_eq!(quotas["Purchased Credits"]["currency"], json!("$"));
    }

    #[test]
    fn monthly_reset_from_signup() {
        // signup 2026-01-15T10:00:00Z, now 2026-02-20 -> next = 2026-03-15
        let created = json!("2026-01-15T10:00:00.000Z");
        let now = chrono::DateTime::parse_from_rfc3339("2026-02-20T00:00:00Z").unwrap().timestamp_millis() as f64;
        assert_eq!(
            next_monthly_reset_from_signup(Some(&created), now).unwrap(),
            "2026-03-15T10:00:00.000Z"
        );
        // clamp hari: signup 2026-01-31, now 2026-02-15 -> Feb has 28d (2026) -> 2026-02-28
        let created31 = json!("2026-01-31T10:00:00.000Z");
        let now2 = chrono::DateTime::parse_from_rfc3339("2026-02-15T00:00:00Z").unwrap().timestamp_millis() as f64;
        assert_eq!(
            next_monthly_reset_from_signup(Some(&created31), now2).unwrap(),
            "2026-02-28T10:00:00.000Z"
        );
        assert_eq!(next_monthly_reset_from_signup(Some(&json!("xxx")), now), None);
    }
}
