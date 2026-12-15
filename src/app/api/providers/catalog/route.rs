//! Port dari 9router `src/app/api/providers/catalog/route.js`
//! (`GET /api/providers/catalog` — katalog provider statis untuk halaman detail).
//!
//! ponytail: asal 9router tidak punya route katalog ini (frontend membaca
//! `AI_PROVIDERS` dari `open-sse/providers/registry` yang di-bundle).
//! Di 9road registry hanya ada di binary Rust, jadi bentuk `AI_PROVIDERS`-nya
//! disajikan di sini dari sumber yang sama (`crate::registry::all()`),
//! persis seperti `GET /api/models` membangun `AI_MODELS` darinya.

use axum::{extract::State, response::IntoResponse, Json};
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

/// `GET /api/providers/catalog`
pub async fn get(_state: State<crate::AppState>) -> axum::response::Response {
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
            "models": def
                .models()
                .map(|list| list.iter().map(reg_to_json).collect::<Vec<Value>>())
                .unwrap_or_default(),
        });
        if let Some(obj) = entry.as_object_mut() {
            obj.insert(
                "directAuthModes".into(),
                json!(direct_auth_modes(def.category())),
            );
        }
        providers.push(entry);
    }
    Json(json!({ "providers": providers })).into_response()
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
}
