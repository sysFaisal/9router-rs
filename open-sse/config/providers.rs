//! port dari 9router `open-sse/config/providers.js` — 1:1.
//!
//! JS asal re-export `PROVIDERS`/`PROVIDER_OAUTH` dari `../providers/index.js`
//! (map id -> transport hasil `buildTransport`, id -> oauth). Accessor
//! `provider_transport`/`provider_oauth` di bawah mendelegasikan ke katalog
//! terbangun `crate::open_sse_providers_index` — jadi field hasil injeksi
//! `buildTransport` (default `format`, oauth `clientId`/`tokenUrl`) ikut ada,
//! persis JS. Registry mentah tetap terbaca lewat `crate::registry::by_id`
//! bila memang dibutuhkan; accessor ini murni internal dan tidak boleh
//! terekspos ke rute publik (oauth membawa `clientSecret`).

use crate::registry::by_id;

/// `OLLAMA_LOCAL_DEFAULT_HOST` (providers.js).
pub const OLLAMA_LOCAL_DEFAULT_HOST: &str = "http://localhost:11434";

/// `resolveOllamaLocalHost(credentials)` — `providerSpecificData.baseUrl`
/// di-trim; kosong -> [`OLLAMA_LOCAL_DEFAULT_HOST`]; lalu strip satu
/// trailing `/` (`replace(/\/$/, "")`).
pub fn resolve_ollama_local_host(credentials: Option<&serde_json::Value>) -> String {
    let raw = credentials
        .and_then(|c| c.get("providerSpecificData"))
        .and_then(|d| d.get("baseUrl"))
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(OLLAMA_LOCAL_DEFAULT_HOST);
    raw.strip_suffix('/').unwrap_or(raw).to_string()
}

/// `XIAOMI_TOKENPLAN_REGIONS` — `PROVIDERS["xiaomi-tokenplan"].regions` di JS.
pub fn xiaomi_tokenplan_regions() -> Vec<(&'static str, &'static str)> {
    let Some(obj) = by_id("xiaomi-tokenplan")
        .and_then(|p| p.jget(&["transport", "regions"]))
        .and_then(|v| v.as_obj())
    else {
        return Vec::new();
    };
    obj.iter()
        .filter_map(|(key, value)| value.as_str().map(|url| (*key, url)))
        .collect()
}

/// `XIAOMI_TOKENPLAN_DEFAULT_REGION` — `PROVIDERS["xiaomi-tokenplan"].defaultRegion`.
pub fn xiaomi_tokenplan_default_region() -> Option<&'static str> {
    by_id("xiaomi-tokenplan")?
        .jget(&["transport", "defaultRegion"])
        .and_then(|v| v.as_str())
}

/// `resolveXiaomiTokenplanBaseUrl(credentials)` —
/// `REGIONS[region] || REGIONS[defaultRegion]`.
pub fn resolve_xiaomi_tokenplan_base_url(
    credentials: Option<&serde_json::Value>,
) -> Option<String> {
    let regions = xiaomi_tokenplan_regions();
    let region = credentials
        .and_then(|c| c.get("providerSpecificData"))
        .and_then(|d| d.get("region"))
        .and_then(|v| v.as_str());
    if let Some(url) = region.and_then(|r| regions.iter().find(|(id, _)| *id == r)) {
        return Some(url.1.to_string());
    }
    let default_region = xiaomi_tokenplan_default_region()?;
    regions
        .iter()
        .find(|(id, _)| *id == default_region)
        .map(|(_, url)| url.to_string())
}

/// `PROVIDERS[id]` — transport hasil `buildTransport` (default `format` +
/// injeksi field oauth), sama seperti re-export JS asal. Konsumen saat ini:
/// tidak ada di luar modul ini (executor membaca registry langsung);
/// delegasi ini aman karena tidak ada pemanggil yang bergantung pada bentuk
/// mentah tanpa default `format`.
pub fn provider_transport(id: &str) -> Option<&'static serde_json::Value> {
    // Leak sekali per provider: katalog terbangun tidak static (JSON runtime),
    // signature lama menuntut &'static. Konsumen internal saja (default.rs:52
    // membaca format/baseUrl); kebocoran dibatasi jumlah provider (puluhan).
    static CACHE: std::sync::OnceLock<
        std::sync::Mutex<std::collections::HashMap<String, &'static serde_json::Value>>,
    > = std::sync::OnceLock::new();
    let cache = CACHE.get_or_init(|| std::sync::Mutex::new(std::collections::HashMap::new()));
    if let Some(v) = cache.lock().unwrap().get(id) {
        return Some(*v);
    }
    let built = crate::open_sse_providers_index::get_provider(id)?;
    let leaked: &'static serde_json::Value = Box::leak(Box::new(built.clone()));
    cache.lock().unwrap().insert(id.to_string(), leaked);
    Some(leaked)
}

/// `PROVIDER_OAUTH[id]` — map oauth terbangun. Satu-satunya konsumen luar:
/// `services/oauthCredentialManager.rs` (`maxRefreshAgeMs`, `refreshLeadMs`,
/// `trackRefreshAt` via `get`/`as_i64`/`as_f64`/`as_bool` — API yang sama di
/// `serde_json::Value`, nilai identik dengan registry mentah).
/// Internal saja: oauth memuat `clientSecret`, jangan ekspos ke rute publik.
pub fn provider_oauth(id: &str) -> Option<&'static serde_json::Value> {
    crate::open_sse_providers_index::provider_oauth().get(id)
}

pub fn module_name() -> &'static str {
    "open-sse/config/providers.js"
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ollama_host_default() {
        assert_eq!(resolve_ollama_local_host(None), "http://localhost:11434");
    }

    #[test]
    fn ollama_host_strips_one_trailing_slash() {
        let creds = serde_json::json!({"providerSpecificData": {"baseUrl": " http://x:11434/ "}});
        assert_eq!(resolve_ollama_local_host(Some(&creds)), "http://x:11434");
        let creds = serde_json::json!({"providerSpecificData": {"baseUrl": "http://x:11434//"}});
        assert_eq!(resolve_ollama_local_host(Some(&creds)), "http://x:11434/");
    }

    #[test]
    fn xiaomi_regions_match_registry() {
        assert_eq!(
            xiaomi_tokenplan_regions(),
            vec![
                ("sgp", "https://token-plan-sgp.xiaomimimo.com/v1"),
                ("cn", "https://token-plan-cn.xiaomimimo.com/v1"),
                ("ams", "https://token-plan-ams.xiaomimimo.com/v1"),
            ]
        );
        assert_eq!(xiaomi_tokenplan_default_region(), Some("sgp"));
    }

    #[test]
    fn xiaomi_resolve_fallbacks() {
        let cn = serde_json::json!({"providerSpecificData": {"region": "cn"}});
        assert_eq!(
            resolve_xiaomi_tokenplan_base_url(Some(&cn)).as_deref(),
            Some("https://token-plan-cn.xiaomimimo.com/v1")
        );
        let unknown = serde_json::json!({"providerSpecificData": {"region": "xx"}});
        assert_eq!(
            resolve_xiaomi_tokenplan_base_url(Some(&unknown)).as_deref(),
            Some("https://token-plan-sgp.xiaomimimo.com/v1")
        );
        assert_eq!(
            resolve_xiaomi_tokenplan_base_url(None).as_deref(),
            Some("https://token-plan-sgp.xiaomimimo.com/v1")
        );
    }

    #[test]
    fn accessors_read_registry() {
        assert!(provider_transport("xiaomi-tokenplan").is_some());
        assert!(provider_oauth("xiaomi-tokenplan").is_none());
        assert!(provider_transport("tidak-ada").is_none());
    }

    #[test]
    fn transport_is_build_transport_output() {
        // Delegasi ke katalog: transport terbangun selalu membawa default
        // `format` dari buildTransport, dan oauth codex terbaca dari map
        // PROVIDER_OAUTH (konsumen oauthCredentialManager).
        let t = provider_transport("xiaomi-tokenplan").expect("transport");
        assert!(t.get("format").is_some());
        assert!(provider_oauth("codex").is_some());
    }
}
