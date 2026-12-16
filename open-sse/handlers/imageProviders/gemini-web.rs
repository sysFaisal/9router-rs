//! Port dari 9router `open-sse/handlers/imageProviders/gemini-web.js` — 1:1.
//! Gemini Web image adapter — delegates to the executor's DOM-driven image
//! generation (type the prompt, wait for the rendered image, download
//! in-page).
//!
//! Delegasi nyata ke `GeminiWebExecutor::generate_media`
//! (`open-sse/executors/gemini-web.rs`): [`execute_via_executor`] membangun
//! args dari body, memanggil executor, dan meneruskan error-nya apa adanya
//! (pesan executor values-free, tidak memuat cookie).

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
/// Signature `(model, body, credentials)` dipertahankan persis pemanggil
/// `imageGenerationCore.rs` (adapter muse/grok memakai `(body, credentials)`
/// karena pemanggilnya disesuaikan untuk mereka; `_model` tidak dipakai
/// executor, sama seperti pola muse).
pub async fn execute_via_executor(
    _model: &str,
    body: &JsonValue,
    credentials: &JsonValue,
    abort: Option<tokio_util::sync::CancellationToken>,
) -> Result<JsonValue, String> {
    let executor = crate::open_sse_executors::gemini_web::GeminiWebExecutor::new();
    let prompt = body.get("prompt").and_then(JsonValue::as_str).unwrap_or_default().to_string();
    let args = crate::open_sse_executors::gemini_web::GenerateMediaArgs {
        prompt,
        n: clamp_n_1_4(body),
        size: body.get("size").and_then(JsonValue::as_str).map(str::to_string),
    };
    let media = executor.generate_media(&args, credentials, abort).await?;
    let media: Vec<(String, Option<String>)> =
        media.iter().map(|m| (m.b64.clone(), Some(m.mime.clone()))).collect();
    Ok(build_success_body(&media))
}

/// `normalize: (responseBody) => responseBody` asal.
pub fn normalize(response_body: JsonValue) -> JsonValue {
    response_body
}

/// Bentuk sukses asal (`created` epoch detik + `data[]` per media) —
/// dipakai [`execute_via_executor`] atas hasil executor; fungsi murni
/// agar bisa diuji tanpa network.
pub fn build_success_body(media: &[(String, Option<String>)]) -> JsonValue {
    let data: Vec<JsonValue> = media
        .iter()
        .map(|(b64, mime)| match mime {
            Some(m) if !m.is_empty() => json!({"b64_json": b64, "mime_type": m}),
            _ => json!({"b64_json": b64}),
        })
        .collect();
    json!({"created": now_sec(), "data": data})
}

pub fn module_name() -> &'static str {
    "open-sse/handlers/imageProviders/gemini-web.js"
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clamp_n_1_4_bounds() {
        assert_eq!(clamp_n_1_4(&json!({"n": 0})), 1);
        assert_eq!(clamp_n_1_4(&json!({"n": 3})), 3);
        assert_eq!(clamp_n_1_4(&json!({"n": 9})), 4);
        assert_eq!(clamp_n_1_4(&json!({})), 1);
    }

    #[tokio::test]
    async fn empty_prompt_delegates_to_executor_error() {
        // Executor menolak prompt kosong sebelum menyentuh cookie/browser;
        // handler meneruskan error itu apa adanya (bukan pesan seam lama).
        let err = execute_via_executor("gemini-web", &json!({}), &json!({}), None)
            .await
            .unwrap_err();
        assert_eq!(err, "prompt is required for image generation");
    }

    #[test]
    fn build_success_body_shape() {
        let out = build_success_body(&[("QUJD".to_string(), Some("image/png".to_string()))]);
        assert_eq!(out["data"][0]["b64_json"], "QUJD");
        assert_eq!(out["data"][0]["mime_type"], "image/png");
    }
}
