//! Port 1:1 dari 9router `open-sse/services/nous.js` (126 baris).
//!
//! Mapping nama: konstanta `NOUS_*` tetap, `normalizeNousModels ->
//! normalize_nous_models`, `normalizeNousFreeModels ->
//! normalize_nous_free_models`, `createNousApiKeyProbe ->
//! create_nous_api_key_probe`, `isNousApiKeyAccepted ->
//! is_nous_api_key_accepted`, `getNousApiKeyValidationError ->
//! get_nous_api_key_validation_error`.
//!
//! Perbedaan yang dipaksa bahasa: object model JS menjadi
//! `serde_json::Value` (field opsional hanya disisipkan bila ada, persis
//! spread kondisional asal). Urutan sort stabil dipertahankan: sort Rust
//! `sort_by` juga stabil (`slice::sort_by` stabil).

#![allow(dead_code)]

use serde_json::{json, Value as JsonValue};

/// `NOUS_INFERENCE_BASE_URL` asal.
pub const NOUS_INFERENCE_BASE_URL: &str = "https://inference-api.nousresearch.com/v1";
/// `NOUS_CHAT_COMPLETIONS_URL` asal.
pub const NOUS_CHAT_COMPLETIONS_URL: &str = "https://inference-api.nousresearch.com/v1/chat/completions";
/// `NOUS_MODELS_URL` asal.
pub const NOUS_MODELS_URL: &str = "https://inference-api.nousresearch.com/v1/models";
/// `NOUS_PORTAL_BASE_URL` asal.
pub const NOUS_PORTAL_BASE_URL: &str = "https://portal.nousresearch.com";
/// `NOUS_DEVICE_CODE_URL` asal.
pub const NOUS_DEVICE_CODE_URL: &str = "https://portal.nousresearch.com/api/oauth/device/code";
/// `NOUS_TOKEN_URL` asal.
pub const NOUS_TOKEN_URL: &str = "https://portal.nousresearch.com/api/oauth/token";
/// `NOUS_AGENT_KEY_URL` asal.
pub const NOUS_AGENT_KEY_URL: &str = "https://portal.nousresearch.com/api/oauth/agent-key";
/// `NOUS_OAUTH_CLIENT_ID` asal.
pub const NOUS_OAUTH_CLIENT_ID: &str = "hermes-cli";
/// `NOUS_OAUTH_SCOPE` asal.
pub const NOUS_OAUTH_SCOPE: &str = "inference:invoke inference:mint_agent_key";

/// `NOUS_VALIDATION_MODEL` asal.
pub const NOUS_VALIDATION_MODEL: &str = "poolside/laguna-xs-2.1:free";

/// `asPositiveInteger(value)` asal: `Number(value)` integer > 0 else undefined.
fn as_positive_integer(value: Option<&JsonValue>) -> Option<i64> {
    let n = value.and_then(|v| {
        if let Some(i) = v.as_i64() {
            Some(i as f64)
        } else if let Some(u) = v.as_u64() {
            Some(u as f64)
        } else if let Some(f) = v.as_f64() {
            Some(f)
        } else if let Some(s) = v.as_str() {
            s.trim().parse::<f64>().ok()
        } else {
            None
        }
    })?;
    if n.fract() == 0.0 && n > 0.0 {
        Some(n as i64)
    } else {
        None
    }
}

/// `isTextCapable(model)` asal.
fn is_text_capable(model: &JsonValue) -> bool {
    match model
        .get("architecture")
        .and_then(|a| a.get("output_modalities"))
    {
        Some(JsonValue::Array(list)) => {
            list.is_empty() || list.iter().any(|x| x.as_str() == Some("text"))
        }
        _ => true,
    }
}

/// `getRawModels(payload)` asal.
fn get_raw_models(payload: Option<&JsonValue>) -> Vec<JsonValue> {
    match payload {
        Some(JsonValue::Array(list)) => list.clone(),
        Some(p) => {
            for key in ["data", "models", "results"] {
                if let Some(JsonValue::Array(list)) = p.get(key) {
                    return list.clone();
                }
            }
            Vec::new()
        }
        None => Vec::new(),
    }
}

/// `isZeroPrice(value)` asal: `Number(value) === 0`, null/undefined -> false.
fn is_zero_price(value: Option<&JsonValue>) -> bool {
    match value {
        None | Some(JsonValue::Null) => false,
        Some(v) => {
            let n = if let Some(i) = v.as_i64() {
                Some(i as f64)
            } else if let Some(u) = v.as_u64() {
                Some(u as f64)
            } else if let Some(f) = v.as_f64() {
                Some(f)
            } else if let Some(s) = v.as_str() {
                s.trim().parse::<f64>().ok()
            } else {
                None
            };
            n == Some(0.0)
        }
    }
}

/// `normalizeNousModels(payload)` asal.
pub fn normalize_nous_models(payload: Option<&JsonValue>) -> Vec<JsonValue> {
    let mut out: Vec<JsonValue> = Vec::new();
    for model in get_raw_models(payload) {
        if !is_text_capable(&model) {
            continue;
        }
        let id = model
            .get("id")
            .and_then(JsonValue::as_str)
            .map(str::trim)
            .unwrap_or("");
        if id.is_empty() {
            continue;
        }
        let context_length = as_positive_integer(
            model.get("context_length").or_else(|| {
                model
                    .get("top_provider")
                    .and_then(|t| t.get("context_length"))
            }),
        );
        let max_output_tokens = as_positive_integer(
            model
                .get("top_provider")
                .and_then(|t| t.get("max_completion_tokens")),
        );
        let name = model
            .get("name")
            .and_then(JsonValue::as_str)
            .filter(|s| !s.is_empty())
            .unwrap_or(id);
        let mut m = json!({ "id": id, "name": name });
        let obj = m.as_object_mut().expect("object");
        if let Some(c) = context_length {
            obj.insert("contextLength".to_string(), json!(c));
        }
        if let Some(c) = max_output_tokens {
            obj.insert("maxOutputTokens".to_string(), json!(c));
        }
        if let Some(desc) = model.get("description").filter(|d| !d.is_null()) {
            if desc.as_str().map(|s| !s.is_empty()).unwrap_or(false) || !desc.is_null() {
                if model.get("description").and_then(JsonValue::as_str) == Some("") {
                    // asal: `...(model.description ? ... : {})` — "" falsy, tak disisip.
                } else {
                    obj.insert("description".to_string(), desc.clone());
                }
            }
        }
        out.push(m);
    }
    // Stable sort: first-party (nousresearch/) first, upstream order kept.
    out.sort_by(|a, b| {
        let ka = if a["id"].as_str().unwrap_or("").starts_with("nousresearch/") { 0 } else { 1 };
        let kb = if b["id"].as_str().unwrap_or("").starts_with("nousresearch/") { 0 } else { 1 };
        ka.cmp(&kb)
    });
    out
}

/// `normalizeNousFreeModels(payload)` asal.
pub fn normalize_nous_free_models(payload: Option<&JsonValue>) -> Vec<JsonValue> {
    let raw = get_raw_models(payload);
    let free: Vec<JsonValue> = raw
        .into_iter()
        .filter(|model| {
            let context_length = as_positive_integer(
                model.get("context_length").or_else(|| {
                    model
                        .get("top_provider")
                        .and_then(|t| t.get("context_length"))
                }),
            );
            is_text_capable(model)
                && is_zero_price(model.get("pricing").and_then(|p| p.get("prompt")))
                && is_zero_price(model.get("pricing").and_then(|p| p.get("completion")))
                && context_length.map(|c| c >= 200_000).unwrap_or(false)
        })
        .collect();
    let mut models = normalize_nous_models(Some(&JsonValue::Array(free)));
    models.sort_by(|a, b| {
        let ca = a.get("contextLength").and_then(JsonValue::as_i64).unwrap_or(0);
        let cb = b.get("contextLength").and_then(JsonValue::as_i64).unwrap_or(0);
        cb.cmp(&ca)
    });
    models
}

/// `createNousApiKeyProbe(apiKey)` asal.
pub fn create_nous_api_key_probe(api_key: &str) -> JsonValue {
    json!({
        "url": NOUS_CHAT_COMPLETIONS_URL,
        "options": {
            "method": "POST",
            "headers": {
                "Authorization": format!("Bearer {api_key}"),
                "Content-Type": "application/json",
            },
            "body": serde_json::to_string(&json!({
                "model": NOUS_VALIDATION_MODEL,
                "messages": [{ "role": "user", "content": "ping" }],
                "max_tokens": 1,
                "stream": false,
            })).unwrap_or_default(),
        },
    })
}

/// `isNousApiKeyAccepted(status)` asal.
pub fn is_nous_api_key_accepted(status: u16) -> bool {
    (200..300).contains(&status)
}

/// `getNousApiKeyValidationError(status)` asal.
pub fn get_nous_api_key_validation_error(status: u16) -> String {
    if status == 401 || status == 403 {
        "Invalid or inactive API key".to_string()
    } else {
        format!("Unable to verify API key (Nous returned {status})")
    }
}

pub fn module_name() -> &'static str {
    "open-sse/services/nous.js"
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalize_filters_and_sorts_first_party_first() {
        let payload = json!({
            "data": [
                {"id": " openai/gpt-x ", "name": "GX", "context_length": 128000,
                 "architecture": {"output_modalities": ["text"]}},
                {"id": "nousresearch/hermes-1", "pricing": {"prompt": "0", "completion": 0}},
                {"id": "img-only", "architecture": {"output_modalities": ["image"]}},
                {"name": "no-id"}
            ]
        });
        let models = normalize_nous_models(Some(&payload));
        assert_eq!(models.len(), 2);
        assert_eq!(models[0]["id"], "nousresearch/hermes-1");
        assert_eq!(models[1]["id"], "openai/gpt-x");
        assert_eq!(models[1]["contextLength"], 128000);
    }

    #[test]
    fn free_models_need_zero_price_and_big_context() {
        let payload = json!([
            {"id": "a/free", "context_length": 300000, "pricing": {"prompt": 0, "completion": 0}},
            {"id": "b/paid", "context_length": 300000, "pricing": {"prompt": 1, "completion": 0}},
            {"id": "c/small", "context_length": 100000, "pricing": {"prompt": 0, "completion": 0}}
        ]);
        let models = normalize_nous_free_models(Some(&payload));
        assert_eq!(models.len(), 1);
        assert_eq!(models[0]["id"], "a/free");
    }

    #[test]
    fn probe_and_status_helpers() {
        let probe = create_nous_api_key_probe("sk-x");
        assert_eq!(probe["url"], NOUS_CHAT_COMPLETIONS_URL);
        assert!(is_nous_api_key_accepted(200));
        assert!(!is_nous_api_key_accepted(401));
        assert_eq!(get_nous_api_key_validation_error(401), "Invalid or inactive API key");
        assert_eq!(
            get_nous_api_key_validation_error(500),
            "Unable to verify API key (Nous returned 500)"
        );
    }
}
