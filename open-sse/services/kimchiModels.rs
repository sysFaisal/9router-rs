//! Port sebagian dari 9router `open-sse/services/kimchiModels.js` (slice
//! executor kimchi): hanya `getCachedKimchiModelMetadata`.
//!
//! ponytail: katalog cache (`metadataByModelId`) di asal hanya diisi
//! `resolveKimchiModels` lewat fetch jaringan ke `llm.kimchi.dev`
//! (`/v1/models/metadata`). Resolver itu belum terport di slice ini
//! (dilarang fetch), jadi cache selalu kosong dan fungsi ini selalu
//! mengembalikan `None`. Pemanggil (`isAnthropicBackedKimchiModel` di
//! `executors/kimchi.rs`) tetap berfungsi lewat fallback regex nama model
//! dari asal. Upgrade path: port `resolveKimchiModels` +
//! `rememberModels` yang mengisi map ini, lalu lookup di bawah dipakai apa
//! adanya.

#![allow(dead_code)]

use serde_json::Value as JsonValue;

/// `getCachedKimchiModelMetadata(modelId)`: guard string kosong; id
/// dipotong setelah `/` terakhir, lalu lookup case-sensitive +
/// lowercase di `metadataByModelId`. Map kosong (lihat doc modul) ->
/// selalu `None` pada slice ini.
pub fn get_cached_kimchi_model_metadata(model_id: &str) -> Option<JsonValue> {
    if model_id.trim().is_empty() {
        return None;
    }
    let _raw = model_id.rsplit('/').next().unwrap_or(model_id);
    // ponytail: `metadataByModelId` kosong sampai catalog resolver terport.
    None
}

pub fn module_name() -> &'static str {
    "open-sse/services/kimchiModels.js"
}
