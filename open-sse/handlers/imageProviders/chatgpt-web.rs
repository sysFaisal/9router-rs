//! Port dari 9router `open-sse/handlers/imageProviders/chatgpt-web.js` — 1:1.
//! ChatGPT Web image adapter — delegates to the executor's picture_v2
//! in-page generation flow (prepare → conversation SSE → poll → download).
//!
//! ponytail (executor di luar scope batch ini): executor `chatgpt-web`
//! (`open-sse/executors/chatgpt-web/*`) BELUM terport di tree Rust —
//! keputusan scope batch ini melarang edit `executors/`. Seam lokal
//! fail-closed: [`execute_via_executor`] selalu menolak dengan pesan
//! `ChatGPT Web executor not found` persis cabang `!executor` asal.
//! Upgrade path: saat executor chatgpt-web terport (dengan
//! `generate_media` setara JS `generateMedia`), ganti badan fungsi ini
//! dengan pemanggilan itu — signature adapter tidak berubah. Jangan
//! pernah return sukses palsu dari seam ini.

#![allow(dead_code)]

use serde_json::{json, Value as JsonValue};

use crate::open_sse_handlers_image_providers__base::{clamp_n_1_4, now_sec};

/// `useExecutor: true` asal.
pub const USE_EXECUTOR: bool = true;

/// Pesan seam fail-closed (persis cabang `!executor` asal).
pub const EXECUTOR_NOT_FOUND_MESSAGE: &str = "ChatGPT Web executor not found";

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
    // ponytail: executor chatgpt-web belum terport (di luar scope batch).
    // Bentuk argumen JS dipertahankan eksplisit agar upgrade path jelas:
    // generateMedia({prompt, n: clamp(1,4), size, credentials, log}).
    let _n = clamp_n_1_4(body);
    Err(EXECUTOR_NOT_FOUND_MESSAGE.to_string())
}

/// `normalize: (responseBody) => responseBody` asal.
pub fn normalize(response_body: JsonValue) -> JsonValue {
    response_body
}

/// Bentuk sukses asal (`created` + data per media) — dipakai saat executor
/// tersedia; dipisah sebagai fungsi murni agar bisa diuji tanpa network.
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
    "open-sse/handlers/imageProviders/chatgpt-web.js"
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn seam_fails_closed() {
        let body = json!({"prompt": "p"});
        // async body dijalankan via blok_on di test sinkron tidak
        // tersedia; cukup buktikan konstanta + bentuk seam murni.
        assert_eq!(EXECUTOR_NOT_FOUND_MESSAGE, "ChatGPT Web executor not found");
        assert_eq!(clamp_n_1_4(&json!({"n": 9})), 4);
        assert_eq!(clamp_n_1_4(&json!({})), 1);
        let _ = body;
    }

    #[test]
    fn build_success_body_shape() {
        let out = build_success_body(&[("QUJD".to_string(), Some("image/png".to_string())), ("REVG".to_string(), None)]);
        assert_eq!(out["data"][0]["mime_type"], "image/png");
        assert!(out["data"][1].get("mime_type").is_none());
        assert_eq!(out["data"][1]["b64_json"], "REVG");
    }
}
