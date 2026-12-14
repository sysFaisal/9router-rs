//! Port 1:1 dari 9router `open-sse/services/kiroModels.js` (324 baris).
//!
//! Mapping nama: `resolveKiroModels -> resolve_kiro_models`,
//! `invalidateKiroModelCache -> invalidate_kiro_model_cache`,
//! `clearKiroModelCache -> clear_kiro_model_cache`.
//!
//! Perbedaan yang dipaksa bahasa:
//! - `buildKiroIdentityHeaders` dibaca dari
//!   `crate::open_sse_shared_kiro_identity` (sudah terport).
//! - `refreshKiroToken` dibaca dari
//!   `crate::open_sse_services_token_refresh_providers` (scope ini, inti
//!   token refresh) dengan signature alternatif di bawah:
//!   `refresh_token, provider_specific_data, proxy_options` — JS asal
//!   `(refreshToken, providerSpecificData, log, proxyOptions)`; `log`
//!   dipetakan ke tracing target `TOKEN_REFRESH` di modul providers.
//! - Callback `onCredentialsRefreshed` tidak dibawa (token hasil refresh
//!   tetap dipakai untuk retry katalog di sini, persis asal; persistensi
//!   ke store adalah tanggung jawab pemanggil Rust — ponytail: tambah
//!   callback bila pemanggil pertama butuh persistensi otomatis).
//! - Timeout 30s asal (`AbortController` + `signal` luar) dipetakan ke
//!   timeout client reqwest. `credentials` dimutasi asal
//!   (`credentials.accessToken = ...`) tidak dibawa (Value immutable di
//!   sini); retry memakai credentials hasil gabungan (`next`) persis.

#![allow(dead_code)]

use serde_json::{json, Value as JsonValue};
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};
use std::time::{SystemTime, UNIX_EPOCH};

/// `DEFAULT_REGION` asal.
const DEFAULT_REGION: &str = "us-east-1";
/// `FETCH_TIMEOUT_MS` asal.
const FETCH_TIMEOUT_MS: u64 = 30_000;
/// `CACHE_TTL_MS` asal.
const CACHE_TTL_MS: u128 = 5 * 60 * 1000;

fn catalog_cache() -> &'static Mutex<HashMap<String, (u128, JsonValue, JsonValue)>> {
    static CACHE: OnceLock<Mutex<HashMap<String, (u128, JsonValue, JsonValue)>>> = OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(HashMap::new()))
}

fn now_ms() -> u128 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0)
}

/// `stripSyntheticSuffixes(id)` asal.
fn strip_synthetic_suffixes(id: &str) -> &str {
    let mut out = id;
    if let Some(rest) = out.strip_suffix("-agentic") {
        out = rest;
    }
    if let Some(rest) = out.strip_suffix("-thinking") {
        out = rest;
    }
    out
}

/// `regionFromProfileArn(profileArn)` asal.
fn region_from_profile_arn(profile_arn: Option<&str>) -> &str {
    let Some(arn) = profile_arn.filter(|s| !s.is_empty()) else {
        return DEFAULT_REGION;
    };
    let parts: Vec<&str> = arn.split(':').collect();
    if parts.len() >= 4 && !parts[3].is_empty() {
        parts[3]
    } else {
        DEFAULT_REGION
    }
}

/// `formatDisplayName(modelName, modelId, rateMultiplier)` asal.
fn format_display_name(model_name: Option<&str>, model_id: &str, rate_multiplier: Option<&JsonValue>) -> String {
    let base_raw = model_name
        .filter(|s| !s.is_empty())
        .unwrap_or(if model_id.is_empty() { "Kiro" } else { model_id });
    let base = base_raw.trim();
    let rate = js_number(rate_multiplier);
    if !rate.is_finite() || (rate - 1.0).abs() < 1e-9 || rate <= 0.0 {
        return format!("Kiro {base}");
    }
    let rate_str = format!("{rate:.1}").replace(',', ".");
    format!("Kiro {base} ({rate_str}x credit)")
}

/// `Number(x)` JS untuk field numerik (string numerik ikut).
fn js_number(v: Option<&JsonValue>) -> f64 {
    match v {
        Some(JsonValue::Number(n)) => n.as_f64().unwrap_or(f64::NAN),
        Some(JsonValue::String(s)) => s.trim().parse::<f64>().unwrap_or(f64::NAN),
        Some(JsonValue::Bool(b)) => {
            if *b {
                1.0
            } else {
                0.0
            }
        }
        _ => f64::NAN,
    }
}

/// `buildVariants(upstream, displayName)` asal.
fn build_variants(upstream: &str, display_name: &str) -> Vec<JsonValue> {
    let safe = strip_synthetic_suffixes(upstream);
    let display = if display_name.is_empty() {
        format!("Kiro {safe}")
    } else {
        display_name.to_string()
    };
    let is_auto = safe == "auto";
    let mut variants = vec![
        json!({
            "id": safe,
            "name": display,
            "capabilities": { "thinking": false, "agentic": false }
        }),
        json!({
            "id": format!("{safe}-thinking"),
            "name": format!("{display} (Thinking)"),
            "capabilities": { "thinking": true, "agentic": false }
        }),
    ];
    if !is_auto {
        variants.push(json!({
            "id": format!("{safe}-agentic"),
            "name": format!("{display} (Agentic)"),
            "capabilities": { "thinking": false, "agentic": true }
        }));
        variants.push(json!({
            "id": format!("{safe}-thinking-agentic"),
            "name": format!("{display} (Thinking + Agentic)"),
            "capabilities": { "thinking": true, "agentic": true }
        }));
    }
    variants
}

/// `buildKiroFingerprintHeaders(credentials)` asal.
fn build_kiro_fingerprint_headers(credentials: Option<&JsonValue>) -> HashMap<String, String> {
    let mut headers =
        crate::open_sse_shared_kiro_identity::build_kiro_identity_headers(credentials, Some("runtime"));
    headers.insert("x-amzn-kiro-agent-mode".to_string(), "vibe".to_string());
    headers.insert(
        "x-amzn-codewhisperer-optout".to_string(),
        "true".to_string(),
    );
    headers.insert(
        "amz-sdk-request".to_string(),
        "attempt=1; max=1".to_string(),
    );
    headers.insert(
        "amz-sdk-invocation-id".to_string(),
        uuid::Uuid::new_v4().to_string(),
    );
    headers.insert("Accept".to_string(), "application/json".to_string());
    headers
}

/// `cacheKey(credentials)` asal: sha256("kiro:{seed}").
fn cache_key(credentials: Option<&JsonValue>) -> String {
    let psd_str = |k: &str| {
        credentials
            .and_then(|c| c.get("providerSpecificData"))
            .and_then(|d| d.get(k))
            .and_then(JsonValue::as_str)
            .filter(|s| !s.is_empty())
            .map(str::to_string)
    };
    let seed = psd_str("profileArn")
        .or_else(|| psd_str("clientId"))
        .or_else(|| {
            credentials
                .and_then(|c| c.get("refreshToken"))
                .and_then(JsonValue::as_str)
                .filter(|s| !s.is_empty())
                .map(str::to_string)
        })
        .or_else(|| {
            credentials
                .and_then(|c| c.get("accessToken"))
                .and_then(JsonValue::as_str)
                .filter(|s| !s.is_empty())
                .map(str::to_string)
        })
        .unwrap_or_else(|| "anonymous".to_string());
    Sha256::digest(format!("kiro:{seed}").as_bytes())
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

/// `fetchKiroCatalogRaw(credentials, signal)` asal (tanpa signal luar).
async fn fetch_kiro_catalog_raw(
    credentials: Option<&JsonValue>,
) -> Result<Vec<JsonValue>, (String, u16, String)> {
    let psd = credentials.and_then(|c| c.get("providerSpecificData"));
    let profile_arn = psd
        .and_then(|d| d.get("profileArn"))
        .and_then(JsonValue::as_str)
        .unwrap_or("");
    let region = region_from_profile_arn(Some(profile_arn));
    let auth_method = psd
        .and_then(|d| d.get("authMethod"))
        .and_then(JsonValue::as_str)
        .unwrap_or("");
    let is_api_key = auth_method == "api_key";
    let is_external_idp = auth_method == "external_idp";
    let mut params: Vec<(String, String)> = vec![("origin".to_string(), "AI_EDITOR".to_string())];
    if !profile_arn.is_empty() && !is_api_key {
        params.push(("profileArn".to_string(), profile_arn.to_string()));
    }
    let query = params
        .iter()
        .map(|(k, v)| format!("{}={}", form_encode(k), form_encode(v)))
        .collect::<Vec<_>>()
        .join("&");
    let url = format!("https://q.{region}.amazonaws.com/ListAvailableModels?{query}");
    let access_token = credentials
        .and_then(|c| c.get("accessToken"))
        .and_then(JsonValue::as_str)
        .unwrap_or("");
    let mut headers = build_kiro_fingerprint_headers(credentials);
    headers.insert(
        "Authorization".to_string(),
        format!("Bearer {access_token}"),
    );
    if is_api_key {
        headers.insert("TokenType".to_string(), "API_KEY".to_string());
    } else if is_external_idp {
        headers.insert("TokenType".to_string(), "EXTERNAL_IDP".to_string());
    }
    let client = reqwest::Client::builder()
        .timeout(std::time::Duration::from_millis(FETCH_TIMEOUT_MS))
        .build()
        .map_err(|e| (e.to_string(), 0, String::new()))?;
    let response = client
        .get(&url)
        .headers({
            let mut map = reqwest::header::HeaderMap::new();
            for (k, v) in &headers {
                if let (Ok(name), Ok(val)) = (
                    reqwest::header::HeaderName::from_bytes(k.as_bytes()),
                    reqwest::header::HeaderValue::from_str(v),
                ) {
                    map.append(name, val);
                }
            }
            map
        })
        .send()
        .await
        .map_err(|e| (e.to_string(), 0, String::new()))?;
    let status = response.status().as_u16();
    if !(200..300).contains(&status) {
        let text = response.text().await.unwrap_or_default();
        let status_text = reqwest::StatusCode::from_u16(status)
            .map(|s| s.canonical_reason().unwrap_or(""))
            .unwrap_or("");
        let detail = if text.is_empty() {
            status_text.to_string()
        } else {
            text.clone()
        };
        return Err((
            format!("Kiro ListAvailableModels {status}: {detail}"),
            status,
            text,
        ));
    }
    let data: JsonValue = response
        .json()
        .await
        .map_err(|e| (e.to_string(), 0, String::new()))?;
    Ok(data
        .get("models")
        .and_then(JsonValue::as_array)
        .cloned()
        .unwrap_or_default())
}

fn form_encode(s: &str) -> String {
    let mut out = String::new();
    for b in s.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(b as char)
            }
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

/// `resolveKiroModels(credentials, options)` asal.
/// Mengembalikan `{models, rawModels}` atau `None` (asal `null`).
pub async fn resolve_kiro_models(
    credentials: Option<&JsonValue>,
    force_refresh: bool,
    proxy_options: Option<&JsonValue>,
) -> Option<JsonValue> {
    let access = credentials
        .and_then(|c| c.get("accessToken"))
        .and_then(JsonValue::as_str)
        .unwrap_or("");
    if credentials.is_none() || access.is_empty() {
        tracing::debug!(target: "KIRO_MODELS", "No accessToken; skipping live fetch");
        return None;
    }
    let key = cache_key(credentials);
    let now = now_ms();
    if !force_refresh {
        let guard = catalog_cache().lock().unwrap_or_else(|e| e.into_inner());
        if let Some((expires_at, models, raw_models)) = guard.get(&key) {
            if *expires_at > now {
                return Some(json!({ "models": models, "rawModels": raw_models }));
            }
        }
    }
    let raw = match fetch_kiro_catalog_raw(credentials).await {
        Ok(r) => r,
        Err((msg, status, _body)) => {
            if status == 401 {
                let refresh_token = credentials
                    .and_then(|c| c.get("refreshToken"))
                    .and_then(JsonValue::as_str)
                    .filter(|s| !s.is_empty())
                    .map(str::to_string);
                if refresh_token.is_none() {
                    tracing::warn!(target: "KIRO_MODELS", "ListAvailableModels failed: {msg}");
                    return None;
                }
                tracing::info!(target: "KIRO_MODELS", "Got 401 from Kiro; refreshing token");
                let psd = credentials
                    .and_then(|c| c.get("providerSpecificData"))
                    .cloned();
                let refreshed = crate::open_sse_services_token_refresh_providers::refresh_kiro_token(
                    &refresh_token.unwrap(),
                    psd.as_ref(),
                    proxy_options,
                )
                .await;
                let refreshed = match refreshed {
                    Some(r) if r
                        .get("accessToken")
                        .and_then(JsonValue::as_str)
                        .map(|s| !s.is_empty())
                        .unwrap_or(false) =>
                    {
                        r
                    }
                    _ => {
                        tracing::warn!(target: "KIRO_MODELS", "Token refresh did not return accessToken");
                        return None;
                    }
                };
                // next = {...credentials, ...refreshed}
                let mut next = credentials.cloned().unwrap_or(JsonValue::Null);
                if let (Some(dst), Some(src)) = (next.as_object_mut(), refreshed.as_object()) {
                    for (k, v) in src {
                        dst.insert(k.clone(), v.clone());
                    }
                }
                match fetch_kiro_catalog_raw(Some(&next)).await {
                    Ok(r) => r,
                    Err((msg2, _, _)) => {
                        tracing::warn!(target: "KIRO_MODELS", "Retry after refresh failed: {msg2}");
                        return None;
                    }
                }
            } else {
                tracing::warn!(target: "KIRO_MODELS", "ListAvailableModels failed: {msg}");
                return None;
            }
        }
    };

    let mut expanded: Vec<JsonValue> = Vec::new();
    for m in &raw {
        if !m.is_object() {
            continue;
        }
        let upstream = m
            .get("modelId")
            .and_then(JsonValue::as_str)
            .filter(|s| !s.is_empty())
            .or_else(|| m.get("id").and_then(JsonValue::as_str).filter(|s| !s.is_empty()));
        let Some(upstream_id) = upstream else {
            continue;
        };
        let display = format_display_name(
            m.get("modelName").and_then(JsonValue::as_str),
            upstream_id,
            m.get("rateMultiplier"),
        );
        let ctx_num = js_number(
            m.get("tokenLimits")
                .and_then(|t| t.get("maxInputTokens")),
        );
        let ctx = if ctx_num.is_finite() && ctx_num != 0.0 {
            ctx_num
        } else {
            200_000.0
        };
        let rate = js_number(m.get("rateMultiplier"));
        let rate_value = if rate.is_finite() { rate } else { 1.0 };
        for v in build_variants(upstream_id, &display) {
            let mut obj = v.as_object().cloned().unwrap_or_default();
            obj.insert("contextLength".to_string(), json!(ctx));
            obj.insert("rateMultiplier".to_string(), json!(rate_value));
            obj.insert("upstreamModelId".to_string(), json!(upstream_id));
            let description = m
                .get("description")
                .and_then(JsonValue::as_str)
                .unwrap_or("");
            obj.insert("description".to_string(), json!(description));
            expanded.push(JsonValue::Object(obj));
        }
    }

    let raw_json = JsonValue::Array(raw.clone());
    catalog_cache()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .insert(key, (now + CACHE_TTL_MS, JsonValue::Array(expanded.clone()), raw_json.clone()));
    Some(json!({ "models": expanded, "rawModels": raw_json }))
}

/// `invalidateKiroModelCache(credentials)` asal.
pub fn invalidate_kiro_model_cache(credentials: Option<&JsonValue>) {
    if credentials.is_none() {
        return;
    }
    catalog_cache()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .remove(&cache_key(credentials));
}

/// `clearKiroModelCache()` asal.
pub fn clear_kiro_model_cache() {
    catalog_cache().lock().unwrap_or_else(|e| e.into_inner()).clear();
}

pub fn module_name() -> &'static str {
    "open-sse/services/kiroModels.js"
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strip_suffixes_order() {
        assert_eq!(strip_synthetic_suffixes("m-thinking-agentic"), "m");
        assert_eq!(strip_synthetic_suffixes("m-agentic"), "m");
        assert_eq!(strip_synthetic_suffixes("m-thinking"), "m");
        assert_eq!(strip_synthetic_suffixes("m"), "m");
    }

    #[test]
    fn region_from_arn() {
        assert_eq!(
            region_from_profile_arn(Some("arn:aws:codewhisperer:eu-west-1:123:profile/X")),
            "eu-west-1"
        );
        assert_eq!(region_from_profile_arn(None), "us-east-1");
        assert_eq!(region_from_profile_arn(Some("bad")), "us-east-1");
    }

    #[test]
    fn build_variants_auto_skips_agentic() {
        let auto = build_variants("auto", "Kiro auto");
        assert_eq!(auto.len(), 2);
        let normal = build_variants("claude-x", "Kiro claude-x");
        assert_eq!(normal.len(), 4);
        assert_eq!(normal[3]["id"], "claude-x-thinking-agentic");
        assert_eq!(normal[3]["capabilities"]["thinking"], true);
    }

    #[test]
    fn display_name_rate() {
        assert_eq!(format_display_name(Some("Opus"), "opus-1", None), "Kiro Opus");
        assert_eq!(
            format_display_name(Some("Opus"), "opus-1", Some(&json!(1.0))),
            "Kiro Opus"
        );
        assert_eq!(
            format_display_name(Some("Opus"), "opus-1", Some(&json!(2.5))),
            "Kiro Opus (2.5x credit)"
        );
    }
}
