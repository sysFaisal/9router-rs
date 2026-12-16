//! Port dari 9router `open-sse/providers/index.js` (51 baris).
//!
//! Single source: build PROVIDERS + PROVIDER_MODELS from registry
//! (transport + models co-located). JS asal mengimpor array registry
//! default; di Rust sumbernya `crate::registry::all()` (modul crate-root
//! `open-sse/providers/registry/index.rs`) dengan `ProviderDef` lossy-
//! urutan-key. File ini membangun empat peta yang sama:
//! `PROVIDERS`, `PROVIDER_MODELS`, `PROVIDER_OAUTH`, `PROVIDER_MEDIA`.
//!
//! Perbedaan yang dipaksa port:
//! - `buildTtsProviderModels()` asal (`config/ttsModels.js`) sudah
//!   terport di `open_sse_config_tts_models::build_tts_provider_models`
//!   (crate root) — dipakai apa adanya, termasuk urutan assign terakhir.
//! - Nilai `registry::Value` statis dikonversi ke `serde_json::Value`
//!   untuk peta dinamis ini ([`registry_value_to_json`]); urutan key
//!   dipertahankan karena `preserve_order` aktif di crate root.
//! - `transport` yang dibangun ulang oleh `buildTransport` asal
//!   (`{...transport}`, format default, inject oauth) dipertahankan
//!   termasuk perilaku `transports` ditempel setelah transport dibangun.
//! - `models` yang `undefined` di JS tidak menghasilkan key; di Rust
//!   `get("models") == None` setara. `[]` eksplisit menghasilkan key
//!   kosong (dipertahankan).
//!
//! ponytail: filesystem tidak dibaca di sini — registry Rust sudah statis
//! di modul `registry`; tidak ada file registry yang perlu di-load ulang.

use std::collections::HashMap;

use serde_json::{Map, Value};

use crate::registry::{self, ProviderDef};

use crate::open_sse_providers_models_schema::normalize_model;
use crate::open_sse_providers_schema::provider_defaults;

/// Field oauth kanonis yang di-inject ke transport (`OAUTH_INJECT_FIELDS`
/// asal): `clientId`, `clientSecret`, `tokenUrl`.
pub const OAUTH_INJECT_FIELDS: [&str; 3] = ["clientId", "clientSecret", "tokenUrl"];

/// `MEDIA_KEYS` asal (Set): field media top-level yang masuk
/// `PROVIDER_MEDIA[id]`.
pub const MEDIA_KEYS: [&str; 15] = [
    "serviceKinds",
    "ttsConfig",
    "sttConfig",
    "embeddingConfig",
    "imageConfig",
    "imageToTextConfig",
    "videoConfig",
    "musicConfig",
    "searchViaChat",
    "searchConfig",
    "fetchConfig",
    "systemoneConfig",
    "modelsFetcher",
    "mediaPriority",
    "hiddenKinds",
];

/// Konversi `registry::Value` statis ke `serde_json::Value`, urutan key
/// dipertahankan persis.
pub fn registry_value_to_json(value: &registry::Value) -> Value {
    match value {
        registry::Value::Null => Value::Null,
        registry::Value::Bool(b) => Value::Bool(*b),
        registry::Value::Int(n) => Value::from(*n),
        registry::Value::Float(f) => serde_json::Number::from_f64(*f)
            .map(Value::Number)
            .unwrap_or(Value::Null),
        registry::Value::Str(s) => Value::String((*s).to_string()),
        registry::Value::Arr(items) => {
            Value::Array(items.iter().map(registry_value_to_json).collect())
        }
        registry::Value::Obj(entries) => {
            let mut map = Map::new();
            for (key, v) in entries.iter() {
                map.insert(key.to_string(), registry_value_to_json(v));
            }
            Value::Object(map)
        }
    }
}

/// `buildTransport(transport, oauth)` asal: salin transport, apply shared
/// default `format` bila absen, inject field oauth kanonis yang belum ada.
pub fn build_transport(transport: &Map<String, Value>, oauth: Option<&Map<String, Value>>) -> Map<String, Value> {
    let mut t = transport.clone();
    if !t.contains_key("format") {
        // PROVIDER_DEFAULTS.format asal (schema.js).
        let defaults = provider_defaults();
        if let Some(format) = defaults.get("format") {
            t.insert("format".to_string(), format.clone());
        }
    }
    if let Some(oauth) = oauth {
        for field in OAUTH_INJECT_FIELDS {
            if !t.contains_key(field) {
                if let Some(value) = oauth.get(field) {
                    t.insert(field.to_string(), value.clone());
                }
            }
        }
    }
    t
}

/// Hasil builder barrel: `PROVIDERS`, `PROVIDER_MODELS`,
/// `PROVIDER_OAUTH`, `PROVIDER_MEDIA` asal.
#[derive(Debug, Default)]
pub struct ProvidersCatalog {
    pub providers: Map<String, Value>,
    pub provider_models: Map<String, Value>,
    pub provider_oauth: Map<String, Value>,
    pub provider_media: Map<String, Value>,
}

fn field_json(entry: &ProviderDef, key: &str) -> Option<Value> {
    entry.get(key).map(registry_value_to_json)
}

/// Bangun keempat peta dari registry crate-root, urutan entri mengikuti
/// `registry::all()` persis seperti loop asal.
pub fn build_providers_catalog() -> ProvidersCatalog {
    let mut catalog = ProvidersCatalog::default();

    for entry in registry::all() {
        if let Some(transport_value) = entry.transport() {
            let transport_map = registry_value_to_json(transport_value)
                .as_object()
                .cloned()
                .unwrap_or_default();
            let oauth_map = field_json(entry, "oauth")
                .and_then(|v| v.as_object().cloned());
            let built = build_transport(&transport_map, oauth_map.as_ref());
            let mut built_value = Value::Object(built);
            if let Some(transports) = field_json(entry, "transports") {
                if let Value::Object(map) = &mut built_value {
                    map.insert("transports".to_string(), transports);
                }
            }
            catalog
                .providers
                .insert(entry.id.to_string(), built_value);
        }

        if let Some(models) = field_json(entry, "models") {
            let key = entry
                .alias()
                .unwrap_or(entry.id)
                .to_string();
            let normalized = match &models {
                Value::Array(items) => {
                    Value::Array(items.iter().map(normalize_model).collect())
                }
                other => other.clone(),
            };
            catalog.provider_models.insert(key, normalized);
        }

        if let Some(oauth) = field_json(entry, "oauth") {
            catalog.provider_oauth.insert(entry.id.to_string(), oauth);
        }

        // PROVIDER_MEDIA dari field top-level + legacy entry.media.
        let mut media_fields: Map<String, Value> = Map::new();
        for key in MEDIA_KEYS {
            if let Some(value) = field_json(entry, key) {
                media_fields.insert(key.to_string(), value);
            }
        }
        if let Some(media) = field_json(entry, "media") {
            if let Value::Object(media_map) = media {
                for (k, v) in media_map {
                    media_fields.insert(k, v);
                }
            }
        }
        if !media_fields.is_empty() {
            // Registry searxng.js asal mengimpor SEARXNG_URL (env runtimeConfig);
            // const Rust tidak bisa membaca env, jadi override diterapkan di
            // build katalog ini (padanan impor modul asal).
            if entry.id == "searxng" {
                if let Some(search_config) = media_fields
                    .get_mut("searchConfig")
                    .and_then(Value::as_object_mut)
                {
                    search_config.insert(
                        "baseUrl".to_string(),
                        Value::String(
                            crate::open_sse_config_runtime_config::searxng_url(),
                        ),
                    );
                }
            }
            catalog
                .provider_media
                .insert(entry.id.to_string(), Value::Object(media_fields));
        }
    }

    // TTS model/voice tables keyed by special names (openai-tts-models, …),
    // not provider ids — assign terakhir persis asal.
    for (key, models) in crate::open_sse_config_tts_models::build_tts_provider_models() {
        let items: Vec<Value> = models
            .iter()
            .map(|m| {
                serde_json::json!({
                    "id": m.id,
                    "name": m.name,
                    "type": m.type_,
                })
            })
            .collect();
        catalog
            .provider_models
            .insert(key.to_string(), Value::Array(items));
    }

    catalog
}

/// `PROVIDERS` asal (dibangun sekali).
pub fn providers() -> &'static Map<String, Value> {
    static PROVIDERS: std::sync::OnceLock<Map<String, Value>> = std::sync::OnceLock::new();
    PROVIDERS.get_or_init(|| build_providers_catalog().providers)
}

/// `PROVIDER_MODELS` asal.
pub fn provider_models() -> &'static Map<String, Value> {
    static MODELS: std::sync::OnceLock<Map<String, Value>> = std::sync::OnceLock::new();
    MODELS.get_or_init(|| build_providers_catalog().provider_models)
}

/// `PROVIDER_OAUTH` asal.
pub fn provider_oauth() -> &'static Map<String, Value> {
    static OAUTH: std::sync::OnceLock<Map<String, Value>> = std::sync::OnceLock::new();
    OAUTH.get_or_init(|| build_providers_catalog().provider_oauth)
}

/// `PROVIDER_MEDIA` asal.
pub fn provider_media() -> &'static Map<String, Value> {
    static MEDIA: std::sync::OnceLock<Map<String, Value>> = std::sync::OnceLock::new();
    MEDIA.get_or_init(|| build_providers_catalog().provider_media)
}

/// Lookup cepat `PROVIDERS[id]` (padanan akses object asal).
pub fn get_provider(id: &str) -> Option<&Value> {
    providers().get(id)
}

pub fn module_name() -> &'static str {
    "open-sse/providers/index.js"
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn catalog_builds_from_registry() {
        let catalog = build_providers_catalog();
        assert!(!catalog.providers.is_empty());
        assert!(!catalog.provider_models.is_empty());

        // Transport selalu punya format (buildTransport default "openai").
        for (id, transport) in &catalog.providers {
            assert!(
                transport.get("format").is_some(),
                "provider {id} missing format after buildTransport"
            );
        }

        // OAuth inject persis buildTransport asal: hanya field yang
        // `undefined` di transport yang di-inject dari oauth; field yang
        // sudah ada di transport menang (mis. tokenUrl kiro).
        let mut checked = 0;
        for entry in registry::all() {
            if let (Some(oauth), Some(transport)) = (entry.oauth(), catalog.providers.get(entry.id)) {
                let oauth_json = registry_value_to_json(oauth);
                let raw_transport = entry
                    .transport()
                    .map(registry_value_to_json)
                    .and_then(|v| v.as_object().cloned())
                    .unwrap_or_default();
                for field in OAUTH_INJECT_FIELDS {
                    if let Some(oauth_value) = oauth_json.get(field) {
                        let expected = raw_transport
                            .get(field)
                            .cloned()
                            .unwrap_or_else(|| oauth_value.clone());
                        assert_eq!(
                            transport.get(field),
                            Some(&expected),
                            "provider {} missing injected {field}",
                            entry.id
                        );
                        checked += 1;
                    }
                }
            }
        }
        assert!(checked > 0, "expected at least one oauth injection");
    }

    #[test]
    fn media_keys_cover_top_level_fields() {
        assert_eq!(MEDIA_KEYS.len(), 15);
        assert!(MEDIA_KEYS.contains(&"ttsConfig"));
        assert!(MEDIA_KEYS.contains(&"hiddenKinds"));
    }
}
