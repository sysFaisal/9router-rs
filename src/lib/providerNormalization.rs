//! Port 1:1 dari 9router `src/lib/providerNormalization.js` (45 baris).
//!
//! Mapping nama: `isXaiModel -> is_xai_model`, `normalizeProviderId ->
//! normalize_provider_id`, `normalizeProviderSpecificData ->
//! normalize_provider_specific_data`.
//!
//! ponytail: `AI_PROVIDERS` asal (`src/shared/constants/providers.js`) belum
//! terport — seam-nya registry crate-root `crate::registry` (sumber yang sama
//! persis: providers.js membangun AI_PROVIDERS dari registry per kategori).
//! `normalize_provider_id` menerima daftar provider eksplisit
//! (`&[ProviderLike]` = `{id, name, alias?, credentialForm?}`) supaya perilaku
//! bisa diuji tanpa registry penuh; helper `normalize_provider_id_from_registry`
//! memakai registry crate-root. Upgrade path: daftarkan modul
//! `src/shared/constants/providers.rs` saat koordinator mengintegrasikan,
//! lalu sumber lookup diganti tabel tersebut (perilaku identik).

use serde_json::{Map, Value};

/// Satu entri `AI_PROVIDERS` asal (cerminan `buildProviderEntry` di
/// providers.js): key lookup adalah `id`; field yang dibaca port ini hanya
/// `id` + `name` (+ `credentialForm` untuk providerConnectionResponse).
#[derive(Debug, Clone)]
pub struct ProviderLike {
    pub id: String,
    pub name: Option<String>,
    pub credential_form: Option<String>,
}

impl ProviderLike {
    pub fn new(id: &str) -> Self {
        ProviderLike { id: id.to_string(), name: None, credential_form: None }
    }
}

/// `isXaiModel(modelId)`: `/^grok[-_]/i` pada trimmed string; non-string -> false.
pub fn is_xai_model(model_id: Option<&str>) -> bool {
    match model_id {
        Some(s) => {
            let t = s.trim();
            let bytes = t.as_bytes();
            bytes.len() >= 5
                && bytes[..4].eq_ignore_ascii_case(b"grok")
                && (bytes[4] == b'-' || bytes[4] == b'_')
        }
        None => false,
    }
}

/// `normalizeProviderId(provider)` asal dengan tabel provider eksplisit.
/// Urutan persis asal: (1) id persis, (2) slug `[^a-z0-9]+ -> -` lalu strip
/// `-` di ujung, dicocokkan ke id, (3) nama case-insensitive, (4) trimmed
/// apa adanya. Non-string di JS dikembalikan apa adanya; di Rust pemanggil
/// hanya memanggil untuk string (bentuk `Option` meniru cabang itu).
pub fn normalize_provider_id(provider: Option<&str>, providers: &[ProviderLike]) -> Option<String> {
    let provider = provider?;
    let trimmed = provider.trim();
    if providers.iter().any(|p| p.id == trimmed) {
        return Some(trimmed.to_string());
    }
    let slug = slugify(trimmed);
    if providers.iter().any(|p| p.id == slug) {
        return Some(slug);
    }
    let lower = trimmed.to_lowercase();
    if let Some(p) = providers
        .iter()
        .find(|p| p.name.as_deref().map(|n| n.to_lowercase()) == Some(lower.clone()))
    {
        return Some(p.id.clone());
    }
    Some(trimmed.to_string())
}

/// `trimmed.toLowerCase().replace(/[^a-z0-9]+/g, "-").replace(/^-|-$/g, "")`.
fn slugify(trimmed: &str) -> String {
    let mut out = String::with_capacity(trimmed.len());
    let mut last_dash = false;
    for c in trimmed.chars() {
        let lc = c.to_lowercase().next().unwrap_or(c);
        if lc.is_ascii_alphanumeric() {
            out.push(lc);
            last_dash = false;
        } else if !last_dash {
            out.push('-');
            last_dash = true;
        }
    }
    let out = out.trim_matches('-').to_string();
    out
}

/// `normalizeProviderId` dengan tabel dari registry crate-root
/// (cerminan `AI_PROVIDERS` asal — lihat header).
pub fn normalize_provider_id_from_registry(provider: Option<&str>) -> Option<String> {
    let provider = provider?;
    let trimmed = provider.trim();
    let all = crate::registry::all();
    if all.iter().any(|p| p.id == trimmed) {
        return Some(trimmed.to_string());
    }
    let slug = slugify(trimmed);
    if all.iter().any(|p| p.id == slug) {
        return Some(slug);
    }
    let lower = trimmed.to_lowercase();
    if let Some(p) = all
        .iter()
        .find(|p| p.display_name().map(|n| n.to_lowercase()) == Some(lower.clone()))
    {
        return Some(p.id.to_string());
    }
    Some(trimmed.to_string())
}

/// `normalizeProviderSpecificData(provider, body = {}, providerSpecificData = null)`.
/// Mengembalikan `None` bila hasil kosong (asal: `Object.keys(next).length > 0 ? next : null`).
pub fn normalize_provider_specific_data(
    provider: &str,
    body: &Value,
    provider_specific_data: Option<&Value>,
) -> Option<Value> {
    let mut next: Map<String, Value> = match provider_specific_data {
        Some(Value::Object(m)) => m.clone(),
        _ => Map::new(),
    };

    if provider == "ollama-local" {
        let get_str = |v: &Value, key: &str| -> Option<String> {
            v.get(key).and_then(Value::as_str).map(|s| s.trim().to_string())
        };
        let base_url = get_str(&Value::Object(next.clone()), "baseUrl")
            .filter(|s| !s.is_empty())
            .or_else(|| get_str(body, "baseUrl"))
            .or_else(|| get_str(body, "baseURL"))
            .or_else(|| get_str(body, "ollamaHostUrl"))
            .unwrap_or_default();
        // JS: `(next.baseUrl || body.baseUrl || ... || "").trim()` lalu
        // `if (baseUrl) next.baseUrl = baseUrl` — nilai non-string ter-truthy
        // ikut; di Rust hanya string yang dipertahankan apa adanya.
        if !base_url.is_empty() {
            next.insert("baseUrl".to_string(), Value::String(base_url));
        }
    }

    if next.is_empty() {
        None
    } else {
        Some(Value::Object(next))
    }
}

pub fn module_name() -> &'static str {
    "src/lib/providerNormalization.js"
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn is_xai_model_matches_js_regex() {
        assert!(is_xai_model(Some("grok-build")));
        assert!(is_xai_model(Some("Grok_4")));
        assert!(is_xai_model(Some("  grok-2  ")));
        assert!(!is_xai_model(Some("grok")));
        assert!(!is_xai_model(Some("xgrok-1")));
        assert!(!is_xai_model(None));
    }

    #[test]
    fn normalize_id_exact_slug_and_name() {
        let providers = vec![
            ProviderLike { id: "ollama-local".into(), name: Some("Ollama Local".into()), credential_form: None },
            ProviderLike { id: "openai".into(), name: Some("OpenAI".into()), credential_form: None },
        ];
        assert_eq!(normalize_provider_id(Some("openai"), &providers).as_deref(), Some("openai"));
        assert_eq!(normalize_provider_id(Some("Ollama Local"), &providers).as_deref(), Some("ollama-local"));
        assert_eq!(normalize_provider_id(Some("ollama local"), &providers).as_deref(), Some("ollama-local"));
        assert_eq!(normalize_provider_id(Some("Unknown X"), &providers).as_deref(), Some("Unknown X"));
        assert_eq!(normalize_provider_id(None, &providers), None);
    }

    #[test]
    fn ollama_local_base_url_fallbacks() {
        let body = json!({"baseURL": " http://localhost:11434 "});
        let out = normalize_provider_specific_data("ollama-local", &body, None).unwrap();
        assert_eq!(out["baseUrl"], "http://localhost:11434");
        let body2 = json!({});
        assert_eq!(normalize_provider_specific_data("ollama-local", &body2, None), None);
        assert_eq!(normalize_provider_specific_data("openai", &body2, None), None);
    }
}
