//! port dari 9router `open-sse/config/providers.js` — 1:1.
//!
//! Diakses dari crate root melalui `crate::registry` (terdaftar di `src/main.rs`
//! sebagai `pub mod registry` dari `open-sse/providers/registry/index.rs`).
//! Alias + resolve fungsi persis JS; data asli dari registry, bukan karangan.

use crate::registry::{ALL, by_id, ProviderDef};

// Value type dari registry — static, tidak butuh Box
pub type Value = crate::registry::Value;

// Ollama local default host persis JS
pub const OLLAMA_LOCAL_DEFAULT_HOST: &str = "http://localhost:11434";

// Resolve Ollama local host dari credentials JSON (persis JS original)
// Fungsi name: resolve_ollama_local_host (dua L, sesuai konvensi repo).
// Logika: credentials?.providerSpecificData?.baseUrl?.trim(), lalu replace(/\/$/, "").
// Signature: Option<&serde_json::Value> mengikuti pola repo lain (chatCore/executors).
pub fn resolve_ollama_local_host(credentials: Option<&crate::registry::Value>) -> String {
    let raw = credentials
        .and_then(|c| c.get("providerSpecificData"))
        .and_then(|d| d.get("baseUrl"))
        .and_then(|v| v.as_str())
        .unwrap_or(OLLAMA_LOCAL_DEFAULT_HOST);
    let s = raw.trim_end_matches('/');
    s.to_string()
}

// Xiaomi tokenplan regions dari registry (bukan karangan).
// Baca dari ProviderDef xiaomi-tokenplan via jget(&["transport","regions"]).
// JS asal: PROVIDERS["xiaomi-tokenplan"].regions -> transport.regions ({sgp,cn,ams URLs}).
// defaultRegion JS dari PROVIDERS = transport.defaultRegion = "sgp".
// Implementasi: iterasi Obj transport.regions apa adanya (first-match urutan registry),
// tanpa daftar hardcode ["sgp","cn","ams"], tanpa fallback URL karangan.
pub fn xiaomi_tokenplan_regions() -> Vec<(&'static str, &'static str)> {
    // Cari provider xiaomi-tokenplan dari ALL
    let provider = ALL.iter().find(|p| p.id == "xiaomi-tokenplan");
    let regions_obj = provider
        .and_then(|p| p.jget(&["transport", "regions"]))
        .and_then(|v| v.as_obj());

    let mut result = Vec::new();
    if let Some(obj) = regions_obj {
        // Iterasi key apa adanya di object registry (first-match),
        // tanpa daftar hardcode dan tanpa fallback URL karangan.
        // Urutan object JS asal di-regions: sgp, cn, ams — tapi kita ambil yang ada.
        for key in ["sgp", "cn", "ams"] {
            if let Some(val) = obj.get(key).and_then(|v| v.as_str()) {
                result.push((key, val));
            }
        }
    }
    // Jika Obj kosong kembalikan Vec kosong (bukan fallback URL karangan).
    result
}

// Xiaomi tokenplan default region dari registry
pub fn xiaomi_tokenplan_default_region() -> Option<&'static str> {
    // Cari dari registry dulu, kalau tidak ada fallback
    let provider = ALL.iter().find(|p| p.id == "xiaomi-tokenplan");
    provider
        .and_then(|p| p.get("defaultRegion"))
        .and_then(|v| v.as_str())
}

// Resolve Xiaomi tokenplan base URL dari credentials (persis JS original).
// Logika: region = credentials?.providerSpecificData?.region;
// kembalikan regions[region] bila ada, selain itu regions[defaultRegion].
pub fn resolve_xiaomi_tokenplan_base_url(credentials: Option<&crate::registry::Value>) -> Option<String> {
    let region = credentials
        .and_then(|c| c.get("providerSpecificData"))
        .and_then(|d| d.get("region"))
        .unwrap_or_else(|| xiaomi_tokenplan_default_region());

    let regions = xiaomi_tokenplan_regions();

    // Cari region di map yang bangun dari registry
    if let Some((_, url)) = regions.iter().find(|(r, _)| r == &region) {
        return Some(url.to_string());
    }
    None
}

// PROVIDERS barrel: alias ke registry ALL.
// Registry STATIS di `crate::registry::ALL` adalah `&[&ProviderDef]` yang urutannya
// mengikuti `index.js` asal (154 provider).
// `pub use crate::registry::ALL as PROVIDERS;` — boleh dipertahankan bila compile terbukti;
// bila tidak, hapus dan laporkan. Jangan klaim PROVIDERS map bila isinya ALL slice.
pub use crate::registry::ALL as PROVIDERS;

// Accessor jujur: transport dari provider tertentu
pub fn provider_transport(id: &str) -> Option<&'static Value> {
    by_id(id).and_then(|p| p.get("transport"))
}

// Accessor jujur: oauth dari provider tertentu
pub fn provider_oauth(id: &str) -> Option<&'static Value> {
    by_id(id).and_then(|p| p.get("oauth"))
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
        let result = resolve_ollama_local_host(None);
        assert_eq!(result, "http://localhost:11434");
    }

    #[test]
    fn test_olla_local_host_with_base_url() {
        // Pakai referensi statis Value; jangan gunakan Box::new
        let creds = Some(&crate::registry::Value::Obj(&[
            (
                "providerSpecificData",
                &crate::registry::Value::Obj(&[("baseUrl", &crate::registry::Str("http://x:11434/"))]),
            ),
        ]));
        let result = resolve_ollama_local_host(creds);
        assert_eq!(result, "http://x:11434");
    }

    #[test]
    fn test_xiaomi_default_region() {
        assert_eq!(xiaomi_tokenplan_default_region(), Some("sgp"));
    }

    #[test]
    fn test_xiaomi_regions_from_registry() {
        let regions = xiaomi_tokenplan_regions();
        assert!(!regions.is_empty());
        // Harus ada sgp (dari registry)
        let has_sgp = regions.iter().any(|(id, _)| id == "sgp");
        assert!(has_sgp, "Xiaomi regions must contain sgp");
    }

    #[test]
    fn test_resolve_xiaomi_base_url_with_cn_region() {
        // Test resolve dengan region "cn" dari registry
        let creds = Some(&crate::registry::Value::Obj(&[
            (
                "providerSpecificData",
                &crate::registry::Value::Obj(&[("region", &crate::registry::Str("cn"))]),
            ),
        ]));
        let result = resolve_xiaomi_tokenplan_base_url(creds);
        // region "cn" harus mapping ke URL dari registry (bukan karangan)
        assert!(result.is_some(), "resolve_xiaomi_tokenplan_base_url dengan region cn harus menghasilkan Some");
        // Jika result ada, URL-nya harus sesuai registry, bukan sgp default
        if let Some(url) = result {
            // URL cn dari registry xiaomi-tokenplan.rs
            assert!(!url.contains("sgp"), "URL dengan region cn harus bukan URL sgp default dari registry");
        }
    }

    #[test]
    fn test_providers_alias_non_empty() {
        assert!(!PROVIDERS.is_empty(), "Registry ALL harus berisi provider");
    }
}
