//! Port dari 9router `open-sse/handlers/imageProviders/muse-web.js` — 1:1.
//! Muse Web (muse.ai Hatch) image adapter — delegates to the executor,
//! which drives the Hatch agent in a real browser page and downloads the
//! generated attachment in-page as base64.
//!
//! ponytail (browser fail-closed): executor muse-web di Rust sudah
//! fail-closed di titik browserPool (lihat header
//! `executors/muse-web.rs`) — `generate_media` selalu gagal dengan pesan
//! actionable yang sama bentuknya dengan kegagalan launch Chromium asal.
//! Adapter ini memanggilnya apa adanya; tidak ada sukses palsu.

#![allow(dead_code)]

use serde_json::{json, Value as JsonValue};

use crate::open_sse_handlers_image_providers__base::{clamp_n_1_4, now_sec};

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

/// `executeViaExecutor(model, body, credentials, log)` asal.
pub async fn execute_via_executor(
    body: &JsonValue,
    credentials: &JsonValue,
    abort: Option<tokio_util::sync::CancellationToken>,
) -> Result<JsonValue, String> {
    let executor = crate::open_sse_executors::muse_web::MuseWebExecutor::new();
    let prompt = body.get("prompt").and_then(JsonValue::as_str).unwrap_or_default().to_string();
    let args = crate::open_sse_executors::muse_web::GenerateMediaArgs {
        prompt,
        kind: "image".to_string(),
        size: body.get("size").and_then(JsonValue::as_str).map(str::to_string),
        duration: None,
        n: clamp_n_1_4(body),
        images: Vec::new(),
    };
    let media = executor
        .generate_media(&args, credentials, abort)
        .await
        .map_err(|e| format!("{e}"))?;
    let data: Vec<JsonValue> = media
        .iter()
        .map(|m| {
            let mut item = serde_json::Map::new();
            item.insert("b64_json".to_string(), JsonValue::String(m.b64.clone()));
            if !m.mime.is_empty() {
                item.insert("mime_type".to_string(), JsonValue::String(m.mime.clone()));
            }
            JsonValue::Object(item)
        })
        .collect();
    Ok(json!({"created": now_sec(), "data": data}))
}

/// `normalize: (responseBody) => responseBody` asal.
pub fn normalize(response_body: JsonValue) -> JsonValue {
    response_body
}

pub fn module_name() -> &'static str {
    "open-sse/handlers/imageProviders/muse-web.js"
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
    fn stubs_match_js() {
        assert_eq!(build_url_stub(), "");
        assert!(build_headers_stub().is_empty());
        assert_eq!(build_body_stub(), json!({}));
    }
}
