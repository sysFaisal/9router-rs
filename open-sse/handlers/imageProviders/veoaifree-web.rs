//! Port dari 9router `open-sse/handlers/imageProviders/veoaifree-web.js` — 1:1.
//! veoaifree-web image adapter — delegates to the executor's nano-banana
//! generator (no auth, ~6 requests/hour per IP).

#![allow(dead_code)]

use std::sync::atomic::AtomicBool;
use std::sync::Arc;

use serde_json::{json, Value as JsonValue};

use crate::open_sse_handlers_image_providers__base::now_sec;

/// `useExecutor: true` asal.
pub const USE_EXECUTOR: bool = true;

/// `buildUrl: () => ""` stub asal.
pub fn build_url_stub() -> &'static str {
    ""
}

/// `buildHeaders: () => ({})` stub asal.
pub fn build_headers_stub() -> Vec<(String, String)> {
    Vec::new()
}

/// `buildBody: () => ({})` stub asal.
pub fn build_body_stub() -> JsonValue {
    json!({})
}

/// `normalize: (responseBody) => responseBody` asal.
pub fn normalize(response_body: JsonValue) -> JsonValue {
    response_body
}

/// `executeViaExecutor(model, body, credentials, log)` asal.
///
/// ponytail (signal): executor Rust menerima flag abort opsional
/// `Option<Arc<AtomicBool>>`; JS `generateMedia` menerima `signal` dari
/// pemanggil — di sini diteruskan `None` (tanpa sinyal), pola sama dengan
/// executor port lain.
/// ponytail (tipe media): executor Rust mengembalikan
/// `MediaItem { url?, b64?, mime? }`; mapping per item persis JS:
/// `m.url ? {url} : {b64_json, mime_type?}`.
pub async fn execute_via_executor(
    body: &JsonValue,
    credentials: &JsonValue,
) -> Result<JsonValue, String> {
    let executor = crate::open_sse_executors::veoaifree_web::VeoAiFreeWebExecutor::new();
    let prompt = body.get("prompt").and_then(JsonValue::as_str).map(str::to_string);
    let size = body.get("size").and_then(JsonValue::as_str);
    let args = crate::open_sse_executors::veoaifree_web::GenerateMediaArgs {
        prompt: prompt.as_deref(),
        kind: Some("image"),
        size,
        credentials,
    };
    let media = executor.generate_media(&args, None).await?;
    let data: Vec<JsonValue> = media
        .iter()
        .map(|m| match &m.url {
            Some(url) if !url.is_empty() => json!({"url": url}),
            _ => {
                let mut item = serde_json::Map::new();
                item.insert(
                    "b64_json".to_string(),
                    JsonValue::String(m.b64.clone().unwrap_or_default()),
                );
                if let Some(mime) = &m.mime {
                    if !mime.is_empty() {
                        item.insert("mime_type".to_string(), JsonValue::String(mime.clone()));
                    }
                }
                JsonValue::Object(item)
            }
        })
        .collect();
    Ok(json!({"created": now_sec(), "data": data}))
}

pub fn module_name() -> &'static str {
    "open-sse/handlers/imageProviders/veoaifree-web.js"
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalize_passthrough() {
        let body = json!({"created": 1, "data": []});
        assert_eq!(normalize(body.clone()), body);
    }

    #[test]
    fn abort_flag_type_available() {
        let _flag: Option<Arc<AtomicBool>> = None;
    }
}
