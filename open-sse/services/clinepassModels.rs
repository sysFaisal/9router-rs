//! Port 1:1 dari 9router `open-sse/services/clinepassModels.js` (145 baris).
//!
//! Mapping nama: `resolveClinepassModels -> resolve_clinepass_models`,
//! `resolveClineModels -> resolve_cline_models`.
//!
//! Perbedaan yang dipaksa bahasa:
//! - `buildClineHeaders` dibaca dari `crate::open_sse_shared_cline_auth`
//!   (sudah terport; path crate-root sesuai deklarasi `src/main.rs`).
//! - Fetch memakai reqwest langsung dengan timeout 5s per panggilan
//!   (`FETCH_TIMEOUT_MS` asal: AbortController per fetch, termasuk feed
//!   free-tier) — param `fetch` tidak dibawa (pola `desearch.rs`).
//! - Merge free-tier (`Map` first-writer-wins) diport dengan urutan sisip.

#![allow(dead_code)]

use serde_json::{json, Value as JsonValue};

use crate::open_sse_executors::base::Headers;

const CLINEPASS_MODELS_ENDPOINT: &str = "https://api.cline.bot/api/v1/models";
const CLINE_RECOMMENDED_MODELS_ENDPOINT: &str =
    "https://api.cline.bot/api/v1/ai/cline/recommended-models";
const FETCH_TIMEOUT_MS: u64 = 5000;

/// `buildModelListHeaders(token, isApiKey)` asal.
fn build_model_list_headers(token: &str, is_api_key: bool) -> Headers {
    if is_api_key {
        let mut headers = Headers::new();
        headers.set("Accept", "application/json");
        headers.set("Authorization", &format!("Bearer {token}"));
        headers
    } else {
        let mut extra = Headers::new();
        extra.set("Accept", "application/json");
        crate::open_sse_shared_cline_auth::build_cline_headers(Some(token), Some(&extra))
    }
}

/// GET JSON dengan timeout asal; `None` pada kegagalan apa pun.
async fn fetch_json(url: &str, headers: &Headers) -> Option<JsonValue> {
    let client = reqwest::Client::builder()
        .timeout(std::time::Duration::from_millis(FETCH_TIMEOUT_MS))
        .build()
        .ok()?;
    let mut request = client.get(url);
    if let Ok(map) = headers.to_header_map() {
        request = request.headers(map);
    }
    let response = request.send().await.ok()?;
    if !response.status().is_success() {
        return None;
    }
    response.json().await.ok()
}

/// `fetchClineRawModels(credentials)` asal.
async fn fetch_cline_raw_models(credentials: Option<&JsonValue>) -> Option<Vec<JsonValue>> {
    let api_key = credentials
        .and_then(|c| c.get("apiKey"))
        .and_then(JsonValue::as_str)
        .filter(|s| !s.is_empty());
    let is_api_key = api_key.is_some();
    let token = api_key
        .map(str::to_string)
        .or_else(|| {
            credentials
                .and_then(|c| c.get("accessToken"))
                .and_then(JsonValue::as_str)
                .filter(|s| !s.is_empty())
                .map(str::to_string)
        })?;
    let headers = build_model_list_headers(&token, is_api_key);
    let json = fetch_json(CLINEPASS_MODELS_ENDPOINT, &headers).await?;
    let raw = match &json {
        JsonValue::Array(list) => Some(list.clone()),
        _ => json.get("data").and_then(JsonValue::as_array).cloned(),
    }?;
    Some(raw)
}

/// `toIdName` mapping asal (filter id string + name fallback id).
fn to_id_name(models: &[JsonValue], require_prefix: Option<&str>) -> Vec<JsonValue> {
    let mut out = Vec::new();
    for m in models {
        let Some(id) = m.get("id").and_then(JsonValue::as_str) else {
            continue;
        };
        match require_prefix {
            Some(prefix) => {
                if !id.starts_with(prefix) {
                    continue;
                }
            }
            None => {
                if id.trim().is_empty() {
                    continue;
                }
            }
        }
        let name = m
            .get("name")
            .and_then(JsonValue::as_str)
            .filter(|s| !s.is_empty())
            .unwrap_or(id);
        out.push(json!({ "id": id, "name": name }));
    }
    out
}

/// `resolveClinepassModels(credentials)` asal.
pub async fn resolve_clinepass_models(credentials: Option<&JsonValue>) -> Option<JsonValue> {
    let raw = fetch_cline_raw_models(credentials).await?;
    let models = to_id_name(&raw, Some("cline-pass/"));
    if models.is_empty() {
        None
    } else {
        Some(json!({ "models": models }))
    }
}

/// `fetchClineFreeTierModels()` asal.
async fn fetch_cline_free_tier_models() -> Option<Vec<JsonValue>> {
    let mut headers = Headers::new();
    headers.set("Accept", "application/json");
    let json = fetch_json(CLINE_RECOMMENDED_MODELS_ENDPOINT, &headers).await?;
    let free = json
        .get("free")
        .and_then(JsonValue::as_array)
        .cloned()
        .unwrap_or_default();
    if free.is_empty() {
        return None;
    }
    let models = to_id_name(&free, None);
    Some(models)
}

/// `resolveClineModels(credentials)` asal (termasuk merge free-tier).
pub async fn resolve_cline_models(credentials: Option<&JsonValue>) -> Option<JsonValue> {
    let raw = fetch_cline_raw_models(credentials).await?;
    let models = to_id_name(&raw, None);
    let free_tier = fetch_cline_free_tier_models().await.unwrap_or_default();
    // Map first-writer-wins dengan urutan sisip (Array.from(Map.values())).
    let mut merged: Vec<JsonValue> = Vec::new();
    let mut seen: Vec<String> = Vec::new();
    for m in models.iter().chain(free_tier.iter()) {
        let id = m["id"].as_str().unwrap_or("");
        if seen.iter().any(|s| s == id) {
            continue;
        }
        seen.push(id.to_string());
        merged.push(m.clone());
    }
    if merged.is_empty() {
        None
    } else {
        Some(json!({ "models": merged }))
    }
}

pub fn module_name() -> &'static str {
    "open-sse/services/clinepassModels.js"
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn id_name_filtering() {
        let raw = vec![
            json!({"id": "cline-pass/claude-opus", "name": "Opus"}),
            json!({"id": "cline-pass/x"}),
            json!({"id": "other/y", "name": "Y"}),
            json!({"id": "  "}),
            json!({"name": "no-id"}),
        ];
        let pass = to_id_name(&raw, Some("cline-pass/"));
        assert_eq!(pass.len(), 2);
        assert_eq!(pass[1]["name"], "cline-pass/x");
        let all = to_id_name(&raw, None);
        assert_eq!(all.len(), 3);
    }

    #[test]
    fn apikey_header_is_plain_bearer() {
        let h = build_model_list_headers("clp_x", true);
        assert_eq!(h.get("Authorization"), Some("Bearer clp_x"));
        assert_eq!(h.get("Accept"), Some("application/json"));
    }
}
