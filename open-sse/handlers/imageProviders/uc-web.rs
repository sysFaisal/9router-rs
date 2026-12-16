//! Port dari 9router `open-sse/handlers/imageProviders/uc-web.js` — 1:1.
//! UC image adapter — delegates to the executor (persona web path,
//! un-metered: Clerk JWT minted from the pasted __client cookie).
//!
//! ponytail (credentials mutable): JS memutasi `credentials.apiKey`
//! in-place bila `__client` berotasi; executor Rust sama. Adapter ini
//! meneruskan `&mut JsonValue` credentials persis semantik itu, dan
//! `imageGenerationCore` yang memanggil wajib meneruskan mutasi yang sama
//! ke lapisan persistensi (seperti `onCredentialsRefreshed` JS).

#![allow(dead_code)]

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
pub async fn execute_via_executor(
    model: &str,
    body: &JsonValue,
    credentials: &mut JsonValue,
    abort: Option<tokio_util::sync::CancellationToken>,
) -> Result<JsonValue, String> {
    let executor = crate::open_sse_executors::uc_web::UcWebExecutor::new();
    let prompt = body.get("prompt").and_then(JsonValue::as_str).unwrap_or_default().to_string();
    let args = crate::open_sse_executors::uc_web::GenerateMediaArgs {
        prompt,
        kind: "image".to_string(),
        size: body.get("size").and_then(JsonValue::as_str).map(str::to_string),
        model: Some(model.to_string()),
        duration: None,
        resolution: body.get("resolution").and_then(JsonValue::as_str).map(str::to_string),
        images: Vec::new(),
    };
    let media = executor
        .generate_media(&args, credentials, abort)
        .await
        .map_err(|e| e.to_string())?;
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

pub fn module_name() -> &'static str {
    "open-sse/handlers/imageProviders/uc-web.js"
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalize_passthrough() {
        let body = json!({"created": 1, "data": []});
        assert_eq!(normalize(body.clone()), body);
    }
}
