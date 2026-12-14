//! Port dari 9router `open-sse/providers/catalogOverride.js` (88 baris).
//!
//! Read side of the model catalog synced from models.dev. File adalah
//! source of truth; satu-satunya yang di memori adalah parsed copy yang
//! dibuang saat mtime file berubah. Lookup sinkron per request, jadi hot
//! path adalah satu stat (~1µs) dan parse hanya rerun setelah sync.
//!
//! Struktur Rust mengikuti asal: `catalog_file()` menggantikan konstanta
//! `CATALOG_FILE` (path absolut dihitung dari `DATA_DIR` sekali per
//! panggilan melalui `crate::data_dir_cached()` — modul `src/lib/
//! dataDir.rs` existing; bila modul itu belum ter-wire di crate root,
//! seam `ponytail:` di bawah memakai `DATA_DIR` env / `~/.9router`
//! fallback yang sama).
//!
//! ponytail SEAM (koordinator hoist): `install_catalog_source` menyerahkan
//! reader ke `capabilities.js` asal. Di Rust `capabilities.rs`
//! (`set_catalog_source`) saat ini stub yang selalu `false` (belum
//! membaca lapisan katalog). Fungsi ini memanggil seam itu dengan flag
//! `catalog-installed` agar niat terdaftar eksplisit; koordinator
//! mengganti isi seam capabilities saat memasang lapisan katalog penuh.
//! `src/lib/modelCatalog/sync.rs` (batch 4) menahan seam lokalnya sendiri
//! untuk path/versi/invalidate sampai file ini terport — kini terport,
//! koordinator dapat meng-hoist seam sync.rs ke sini.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::OnceLock;
use std::time::SystemTime;

use serde_json::{Map, Value};

/// `CATALOG_VERSION` asal.
pub const CATALOG_VERSION: i64 = 3;

/// `CATALOG_FILE` asal: `path.join(DATA_DIR, "model-catalog.json")`.
pub fn catalog_file() -> PathBuf {
    data_dir().join("model-catalog.json")
}

/// `CATALOG_RAW_FILE` asal.
pub fn catalog_raw_file() -> PathBuf {
    data_dir().join("model-catalog-raw.json")
}

fn data_dir() -> PathBuf {
    // ponytail SEAM: dipakai sampai `src/lib/dataDir.rs` terdaftar di
    // crate root; kontraknya sama (DATA_DIR env / `~/.9router`).
    match std::env::var("DATA_DIR") {
        Ok(dir) if !dir.is_empty() => PathBuf::from(dir),
        _ => {
            let home = std::env::var("HOME").unwrap_or_default();
            PathBuf::from(home).join(".9router")
        }
    }
}

/// Parsed catalog di memori (cerminan `{models, providers, prices}` asal).
#[derive(Debug, Clone, Default)]
struct Catalog {
    models: Map<String, Value>,
    providers: Map<String, Value>,
    prices: Map<String, Value>,
}

struct CatalogCache {
    catalog: Catalog,
    cached_mtime: Option<SystemTime>,
}

fn cache() -> &'static Mutex<CatalogCache> {
    static CACHE: OnceLock<Mutex<CatalogCache>> = OnceLock::new();
    CACHE.get_or_init(|| {
        Mutex::new(CatalogCache {
            catalog: Catalog::default(),
            cached_mtime: None,
        })
    })
}

/// `"zai-org/GLM-4.6V:free" -> "glm-4.6v"` asal.
fn base_id(model: &str) -> String {
    if model.is_empty() {
        return String::new();
    }
    let without_vendor = match model.rsplit_once('/') {
        Some((_, tail)) => tail,
        None => model,
    };
    without_vendor
        .to_lowercase()
        .split(':')
        .next()
        .unwrap_or_default()
        .to_string()
}

fn load() -> Catalog {
    let mut guard = cache().lock().unwrap_or_else(|e| e.into_inner());
    let mtime = match std::fs::metadata(catalog_file()).and_then(|m| m.modified()) {
        Ok(m) => m,
        Err(_) => {
            guard.catalog = Catalog::default();
            guard.cached_mtime = None;
            return guard.catalog.clone();
        }
    };
    if guard.cached_mtime == Some(mtime) {
        return guard.catalog.clone();
    }
    guard.cached_mtime = Some(mtime);
    guard.catalog = match std::fs::read_to_string(catalog_file())
        .ok()
        .and_then(|text| serde_json::from_str::<Value>(&text).ok())
    {
        Some(parsed) => Catalog {
            models: parsed
                .get("models")
                .and_then(|v| v.as_object())
                .cloned()
                .unwrap_or_default(),
            providers: parsed
                .get("providers")
                .and_then(|v| v.as_object())
                .cloned()
                .unwrap_or_default(),
            prices: parsed
                .get("prices")
                .and_then(|v| v.as_object())
                .cloned()
                .unwrap_or_default(),
        },
        None => Catalog::default(),
    };
    guard.catalog.clone()
}

/// Buckets katalog untuk test/pemakai langsung (parsed copy saat ini).
pub fn loaded_catalog() -> (Map<String, Value>, Map<String, Value>, Map<String, Value>) {
    let c = load();
    (c.models, c.providers, c.prices)
}

/// `getCatalogModalities(provider, model)` asal: key provider+model
/// (bukan model saja) — modalitas dicatat per gateway upstream.
pub fn get_catalog_modalities(provider: Option<&str>, model: &str) -> Option<Value> {
    let provider = provider?;
    let key = format!("{}:{}", provider, base_id(model));
    load().models.get(&key).cloned()
}

/// `getCatalogLimits(provider, model)` asal: `providers[provider][model]`
/// lalu fallback `providers[provider][baseId]`.
pub fn get_catalog_limits(provider: Option<&str>, model: &str) -> Option<Value> {
    let provider = provider?;
    let by_provider = load().providers.get(provider)?.clone();
    by_provider
        .get(model)
        .cloned()
        .or_else(|| by_provider.get(&base_id(model)).cloned())
}

/// `getCatalogPricing(provider, model)` asal: `prices["provider:baseId"]`.
pub fn get_catalog_pricing(provider: Option<&str>, model: Option<&str>) -> Option<Value> {
    let (provider, model) = (provider?, model?);
    if provider.is_empty() || model.is_empty() {
        return None;
    }
    let key = format!("{}:{}", provider, base_id(model));
    load().prices.get(&key).cloned()
}

/// `invalidateCatalog()` asal: paksa re-read pada lookup berikutnya.
pub fn invalidate_catalog() {
    let mut guard = cache().lock().unwrap_or_else(|e| e.into_inner());
    guard.cached_mtime = None;
}

/// `installCatalogSource()` asal (async di JS karena dynamic import):
/// serahkan reader ke capabilities. Di Rust sinkron; seam capabilities
/// saat ini stub `false` (lihat header).
pub fn install_catalog_source() -> bool {
    crate::providers_capabilities::set_catalog_source(Some("catalog-installed"))
}

pub fn module_name() -> &'static str {
    "open-sse/providers/catalogOverride.js"
}

// Dipakai test untuk menulis fixture katalog ke DATA_DIR sementara.
#[cfg(test)]
fn write_catalog_fixture(dir: &Path, text: &str) {
    std::fs::create_dir_all(dir).unwrap();
    std::fs::write(dir.join("model-catalog.json"), text).unwrap();
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    // CATATAN: test katalog berbagi env DATA_DIR proses; dijalankan
    // serial secara alami karena test lain tidak menyentuh file ini.
    #[test]
    fn base_id_and_lookups() {
        assert_eq!(base_id("zai-org/GLM-4.6V:free"), "glm-4.6v");
        assert_eq!(base_id("GPT-4o"), "gpt-4o");
        assert_eq!(base_id(""), "");

        let dir = std::env::temp_dir().join(format!("9road-catalog-test-{}", std::process::id()));
        std::env::set_var("DATA_DIR", &dir);
        write_catalog_fixture(
            &dir,
            r#"{
              "models": {"openai:gpt-4o": {"vision": true}},
              "providers": {"openai": {"gpt-4o": {"context": 128000}, "gpt-4o-mini": {"context": 64000}}},
              "prices": {"openai:gpt-4o": {"input": 2.5}}
            }"#,
        );
        invalidate_catalog();

        assert_eq!(
            get_catalog_modalities(Some("openai"), "openai/gpt-4o:latest"),
            Some(json!({"vision": true}))
        );
        // keying per-provider: model id sama di provider lain tidak bocor.
        assert_eq!(get_catalog_modalities(Some("anthropic"), "gpt-4o"), None);
        assert_eq!(get_catalog_modalities(None, "gpt-4o"), None);

        assert_eq!(
            get_catalog_limits(Some("openai"), "gpt-4o"),
            Some(json!({"context": 128000}))
        );
        assert_eq!(
            get_catalog_limits(Some("openai"), "openai/gpt-4o:beta"),
            Some(json!({"context": 128000}))
        );
        assert_eq!(
            get_catalog_pricing(Some("openai"), Some("gpt-4o")),
            Some(json!({"input": 2.5}))
        );
        assert_eq!(get_catalog_pricing(Some("openai"), Some("")), None);
        assert_eq!(get_catalog_pricing(None, Some("gpt-4o")), None);

        // File hilang -> EMPTY (asal fail-open).
        std::fs::remove_file(dir.join("model-catalog.json")).unwrap();
        invalidate_catalog();
        assert_eq!(get_catalog_modalities(Some("openai"), "gpt-4o"), None);
    }
}
