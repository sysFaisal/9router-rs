//! Port dari 9router `open-sse/handlers/imageProviders/cloudflareAi.js` — 1:1.
//! Cloudflare Workers AI image adapter asal.

#![allow(dead_code)]

use base64::{engine::general_purpose::STANDARD as BASE64_STANDARD, Engine as _};
use serde_json::{json, Map, Value as JsonValue};

use crate::open_sse_handlers_image_providers__base::{cred_key, image_base_url, now_sec, num_field, url_to_base64};

/// `MULTIPART_MODELS` asal.
pub const MULTIPART_MODELS: &[&str] = &[
    "@cf/black-forest-labs/flux-2-dev",
    "@cf/black-forest-labs/flux-2-klein-4b",
    "@cf/black-forest-labs/flux-2-klein-9b",
];

/// `OPTIONAL_FIELDS` asal.
pub const OPTIONAL_FIELDS: &[&str] = &[
    "negative_prompt",
    "guidance",
    "seed",
    "num_steps",
    "steps",
    "strength",
];

/// `sizeToDimensions(size)` asal.
fn size_to_dimensions(size: Option<&str>) -> Map<String, JsonValue> {
    let mut out = Map::new();
    if let Some(s) = size {
        let mut it = s.split('x');
        if let (Some(w), Some(h)) = (it.next(), it.next()) {
            if let (Ok(wn), Ok(hn)) = (w.parse::<i64>(), h.parse::<i64>()) {
                if it.next().is_none() {
                    out.insert("width".to_string(), json!(wn));
                    out.insert("height".to_string(), json!(hn));
                }
            }
        }
    }
    out
}

/// `getDimensions(body)` asal: size dims lalu width/height eksplisit menang
/// (`Number.isFinite(Number(body.width))`).
fn get_dimensions(body: &JsonValue) -> Map<String, JsonValue> {
    let mut dims = size_to_dimensions(body.get("size").and_then(JsonValue::as_str));
    if let Some(w) = num_field(body, "width") {
        dims.insert("width".to_string(), json!(w as i64));
    }
    if let Some(h) = num_field(body, "height") {
        dims.insert("height".to_string(), json!(h as i64));
    }
    dims
}

/// Hasil `resolveImageInput` asal: `{ bytes, b64 }`.
struct ImageData {
    bytes: Vec<u8>,
    b64: String,
}

fn base64_to_bytes(value: &str) -> Vec<u8> {
    BASE64_STANDARD.decode(value).unwrap_or_else(|_| value.as_bytes().to_vec())
}

/// `resolveImageInput(value)` asal.
async fn resolve_image_input(value: Option<&JsonValue>) -> Option<ImageData> {
    match value {
        Some(JsonValue::Array(arr)) => {
            let bytes: Vec<u8> = arr
                .iter()
                .filter_map(|v| v.as_i64())
                .map(|n| n as u8)
                .collect();
            Some(ImageData {
                b64: BASE64_STANDARD.encode(&bytes),
                bytes,
            })
        }
        Some(JsonValue::String(s)) => {
            let trimmed = s.trim();
            if trimmed.is_empty() {
                return None;
            }
            if trimmed.to_lowercase().starts_with("http://")
                || trimmed.to_lowercase().starts_with("https://")
            {
                let b64 = url_to_base64(trimmed).await.ok()?;
                return Some(ImageData {
                    bytes: base64_to_bytes(&b64),
                    b64,
                });
            }
            let b64 = strip_data_image_prefix(trimmed).unwrap_or(trimmed);
            Some(ImageData {
                bytes: base64_to_bytes(b64),
                b64: b64.to_string(),
            })
        }
        _ => None,
    }
}

fn strip_data_image_prefix(s: &str) -> Option<&str> {
    let lower = s.to_lowercase();
    if !lower.starts_with("data:image/") {
        return None;
    }
    s.find(";base64,").map(|i| &s[i + ";base64,".len()..])
}

/// `addOptionalFields(target, body, append)` asal — skip undefined/null/"".
fn add_optional_fields<F: FnMut(&mut Map<String, JsonValue>, &str, &JsonValue)>(
    target: &mut Map<String, JsonValue>,
    body: &JsonValue,
    mut append: F,
) {
    for key in OPTIONAL_FIELDS {
        match body.get(*key) {
            None | Some(JsonValue::Null) => continue,
            Some(JsonValue::String(s)) if s.is_empty() => continue,
            Some(v) => append(target, key, v),
        }
    }
}

/// `buildJsonBody(body)` asal.
async fn build_json_body(body: &JsonValue) -> JsonValue {
    let mut req = Map::new();
    req.insert(
        "prompt".to_string(),
        body.get("prompt").cloned().unwrap_or(JsonValue::Null),
    );
    for (k, v) in get_dimensions(body) {
        req.insert(k, v);
    }
    add_optional_fields(&mut req, body, |target, key, value| {
        target.insert(key.to_string(), value.clone());
    });
    if let Some(image_data) = resolve_image_input(body.get("image")).await {
        req.insert("image_b64".to_string(), JsonValue::String(image_data.b64.clone()));
        req.insert(
            "image".to_string(),
            JsonValue::Array(image_data.bytes.iter().map(|b| json!(b)).collect()),
        );
    }
    let mask_value = body
        .get("mask_image")
        .or_else(|| body.get("maskImage"))
        .or_else(|| body.get("mask"));
    if let Some(mask_data) = resolve_image_input(mask_value).await {
        req.insert("mask_b64".to_string(), JsonValue::String(mask_data.b64.clone()));
        let bytes_arr: Vec<JsonValue> = mask_data.bytes.iter().map(|b| json!(b)).collect();
        req.insert("mask".to_string(), JsonValue::Array(bytes_arr.clone()));
        req.insert("mask_image".to_string(), JsonValue::Array(bytes_arr));
    }
    JsonValue::Object(req)
}

/// Badan multipart asal (`buildMultipartBody`).
///
/// ponytail (multipart tanpa feature reqwest): Cargo.toml tidak mengaktifkan
/// feature `multipart` reqwest dan file ini tidak boleh menambah crate.
/// Pola yang sama dengan `shared/qoder/attachments.rs` di repo ini: render
/// `multipart/form-data` manual dengan boundary acak — bentuk wire sama
/// dengan JS `FormData` (append field string apa adanya).
pub struct MultipartBody {
    pub boundary: String,
    pub body: Vec<u8>,
}

fn build_multipart_body(body: &JsonValue) -> MultipartBody {
    let boundary = format!("----9router-rs{}", uuid::Uuid::new_v4().simple());
    let mut out: Vec<u8> = Vec::new();
    let mut field = |name: &str, value: &str| {
        out.extend_from_slice(format!("--{boundary}\r\nContent-Disposition: form-data; name=\"{name}\"\r\n\r\n{value}\r\n").as_bytes());
    };
    let prompt = body
        .get("prompt")
        .and_then(JsonValue::as_str)
        .unwrap_or_default()
        .to_string();
    field("prompt", &prompt);
    for (k, v) in get_dimensions(body) {
        field(&k, &v.to_string());
    }
    for key in OPTIONAL_FIELDS {
        match body.get(*key) {
            None | Some(JsonValue::Null) => continue,
            Some(JsonValue::String(s)) if s.is_empty() => continue,
            Some(v) => {
                field(key, &multipart_value_string(v));
            }
        }
    }
    out.extend_from_slice(format!("--{boundary}--\r\n").as_bytes());
    MultipartBody { boundary, body: out }
}

fn multipart_value_string(v: &JsonValue) -> String {
    match v {
        JsonValue::String(s) => s.clone(),
        JsonValue::Number(n) => n.to_string(),
        JsonValue::Bool(b) => b.to_string(),
        _ => serde_json::to_string(v).unwrap_or_default(),
    }
}

/// `imageItemFromString(value)` asal.
fn image_item_from_string(value: Option<&str>) -> Option<JsonValue> {
    let value = value.filter(|s| !s.is_empty())?;
    let lower = value.to_lowercase();
    if lower.starts_with("data:image/") && lower.contains(";base64,") {
        let rest = &value[value.find(";base64,").unwrap() + ";base64,".len()..];
        return Some(json!({"b64_json": rest}));
    }
    if lower.starts_with("http://") || lower.starts_with("https://") {
        return Some(json!({"url": value}));
    }
    Some(json!({"b64_json": value}))
}

/// `normalizeCloudflareResponse(responseBody)` asal.
pub fn normalize_cloudflare_response(response_body: &JsonValue) -> JsonValue {
    if response_body.get("created").map(|v| !v.is_null()).unwrap_or(false)
        && response_body.get("data").and_then(JsonValue::as_array).is_some()
    {
        return response_body.clone();
    }
    let result = response_body.get("result").unwrap_or(response_body);
    let queued = result
        .get("responses")
        .and_then(JsonValue::as_array)
        .and_then(|arr| {
            arr.iter()
                .find(|item| item.get("success").map(|s| s.as_bool() != Some(false)).unwrap_or(true))
                .and_then(|item| item.get("result"))
        });
    if let Some(q) = queued {
        return normalize_cloudflare_response(q);
    }
    let image: Option<String> = if let Some(s) = result.as_str() {
        Some(s.to_string())
    } else {
        result
            .get("image")
            .and_then(JsonValue::as_str)
            .map(str::to_string)
            .or_else(|| {
                result
                    .get("data")
                    .and_then(JsonValue::as_array)
                    .and_then(|a| a.first())
                    .and_then(|d| d.get("b64_json"))
                    .and_then(JsonValue::as_str)
                    .map(str::to_string)
            })
            .or_else(|| {
                result
                    .get("data")
                    .and_then(JsonValue::as_array)
                    .and_then(|a| a.first())
                    .and_then(|d| d.get("url"))
                    .and_then(JsonValue::as_str)
                    .map(str::to_string)
            })
    };
    let item = image_item_from_string(image.as_deref());
    json!({
        "created": now_sec(),
        "data": match item {
            Some(i) => vec![i],
            None => Vec::new(),
        },
    })
}

/// `buildUrl(model, creds)` asal.
pub fn build_url(model: &str, creds: &JsonValue) -> Result<String, String> {
    let account_id = creds
        .get("providerSpecificData")
        .and_then(|d| d.get("accountId"))
        .and_then(JsonValue::as_str)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| "cloudflare-ai requires accountId in providerSpecificData".to_string())?;
    Ok(format!(
        "{}/{}/ai/run/{}",
        image_base_url("cloudflare-ai").unwrap_or_default(),
        account_id,
        model
    ))
}

/// `buildHeaders(creds, requestBody)` asal — multipart tanpa Content-Type
/// JSON (boundary ditambahkan pemanggil saat mengirim body multipart;
/// lihat `imageGenerationCore::send_request`).
pub fn build_headers(creds: &JsonValue, is_multipart: bool) -> Vec<(String, String)> {
    let mut headers = Vec::new();
    if !is_multipart {
        headers.push(("Content-Type".to_string(), "application/json".to_string()));
    }
    if let Some(key) = cred_key(creds) {
        headers.push(("Authorization".to_string(), format!("Bearer {key}")));
    }
    headers
}

/// Badan request asal: multipart untuk `MULTIPART_MODELS`.
pub enum BuiltBody {
    Json(JsonValue),
    Multipart(MultipartBody),
}

/// `buildBody(model, body)` asal.
pub async fn build_body(model: &str, body: &JsonValue) -> BuiltBody {
    if MULTIPART_MODELS.contains(&model) {
        BuiltBody::Multipart(build_multipart_body(body))
    } else {
        BuiltBody::Json(build_json_body(body).await)
    }
}

/// `parseResponse(response)` asal: `image/*` -> base64; selain itu JSON +
/// normalize.
pub async fn parse_response(response: reqwest::Response) -> Result<JsonValue, String> {
    let content_type = response
        .headers()
        .get("content-type")
        .and_then(|v| v.to_str().ok())
        .unwrap_or("")
        .to_lowercase();
    if content_type.starts_with("image/") {
        let buf = response.bytes().await.map_err(|e| e.to_string())?;
        return Ok(json!({
            "created": now_sec(),
            "data": [{"b64_json": BASE64_STANDARD.encode(&buf)}],
        }));
    }
    let parsed: JsonValue = response.json().await.map_err(|e| e.to_string())?;
    Ok(normalize_cloudflare_response(&parsed))
}

/// `normalize: normalizeCloudflareResponse` asal.
pub fn normalize(response_body: &JsonValue) -> JsonValue {
    normalize_cloudflare_response(response_body)
}

pub fn module_name() -> &'static str {
    "open-sse/handlers/imageProviders/cloudflareAi.js"
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn build_url_requires_account() {
        let creds = serde_json::json!({});
        assert!(build_url("@cf/foo", &creds).is_err());
        let creds = serde_json::json!({"providerSpecificData": {"accountId": "acc1"}});
        let url = build_url("@cf/black-forest-labs/flux-1-schnell", &creds).unwrap();
        assert!(url.ends_with("/acc1/ai/run/@cf/black-forest-labs/flux-1-schnell"), "{url}");
    }

    #[test]
    fn normalize_string_result_and_url_data() {
        let out = normalize_cloudflare_response(&serde_json::json!({"result": "QUJD"}));
        assert_eq!(out["data"][0]["b64_json"], "QUJD");
        let out = normalize_cloudflare_response(&serde_json::json!({"result": {"data": [{"url": "https://x/i.png"}]}}));
        assert_eq!(out["data"][0]["url"], "https://x/i.png");
    }

    #[test]
    fn normalize_passthrough_when_already_openai_shape() {
        let body = serde_json::json!({"created": 5, "data": [{"url": "u"}]});
        assert_eq!(normalize_cloudflare_response(&body), body);
    }

    #[test]
    fn dimensions_explicit_width_wins() {
        let dims = get_dimensions(&serde_json::json!({"size": "1024x768", "width": 512}));
        assert_eq!(dims["width"], 512);
        assert_eq!(dims["height"], 768);
    }
}
