//! Port dari 9router `src/app/api/providers/catalog/route.js`
//! (`GET /api/providers/catalog` — katalog provider statis untuk halaman detail).
//!
//! ponytail: asal 9router tidak punya route katalog ini (frontend membaca
//! `AI_PROVIDERS` dari `open-sse/providers/registry` yang di-bundle).
//! Di 9router-rs registry hanya ada di binary Rust, jadi bentuk `AI_PROVIDERS`-nya
//! disajikan di sini dari sumber yang sama (`crate::registry::all()`),
//! persis seperti `GET /api/models` membangun `AI_MODELS` darinya.

use std::sync::OnceLock;

use axum::{body::Bytes, extract::State, http::HeaderMap};
use serde_json::{json, Value};

fn reg_to_json(v: &crate::registry::Value) -> Value {
    match v {
        crate::registry::Value::Null => Value::Null,
        crate::registry::Value::Bool(b) => Value::Bool(*b),
        crate::registry::Value::Int(n) => json!(*n),
        crate::registry::Value::Float(f) => json!(*f),
        crate::registry::Value::Str(s) => Value::String(s.to_string()),
        crate::registry::Value::Arr(a) => Value::Array(a.iter().map(reg_to_json).collect()),
        crate::registry::Value::Obj(o) => {
            let mut m = serde_json::Map::new();
            for (k, val) in *o {
                m.insert(k.to_string(), reg_to_json(val));
            }
            Value::Object(m)
        }
    }
}

/// Field opsional katalog: disalin dari registry HANYA bila ada di entry.
/// SECURITY: allowlist eksplisit — field internal (`transport`, `oauth`,
/// `auth`, clientId/tokenUrl/header) TIDAK PERNAH ikut ke katalog publik.
const OPTIONAL_FIELDS: &[&str] = &[
    // uiAlias mentah (alias ter-collapse di atas tetap dipertahankan).
    "uiAlias",
    // Display lengkap (frontend butuh icon/textIcon/website/notice/deprecated).
    "display",
    // Media (MEDIA_ENTRY_KEYS providers.js asal + objek `media` bila ada).
    "media",
    "serviceKinds",
    "mediaPriority",
    "hiddenKinds",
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
    "credentialFallback",
    "systemoneConfig",
    "modelsFetcher",
    // Auth/feature flags yang dibaca buildProviderEntry + konsumenshared.
    "hasFree",
    "passthroughModels",
    "authType",
    "authHint",
    "apiKeyOptionalWith",
    "usageCredential",
    "credentialForm",
    "thinkingConfig",
    "regions",
    "defaultRegion",
    "hasProviderSpecificData",
];

/// Subkey `display.*` yang aman dipublikasikan (display hanya berisi
/// metadata UI; tetap allowlist agar tak ada kebocoran bila registry berubah).
const DISPLAY_KEYS: &[&str] = &[
    "name",
    "icon",
    "color",
    "textIcon",
    "website",
    "notice",
    "deprecated",
    "deprecationNotice",
];

static CATALOG_FULL_CACHE: OnceLock<(Bytes, String)> = OnceLock::new();
static CATALOG_LITE_CACHE: OnceLock<(Bytes, String)> = OnceLock::new();

fn build_catalog_payload(lite: bool) -> (Bytes, String) {
    let mut providers = Vec::new();
    for def in crate::registry::all() {
        let alias = def
            .ui_alias()
            .filter(|s| !s.is_empty())
            .or_else(|| def.alias().filter(|s| !s.is_empty()))
            .unwrap_or(def.id);
        let mut entry = json!({
            "id": def.id,
            "name": def.display_name().unwrap_or(def.id),
            "color": def.display_color().unwrap_or("#64748B"),
            "alias": alias,
            "category": def.category().unwrap_or("apikey"),
            "priority": def.priority(),
            "noAuth": def.get("noAuth").and_then(|v| v.as_bool()).unwrap_or(false),
            "hasOAuth": def.get("hasOAuth").and_then(|v| v.as_bool()).unwrap_or(false),
            "hidden": def.get("hidden").and_then(|v| v.as_bool()).unwrap_or(false),
            "authModes": def.get("authModes").map(reg_to_json).unwrap_or_else(|| json!([])),
        });
        if !lite {
            entry.as_object_mut().expect("entry selalu object").insert(
                "models".into(),
                Value::Array(
                    def.models()
                        .map(|list| list.iter().map(reg_to_json).collect::<Vec<Value>>())
                        .unwrap_or_default(),
                ),
            );
        }
        let obj = entry.as_object_mut().expect("entry selalu object");
        obj.insert(
            "directAuthModes".into(),
            json!(direct_auth_modes(def.category())),
        );
        // Field opsional allowlist: hanya bila ada di registry entry.
        for key in OPTIONAL_FIELDS {
            let Some(v) = def.get(key) else { continue };
            if *key == "display" {
                // `display` diproyeksikan per-subkey allowlist (bukan salin
                // utuh) agar subkey baru di registry tak bocor diam-diam.
                let mut display = serde_json::Map::new();
                for sub in DISPLAY_KEYS {
                    if let Some(sv) = v.get(sub) {
                        display.insert(sub.to_string(), reg_to_json(sv));
                    }
                }
                obj.insert("display".into(), Value::Object(display));
            } else {
                obj.insert(key.to_string(), reg_to_json(v));
            }
        }
        // features: hanya usage/usageApikey (USAGE_SUPPORTED_PROVIDERS asal).
        if let Some(f) = def.get("features") {
            let mut features = serde_json::Map::new();
            for sub in ["usage", "usageApikey"] {
                if let Some(fv) = f.get(sub) {
                    features.insert(sub.to_string(), reg_to_json(fv));
                }
            }
            if !features.is_empty() {
                obj.insert("features".into(), Value::Object(features));
            }
        }
        providers.push(entry);
    }
    let bytes =
        Bytes::from(serde_json::to_vec(&json!({ "providers": providers })).unwrap_or_default());
    let etag = crate::proxy::compute_weak_etag(&bytes);
    (bytes, etag)
}

/// `GET /api/providers/catalog`
/// Query `?lite=1` / `?lite=true`: entry tanpa `models` (array model statis semua
/// provider adalah porsi terbesar katalog; hanya halaman detail provider yang
/// memakainya). Tanpa query, bentuk penuh persis seperti sebelumnya.
pub async fn get(
    _state: State<crate::AppState>,
    headers: HeaderMap,
    axum::extract::Query(params): axum::extract::Query<std::collections::HashMap<String, String>>,
) -> axum::response::Response {
    let lite = params
        .get("lite")
        .is_some_and(|v| v == "1" || v.eq_ignore_ascii_case("true"));
    let slot = if lite {
        &CATALOG_LITE_CACHE
    } else {
        &CATALOG_FULL_CACHE
    };
    let (bytes, etag) = slot.get_or_init(|| build_catalog_payload(lite));
    crate::proxy::etag_json_response(&headers, bytes.clone(), etag)
}

fn direct_auth_modes(category: Option<&str>) -> &'static [&'static str] {
    match category {
        Some("oauth") | Some("free") => &["oauth"],
        Some("webCookie") => &["cookie"],
        Some("apikey") | Some("freeTier") => &["apikey"],
        _ => &[],
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn catalog_contains_claude_with_models() {
        // `get` async; verifikasi bentuk entry lewat registry langsung.
        let def = crate::registry::by_id("claude").expect("claude terdaftar");
        assert_eq!(direct_auth_modes(def.category()), &["oauth"]);
        assert!(!def.models().unwrap_or(&[]).is_empty());
    }

    #[test]
    fn catalog_allowlist_exposes_display_and_features_only() {
        // Display claude membawa deprecationNotice token (frontend resolve
        // RISK_NOTICE) + features.usage — keduanya sumber field baru katalog.
        let def = crate::registry::by_id("claude").expect("claude terdaftar");
        let notice = def.jget(&["display", "deprecationNotice"]);
        assert_eq!(notice.and_then(|v| v.as_str()), Some("RISK_NOTICE"));
        assert_eq!(
            def.jget(&["features", "usage"]).and_then(|v| v.as_bool()),
            Some(true)
        );
        // SECURITY: transport/oauth tidak ada di allowlist katalog publik.
        assert!(!OPTIONAL_FIELDS.contains(&"transport"));
        assert!(!OPTIONAL_FIELDS.contains(&"oauth"));
        assert!(!DISPLAY_KEYS.contains(&"apiKeyUrl"));
    }
}
