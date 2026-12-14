//! Port 1:1 dari 9router `src/lib/network/connectionProxy.js` (199 baris).
//!
//! Mapping nama: `pickProxyPoolId -> pick_proxy_pool_id`,
//! `resolveConnectionProxyConfig -> resolve_connection_proxy_config`,
//! `normalizeString -> normalize_string`, `normalizeLegacyProxy ->
//! normalize_legacy_proxy`.
//! `getProxyPoolById` asal (dari `@/models`) -> fungsi db Rust
//! `crate::db::repos::proxyPoolsRepo::get_proxy_pool_by_id`
//! (sumber yang sama: tabel `proxyPools`, sudah terport).
//! State rotasi in-memory (`rotateState`, Map providerId -> {index}) sama.
//! Random JS `Math.random()` -> `getrandom` (crate sudah di Cargo.toml).

use std::collections::HashMap;
use std::sync::Mutex;

use serde_json::{json, Value};

use crate::db::driver::DbPool;

fn normalize_string(value: Option<&str>) -> String {
    match value {
        None => String::new(),
        Some(s) => s.trim().to_string(),
    }
}

fn get_str<'a>(v: &'a Value, key: &str) -> Option<&'a str> {
    v.get(key).and_then(Value::as_str)
}

fn is_true(v: &Value, key: &str) -> bool {
    v.get(key).and_then(Value::as_bool) == Some(true)
}

// ─── Proxy pool rotation state (in-memory) ─────────────────────────
static ROTATE_STATE: Mutex<Option<HashMap<String, i64>>> = Mutex::new(None);

/// Pick one proxy pool ID from a list based on strategy.
/// round-robin: cycle sequentially (in-memory, resets on restart)
/// random:      uniform random pick
/// none/single: return first entry
pub fn pick_proxy_pool_id(pool_ids: &[String], strategy: Option<&str>, provider_id: &str) -> Option<String> {
    if pool_ids.is_empty() {
        return None;
    }
    if pool_ids.len() == 1 {
        return Some(pool_ids[0].clone());
    }

    if strategy == Some("round-robin") {
        let mut guard = ROTATE_STATE.lock().unwrap();
        let map = guard.get_or_insert_with(HashMap::new);
        let entry = map.entry(provider_id.to_string()).or_insert(-1);
        *entry = (*entry + 1) % pool_ids.len() as i64;
        return Some(pool_ids[*entry as usize].clone());
    }

    if strategy == Some("random") {
        let mut buf = [0u8; 8];
        getrandom::fill(&mut buf).ok();
        let n = u64::from_le_bytes(buf) as usize;
        return Some(pool_ids[n % pool_ids.len()].clone());
    }

    Some(pool_ids[0].clone()) // "none" or unknown
}

/// Normalize legacy proxy configuration.
pub fn normalize_legacy_proxy(
    connection_proxy_enabled: bool,
    connection_proxy_url: &str,
    connection_no_proxy: &str,
) -> Value {
    json!({
        "connectionProxyEnabled": connection_proxy_enabled,
        "connectionProxyUrl": connection_proxy_url,
        "connectionNoProxy": connection_no_proxy,
    })
}

/// Resolve final proxy configuration. Priority: 1. Proxy Pool, 2. Legacy, 3. No Proxy.
/// Mengembalikan `Value` object (cerminan return object JS persis, termasuk
/// key yang absen per cabang).
pub async fn resolve_connection_proxy_config(
    db: &DbPool,
    provider_specific_data: &Value,
) -> Value {
    match resolve_inner(db, provider_specific_data).await {
        Ok(v) => v,
        Err(error) => {
            eprintln!("[resolveConnectionProxyConfig] Failed to resolve proxy config: {error}");
            json!({
                "source": "error",
                "proxyPoolId": Value::Null,
                "proxyPool": Value::Null,
                "connectionProxyEnabled": false,
                "connectionProxyUrl": "",
                "connectionNoProxy": "",
                "strictProxy": false,
            })
        }
    }
}

async fn resolve_inner(db: &DbPool, psd: &Value) -> anyhow::Result<Value> {
    let empty = Value::Object(Default::default());
    let psd = if psd.is_object() { psd } else { &empty };

    let proxy_pool_id_raw = normalize_string(get_str(psd, "proxyPoolId"));

    // "__none__" means explicitly disabled
    let proxy_pool_id = if proxy_pool_id_raw == "__none__" {
        String::new()
    } else {
        proxy_pool_id_raw
    };

    let legacy_enabled = is_true(psd, "connectionProxyEnabled");
    let legacy_url = normalize_string(get_str(psd, "connectionProxyUrl"));
    let legacy_no_proxy = normalize_string(get_str(psd, "connectionNoProxy"));
    let legacy = normalize_legacy_proxy(legacy_enabled, &legacy_url, &legacy_no_proxy);

    // A strict pool must keep its guarantee even when the pool itself is not
    // usable (inactive, or saved without a url). Otherwise the unusable-pool
    // path below reports strictProxy:false and the request silently leaves
    // over the direct IP — the leak strict mode exists to prevent (#4333).
    let mut pool_strict_proxy = false;

    // ---------------- Proxy Pool Resolution ----------------
    if !proxy_pool_id.is_empty() {
        let proxy_pool = crate::db::repos::proxyPoolsRepo::get_proxy_pool_by_id(db, &proxy_pool_id).await?;
        let (proxy_url, no_proxy, is_active, strict, pool_type) = match &proxy_pool {
            Some(p) => (
                normalize_string(get_str(p, "proxyUrl")),
                normalize_string(get_str(p, "noProxy")),
                is_true(p, "isActive"),
                is_true(p, "strictProxy"),
                get_str(p, "type").unwrap_or("").to_string(),
            ),
            None => (String::new(), String::new(), false, false, String::new()),
        };

        let is_valid_pool = proxy_pool.is_some() && is_active && !proxy_url.is_empty();
        pool_strict_proxy = strict;

        if is_valid_pool {
            let pool = proxy_pool.clone().unwrap();

            // Vercel/Cloudflare/Deno/Netlify relay proxies use base URL rewriting
            // instead of HTTP_PROXY environment variables.
            if pool_type == "vercel" || pool_type == "cloudflare" || pool_type == "deno" || pool_type == "netlify" {
                return Ok(json!({
                    "source": pool_type,
                    "proxyPoolId": proxy_pool_id,
                    "proxyPool": pool,
                    "connectionProxyEnabled": false,
                    "connectionProxyUrl": "",
                    "connectionNoProxy": no_proxy,
                    "strictProxy": strict,
                    "vercelRelayUrl": proxy_url,
                }));
            }

            // Standard proxy pool
            return Ok(json!({
                "source": "pool",
                "proxyPoolId": proxy_pool_id,
                "proxyPool": pool,
                "connectionProxyEnabled": true,
                "connectionProxyUrl": proxy_url,
                "connectionNoProxy": no_proxy,
                "strictProxy": strict,
            }));
        }
    }

    // ---------------- Legacy Proxy Fallback ----------------
    if legacy_enabled && !legacy_url.is_empty() {
        let mut out = serde_json::Map::new();
        out.insert("source".to_string(), json!("legacy"));
        out.insert(
            "proxyPoolId".to_string(),
            if proxy_pool_id.is_empty() { Value::Null } else { json!(proxy_pool_id) },
        );
        out.insert("proxyPool".to_string(), Value::Null);
        out.insert("strictProxy".to_string(), json!(pool_strict_proxy));
        if let Value::Object(m) = legacy {
            for (k, v) in m {
                out.insert(k, v);
            }
        }
        return Ok(Value::Object(out));
    }

    // ---------------- No Proxy Config ----------------
    let mut out = serde_json::Map::new();
    out.insert("source".to_string(), json!("none"));
    out.insert(
        "proxyPoolId".to_string(),
        if proxy_pool_id.is_empty() { Value::Null } else { json!(proxy_pool_id) },
    );
    out.insert("proxyPool".to_string(), Value::Null);
    out.insert("strictProxy".to_string(), json!(pool_strict_proxy));
    if let Value::Object(m) = legacy {
        for (k, v) in m {
            out.insert(k, v);
        }
    }
    Ok(Value::Object(out))
}

pub fn module_name() -> &'static str {
    "src/lib/network/connectionProxy.js"
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pick_single_and_empty() {
        assert_eq!(pick_proxy_pool_id(&[], Some("random"), "p"), None);
        assert_eq!(pick_proxy_pool_id(&["a".into()], Some("round-robin"), "p").as_deref(), Some("a"));
    }

    #[test]
    fn pick_round_robin_cycles() {
        let ids = vec!["a".to_string(), "b".to_string(), "c".to_string()];
        let mut got = Vec::new();
        for _ in 0..4 {
            got.push(pick_proxy_pool_id(&ids, Some("round-robin"), "provider-rr-test").unwrap());
        }
        assert_eq!(got, vec!["a", "b", "c", "a"]);
    }

    #[test]
    fn pick_none_returns_first() {
        let ids = vec!["a".to_string(), "b".to_string()];
        assert_eq!(pick_proxy_pool_id(&ids, Some("none"), "p").as_deref(), Some("a"));
        assert_eq!(pick_proxy_pool_id(&ids, None, "p").as_deref(), Some("a"));
        let r = pick_proxy_pool_id(&ids, Some("random"), "p").unwrap();
        assert!(ids.contains(&r));
    }
}
