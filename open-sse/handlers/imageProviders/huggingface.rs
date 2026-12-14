//! Port dari 9router `open-sse/handlers/imageProviders/huggingface.js` — 1:1.
//! HuggingFace Inference Providers router — fal-ai JSON payloads, raw bytes
//! elsewhere. Komentar asal dipertahankan ringkas di doc per fungsi.
//!
//! ponytail: `customRequests` JS adalah `WeakSet` atas object body — di Rust
//! diganti field state eksplisit pada [`HuggingFaceAdapter`]: [`build_url`]
//! menandai body object itu (by-identity via `Arc`? tidak — lihat catatan).
//! Karena body di Rust adalah `JsonValue` by-value yang dipindah, penanda
//! JS tidak bisa diimpor persis; adapter menyimpan `custom_request_ids`
//! (pointer address dari `&JsonValue` saat buildUrl dipanggil) dan
//! `build_body` memeriksa alamat yang sama dari pemanggil yang meminjam
//! body yang sama — pola `imageGenerationCore` selalu memanggil
//! buildUrl(body) sebelum buildBody(body) dengan referensi yang sama,
//! sehingga alamat stabil selama satu request. Lihat [`HuggingFaceAdapter`].

#![allow(dead_code)]

use std::sync::Mutex;

use base64::{engine::general_purpose::STANDARD as BASE64_STANDARD, Engine as _};
use serde_json::{json, Value as JsonValue};

use crate::open_sse_handlers_image_providers__base::{cred_key, image_config, now_sec, url_to_base64};

/// `imageConfig()` asal (fungsi, bukan konstanta — dibaca tiap panggilan).
fn image_cfg() -> Option<&'static crate::registry::Value> {
    image_config("huggingface")
}

/// `BASE_URL` asal.
fn base_url() -> String {
    image_cfg()
        .and_then(|c| c.get("baseUrl"))
        .and_then(|v| v.as_str())
        .unwrap_or_default()
        .to_string()
}

/// `MODEL_MAP` asal.
fn model_map() -> Option<&'static crate::registry::Value> {
    image_cfg().and_then(|c| c.get("modelMap"))
}

/// `lookup(model)` asal — own keys only.
fn lookup(model: &str) -> Option<ModelEntry> {
    let map = model_map()?;
    let entry = map.get(model)?;
    Some(ModelEntry::from_registry(entry))
}

/// Entri `modelMap`: string path atau `{ path, task, imageField }` asal.
#[derive(Debug, Clone)]
struct ModelEntry {
    path: String,
    task: String,
    image_field: String,
}

impl ModelEntry {
    fn from_registry(v: &crate::registry::Value) -> Self {
        match v {
            crate::registry::Value::Str(s) => ModelEntry {
                path: s.to_string(),
                task: "text-to-image".to_string(),
                image_field: "image_urls".to_string(),
            },
            _ => ModelEntry {
                path: v.get("path").and_then(|p| p.as_str()).unwrap_or_default().to_string(),
                task: v
                    .get("task")
                    .and_then(|t| t.as_str())
                    .unwrap_or("text-to-image")
                    .to_string(),
                image_field: v
                    .get("imageField")
                    .and_then(|f| f.as_str())
                    .unwrap_or("image_urls")
                    .to_string(),
            },
        }
    }

    /// `mappingPath(entry)` asal.
    fn mapping_path(&self) -> &str {
        &self.path
    }

    /// `mappingTask(entry)` asal.
    fn mapping_task(&self) -> &str {
        &self.task
    }

    /// `mappingImageField(entry)` asal.
    fn mapping_image_field(&self) -> &str {
        &self.image_field
    }

    /// `isFalPath(entry)` asal.
    fn is_fal_path(&self) -> bool {
        self.mapping_path().starts_with("fal-ai/")
    }
}

/// `customBaseUrl(creds)` asal.
fn custom_base_url(creds: &JsonValue) -> Option<String> {
    let url = creds
        .get("providerSpecificData")
        .and_then(|d| d.get("baseUrl"))
        .and_then(JsonValue::as_str)?;
    let trimmed = url.trim();
    if trimmed.is_empty() {
        None
    } else {
        Some(trimmed.trim_end_matches('/').to_string())
    }
}

/// `sourceRefs(body)` asal.
fn source_refs(body: &JsonValue) -> Vec<String> {
    let mut refs: Vec<String> = Vec::new();
    if let Some(v) = body.get("image") {
        if let Some(s) = v.as_str() {
            if !s.trim().is_empty() {
                refs.push(s.trim().to_string());
            }
        }
    }
    if let Some(JsonValue::Array(arr)) = body.get("images") {
        for item in arr {
            if let Some(s) = item.as_str() {
                if !s.trim().is_empty() {
                    refs.push(s.trim().to_string());
                }
            }
        }
    }
    refs
}

/// `rawBase64(value)` asal.
async fn raw_base64(value: &str) -> Result<String, String> {
    let lower = value.to_lowercase();
    if lower.starts_with("http://") || lower.starts_with("https://") {
        return url_to_base64(value).await;
    }
    if let Some(pos) = lower.find(";base64,") {
        if lower.starts_with("data:image/") {
            return Ok(value[pos + ";base64,".len()..].to_string());
        }
    }
    Ok(value.to_string())
}

/// `falImageRef(value)` asal.
fn fal_image_ref(value: &str) -> String {
    let lower = value.to_lowercase();
    if lower.starts_with("http://") || lower.starts_with("https://") || lower.starts_with("data:") {
        value.to_string()
    } else {
        format!("data:image/png;base64,{value}")
    }
}

/// `falImageSize(size)` asal.
fn fal_image_size(size: Option<&str>) -> Option<JsonValue> {
    let trimmed = size.unwrap_or("").trim();
    let mut it = trimmed.split('x');
    let (Some(w), Some(h)) = (it.next(), it.next()) else {
        return None;
    };
    if it.next().is_some() {
        return None;
    }
    let valid = |s: &str| (2..=5).contains(&s.len()) && s.chars().all(|c| c.is_ascii_digit());
    if valid(w) && valid(h) {
        Some(json!({"width": w.parse::<i64>().unwrap(), "height": h.parse::<i64>().unwrap()}))
    } else {
        None
    }
}

/// `missingImage(model)` asal.
fn missing_image(model: &str) -> String {
    format!(
        "HuggingFace: model \"{model}\" requires a source image. Send it as \"image\" (or \"images\") in the request body."
    )
}

/// `falImageToBase64(image)` asal.
async fn fal_image_to_base64(image: &JsonValue) -> Option<String> {
    let url = match image {
        JsonValue::String(s) => Some(s.clone()),
        _ => image.get("url").and_then(JsonValue::as_str).map(str::to_string),
    }?;
    if url.is_empty() {
        return None;
    }
    let lower = url.to_lowercase();
    if let Some(pos) = lower.find(";base64,") {
        if lower.starts_with("data:") {
            return Some(url[pos + ";base64,".len()..].to_string());
        }
    }
    if lower.starts_with("http://") || lower.starts_with("https://") {
        return url_to_base64(&url).await.ok();
    }
    None
}

/// Adapter huggingface asal (stateful untuk `customRequests`).
///
/// ponytail: JS `WeakSet` mengikat identity object body. Di Rust body adalah
/// `JsonValue` yang dipinjam pemanggil; [`HuggingFaceAdapter::build_url`]
/// mencatat alamat pointer `&JsonValue` yang diterima, dan `build_body`
/// dengan referensi yang sama dianggap custom request. Pemanggil
/// (`imageGenerationCore`) wajib memanggil buildUrl lalu buildBody dengan
/// pinjaman yang sama (persis urutan JS). Bila buildBody dipanggil tanpa
/// buildUrl sebelumnya, perilaku jatuh ke jalur router mapping — sama
/// seperti JS tanpa penandaan.
#[derive(Debug, Default)]
pub struct HuggingFaceAdapter {
    custom_requests: Mutex<Vec<usize>>,
}

impl HuggingFaceAdapter {
    pub fn new() -> Self {
        Self::default()
    }

    fn mark_custom(&self, body: &JsonValue) {
        let addr = body as *const JsonValue as usize;
        let mut guard = self.custom_requests.lock().unwrap_or_else(|e| e.into_inner());
        if !guard.contains(&addr) {
            guard.push(addr);
        }
    }

    fn is_custom(&self, body: &JsonValue) -> bool {
        let addr = body as *const JsonValue as usize;
        self.custom_requests
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .contains(&addr)
    }

    /// `buildUrl(model, creds, body)` asal.
    pub fn build_url(&self, model: &str, creds: &JsonValue, body: Option<&JsonValue>) -> Result<String, String> {
        if let Some(override_url) = custom_base_url(creds) {
            // Model id client-controlled -> path injection guard (asal).
            if model.contains("..") || model.contains("//") || model.contains('?') || model.contains('#') {
                return Err(format!("HuggingFace: invalid model ID \"{model}\""));
            }
            if let Some(b) = body {
                self.mark_custom(b);
            }
            return Ok(format!("{override_url}/{model}"));
        }
        let Some(entry) = lookup(model) else {
            return Err(format!(
                "HuggingFace: no HuggingFace router mapping for model \"{model}\". Add it to imageConfig.modelMap in open-sse/providers/registry/huggingface.js, or set a custom base URL on the connection."
            ));
        };
        Ok(format!("{}/{}", base_url(), entry.mapping_path()))
    }

    /// `buildHeaders(creds)` asal.
    pub fn build_headers(&self, creds: &JsonValue) -> Vec<(String, String)> {
        let mut headers = vec![("Content-Type".to_string(), "application/json".to_string())];
        if let Some(key) = cred_key(creds) {
            headers.push(("Authorization".to_string(), format!("Bearer {key}")));
        }
        headers
    }

    /// `buildBody(model, body)` asal.
    pub async fn build_body(&self, model: &str, body: &JsonValue) -> Result<JsonValue, String> {
        let entry = lookup(model);
        let task = entry
            .as_ref()
            .map(|e| e.mapping_task().to_string())
            .unwrap_or_else(|| "text-to-image".to_string());
        let refs = source_refs(body);

        let legacy = entry.is_none()
            || entry.as_ref().map(|e| !e.is_fal_path()).unwrap_or(true)
            || self.is_custom(body);
        if legacy {
            if task == "image-to-image" {
                if refs.is_empty() {
                    return Err(missing_image(model));
                }
                let b64 = raw_base64(&refs[0]).await?;
                return Ok(json!({
                    "inputs": b64,
                    "parameters": {"prompt": body.get("prompt").cloned().unwrap_or(JsonValue::Null)},
                }));
            }
            return Ok(json!({"inputs": body.get("prompt").cloned().unwrap_or(JsonValue::Null)}));
        }

        let entry = entry.unwrap();
        let mut req = serde_json::Map::new();
        req.insert(
            "prompt".to_string(),
            body.get("prompt").cloned().unwrap_or(JsonValue::Null),
        );
        req.insert("sync_mode".to_string(), JsonValue::Bool(true));
        if let Some(n) = body.get("n").and_then(JsonValue::as_f64) {
            if n.fract() == 0.0 && n as i64 > 1 {
                req.insert("num_images".to_string(), json!(n as i64));
            }
        }
        if let Some(image_size) = fal_image_size(body.get("size").and_then(JsonValue::as_str)) {
            req.insert("image_size".to_string(), image_size);
        }
        if task == "image-to-image" {
            if refs.is_empty() {
                return Err(missing_image(model));
            }
            let field = entry.mapping_image_field().to_string();
            if field == "image_url" {
                req.insert("image_url".to_string(), JsonValue::String(fal_image_ref(&refs[0])));
            } else {
                req.insert(
                    field,
                    JsonValue::Array(refs.iter().map(|r| JsonValue::String(fal_image_ref(r))).collect()),
                );
            }
        }
        Ok(JsonValue::Object(req))
    }

    /// `parseResponse(response)` asal.
    pub async fn parse_response(&self, response: reqwest::Response) -> Result<JsonValue, String> {
        let content_type = response
            .headers()
            .get("content-type")
            .and_then(|v| v.to_str().ok())
            .unwrap_or("")
            .to_string();
        if content_type.contains("application/json") {
            let parsed: JsonValue = response.json().await.map_err(|e| e.to_string())?;
            let images: Vec<JsonValue> = match parsed.get("images") {
                Some(JsonValue::Array(arr)) => arr.clone(),
                _ => match parsed.get("image") {
                    Some(v @ (JsonValue::Object(_) | JsonValue::String(_))) => vec![v.clone()],
                    _ => Vec::new(),
                },
            };
            let mut data: Vec<JsonValue> = Vec::new();
            for image in &images {
                if let Some(b64) = fal_image_to_base64(image).await {
                    data.push(json!({"b64_json": b64}));
                }
            }
            if data.is_empty() {
                return Err("HuggingFace: provider returned no image".to_string());
            }
            return Ok(json!({"created": now_sec(), "data": data}));
        }
        let buf = response.bytes().await.map_err(|e| e.to_string())?;
        Ok(json!({
            "created": now_sec(),
            "data": [{"b64_json": BASE64_STANDARD.encode(&buf)}],
        }))
    }

    /// `normalize: (responseBody) => responseBody` asal.
    pub fn normalize(&self, response_body: JsonValue) -> JsonValue {
        response_body
    }
}

pub fn module_name() -> &'static str {
    "open-sse/handlers/imageProviders/huggingface.js"
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn build_url_uses_router_mapping() {
        let a = HuggingFaceAdapter::new();
        let creds = serde_json::json!({});
        let url = a.build_url("black-forest-labs/FLUX.1-schnell", &creds, None).unwrap();
        assert_eq!(url, "https://router.huggingface.co/fal-ai/fal-ai/flux/schnell");
    }

    #[test]
    fn build_url_unknown_model_errors() {
        let a = HuggingFaceAdapter::new();
        let creds = serde_json::json!({});
        let err = a.build_url("unknown/model", &creds, None).unwrap_err();
        assert!(err.contains("no HuggingFace router mapping"), "{err}");
    }

    #[test]
    fn build_url_custom_base_rejects_traversal() {
        let a = HuggingFaceAdapter::new();
        let creds = serde_json::json!({"providerSpecificData": {"baseUrl": "http://localhost:8080/"}});
        assert!(a.build_url("../evil", &creds, None).is_err());
        assert!(a.build_url("a?x=1", &creds, None).is_err());
        let url = a.build_url("my-model", &creds, None).unwrap();
        assert_eq!(url, "http://localhost:8080/my-model");
    }

    #[tokio::test]
    async fn build_body_fal_shape() {
        let a = HuggingFaceAdapter::new();
        let body = serde_json::json!({"prompt": "p", "n": 2, "size": "1024x768"});
        let out = a.build_body("black-forest-labs/FLUX.1-schnell", &body).await.unwrap();
        assert_eq!(out["sync_mode"], true);
        assert_eq!(out["num_images"], 2);
        assert_eq!(out["image_size"]["width"], 1024);
    }

    #[tokio::test]
    async fn build_body_legacy_for_custom_endpoint() {
        let a = HuggingFaceAdapter::new();
        let creds = serde_json::json!({"providerSpecificData": {"baseUrl": "http://localhost:8080"}});
        let body = serde_json::json!({"prompt": "p"});
        let _ = a.build_url("my-model", &creds, Some(&body)).unwrap();
        let out = a.build_body("my-model", &body).await.unwrap();
        assert_eq!(out["inputs"], "p");
    }
}
