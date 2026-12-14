//! Port dari 9router `open-sse/handlers/imageProviders/antigravity.js` — 1:1.
//! Delegates to the executor for correct request envelope (project, model,
//! requestType, sessionId) and auth headers.
//!
//! ponytail (pemanggilan executor): JS memakai
//! `getExecutor("antigravity").execute({model, body, stream, credentials,
//! log})` yang mengembalikan `{ response }`. Di Rust executor antigravity
//! (`crate::open_sse_executors::antigravity::AntigravityExecutor`) tidak
//! mengekspos `execute` publik di luar tree executors (hanya
//! `ChatExecutor::execute_json` via trait), jadi handler ini memanggil
//! trait itu dengan `ExecutorRequest` setara (`stream: false`). Kegagalan
//! transport yang oleh JS dilempar sebagai `Error` (dengan `.status`/
//! `.resetsAtMs` dari cabang !ok) tetap dipertahankan: cabang !ok di port
//! ini membaca text+status persis asal; error transport dari executor
//! dipetakan ke [`ExecutorError`] dengan pesan sama.

#![allow(dead_code)]

use serde_json::{json, Value as JsonValue};

use crate::open_sse_handlers::chat_core::{ChatExecutor, ExecutorRequest};

use crate::open_sse_handlers_image_providers__base::{now_sec, size_to_aspect_ratio};

/// `MAX_REFERENCE_IMAGES` asal.
pub const MAX_REFERENCE_IMAGES: usize = 10;

/// `useExecutor: true` asal.
pub const USE_EXECUTOR: bool = true;

/// Error `executeViaExecutor` asal: `Error` dengan `.status`/`.resetsAtMs`.
#[derive(Debug, Clone)]
pub struct ExecutorError {
    pub message: String,
    pub status: Option<u16>,
    pub resets_at_ms: Option<i64>,
}

impl std::fmt::Display for ExecutorError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.message)
    }
}
impl std::error::Error for ExecutorError {}

fn err(message: impl Into<String>) -> ExecutorError {
    ExecutorError {
        message: message.into(),
        status: None,
        resets_at_ms: None,
    }
}

/// `resolveImageInput(input)` asal: object -> url/data/b64_json; string
/// data-uri atau raw base64 (>100 char, bukan http) -> inlineData.
fn resolve_image_input(input: &JsonValue) -> Option<JsonValue> {
    let candidate: Option<String> = if input.is_object() {
        input
            .get("image_url")
            .and_then(|u| u.get("url"))
            .and_then(JsonValue::as_str)
            .map(str::to_string)
            .or_else(|| input.get("url").and_then(JsonValue::as_str).map(str::to_string))
            .or_else(|| input.get("data").and_then(JsonValue::as_str).map(str::to_string))
            .or_else(|| input.get("b64_json").and_then(JsonValue::as_str).map(str::to_string))
    } else {
        input.as_str().map(str::to_string)
    };
    let input = candidate?;
    if let Some(rest) = input.strip_prefix("data:") {
        if let Some((mime, data)) = rest.split_once(";base64,") {
            if mime.starts_with("image/") {
                return Some(json!({"inlineData": {"mimeType": mime, "data": data}}));
            }
        }
    }
    if input.len() > 100
        && !input.starts_with("http")
        && input.chars().next().map(|c| c.is_ascii_alphanumeric() || c == '+' || c == '/').unwrap_or(false)
    {
        return Some(json!({"inlineData": {"mimeType": "image/png", "data": input}}));
    }
    None
}

/// `collectImageInputs(body)` asal.
fn collect_image_inputs(body: &JsonValue) -> Vec<JsonValue> {
    let mut out: Vec<JsonValue> = Vec::new();
    for key in ["reference_images", "images", "reference_image", "image"] {
        match body.get(key) {
            Some(JsonValue::Array(arr)) => out.extend(arr.iter().cloned()),
            Some(v @ (JsonValue::Object(_) | JsonValue::String(_))) => out.push(v.clone()),
            _ => {}
        }
    }
    out.truncate(MAX_REFERENCE_IMAGES);
    out
}

/// `isImageModel(m)` asal.
fn is_image_model(m: &str) -> bool {
    let lower = m.to_lowercase();
    lower.contains("image") || lower.contains("imagen") || lower.contains("image-generation")
}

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
    model: &str,
    body: &JsonValue,
    credentials: &JsonValue,
) -> Result<JsonValue, ExecutorError> {
    let executor = crate::open_sse_executors::antigravity::AntigravityExecutor::new();

    let target_model = if is_image_model(model) {
        model.to_string()
    } else {
        "gemini-3.1-flash-image".to_string()
    };

    // Aspect ratio: explicit body.aspect_ratio wins, then body.size.
    let mut target_model = target_model;
    let ratio: Option<String> = match body.get("aspect_ratio").and_then(JsonValue::as_str) {
        Some(s) if valid_ratio(s) => Some(s.to_string()),
        _ => match body.get("size").and_then(JsonValue::as_str) {
            Some(size) => Some(size_to_aspect_ratio(Some(size)).to_string()),
            None => None,
        },
    };
    if let Some(ratio) = ratio {
        let suffix = ratio.replace(':', "x");
        if !target_model.contains(&suffix) {
            target_model = format!("{target_model}-{suffix}");
        }
    }

    // Gemini image models have no negative prompt param — fold into prompt.
    let prompt_text = body.get("prompt").and_then(JsonValue::as_str).unwrap_or_default();
    let prompt = match body.get("negative_prompt").and_then(JsonValue::as_str).filter(|s| !s.is_empty()) {
        Some(np) => format!("{prompt_text}\n\nNegative prompt: {np}"),
        None => prompt_text.to_string(),
    };

    let mut parts: Vec<JsonValue> = Vec::new();
    for image_input in collect_image_inputs(body) {
        if let Some(inline) = resolve_image_input(&image_input) {
            parts.push(inline);
        }
    }
    parts.push(json!({"text": prompt}));

    let chat_body = json!({"contents": [{"role": "user", "parts": parts}]});

    let req = ExecutorRequest {
        provider: "antigravity".to_string(),
        model: target_model,
        body: chat_body,
        credentials: credentials.clone(),
        stream: false,
    };
    let response = executor
        .execute_json(req)
        .await
        .map_err(|e| err(e))?;
    let status = response.status().as_u16();
    if !response.status().is_success() {
        let text = response.text().await.unwrap_or_default();
        let mut error = ExecutorError {
            message: if text.is_empty() { format!("HTTP {status}") } else { text.clone() },
            status: Some(status),
            resets_at_ms: None,
        };
        if let Ok(parsed) = serde_json::from_str::<JsonValue>(&text) {
            if let Some(details) = parsed
                .get("error")
                .and_then(|e| e.get("details"))
                .and_then(JsonValue::as_array)
            {
                for d in details {
                    if let Some(ts) = d.get("metadata").and_then(|m| m.get("quotaResetTimeStamp")).and_then(JsonValue::as_str) {
                        if let Some(ms) = parse_iso_ms(ts) {
                            if ms > now_ms() {
                                error.resets_at_ms = Some(ms);
                                break;
                            }
                        }
                    }
                }
            }
        }
        return Err(error);
    }
    response.json().await.map_err(|e| err(e.to_string()))
}

fn valid_ratio(s: &str) -> bool {
    // /^\d{1,2}:\d{1,2}$/ asal.
    let Some((a, b)) = s.split_once(':') else { return false };
    (1..=2).contains(&a.len())
        && (1..=2).contains(&b.len())
        && a.chars().all(|c| c.is_ascii_digit())
        && b.chars().all(|c| c.is_ascii_digit())
}

fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

/// `new Date(iso).getTime()` untuk bentuk RFC3339 yang dipakai upstream.
fn parse_iso_ms(raw: &str) -> Option<i64> {
    chrono::DateTime::parse_from_rfc3339(raw)
        .ok()
        .map(|dt| dt.timestamp_millis())
        .or_else(|| {
            chrono::NaiveDateTime::parse_from_str(raw, "%Y-%m-%dT%H:%M:%S%.fZ")
                .ok()
                .map(|dt| dt.and_utc().timestamp_millis())
        })
}

/// `normalize(responseBody, prompt)` asal.
pub fn normalize(response_body: &JsonValue, prompt: &str) -> JsonValue {
    let candidates = response_body
        .get("candidates")
        .cloned()
        .or_else(|| {
            response_body
                .get("response")
                .and_then(|r| r.get("candidates"))
                .cloned()
        })
        .and_then(|c| c.as_array().cloned())
        .unwrap_or_default();
    let parts = candidates
        .first()
        .and_then(|c| c.get("content"))
        .and_then(|c| c.get("parts"))
        .and_then(JsonValue::as_array)
        .cloned()
        .unwrap_or_default();
    let images: Vec<JsonValue> = parts
        .iter()
        .filter_map(|p| {
            p.get("inlineData")
                .and_then(|d| d.get("data"))
                .and_then(JsonValue::as_str)
                .filter(|s| !s.is_empty())
                .map(|d| json!({"b64_json": d}))
        })
        .collect();
    json!({
        "created": now_sec(),
        "data": if images.is_empty() {
            vec![json!({"b64_json": "", "revised_prompt": prompt})]
        } else {
            images
        },
    })
}

pub fn module_name() -> &'static str {
    "open-sse/handlers/imageProviders/antigravity.js"
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolve_inputs_variants() {
        let obj = json!({"image_url": {"url": "data:image/jpeg;base64,QUJD"}});
        let out = resolve_image_input(&obj).unwrap();
        assert_eq!(out["inlineData"]["mimeType"], "image/jpeg");
        let long_b64 = "A".repeat(150);
        let out = resolve_image_input(&json!(long_b64)).unwrap();
        assert_eq!(out["inlineData"]["mimeType"], "image/png");
        assert!(resolve_image_input(&json!("https://x/y.png")).is_none());
        assert!(resolve_image_input(&json!("short")).is_none());
    }

    #[test]
    fn collect_caps_at_ten() {
        let images: Vec<JsonValue> = (0..15).map(|i| json!(format!("data:image/png;base64,{i}"))).collect();
        let body = json!({"images": images});
        assert_eq!(collect_image_inputs(&body).len(), 10);
    }

    #[test]
    fn normalize_maps_candidates() {
        let resp = json!({"candidates": [{"content": {"parts": [{"inlineData": {"data": "QUJD"}}]}}]});
        let out = normalize(&resp, "p");
        assert_eq!(out["data"][0]["b64_json"], "QUJD");
        let out = normalize(&json!({}), "p");
        assert_eq!(out["data"][0]["revised_prompt"], "p");
    }

    #[test]
    fn ratio_validation() {
        assert!(valid_ratio("16:9"));
        assert!(!valid_ratio("166:9"));
        assert!(!valid_ratio("16x9"));
    }
}
