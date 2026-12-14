//! Port dari 9router `open-sse/providers/models/schema.js` (53 baris).
//!
//! Normalisasi entry model registry + accessor dengan default terpusat.
//! Entry model di registry Rust berbentuk `registry::Value` statis maupun
//! `serde_json::Value` dinamis; file ini bekerja pada `serde_json::Value`
//! (bentuk yang dipakai `providers/index.rs` saat membangun katalog), sama
//! seperti JS yang bekerja pada object bebas.

#![allow(dead_code)]

use serde_json::{Map, Value};

use crate::open_sse_providers_models_name_patterns::derive_model_name;

/// `MODEL_DEFAULTS` asal: `kind:"llm"`, `quotaFamily:"normal"`,
/// `strip:[]`, `targetFormat:null`.
pub mod model_defaults {
    pub const KIND: &str = "llm";
    pub const QUOTA_FAMILY: &str = "normal";
    pub const TARGET_FORMAT: Option<&str> = None;
}

/// `normalizeModelId(modelId)` asal: hyphen di antara dua digit menjadi
/// titik (`(\d)-(\d)` global). Non-string dikembalikan apa adanya; dalam
/// Rust input selalu string, jadi fungsi bekerja pada `&str`.
/// Hasil mengikuti regex global JS: satu pass kiri→kanan, karakter yang
/// sudah dipakai tidak dipakai ulang.
pub fn normalize_model_id(model_id: &str) -> String {
    let chars: Vec<char> = model_id.chars().collect();
    let mut out: Vec<char> = Vec::with_capacity(chars.len());
    let mut i = 0;
    while i < chars.len() {
        if i + 2 < chars.len()
            && chars[i].is_ascii_digit()
            && chars[i + 1] == '-'
            && chars[i + 2].is_ascii_digit()
        {
            out.push(chars[i]);
            out.push('.');
            // JS regex /\d-\d/g mengonsumsi digit kanan sebagai bagian
            // match; scan lanjut SETELAH digit kanan (bukan mulai di sana),
            // sehingga "a1-2-3" -> "a1.2-3" (match kedua tidak terjadi).
            out.push(chars[i + 2]);
            i += 3;
            continue;
        }
        out.push(chars[i]);
        i += 1;
    }
    out.into_iter().collect()
}

/// `normalizeModel(raw)` asal: string terse `"id"` diterima; `name` hilang
/// diisi dari [`derive_model_name`]; field lain (termasuk override) menang
/// karena spread terakhir di asal ekuivalen dengan mempertahankan semua
/// key yang ada.
pub fn normalize_model(raw: &Value) -> Value {
    let mut model: Map<String, Value> = match raw {
        Value::String(id) => {
            let mut m = Map::new();
            m.insert("id".to_string(), Value::String(id.clone()));
            m
        }
        Value::Object(m) => m.clone(),
        other => {
            // JS: `{...raw}` atas non-object memberi object kosong lalu
            // deriveModelName(undefined) -> undefined; pertahankan apa
            // adanya secara defensif.
            let mut m = Map::new();
            m.insert("value".to_string(), other.clone());
            m
        }
    };
    if !model.contains_key("name") {
        let name = match model.get("id") {
            Some(Value::String(id)) => derive_model_name(id),
            _ => String::new(),
        };
        model.insert("name".to_string(), Value::String(name));
    }
    Value::Object(model)
}

/// `modelKind(model)` asal: `kind || type || "llm"` (truthiness JS).
pub fn model_kind(model: Option<&Value>) -> &str {
    let get = |key: &str| {
        model
            .and_then(|m| m.get(key))
            .and_then(|v| v.as_str())
            .filter(|s| !s.is_empty())
    };
    get("kind")
        .or_else(|| get("type"))
        .unwrap_or(model_defaults::KIND)
}

/// `modelParams(model)` asal: daftar param eksplisit atau `[]`.
pub fn model_params(model: Option<&Value>) -> Vec<Value> {
    model
        .and_then(|m| m.get("params"))
        .and_then(|v| v.as_array())
        .cloned()
        .unwrap_or_default()
}

/// `modelQuotaFamily(model)` asal: `quotaFamily || "normal"`.
pub fn model_quota_family(model: Option<&Value>) -> &str {
    model
        .and_then(|m| m.get("quotaFamily"))
        .and_then(|v| v.as_str())
        .filter(|s| !s.is_empty())
        .unwrap_or(model_defaults::QUOTA_FAMILY)
}

/// `modelStrip(model)` asal: `strip || []`.
pub fn model_strip(model: Option<&Value>) -> Vec<Value> {
    model
        .and_then(|m| m.get("strip"))
        .and_then(|v| v.as_array())
        .cloned()
        .unwrap_or_default()
}

/// `modelTargetFormat(model)` asal: `targetFormat || null`.
pub fn model_target_format(model: Option<&Value>) -> Option<&str> {
    model.and_then(|m| m.get("targetFormat")).and_then(|v| v.as_str())
}

/// `modelSupportedFormats(model)` asal: `supportedFormats || null`.
pub fn model_supported_formats(model: Option<&Value>) -> Option<&Vec<Value>> {
    model
        .and_then(|m| m.get("supportedFormats"))
        .and_then(|v| v.as_array())
}

pub fn module_name() -> &'static str {
    "open-sse/providers/models/schema.js"
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn normalize_id_digit_hyphens() {
        assert_eq!(normalize_model_id("claude-sonnet-4-5"), "claude-sonnet-4.5");
        assert_eq!(normalize_model_id("gpt-5"), "gpt-5");
        // Chained: "1-2-3" — regex /(\d)-(\d)/g global: match "1-2" lalu
        // lanjut dari "3" -> "1.2-3".
        assert_eq!(normalize_model_id("a1-2-3"), "a1.2-3");
        assert_eq!(normalize_model_id("qwen3-coder-next"), "qwen3-coder-next");
    }

    #[test]
    fn normalize_and_accessors() {
        let terse = normalize_model(&json!("kimi-k2"));
        assert_eq!(terse["id"], "kimi-k2");
        assert_eq!(terse["name"], "Kimi K2");

        let named = normalize_model(&json!({"id": "x-1", "name": "Custom"}));
        assert_eq!(named["name"], "Custom");

        assert_eq!(model_kind(Some(&json!({"type": "image"}))), "image");
        assert_eq!(model_kind(Some(&json!({}))), "llm");
        assert_eq!(model_quota_family(Some(&json!({}))), "normal");
        assert!(model_params(Some(&json!({}))).is_empty());
        assert_eq!(model_target_format(Some(&json!({}))), None);
    }
}
