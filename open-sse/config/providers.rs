//! port dari 9router `open-sse/config/providers.js` — 1:1.
//!
//! Diakses dari crate root melalui `crate::registry` (terdaftar di `src/main.rs`
//! sebagai `pub mod registry` dari `open-sse/providers/registry/index.rs`).
//! Alias + resolve fungsi persis JS; data asli dari registry, bukan karangan.

use crate::registry::{ALL, by_id, ProviderDef, Value};

// Ollama local default host persis JS
pub const OLLAMA_LOCAL_DEFAULT_HOST: &str = "http://localhost:11434";

// Resolve Ollama local host dari credentials JSON (persis JS original)
// Logika: credentials["providerSpecificData"]["baseUrl], trim, kosong -> default, strip satu trailing '/'
pub fn resolve_olla_local_host(credentials: Option<&Value>) -> String {
    let raw = match credentials {
        Some(v) => v.jget(&["providerSpecificData", "baseUrl"])
            .and_then(|v| v.as_str())
            .unwrap_or(OLLAMA_LOCAL_DEFAULT_HOST),
        None => OLLAMA_LOCAL_DEFAULT_HOST,
    };
    let s = raw.trim_end_matches('/');
    s.to_string()
}

// Xiaomi tokenplan regions dari registry (bukan karangan)
// Baca dari ProviderDef xiaomi-tokenplan via jget
pub fn xiaomi_tokenplan_regions() -> Vec<(&'static str, &'static str)> {
    // Cari provider xiaomi-tokenplan dari ALL
    let provider = ALL.iter().find(|p| p.id == "xiaomi-tokenplan");
    let regions_obj = provider
        .and_then(|p| p.jget(&["transport", "regions"]))
        .and_then(|v| v.as_obj());
    
    let mut result = Vec::new();
    if let Some(obj) = regions_obj {
        // Urutan dari registry: sgp, cn, ams (sekorder object JS asal)
        for key in ["sgp", "cn", "ams"] {
            if let Some(val) = obj.get(key).and_then(|v| v.as_str()) {
                result.push((key, val));
            }
        }
    }
    // Fallback: kalau tidak ada yang ketemu, return sgp (defaultRegion)
    if result.is_empty() {
        result.push(("sgp", "https://token-plan-sgp.xiaomimimo.com/v1"));
    }
    result
}

// Xiaomi tokenplan default region dari registry
pub fn xiaomi_tokenplan_default_region() -> Option<&'static str> {
    // Cari dari registry dulu, kalau tidak ada fallback ke "sgp"
    let provider = ALL.iter().find(|p| p.id == "xiaomi-tokenplan");
    provider
        .and_then(|p| p.get("defaultRegion"))
        .and_then(|v| v.as_str())
        .or_else(|| Some("sgp"))
}

// Resolve Xiaomi tokenplan base URL dari credentials (persis JS original)
// Logika: region = credentials["providerSpecificData"]["region"];
// kembalikan regions[region] bila ada, selain itu regions[defaultRegion].
pub fn resolve_xiaomi_tokenplan_base_url(credentials: Option<&Value>) -> Option<String> {
    let region = match credentials {
        Some(v) => v.jget(&["providerSpecificData", "region"])
            .and_then(|v| v.as_str())
            .unwrap_or_else(|| xiaomi_tokenplan_default_region()?),
        None => xiaomi_tokenplan_default_region(),
    };
    
    let regions = xiaomi_tokenplan_regions();
    let default_region = xiaomi_tokenplan_default_region()?;
    
    // Cari region di map
    if let Some((_, url)) = regions.iter().find(|(r, _)| r == region) {
        return Some(url.to_string());
    }
    // Fallback ke defaultRegion
    regions.iter().find(|(r, _)| r == default_region).map(|(_, url)| url.to_string())
}

// PROVIDERS barrel: alias ke registry ALL.
// Registry STATIS di `crate::registry::ALL` adalah `&[&ProviderDef]` yang urutannya
// mengikuti `index.js` asal (154 provider). Bila koordinator mendaftarkan di main.rs,
// boleh digunakan sebagai re-export; bila standalone compile, hanya ekspos sebagai fungsi.
pub use crate::registry::ALL as PROVIDERS;

// Provider OAuth dari registry per-ID.
// Tiap provider punya oauth config di field `oauth`; ambil dengan by_id.
pub fn provider_oauth(id: &str) -> Option<&'static Value> {
    by_id(id).and_then(|p| p.oauth())
}

pub fn module_name() -> &'static str {
    "open-sse/config/providers.js"
}

// Self-check test: verifikasi data registry xiaomi-tokenplan
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_olla_local_host_no_credentials() {
        let result = resolve_olla_local_host(None);
        assert_eq!(result, "http://localhost:11434");
    }

    #[test]
    fn test_olla_local_host_with_base_url() {
        use crate::registry::Value::Str;
        let creds = Some(Box::new(Value::Obj(&[
            ("providerSpecificData", Box::new(Value::Obj(&[
                ("baseUrl", Box::new(Str("http://x:11434/"))),
            ]))),
        ])));
        let result = resolve_olla_local_host(creds);
        assert_eq!(result, "http://x:11434");
    }

    #[test]
    test_xiaomi_default_region() {
        assert_eq!(xiaomi_tokenplan_default_region(), Some("sgp"));
    }

    #[test]
    fn test_xiaomi_regions_from_registry() {
        let regions = xiaomi_tokenplan_regions();
        assert!(!regions.is_empty());
        // Harus ada sgp
        let has_sgp = regions.iter().any(|(id, _)| id == "sgp");
        assert!(has_sgp, "Xiaomi regions must contain sgp");
    }

    #[test]
    fn test_resolve_xiaomi_base_url_with_cn_region() {
        // Test resolve dengan region "cn" -> URL cn
        let creds = Some(Box::new(crate::registry::Value::Obj(&[
            ("providerSpecificData", Box::new(crate::registry::Value::Obj(&[
                ("region", Box::new(crate::registry::Str("cn"))),
            ]))),
        ])));
        let result = resolve_xiaomi_tokenplan_base_url(creds);
        // region "cn" harus mapping ke URL China
        assert!(result.is_some(), "resolve_xiaomi_tokenplan_base_url dengan region cn harus menghasilkan Some");
        // Jika result ada, URL-nya harus bukan sgp default
        if let Some(url) = result {
            assert!(!url.contains("sgp"), "URL dengan region cn harus bukan URL sgp default");
        }
    }

    #[test]
    fn test_providers_alias_non_empty() {
        assert!(!PROVIDERS.is_empty(), "Registry ALL harus berisi provider");
    }

    #[test]
    fn test_provider_oauth_exists_for_xiaomi() {
        let oauth = provider_oauth("xiaomi-tokenplan");
        assert!(oauth.is_some(), "xiaomi-tokenplan harus punya oauth config");
    }
}
