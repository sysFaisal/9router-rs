//! Port dari 9router `open-sse/handlers/imageProviders/openai.js` — 1:1.
//!
//! `createOpenAIAdapter(providerId)` asal. `PROVIDER_MEDIA[id].imageConfig`
//! dibaca dari registry crate-root dengan helper `_base`.
//!
//! ponytail: JS `cfg.headers`/`cfg.bodyFields` adalah object/array registry
//! statis; di Rust bentuknya `crate::registry::Value` statis, dibaca apa
//! adanya saat buildBody/buildHeaders dipanggil. Urutan field request
//! persis JS: `model, prompt, n, size, output_format` lalu quality/style/
//! response_format kondisional, lalu whitelist bodyFields.

#![allow(dead_code)]

use serde_json::{json, Map, Value as JsonValue};

use crate::open_sse_handlers_image_providers__base::cred_key;
// ponytail: modul `_base` dideklarasikan sebagai sibling oleh koordinator
// (pola registry index); path registry di bawah menunjuk deklarasi itu.

/// `imageCfg(id)` asal.
fn image_cfg(id: &str) -> Option<&'static crate::registry::Value> {
    crate::open_sse_handlers_image_providers__base::image_config(id)
}

/// `imageUrl(id)` asal.
fn image_url(id: &str) -> Option<String> {
    image_cfg(id)
        .and_then(|c| c.get("baseUrl"))
        .and_then(|v| v.as_str())
        .map(str::to_string)
}

/// Adapter hasil `createOpenAIAdapter(providerId)` asal.
#[derive(Debug, Clone, Copy)]
pub struct OpenAIAdapter {
    pub provider_id: &'static str,
}

/// `createOpenAIAdapter(providerId)` asal.
pub fn create_open_ai_adapter(provider_id: &'static str) -> OpenAIAdapter {
    OpenAIAdapter { provider_id }
}

impl OpenAIAdapter {
    /// `buildUrl: () => imageUrl(providerId)` asal (tanpa model/creds/body).
    pub fn build_url(&self) -> Option<String> {
        image_url(self.provider_id)
    }

    /// `buildHeaders(creds)` asal.
    pub fn build_headers(&self, creds: &JsonValue) -> Vec<(String, String)> {
        let mut headers: Vec<(String, String)> =
            vec![("Content-Type".to_string(), "application/json".to_string())];
        if let Some(cfg_headers) = image_cfg(self.provider_id)
            .and_then(|c| c.get("headers"))
            .and_then(|v| v.as_obj())
        {
            for (k, v) in cfg_headers {
                if let Some(s) = v.as_str() {
                    headers.push((k.to_string(), s.to_string()));
                }
            }
        }
        if let Some(key) = cred_key(creds) {
            headers.push(("Authorization".to_string(), format!("Bearer {key}")));
        }
        headers
    }

    /// `buildBody(model, body)` asal — whitelist `cfg.bodyFields` persis.
    pub fn build_body(&self, model: &str, body: &JsonValue) -> JsonValue {
        let prompt = body.get("prompt").cloned().unwrap_or(JsonValue::Null);
        let n = body.get("n").cloned().unwrap_or_else(|| json!(1));
        let size = body
            .get("size")
            .cloned()
            .unwrap_or_else(|| JsonValue::String("1024x1024".to_string()));
        let mut full = Map::new();
        full.insert("model".to_string(), JsonValue::String(model.to_string()));
        full.insert("prompt".to_string(), prompt.clone());
        full.insert("n".to_string(), n.clone());
        full.insert("size".to_string(), size.clone());
        // output_format selalu ada di object `full` JS (undefined bila
        // absen; di JSON menjadi hilang saat stringify — di sini insert
        // hanya bila present, setara hasil wire).
        if let Some(v) = body.get("output_format") {
            full.insert("output_format".to_string(), v.clone());
        }
        for field in ["quality", "style", "response_format"] {
            if let Some(v) = body.get(field).filter(|v| !v.is_null()) {
                full.insert(field.to_string(), v.clone());
            }
        }
        let cfg = image_cfg(self.provider_id);
        let body_fields: Option<Vec<String>> = cfg
            .and_then(|c| c.get("bodyFields"))
            .and_then(|v| v.as_arr())
            .map(|arr| {
                arr.iter()
                    .filter_map(|v| v.as_str().map(str::to_string))
                    .collect()
            });
        for field in ["output_format", "watermark", "prompt_extend"] {
            let whitelisted = body_fields
                .as_ref()
                .map(|f| f.iter().any(|x| x == field))
                .unwrap_or(false);
            if whitelisted {
                if let Some(v) = body.get(field) {
                    if !v.is_null() {
                        full.insert(field.to_string(), v.clone());
                    }
                }
            }
        }
        if let Some(fields) = &body_fields {
            let mut req = Map::new();
            for f in fields {
                if let Some(v) = full.get(f) {
                    req.insert(f.clone(), v.clone());
                }
            }
            return JsonValue::Object(req);
        }
        JsonValue::Object(full)
    }

    /// `normalize: (responseBody) => responseBody` asal.
    pub fn normalize(&self, response_body: JsonValue) -> JsonValue {
        response_body
    }
}

pub fn module_name() -> &'static str {
    "open-sse/handlers/imageProviders/openai.js"
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn openai_adapter_build_body_defaults() {
        let a = create_open_ai_adapter("openai");
        let body = serde_json::json!({"prompt": "cat"});
        let out = a.build_body("gpt-image-1", &body);
        assert_eq!(out["model"], "gpt-image-1");
        assert_eq!(out["prompt"], "cat");
        assert_eq!(out["n"], 1);
        assert_eq!(out["size"], "1024x1024");
        assert!(out.get("output_format").is_none());
    }

    #[test]
    fn xai_whitelist_keeps_only_listed_fields() {
        let a = create_open_ai_adapter("xai");
        let body = serde_json::json!({"prompt": "cat", "n": 2, "size": "1024x1024", "quality": "high"});
        let out = a.build_body("grok-imagine-image", &body);
        assert_eq!(out["n"], 2);
        assert!(out.get("size").is_none());
        assert!(out.get("quality").is_none());
    }

    #[test]
    fn headers_include_bearer_and_cfg() {
        let a = create_open_ai_adapter("openrouter");
        let creds = serde_json::json!({"apiKey": "sk-x"});
        let h = a.build_headers(&creds);
        assert!(h.iter().any(|(k, v)| k == "Authorization" && v == "Bearer sk-x"));
        assert!(h.iter().any(|(k, _)| k == "HTTP-Referer"));
        assert_eq!(a.build_url().as_deref(), Some("https://openrouter.ai/api/v1/images/generations"));
    }
}
