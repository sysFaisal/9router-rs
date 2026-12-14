//! Port dari 9router `open-sse/handlers/embeddingProviders/openai.js` — 1:1.
//!
//! Adapter OpenAI-compatible embeddings. Mapping JS:
//! `createOpenAIEmbeddingAdapter -> create_openai_embedding_adapter`,
//! `embedCfg/embedUrl` lokal, `ENDPOINTS` lokal.
//!
//! `PROVIDER_MEDIA[id].embeddingConfig` asal dibaca dari registry statis
//! `crate::registry::by_id(id)` field `embeddingConfig` (field top-level
//! yang sama yang dipakai `providers/index.js` asal untuk membangun
//! `PROVIDER_MEDIA`), plus fallback legacy `media.embeddingConfig`.
//!
//! Adapter berbentuk struct [`OpenAiEmbeddingAdapter`]
//! (`build_url`/`build_headers`/`build_body`/`normalize`) — padanan objek
//! adapter JS; [`create_openai_embedding_adapter`] adalah pabriknya.

#![allow(dead_code)]

use serde_json::{json, Map, Value as JsonValue};

use crate::open_sse_handlers_embedding_providers_base::bearer_auth;

/// `ENDPOINTS` asal: media-only providers tanpa registry file.
const ENDPOINTS: &[(&str, &str)] = &[("jina-ai", "https://api.jina.ai/v1/embeddings")];

/// `embedCfg(id)` asal: `PROVIDER_MEDIA[id]?.embeddingConfig || {}`.
fn embed_cfg(id: &str) -> JsonValue {
    let Some(def) = crate::registry::by_id(id) else {
        return json!({});
    };
    let cfg = def
        .get("embeddingConfig")
        .or_else(|| def.jget(&["media", "embeddingConfig"]));
    match cfg {
        Some(v) => registry_value_to_json(v),
        None => json!({}),
    }
}

/// `embedUrl(id)` asal: `embedCfg(id).baseUrl || ENDPOINTS[id]`.
fn embed_url(id: &str) -> Option<String> {
    let cfg = embed_cfg(id);
    if let Some(url) = cfg.get("baseUrl").and_then(JsonValue::as_str) {
        if !url.is_empty() {
            return Some(url.to_string());
        }
    }
    ENDPOINTS
        .iter()
        .find(|(k, _)| *k == id)
        .map(|(_, v)| v.to_string())
}

/// Konversi `registry::Value` statis -> `serde_json::Value`
/// (pola sama `executors/default.rs`: urutan object dipertahankan).
fn registry_value_to_json(value: &crate::registry::Value) -> JsonValue {
    use crate::registry::Value as V;
    match value {
        V::Null => JsonValue::Null,
        V::Bool(b) => JsonValue::Bool(*b),
        V::Int(n) => json!(*n),
        V::Float(f) => serde_json::Number::from_f64(*f)
            .map(JsonValue::Number)
            .unwrap_or(JsonValue::Null),
        V::Str(s) => JsonValue::String((*s).to_string()),
        V::Arr(items) => JsonValue::Array(items.iter().map(registry_value_to_json).collect()),
        V::Obj(fields) => {
            let mut map = Map::new();
            for (key, val) in *fields {
                map.insert((*key).to_string(), registry_value_to_json(val));
            }
            JsonValue::Object(map)
        }
    }
}

/// Body yang dibangun `buildBody` asal: `{ model, input, encoding_format?,
/// dimensions?, input_type? }` — param diteruskan apa adanya dari asal:
/// `encoding_format`/`input_type` hanya bila truthy; `dimensions` hanya
/// bila finite dan > 0 (konversi `Number(dimensions)` asal).
#[derive(Debug, Clone)]
pub struct BuildBodyParams {
    pub input: JsonValue,
    pub encoding_format: Option<JsonValue>,
    pub dimensions: Option<JsonValue>,
    pub input_type: Option<JsonValue>,
}

/// `{}` truthiness JS untuk nilai-nilai yang dipakai slot opsional di atas.
fn js_truthy_str_or_value(value: &Option<JsonValue>) -> bool {
    match value {
        None => false,
        Some(JsonValue::Null) | Some(JsonValue::Bool(false)) => false,
        Some(JsonValue::String(s)) => !s.is_empty(),
        Some(_) => true,
    }
}

/// `dimensions` asal: `Number(dimensions)`; hanya finite > 0 yang dikirim.
fn js_number(value: &JsonValue) -> f64 {
    match value {
        JsonValue::Number(n) => n.as_f64().unwrap_or(f64::NAN),
        JsonValue::String(s) => s.trim().parse::<f64>().unwrap_or(f64::NAN),
        JsonValue::Bool(true) => 1.0,
        JsonValue::Bool(false) => 0.0,
        JsonValue::Null => 0.0,
        _ => f64::NAN,
    }
}

/// Adapter embedding OpenAI-compatible untuk satu `providerId`
/// (`createOpenAIEmbeddingAdapter(providerId)` asal).
#[derive(Debug, Clone)]
pub struct OpenAiEmbeddingAdapter {
    pub provider_id: String,
    cfg: JsonValue,
}

impl OpenAiEmbeddingAdapter {
    pub fn new(provider_id: &str) -> Self {
        Self {
            provider_id: provider_id.to_string(),
            cfg: embed_cfg(provider_id),
        }
    }

    /// `buildUrl: () => embedUrl(providerId)`.
    pub fn build_url(&self) -> Option<String> {
        embed_url(&self.provider_id)
    }

    /// `buildHeaders: (creds) => ({ "Content-Type": "application/json",
    /// ...bearerAuth(creds), ...(cfg.headers || {}) })`.
    pub fn build_headers(&self, credentials: &JsonValue) -> JsonValue {
        let mut headers = json!({ "Content-Type": "application/json" });
        if let (Some(obj), Some(auth)) =
            (headers.as_object_mut(), bearer_auth(credentials).as_object())
        {
            for (k, v) in auth {
                obj.insert(k.clone(), v.clone());
            }
        }
        if let Some(extra) = self.cfg.get("headers").and_then(JsonValue::as_object) {
            if let Some(obj) = headers.as_object_mut() {
                for (k, v) in extra {
                    obj.insert(k.clone(), v.clone());
                }
            }
        }
        headers
    }

    /// `buildBody: (model, { input, encoding_format, dimensions, input_type })`.
    pub fn build_body(&self, model: &str, params: &BuildBodyParams) -> JsonValue {
        let mut body = json!({ "model": model, "input": params.input });
        if js_truthy_str_or_value(&params.encoding_format) {
            body["encoding_format"] = params.encoding_format.clone().unwrap();
        }
        if let Some(dimensions) = &params.dimensions {
            if dimensions != &JsonValue::String(String::new()) && !dimensions.is_null() {
                let dim = js_number(dimensions);
                if dim.is_finite() && dim > 0.0 {
                    body["dimensions"] = json!(dim);
                }
            }
        }
        if js_truthy_str_or_value(&params.input_type) {
            body["input_type"] = params.input_type.clone().unwrap();
        }
        body
    }

    /// `normalize: (responseBody) => responseBody`.
    pub fn normalize(&self, response_body: JsonValue) -> JsonValue {
        response_body
    }
}

/// `createOpenAIEmbeddingAdapter(providerId)` asal.
pub fn create_openai_embedding_adapter(provider_id: &str) -> OpenAiEmbeddingAdapter {
    OpenAiEmbeddingAdapter::new(provider_id)
}

pub fn module_name() -> &'static str {
    "open-sse/handlers/embeddingProviders/openai.js"
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn open_sse_handlers_embedding_providers_openai_build_body_dimensions() {
        let adapter = create_openai_embedding_adapter("openai");
        let body = adapter.build_body(
            "text-embedding-3-small",
            &BuildBodyParams {
                input: json!("halo"),
                encoding_format: Some(json!("float")),
                dimensions: Some(json!(1536)),
                input_type: None,
            },
        );
        assert_eq!(body["model"], "text-embedding-3-small");
        assert_eq!(body["dimensions"], json!(1536.0));

        let empty = adapter.build_body(
            "m",
            &BuildBodyParams {
                input: json!("x"),
                encoding_format: None,
                dimensions: Some(json!("")),
                input_type: Some(json!("passage")),
            },
        );
        assert!(empty.get("dimensions").is_none());
        assert_eq!(empty["input_type"], "passage");

        assert_eq!(
            adapter.build_url().as_deref(),
            Some("https://api.openai.com/v1/embeddings")
        );
        assert_eq!(
            create_openai_embedding_adapter("jina-ai").build_url().as_deref(),
            Some("https://api.jina.ai/v1/embeddings")
        );
        let headers = adapter.build_headers(&json!({ "apiKey": "sk-x" }));
        assert_eq!(headers["Authorization"], "Bearer sk-x");
    }
}
