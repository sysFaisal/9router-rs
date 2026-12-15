//! Port dari 9router `open-sse/services/kimchiModels.js` — 1:1.
//!
//! Mapping nama: `KIMCHI_API`/`KIMCHI_USER_AGENT` tetap,
//! `buildKimchiModelsUrl -> build_kimchi_models_url`,
//! `normalizeKimchiModel -> normalize_kimchi_model`,
//! `getCachedKimchiModelMetadata -> get_cached_kimchi_model_metadata`,
//! `resolveKimchiModels -> resolve_kimchi_models`,
//! `clearKimchiCatalog -> clear_kimchi_catalog`.
//!
//! Perbedaan yang dipaksa bahasa:
//! - `options.{forceRefresh,endpoint,signal,log,proxyOptions}` asal menjadi
//!   [`KimchiResolveOptions`] (signal/proxyOptions belum terport di jalur
//!   fetch ini — reqwest timeout 20s per-attempt adalah padanan
//!   `AbortController`; proxy diteruskan bila caller menyematkannya di
//!   credentials, pola `proxyOptions` JSON di tree ini tidak dipakai di sini).
//! - Cache katalog: `HashMap<key, (expiresAtMs, models, rawModels)>` dengan
//!   TTL 5 menit (pola `cursorModels.rs`); `metadataByModelId` persis asal
//!   (id + lowercase). `remember_models` mengisi keduanya.
//! - `get_cached_kimchi_model_metadata` kini membaca map yang diisi
//!   `resolve_kimchi_models`; pemanggil regex fallback (`executors/kimchi.rs`)
//!   tidak berubah (cache kosong -> `None` -> regex).
//! - SECURITY: token hanya masuk header `Authorization` attempt fetch;
//!   pesan error hanya status/statusText (tanpa token), seperti asal.

#![allow(dead_code)]

use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde_json::{json, Map, Value as JsonValue};
use sha2::{Digest, Sha256};

/// `KIMCHI_API` asal.
pub const KIMCHI_API: &str = "https://llm.kimchi.dev";
/// `KIMCHI_USER_AGENT` asal.
pub const KIMCHI_USER_AGENT: &str = "kimchi/0.1.40";

const FETCH_TIMEOUT_MS: u64 = 20_000;
const CACHE_TTL_MS: u128 = 5 * 60 * 1000;
const RETRYABLE_STATUSES: &[u16] = &[429, 500, 502, 503, 504];

fn now_ms() -> u128 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0)
}

/// `catalogCache` asal: key -> (expiresAt, models, rawModels).
fn catalog_cache() -> &'static Mutex<HashMap<String, (u128, Vec<JsonValue>, Vec<JsonValue>)>> {
    static CACHE: OnceLock<Mutex<HashMap<String, (u128, Vec<JsonValue>, Vec<JsonValue>)>>> = OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(HashMap::new()))
}

/// `metadataByModelId` asal.
fn metadata_by_model_id() -> &'static Mutex<HashMap<String, JsonValue>> {
    static MAP: OnceLock<Mutex<HashMap<String, JsonValue>>> = OnceLock::new();
    MAP.get_or_init(|| Mutex::new(HashMap::new()))
}

/// Hasil `resolveKimchiModels` asal: `{ expiresAt, models, rawModels }`.
#[derive(Debug, Clone)]
pub struct KimchiCatalog {
    pub expires_at: u128,
    pub models: Vec<JsonValue>,
    pub raw_models: Vec<JsonValue>,
}

/// Opsi `resolveKimchiModels(credentials, options)` asal (subset).
#[derive(Debug, Clone, Default)]
pub struct KimchiResolveOptions {
    pub force_refresh: bool,
    pub endpoint: Option<String>,
}

fn normalize_kimchi_endpoint(endpoint: Option<&str>) -> String {
    let raw = endpoint.map(str::trim).unwrap_or("");
    let base = if raw.is_empty() { KIMCHI_API } else { raw };
    base.trim_end_matches('/').to_string()
}

/// `buildKimchiModelsUrl(endpoint)` asal.
pub fn build_kimchi_models_url(endpoint: Option<&str>) -> String {
    format!("{}/v1/models/metadata?include_in_cli=true", normalize_kimchi_endpoint(endpoint))
}

fn cred_str<'a>(credentials: Option<&'a JsonValue>, key: &str) -> Option<&'a str> {
    credentials.and_then(|c| c.get(key)).and_then(JsonValue::as_str)
}

/// `readToken(credentials)` asal: accessToken || apiKey || psd.apiKey.
fn read_token(credentials: Option<&JsonValue>) -> Option<String> {
    cred_str(credentials, "accessToken")
        .filter(|s| !s.is_empty())
        .or_else(|| cred_str(credentials, "apiKey").filter(|s| !s.is_empty()))
        .or_else(|| {
            credentials
                .and_then(|c| c.get("providerSpecificData"))
                .and_then(|d| d.get("apiKey"))
                .and_then(JsonValue::as_str)
                .filter(|s| !s.is_empty())
        })
        .map(str::to_string)
}

fn sha256_hex(s: &str) -> String {
    Sha256::digest(s.as_bytes()).iter().map(|b| format!("{b:02x}")).collect()
}

/// `cacheKey(credentials, endpoint)` asal:
/// sha256("kimchi:{endpoint}:{userId||username||refreshToken||token||anonymous}").
fn cache_key(credentials: Option<&JsonValue>, endpoint: Option<&str>) -> String {
    let psd = credentials.and_then(|c| c.get("providerSpecificData"));
    let psd_str = |key: &str| {
        psd.and_then(|d| d.get(key))
            .and_then(JsonValue::as_str)
            .filter(|s| !s.is_empty())
    };
    let token = read_token(credentials);
    let seed = psd_str("userId")
        .or_else(|| psd_str("username"))
        .or_else(|| cred_str(credentials, "refreshToken").filter(|s| !s.is_empty()))
        .or(token.as_deref())
        .unwrap_or("anonymous");
    sha256_hex(&format!("kimchi:{}:{seed}", normalize_kimchi_endpoint(endpoint)))
}

/// `toModelKind(inputModalities)` asal.
fn to_model_kind(input_modalities: &[String]) -> &'static str {
    if input_modalities.iter().any(|m| m == "image") {
        "imageToText"
    } else {
        "llm"
    }
}

fn js_number(v: Option<&JsonValue>) -> Option<f64> {
    // JS `Number(...) || undefined`: 0/NaN -> undefined.
    let n = match v {
        Some(JsonValue::Number(n)) => n.as_f64()?,
        Some(JsonValue::String(s)) => s.trim().parse::<f64>().ok()?,
        Some(JsonValue::Bool(b)) => {
            if *b {
                1.0
            } else {
                0.0
            }
        }
        _ => return None,
    };
    if n == 0.0 || !n.is_finite() {
        None
    } else {
        Some(n)
    }
}

fn num_json(n: f64) -> JsonValue {
    // JS Number serializes integral values tanpa fraksi (200000, bukan
    // 200000.0); pertahankan bentuk integer seperti asal.
    if n.fract() == 0.0 && n >= i64::MIN as f64 && n <= i64::MAX as f64 {
        return JsonValue::Number((n as i64).into());
    }
    serde_json::Number::from_f64(n).map(JsonValue::Number).unwrap_or(JsonValue::Null)
}

/// `normalizeKimchiModel(item)` asal.
pub fn normalize_kimchi_model(item: &JsonValue) -> Option<JsonValue> {
    if !item.is_object() {
        return None;
    }
    let id = ["slug", "id", "model", "name"]
        .iter()
        .find_map(|k| item.get(*k))
        .and_then(JsonValue::as_str)?;
    if id.trim().is_empty() {
        return None;
    }
    let input_modalities: Vec<String> = item
        .get("input_modalities")
        .and_then(JsonValue::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(JsonValue::as_str)
                .filter(|v| *v == "text" || *v == "image")
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_default();
    let limits = item.get("limits").filter(|l| l.is_object());
    let context_length = js_number(limits.and_then(|l| l.get("context_window")))
        .or_else(|| js_number(item.get("contextLength")))
        .or_else(|| js_number(item.get("context_length")));
    let max_output_tokens = js_number(limits.and_then(|l| l.get("max_output_tokens")))
        .or_else(|| js_number(item.get("maxOutputTokens")))
        .or_else(|| js_number(item.get("max_output_tokens")));
    let upstream_provider = item
        .get("provider")
        .and_then(JsonValue::as_str)
        .unwrap_or("")
        .to_string();
    let reasoning = item.get("reasoning").and_then(JsonValue::as_bool) == Some(true);
    let kind = to_model_kind(&input_modalities);
    let vision = input_modalities.iter().any(|m| m == "image");

    let mut model = item.as_object().cloned().unwrap_or_default();
    let name = ["display_name", "displayName", "name"]
        .iter()
        .find_map(|k| item.get(*k))
        .and_then(JsonValue::as_str)
        .unwrap_or(id)
        .trim()
        .to_string();
    model.insert("id".to_string(), JsonValue::String(id.trim().to_string()));
    model.insert("name".to_string(), JsonValue::String(name));
    model.insert("provider".to_string(), JsonValue::String(upstream_provider.clone()));
    model.insert("upstreamProvider".to_string(), JsonValue::String(upstream_provider.clone()));
    model.insert("reasoning".to_string(), JsonValue::Bool(reasoning));
    model.insert(
        "inputModalities".to_string(),
        JsonValue::Array(input_modalities.iter().cloned().map(JsonValue::String).collect()),
    );
    model.insert("kind".to_string(), JsonValue::String(kind.to_string()));
    model.insert("type".to_string(), JsonValue::String(kind.to_string()));

    let mut capabilities = Map::new();
    capabilities.insert("vision".to_string(), JsonValue::Bool(vision));
    capabilities.insert("reasoning".to_string(), JsonValue::Bool(reasoning));
    if let Some(n) = context_length {
        capabilities.insert("contextWindow".to_string(), num_json(n));
    }
    if let Some(n) = max_output_tokens {
        capabilities.insert("maxOutput".to_string(), num_json(n));
    }
    if !upstream_provider.is_empty() {
        capabilities.insert("upstreamProvider".to_string(), JsonValue::String(upstream_provider.clone()));
    }
    model.insert("capabilities".to_string(), JsonValue::Object(capabilities));
    if let Some(n) = context_length {
        model.insert("contextLength".to_string(), num_json(n));
    }
    if let Some(n) = max_output_tokens {
        model.insert("maxOutputTokens".to_string(), num_json(n));
    }
    if upstream_provider == "anthropic" {
        model.insert(
            "compat".to_string(),
            json!({ "supportsReasoningEffort": false, "cacheControlFormat": "anthropic" }),
        );
    }
    Some(JsonValue::Object(model))
}

/// `rememberModels(models)` asal: id persis + lowercase.
fn remember_models(models: &[JsonValue]) {
    let mut guard = metadata_by_model_id().lock().unwrap_or_else(|e| e.into_inner());
    for model in models {
        let Some(id) = model.get("id").and_then(JsonValue::as_str).filter(|s| !s.is_empty()) else {
            continue;
        };
        guard.insert(id.to_string(), model.clone());
        guard.insert(id.to_lowercase(), model.clone());
    }
}

/// `getCachedKimchiModelMetadata(modelId)` asal.
pub fn get_cached_kimchi_model_metadata(model_id: &str) -> Option<JsonValue> {
    if model_id.trim().is_empty() {
        return None;
    }
    let raw = model_id.rsplit('/').next().unwrap_or(model_id);
    let guard = metadata_by_model_id().lock().unwrap_or_else(|e| e.into_inner());
    guard.get(raw).or_else(|| guard.get(&raw.to_lowercase())).cloned()
}

/// `fetchKimchiCatalogRaw(token, endpoint, options)` asal via reqwest:
/// GET metadata URL, Bearer token, timeout 20s; error -> `None`
/// (asal throw dengan `.status`/`.retryable`; caller hanya log + null —
/// retryable hanya telemetri, tidak mengubah hasil).
async fn fetch_kimchi_catalog_raw(token: &str, endpoint: Option<&str>) -> Option<Vec<JsonValue>> {
    let url = build_kimchi_models_url(endpoint);
    let client = reqwest::Client::new();
    let resp = client
        .get(&url)
        .header("Accept", "application/json")
        .header("Authorization", format!("Bearer {token}"))
        .header("User-Agent", KIMCHI_USER_AGENT)
        .timeout(Duration::from_millis(FETCH_TIMEOUT_MS))
        .send()
        .await
        .ok()?;
    if !resp.status().is_success() {
        tracing::warn!(
            target: "KIMCHI_MODELS",
            "Kimchi models {}: {}",
            resp.status().as_u16(),
            resp.status()
        );
        return None;
    }
    let data: JsonValue = resp.json().await.ok()?;
    Some(
        data.get("models")
            .and_then(JsonValue::as_array)
            .cloned()
            .unwrap_or_default(),
    )
}

/// `resolveKimchiModels(credentials, options)` asal: token guard ->
/// cache hit (TTL 5m) -> fetch -> normalize -> remember + cache.
/// Fetch gagal / models kosong -> `None` (asal `return null`).
pub async fn resolve_kimchi_models(
    credentials: Option<&JsonValue>,
    options: &KimchiResolveOptions,
) -> Option<KimchiCatalog> {
    let token = read_token(credentials)?;
    let endpoint = credentials
        .and_then(|c| c.get("providerSpecificData"))
        .and_then(|d| d.get("kimchiEndpoint"))
        .and_then(JsonValue::as_str)
        .map(str::to_string)
        .or_else(|| options.endpoint.clone())
        .unwrap_or_else(|| KIMCHI_API.to_string());
    let key = cache_key(credentials, Some(&endpoint));
    let now = now_ms();
    if !options.force_refresh {
        let guard = catalog_cache().lock().unwrap_or_else(|e| e.into_inner());
        if let Some((expires_at, models, raw_models)) = guard.get(&key) {
            if *expires_at > now {
                return Some(KimchiCatalog {
                    expires_at: *expires_at,
                    models: models.clone(),
                    raw_models: raw_models.clone(),
                });
            }
        }
    }
    let raw_models = fetch_kimchi_catalog_raw(&token, Some(&endpoint)).await?;
    let models: Vec<JsonValue> = raw_models.iter().filter_map(normalize_kimchi_model).collect();
    if models.is_empty() {
        return None;
    }
    remember_models(&models);
    let entry = KimchiCatalog {
        expires_at: now_ms() + CACHE_TTL_MS,
        models: models.clone(),
        raw_models: raw_models.clone(),
    };
    catalog_cache()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .insert(key, (entry.expires_at, models, raw_models));
    Some(entry)
}

/// `clearKimchiCatalog()` asal.
pub fn clear_kimchi_catalog() {
    catalog_cache().lock().unwrap_or_else(|e| e.into_inner()).clear();
    metadata_by_model_id().lock().unwrap_or_else(|e| e.into_inner()).clear();
}

pub fn module_name() -> &'static str {
    "open-sse/services/kimchiModels.js"
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn url_and_endpoint_normalize() {
        assert_eq!(
            build_kimchi_models_url(None),
            "https://llm.kimchi.dev/v1/models/metadata?include_in_cli=true"
        );
        assert_eq!(
            build_kimchi_models_url(Some("https://x.dev///")),
            "https://x.dev/v1/models/metadata?include_in_cli=true"
        );
        assert_eq!(
            build_kimchi_models_url(Some("  ")),
            "https://llm.kimchi.dev/v1/models/metadata?include_in_cli=true"
        );
    }

    #[test]
    fn normalize_and_cache_lookup() {
        clear_kimchi_catalog();
        let m = normalize_kimchi_model(&json!({
            "slug": "claude-sonnet-4-5",
            "display_name": "Claude Sonnet 4.5",
            "provider": "anthropic",
            "input_modalities": ["text", "image", "audio"],
            "limits": { "context_window": 200000, "max_output_tokens": 64000 },
            "reasoning": true
        }))
        .expect("normalized");
        assert_eq!(m["id"], "claude-sonnet-4-5");
        assert_eq!(m["name"], "Claude Sonnet 4.5");
        assert_eq!(m["kind"], "imageToText");
        assert_eq!(m["capabilities"]["vision"], true);
        assert_eq!(m["capabilities"]["contextWindow"], 200000);
        assert_eq!(m["contextLength"], 200000);
        assert_eq!(m["maxOutputTokens"], 64000);
        assert_eq!(m["compat"]["cacheControlFormat"], "anthropic");
        assert_eq!(m["compat"]["supportsReasoningEffort"], false);
        // non-object / id kosong -> None; text-only -> llm
        assert!(normalize_kimchi_model(&json!("x")).is_none());
        assert!(normalize_kimchi_model(&json!({ "slug": " " })).is_none());
        let plain = normalize_kimchi_model(&json!({ "id": "gpt-x", "input_modalities": ["text"] })).unwrap();
        assert_eq!(plain["kind"], "llm");
        assert_eq!(plain["capabilities"]["vision"], false);

        remember_models(std::slice::from_ref(&m));
        assert!(get_cached_kimchi_model_metadata("acme/claude-sonnet-4-5").is_some());
        assert!(get_cached_kimchi_model_metadata("CLAUDE-SONNET-4-5").is_some());
        assert!(get_cached_kimchi_model_metadata("").is_none());
        assert!(get_cached_kimchi_model_metadata("nope").is_none());
        clear_kimchi_catalog();
        assert!(get_cached_kimchi_model_metadata("claude-sonnet-4-5").is_none());
    }

    #[tokio::test]
    async fn resolve_without_token_is_none() {
        assert!(resolve_kimchi_models(None, &KimchiResolveOptions::default()).await.is_none());
        assert!(resolve_kimchi_models(Some(&json!({})), &KimchiResolveOptions::default()).await.is_none());
    }
}
