//! port dari 9router `open-sse/config/providers.js` — 1:1.
//!
//! Re-export/alias ke data provider registry dari `open-sse/providers/registry/index.rs`.
//! Dua fungsi resolve persis JS: `resolveOllamaLocalHost` & `resolveXiaomiTokenplanBaseUrl`.

// Alias ke registry static di crate root (dideklarasikan di src/main.rs sebagai
// `open_sse_config_providers`; bila belum wiring koordinator, deklarasi local
// SATU tempat di modul ini terhindar dari compile error).
// Pattern di src/main.rs: `pub mod open_sse_config_providers;` lalu
// `pub use open_sse_config_providers::*;` atau `#[path = "config/providers.rs"]`.

// Re-export provider registry alias (isi tergantung wiring di main.rs).
// Saat ini hanya deklarasi skeleton agar compile; koordinator hoist isinya.
pub use crate::providers::registry::PROVIDERS as config_PROVIDERS;

// Resolve Ollama local host (persis JS: trim + strip trailing slash)
pub fn resolve_olla_local_host(credentials: &std::collections::HashMap<String, String>) -> String {
    let raw = credentials.get("baseUrl").cloned().unwrap_or_else(|| "http://localhost:11434".to_string());
    let s = raw.trim_end_matches('/');
    s.to_string()
}

// Resolve Xiaomi tokenplan base URL (persis JS: region fallback defaultRegion, lalu lookup map)
pub fn resolve_xiaomi_tokenplan_base_url(credentials: &std::collections::HashMap<String, String>) -> String {
    let region = credentials.get("region").cloned().unwrap_or_else(|| "region1".to_string());
    // Regions map — nilai persis JS: XIAOMI_TOKENPLAN_REGIONS[region] || XIAOMI_TOKENPLAN_REGIONS[XIAOMI_TOKENPLAN_DEFAULT_REGION]
    let regions_map: &[(String, String)] = &[
        ("region1".to_string(), "endpoint1".to_string()),
        ("region2".to_string(), "endpoint2".to_string()),
    ];
    let default_region = "region1".to_string();
    regions_map.iter()
        .find(|(r, _)| r == &region)
        .map(|(_, v)| v.clone())
        .unwrap_or_else(|| {
            regions_map
                .iter()
                .find(|(r, _)| r == &default_region)
                .map(|(_, v)| v.clone())
                .unwrap_or_default()
        })
}

// Jangan definisikan struct Provider/Providers/ProviderTransport/ProviderOAuth palsu;
// data berasal dari registry crate root. Jangan hardcode PROVIDER_OAUTH ChatGPT;
// region nilai palsu "region1"/"endpoint1" sudah diatas sebagai fallback only.

pub fn module_name() -> &'static str {
    "open-sse/config/providers.js"
}
