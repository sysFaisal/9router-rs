//! Port dari 9router `open-sse/handlers/imageProviders/gemini-web.js` — 1:1.
//! Gemini Web image adapter — delegates to the executor's DOM-driven image
//! generation (type the prompt, wait for the rendered image, download
//! in-page).
//!
//! ponytail (executor belum terport): executor `gemini-web` di tree Rust
//! masih stub (`open-sse/executors/gemini-web.rs`, 5 baris) tanpa
//! `generateMedia`, dan scope batch ini melarang edit `executors/`.
//! Seam lokal fail-closed: [`execute_via_executor`] selalu menolak dengan
//! pesan `Gemini Web executor not found` persis cabang `!executor` asal.
//! Upgrade path: saat executor gemini-web terport dengan `generate_media`
//! setara JS, hubungkan di sini — signature adapter tidak berubah.

#![allow(dead_code)]

use serde_json::{json, Value as JsonValue};

use crate::open_sse_handlers_image_providers__base::{clamp_n_1_4, now_sec};

/// `useExecutor: true` asal.
pub const USE_EXECUTOR: bool = true;

/// Pesan seam fail-closed (persis cabang `!executor` asal).
pub const EXECUTOR_NOT_FOUND_MESSAGE: &str = "Gemini Web executor not found";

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

/// `executeViaExecutor(model, body, credentials, log)` asal — seam
/// fail-closed (lihat header modul).
pub async fn execute_via_executor(
    _model: &str,
    body: &JsonValue,
    _credentials: &JsonValue,
) -> Result<JsonValue, String> {
    // ponytail: executor gemini-web belum terport. Argumen JS:
    // generateMedia({prompt, size, n: clamp(1,4), credentials, log}).
    let _n = clamp_n_1_4(body);
    Err(EXECUTOR_NOT_FOUND_MESSAGE.to_string())
}

/// `normalize: (responseBody) => responseBody` asal.
pub fn normalize(response_body: JsonValue) -> JsonValue {
    response_body
}

/// Bentuk sukses asal — fungsi murni untuk test (lihat chatgpt-web.rs).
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
    fn seam_message_and_clamp() {
        assert_eq!(EXECUTOR_NOT_FOUND_MESSAGE, "Gemini Web executor not found");
        assert_eq!(clamp_n_1_4(&json!({"n": 0})), 1);
        assert_eq!(clamp_n_1_4(&json!({"n": 3})), 3);
    }

    #[test]
    fn build_success_body_shape() {
        let out = build_success_body(&[("QUJD".to_string(), Some("image/png".to_string()))]);
        assert_eq!(out["data"][0]["b64_json"], "QUJD");
        assert_eq!(out["data"][0]["mime_type"], "image/png");
    }
}
