//! port dari 9router `open-sse/services/usage/cursor.js` — Cursor IDE usage.
//!
//! Mapping: `getCursorUsage -> get_cursor_usage`, `centsToUsd -> cents_to_usd`,
//! `addPlanSpendQuotas -> add_plan_spend_quotas`,
//! `addOnDemandQuota -> add_on_demand_quota`,
//! `addAuthUsageQuotas -> add_auth_usage_quotas`.
//! ponytail: `buildCursorHeaders` asal (`utils/cursorChecksum.js`) masih stub di
//! tree Rust — diimplementasikan lokal di file ini (SHA-256 `sha2`, UUIDv5
//! manual atas SHA-1 lokal `crate::open_sse_executors::mimo_account::sha1_digest`,
//! Jyh cipher persis asal). Koordinator: hoist ke `utils/cursorChecksum.rs`.

#![allow(dead_code)]

use std::time::{SystemTime, UNIX_EPOCH};

use serde_json::{json, Map, Value as JsonValue};
use sha2::{Digest, Sha256};

use crate::open_sse_services_usage_shared::{parse_reset_time, to_finite_number, u_str};
use crate::open_sse_utils_proxy_fetch::{proxy_aware_fetch, ProxyAwareFetchOptions, ProxyOptions};
use crate::open_sse_executors::base::Headers;

const CURSOR_SAFE_STORAGE_PREFIX: &str = "cursor-safe-storage:v1:";

fn now_ms() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0)
}

/// `generateHashed64Hex(input, salt)` asal: SHA-256 hex (input+salt).
pub fn generate_hashed64_hex(input: &str, salt: &str) -> String {
    let mut hasher = Sha256::new();
    hasher.update(input.as_bytes());
    hasher.update(salt.as_bytes());
    hex_lower(&hasher.finalize())
}

fn hex_lower(bytes: &[u8]) -> String {
    const HEX: &[u8] = b"0123456789abcdef";
    let mut out = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        out.push(HEX[(b >> 4) as usize] as char);
        out.push(HEX[(b & 0xf) as usize] as char);
    }
    out
}

/// `generateSessionId(authToken)` asal: UUIDv5(token, DNS namespace
/// `6ba7b810-9dad-11d1-80b4-00c04fd430c8`). SHA-1 lokal (asli `uuid` v5 JS).
pub fn generate_session_id(auth_token: &str) -> String {
    let namespace: [u8; 16] = [
        0x6b, 0xa7, 0xb8, 0x10, 0x9d, 0xad, 0x11, 0xd1, 0x80, 0xb4, 0x00, 0xc0, 0x4f, 0xd4, 0x30, 0xc8,
    ];
    let mut data = namespace.to_vec();
    data.extend_from_slice(auth_token.as_bytes());
    let digest = crate::open_sse_executors::mimo_account::sha1_digest(&data);
    let mut bytes = [0u8; 16];
    bytes.copy_from_slice(&digest[..16]);
    bytes[6] = (bytes[6] & 0x0f) | 0x50; // versi 5
    bytes[8] = (bytes[8] & 0x3f) | 0x80; // varian RFC4122
    format!(
        "{}-{}-{}-{}-{}",
        hex_lower(&bytes[0..4]),
        hex_lower(&bytes[4..6]),
        hex_lower(&bytes[6..8]),
        hex_lower(&bytes[8..10]),
        hex_lower(&bytes[10..16])
    )
}

/// `generateCursorChecksum(machineId)` asal (Jyh cipher).
pub fn generate_cursor_checksum(machine_id: &str, now_ms: u64) -> String {
    let timestamp = (now_ms / 1_000_000) as u64;
    let mut byte_array = [
        ((timestamp >> 40) & 0xff) as u8,
        ((timestamp >> 32) & 0xff) as u8,
        ((timestamp >> 24) & 0xff) as u8,
        ((timestamp >> 16) & 0xff) as u8,
        ((timestamp >> 8) & 0xff) as u8,
        (timestamp & 0xff) as u8,
    ];
    let mut t: u8 = 165;
    for i in 0..byte_array.len() {
        byte_array[i] = ((byte_array[i] ^ t).wrapping_add((i % 256) as u8)) & 0xff;
        t = byte_array[i];
    }
    const ALPHABET: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
    let mut encoded = String::new();
    let mut i = 0;
    while i < byte_array.len() {
        let a = byte_array[i] as usize;
        let b = byte_array.get(i + 1).copied().unwrap_or(0) as usize;
        let c = byte_array.get(i + 2).copied().unwrap_or(0) as usize;
        encoded.push(ALPHABET[a >> 2] as char);
        encoded.push(ALPHABET[((a & 3) << 4) | (b >> 4)] as char);
        if i + 1 < byte_array.len() {
            encoded.push(ALPHABET[((b & 15) << 2) | (c >> 6)] as char);
        }
        if i + 2 < byte_array.len() {
            encoded.push(ALPHABET[c & 63] as char);
        }
        i += 3;
    }
    format!("{encoded}{machine_id}")
}

fn node_os() -> &'static str {
    match std::env::consts::OS {
        "windows" => "windows",
        "macos" => "macos",
        _ => "linux",
    }
}

fn node_arch() -> &'static str {
    match std::env::consts::ARCH {
        "aarch64" => "aarch64",
        _ => "x64",
    }
}

/// `buildCursorHeaders(accessToken, machineId, ghostMode)` asal. `Err` untuk
/// token terenkripsi (asal: throw).
pub fn build_cursor_headers(access_token: &str, machine_id: Option<&str>, ghost_mode: bool) -> Result<Headers, String> {
    if access_token.starts_with(CURSOR_SAFE_STORAGE_PREFIX) {
        return Err("Cursor access token is still encrypted at rest (cursor-safe-storage). Import the decrypted session.".to_string());
    }
    let clean_token = match access_token.split_once("::") {
        Some((_, rest)) => rest,
        None => access_token,
    };
    let effective_machine_id = machine_id
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .unwrap_or_else(|| generate_hashed64_hex(clean_token, "machineId"));
    let session_id = generate_session_id(clean_token);
    let client_key = generate_hashed64_hex(clean_token, "");
    let checksum = generate_cursor_checksum(&effective_machine_id, now_ms());
    let mut h = Headers::new();
    h.set("authorization", &format!("Bearer {clean_token}"));
    h.set("connect-accept-encoding", "gzip");
    h.set("connect-protocol-version", "1");
    h.set("content-type", "application/connect+proto");
    h.set("user-agent", "connect-es/1.6.1");
    h.set("x-amzn-trace-id", &format!("Root={}", uuid::Uuid::new_v4()));
    h.set("x-client-key", &client_key);
    h.set("x-cursor-checksum", &checksum);
    h.set("x-cursor-client-version", "3.12.17");
    h.set("x-cursor-client-commit", "0fb762053c34788bb7760d5673f8a6d4c8589d50");
    h.set("x-cursor-client-type", "ide");
    h.set("x-cursor-client-os", node_os());
    h.set("x-cursor-client-arch", node_arch());
    h.set("x-cursor-client-device-type", "desktop");
    h.set("x-cursor-config-version", &uuid::Uuid::new_v4().to_string());
    // `Intl.DateTimeFormat().resolvedOptions().timeZone` asal: tidak ada padanan
    // std tanpa crate tz; fallback "UTC" (asal juga fallback ke "UTC").
    // ponytail: baca env TZ bila ada — tidak identik startup JS, tetapi tidak mengubah semantik quota.
    h.set("x-cursor-timezone", &std::env::var("TZ").ok().filter(|s| !s.is_empty()).unwrap_or_else(|| "UTC".to_string()));
    h.set("x-ghost-mode", if ghost_mode { "true" } else { "false" });
    h.set("x-request-id", &uuid::Uuid::new_v4().to_string());
    h.set("x-session-id", &session_id);
    Ok(h)
}

/// `centsToUsd(cents)` asal: `Number((n/100).toFixed(2))`.
pub fn cents_to_usd(cents: Option<&JsonValue>) -> f64 {
    let v = to_finite_number(cents, 0.0) / 100.0;
    // toFixed(2) JS: round-half-even ke string 2 desimal; f64 round cukup.
    (v * 100.0).round() / 100.0
}

fn remaining_from_percent_used(percent_used: Option<&JsonValue>) -> f64 {
    let used = to_finite_number(percent_used, 0.0).clamp(0.0, 100.0);
    (100.0 - used).max(0.0)
}

fn connect_json_headers(access_token: &str, machine_id: Option<&str>) -> Result<Headers, String> {
    let mut h = build_cursor_headers(access_token, machine_id, true)?;
    h.set("content-type", "application/json");
    h.set("accept", "application/json");
    Ok(h)
}

async fn post_connect_json(
    url: &str,
    access_token: &str,
    machine_id: Option<&str>,
    proxy_options: Option<&ProxyOptions>,
) -> Result<reqwest::Response, String> {
    let headers = connect_json_headers(access_token, machine_id)?;
    let options = ProxyAwareFetchOptions { method: Some("POST".to_string()), headers, body: Some("{}".to_string()), ..Default::default() };
    proxy_aware_fetch(url, &options, proxy_options).await
}

async fn read_json(response: reqwest::Response) -> Option<JsonValue> {
    response.json().await.ok()
}

/// `addPlanSpendQuotas(quotas, data)` asal -> bool.
pub fn add_plan_spend_quotas(quotas: &mut Map<String, JsonValue>, data: &JsonValue) -> bool {
    let Some(plan_usage) = data.get("planUsage").filter(|v| v.is_object()) else {
        return false;
    };
    let limit_cents = to_finite_number(plan_usage.get("limit"), 0.0);
    let used_cents = to_finite_number(
        plan_usage.get("includedSpend").or_else(|| plan_usage.get("totalSpend")),
        0.0,
    );
    let remaining_cents = to_finite_number(
        plan_usage.get("remaining"),
        (limit_cents - used_cents).max(0.0),
    );
    let reset_at = parse_reset_time(data.get("billingCycleEnd")).map(JsonValue::String).unwrap_or(JsonValue::Null);
    if limit_cents > 0.0 {
        let total = cents_to_usd(Some(&json!(limit_cents)));
        let used = cents_to_usd(Some(&json!(used_cents)));
        let remaining_usd = cents_to_usd(Some(&json!(remaining_cents)));
        let remaining_percentage = if plan_usage.get("totalPercentUsed").is_some_and(|v| !v.is_null()) {
            remaining_from_percent_used(plan_usage.get("totalPercentUsed"))
        } else if total > 0.0 {
            remaining_usd / total * 100.0
        } else {
            0.0
        };
        quotas.insert(
            "Plan (USD)".to_string(),
            json!({ "used": used, "total": total, "remainingPercentage": remaining_percentage, "resetAt": reset_at.clone() }),
        );
    } else if plan_usage.get("totalPercentUsed").is_some_and(|v| !v.is_null()) {
        let used = to_finite_number(plan_usage.get("totalPercentUsed"), 0.0);
        quotas.insert(
            "Included usage".to_string(),
            json!({ "used": used, "total": 100, "remainingPercentage": remaining_from_percent_used(plan_usage.get("totalPercentUsed")), "resetAt": reset_at.clone() }),
        );
    }
    if plan_usage.get("autoPercentUsed").is_some_and(|v| !v.is_null()) {
        let used = to_finite_number(plan_usage.get("autoPercentUsed"), 0.0);
        quotas.insert(
            "Auto models (%)".to_string(),
            json!({ "used": used, "total": 100, "remainingPercentage": remaining_from_percent_used(plan_usage.get("autoPercentUsed")), "resetAt": reset_at.clone() }),
        );
    }
    if plan_usage.get("apiPercentUsed").is_some_and(|v| !v.is_null()) {
        let used = to_finite_number(plan_usage.get("apiPercentUsed"), 0.0);
        quotas.insert(
            "Named models (%)".to_string(),
            json!({ "used": used, "total": 100, "remainingPercentage": remaining_from_percent_used(plan_usage.get("apiPercentUsed")), "resetAt": reset_at.clone() }),
        );
    }
    !quotas.is_empty()
}

/// `addOnDemandQuota(quotas, data)` asal.
pub fn add_on_demand_quota(quotas: &mut Map<String, JsonValue>, data: &JsonValue) {
    let Some(spend) = data.get("spendLimitUsage").filter(|v| v.is_object()) else {
        return;
    };
    let individual_limit = to_finite_number(spend.get("individualLimit"), 0.0);
    let pooled_limit = to_finite_number(spend.get("pooledLimit"), 0.0);
    let reset_at = parse_reset_time(data.get("billingCycleEnd")).map(JsonValue::String).unwrap_or(JsonValue::Null);

    if individual_limit > 0.0 {
        let used = cents_to_usd(spend.get("individualUsed"));
        let total = cents_to_usd(Some(&json!(individual_limit)));
        let remaining_cents = spend
            .get("individualRemaining")
            .filter(|v| !v.is_null())
            .map(|v| to_finite_number(Some(v), 0.0))
            .unwrap_or_else(|| (individual_limit - to_finite_number(spend.get("individualUsed"), 0.0)).max(0.0));
        let remaining_usd = cents_to_usd(Some(&json!(remaining_cents)));
        quotas.insert(
            "On-demand (USD)".to_string(),
            json!({
                "used": used,
                "total": total,
                "remainingPercentage": if total > 0.0 { remaining_usd / total * 100.0 } else { 0.0 },
                "resetAt": reset_at,
            }),
        );
        return;
    }
    if pooled_limit > 0.0 {
        let used = cents_to_usd(spend.get("pooledUsed"));
        let total = cents_to_usd(Some(&json!(pooled_limit)));
        let remaining_cents = spend
            .get("pooledRemaining")
            .filter(|v| !v.is_null())
            .map(|v| to_finite_number(Some(v), 0.0))
            .unwrap_or_else(|| (pooled_limit - to_finite_number(spend.get("pooledUsed"), 0.0)).max(0.0));
        let remaining_usd = cents_to_usd(Some(&json!(remaining_cents)));
        quotas.insert(
            "Team on-demand (USD)".to_string(),
            json!({
                "used": used,
                "total": total,
                "remainingPercentage": if total > 0.0 { remaining_usd / total * 100.0 } else { 0.0 },
                "resetAt": reset_at,
            }),
        );
    }
}

/// `addAuthUsageQuotas(quotas, data)` asal -> bool.
pub fn add_auth_usage_quotas(quotas: &mut Map<String, JsonValue>, data: &JsonValue) -> bool {
    if !data.is_object() {
        return false;
    }
    let reset_at = parse_reset_time(data.get("startOfMonth")).map(JsonValue::String).unwrap_or(JsonValue::Null);
    let mut added = false;
    if let Some(obj) = data.as_object() {
        for (key, bucket) in obj {
            if !bucket.is_object() || bucket.is_array() {
                continue;
            }
            let total = to_finite_number(bucket.get("maxRequestUsage"), 0.0);
            if total <= 0.0 {
                continue;
            }
            let used = to_finite_number(bucket.get("numRequests"), 0.0);
            quotas.insert(
                format!("{key} requests"),
                json!({
                    "used": used,
                    "total": total,
                    "remainingPercentage": if total > 0.0 { (((total - used) / total) * 100.0).max(0.0) } else { 0.0 },
                    "resetAt": reset_at.clone(),
                }),
            );
            added = true;
        }
    }
    added
}

/// `getCursorUsage(accessToken, providerSpecificData, proxyOptions)` asal.
pub async fn get_cursor_usage(
    access_token: Option<&str>,
    provider_specific_data: Option<&JsonValue>,
    proxy_options: Option<&ProxyOptions>,
) -> JsonValue {
    let Some(token_raw) = access_token.filter(|s| !s.trim().is_empty()) else {
        return json!({ "message": "Cursor access token not available. Reconnect Cursor to view quota." });
    };
    let token = token_raw.trim();
    let machine_id = provider_specific_data
        .and_then(|p| p.get("machineId"))
        .and_then(JsonValue::as_str)
        .filter(|s| !s.is_empty())
        .map(str::to_string);
    let period_url = u_str("cursor", "url");
    let plan_info_url = u_str("cursor", "planInfoUrl");
    let auth_usage_url = u_str("cursor", "authUsageUrl");
    let Some(period_url) = period_url.filter(|s| !s.is_empty()) else {
        return json!({ "message": "Cursor usage endpoint is not configured." });
    };

    let period_response = match post_connect_json(&period_url, token, machine_id.as_deref(), proxy_options).await {
        Ok(r) => r,
        Err(e) => return json!({ "message": format!("Cursor error: {e}") }),
    };
    let period_status = period_response.status().as_u16();
    if period_status == 401 || period_status == 403 {
        return json!({
            "plan": "Cursor",
            "message": "Cursor authentication failed. Reconnect the Cursor provider.",
        });
    }
    let period_ok = period_response.status().is_success();
    let mut quotas = Map::new();
    let mut period_data: Option<JsonValue> = None;
    if period_ok {
        period_data = read_json(period_response).await;
        if let Some(data) = &period_data {
            add_plan_spend_quotas(&mut quotas, data);
            add_on_demand_quota(&mut quotas, data);
        }
    }

    if quotas.is_empty() {
        if let Some(auth_url) = &auth_usage_url {
            let auth_token = match token.split_once("::") {
                Some((_, rest)) => rest,
                None => token,
            };
            let mut headers = Headers::new();
            headers.set("Authorization", &format!("Bearer {auth_token}"));
            headers.set("Accept", "application/json");
            let options = ProxyAwareFetchOptions { method: Some("GET".to_string()), headers, body: None, ..Default::default() };
            match proxy_aware_fetch(auth_url, &options, proxy_options).await {
                Ok(resp) if resp.status().is_success() => {
                    if let Some(data) = read_json(resp).await {
                        add_auth_usage_quotas(&mut quotas, &data);
                    }
                }
                Ok(_) => {
                    if !period_ok {
                        return json!({
                            "plan": "Cursor",
                            "message": format!("Cursor usage API error ({period_status})"),
                        });
                    }
                }
                Err(_) => {
                    if !period_ok {
                        return json!({
                            "plan": "Cursor",
                            "message": format!("Cursor usage API error ({period_status})"),
                        });
                    }
                }
            }
        } else if !period_ok {
            return json!({
                "plan": "Cursor",
                "message": format!("Cursor usage API error ({period_status})"),
            });
        }
    }

    if quotas.is_empty() {
        let message = period_data
            .as_ref()
            .and_then(|d| d.get("displayMessage"))
            .and_then(JsonValue::as_str)
            .filter(|s| !s.is_empty())
            .unwrap_or("Cursor connected. No quota data returned for this plan.");
        return json!({ "plan": "Cursor", "message": message });
    }

    let mut plan = "Cursor".to_string();
    if let Some(plan_url) = &plan_info_url {
        if let Ok(resp) = post_connect_json(plan_url, token, machine_id.as_deref(), proxy_options).await {
            if resp.status().is_success() {
                if let Some(data) = read_json(resp).await {
                    if let Some(name) = data.get("planInfo").and_then(|p| p.get("planName")).and_then(JsonValue::as_str).filter(|s| !s.trim().is_empty()) {
                        plan = format!("Cursor {}", name.trim());
                    }
                }
            }
        }
    }
    json!({ "plan": plan, "quotas": JsonValue::Object(quotas) })
}

pub fn module_name() -> &'static str {
    "open-sse/services/usage/cursor.js"
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn checksum_and_session_id() {
        // timestamp 0 -> byteArray semua 0; Jyh: i=0: (0^165)+0=165; i=1: (0^165)+1=166;
        // i=2: (0^166)+2=168; i=3: (0^168)+3=171; i=4: (0^171)+4=175; i=5: (0^175)+5=180.
        let c = generate_cursor_checksum("machine-1", 0);
        assert!(c.ends_with("machine-1"));
        assert_eq!(c.len(), "machine-1".len() + 8); // 6 byte -> 8 char base64url tanpa padding
        // UUIDv5 DNS untuk "www.example.com" tidak dipakai di sini; cek bentuk + deterministik.
        let s1 = generate_session_id("token-abc");
        let s2 = generate_session_id("token-abc");
        assert_eq!(s1, s2);
        let parts: Vec<&str> = s1.split('-').collect();
        assert_eq!(parts.len(), 5);
        assert_eq!(parts[2].len(), 4);
        assert!(parts[2].starts_with('5'));
        assert!(parts[3].starts_with(|c: char| matches!(c, '8' | '9' | 'a' | 'b')));
        // sha256 hex 64 char
        assert_eq!(generate_hashed64_hex("abc", "").len(), 64);
        assert_eq!(
            generate_hashed64_hex("abc", ""),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
    }

    #[test]
    fn plan_spend_quotas() {
        let mut quotas = Map::new();
        let data = json!({
            "billingCycleEnd": "2026-02-01T00:00:00Z",
            "planUsage": {
                "limit": 2000, "includedSpend": 500, "remaining": 1500,
                "totalPercentUsed": 25, "autoPercentUsed": 10, "apiPercentUsed": 40
            },
            "spendLimitUsage": { "individualLimit": 1000, "individualUsed": 250 }
        });
        assert!(add_plan_spend_quotas(&mut quotas, &data));
        assert_eq!(quotas["Plan (USD)"]["used"], json!(5.0));
        assert_eq!(quotas["Plan (USD)"]["total"], json!(20.0));
        assert_eq!(quotas["Plan (USD)"]["remainingPercentage"], json!(75.0));
        assert_eq!(quotas["Auto models (%)"]["used"], json!(10.0));
        quotas.clear();
        add_on_demand_quota(&mut quotas, &data);
        assert_eq!(quotas["On-demand (USD)"]["used"], json!(2.5));
        assert_eq!(quotas["On-demand (USD)"]["total"], json!(10.0));
        assert_eq!(quotas["On-demand (USD)"]["remainingPercentage"], json!(75.0));
    }

    #[test]
    fn auth_usage_buckets() {
        let mut quotas = Map::new();
        let data = json!({
            "startOfMonth": "2026-02-01T00:00:00Z",
            "gpt-4": {"maxRequestUsage": 100, "numRequests": 30},
            "claude": {"maxRequestUsage": 0},
            "junk": "x"
        });
        assert!(add_auth_usage_quotas(&mut quotas, &data));
        assert_eq!(quotas["gpt-4 requests"]["used"], json!(30.0));
        assert_eq!(quotas["gpt-4 requests"]["remainingPercentage"], json!(70.0));
        assert!(!add_auth_usage_quotas(&mut Map::new(), &json!([1, 2])));
    }

    #[test]
    fn cents_to_usd_cases() {
        assert_eq!(cents_to_usd(Some(&json!(445))), 4.45);
        assert_eq!(cents_to_usd(Some(&json!("1234"))), 12.34);
        assert_eq!(cents_to_usd(None), 0.0);
    }
}
