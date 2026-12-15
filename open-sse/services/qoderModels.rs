//! Port 1:1 dari 9router `open-sse/services/qoderModels.js` (405 baris).
//!
//! Mapping nama: `isQoderPat -> is_qoder_pat`,
//! `resolveQoderCredentials -> resolve_qoder_credentials`,
//! `getQoderModelConfig -> get_qoder_model_config`,
//! `resolveQoderModels -> resolve_qoder_models`,
//! `routableQoderModels -> routable_qoder_models`,
//! `invalidateQoderCatalog -> invalidate_qoder_catalog`,
//! `clearQoderCatalog -> clear_qoder_catalog`.
//!
//! Perbedaan yang dipaksa bahasa:
//! - `proxyAwareFetch` -> `crate::open_sse_utils_proxy_fetch::proxy_aware_fetch`;
//!   `signal` (AbortSignal) tidak dibawa — timeout diterapkan di client
//!   fetch langsung untuk jalur non-proxy dan diabaikan pada jalur proxy
//!   (ponytail: client proxyFetch repo ini tidak membawa timeout per-call).
//! - `buildCosyHeaders` dibaca dari `crate::open_sse_shared_qoder_cosy`
//!   (sudah terport, mengembalikan `Result<Headers, String>`).
//! - Konstanta qoder dibaca dari `crate::open_sse_shared_qoder_constants`.
//! - Cache katalog (`catalogCache`) + PAT job cache dipertahankan dengan
//!   TTL asal. Coalescing in-flight (`inflight` Map<Promise>) tidak
//!   dimodelkan: pemanggil bersamaan saat miss dapat sama-sama fetch
//!   (hasil akhir sama) — ponytail: tambah Notify cell seperti
//!   `tokenRefresh/dedup.rs` bila perlu fan-out tunggal persis asal.
//! - `Date.parse(expires_at)` PAT (RFC3339) dipetakan ke
//!   `chrono::DateTime::parse_from_rfc3339` (crate sudah ada).
//! - Hasil katalog dikembalikan sebagai `serde_json::Value` dengan field
//!   `models`/`rawConfigs` (object urut, bukan `Map` JS) + `expiresAt`/
//!   `fetched` seperti entri cache asal; `get_qoder_model_config` membaca
//!   `rawConfigs` dari bentuk JSON itu.

#![allow(dead_code)]

use serde_json::{json, Map, Value as JsonValue};
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};
use std::time::{SystemTime, UNIX_EPOCH};

use crate::open_sse_executors::base::Headers;
use crate::open_sse_shared_qoder_constants::{
    qoder_inference_base as inference_base, qoder_job_token_exchange_url, qoder_region_of,
    qoder_static_model_configs, qoder_user_info_url, QODER_CLIENT_TYPE, QODER_IDE_VERSION,
};
use crate::open_sse_shared_qoder_cosy::{build_cosy_headers, CosyCredentials};

/// `FETCH_TIMEOUT_MS` asal.
const FETCH_TIMEOUT_MS: u64 = 15_000;
/// `CACHE_TTL_MS` asal (1 jam).
const CACHE_TTL_MS: u128 = 60 * 60 * 1000;
/// `PAT_PREFIX` asal.
const PAT_PREFIX: &str = "pt-";
/// `PAT_REFRESH_BUFFER_MS` asal (5 menit).
const PAT_REFRESH_BUFFER_MS: u128 = 5 * 60 * 1000;
/// `PAT_DEFAULT_TTL_MS` asal (24 jam).
const PAT_DEFAULT_TTL_MS: u128 = 24 * 60 * 60 * 1000;

fn pat_job_cache() -> &'static Mutex<HashMap<String, (String, String, u128)>> {
    static CACHE: OnceLock<Mutex<HashMap<String, (String, String, u128)>>> = OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(HashMap::new()))
}

fn catalog_cache() -> &'static Mutex<HashMap<String, JsonValue>> {
    static CACHE: OnceLock<Mutex<HashMap<String, JsonValue>>> = OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(HashMap::new()))
}

fn now_ms() -> u128 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0)
}

/// `isQoderPat(token)` asal.
pub fn is_qoder_pat(token: Option<&str>) -> bool {
    token.map(|t| t.starts_with(PAT_PREFIX)).unwrap_or(false)
}

fn psd_str<'a>(credentials: Option<&'a JsonValue>, key: &str) -> Option<&'a str> {
    credentials
        .and_then(|c| c.get("providerSpecificData"))
        .and_then(|d| d.get(key))
        .and_then(JsonValue::as_str)
}

fn cred_str<'a>(credentials: Option<&'a JsonValue>, key: &str) -> Option<&'a str> {
    credentials
        .and_then(|c| c.get(key))
        .and_then(JsonValue::as_str)
}

/// `cacheKey(credentials)` asal: sha256("qoder:{region}:{seed}").
fn cache_key(credentials: Option<&JsonValue>) -> String {
    let seed = psd_str(credentials, "userId")
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .or_else(|| cred_str(credentials, "refreshToken").map(str::to_string))
        .or_else(|| cred_str(credentials, "accessToken").map(str::to_string))
        .unwrap_or_else(|| "anonymous".to_string());
    let provider = cred_str(credentials, "provider");
    let region = qoder_region_of(provider);
    Sha256::digest(format!("qoder:{region}:{seed}").as_bytes())
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

/// `cosyCredsFromConnection(credentials)` asal.
fn cosy_creds_from_connection(credentials: Option<&JsonValue>) -> CosyCredentials {
    CosyCredentials {
        user_id: psd_str(credentials, "userId").unwrap_or("").to_string(),
        auth_token: cred_str(credentials, "accessToken").unwrap_or("").to_string(),
        name: cred_str(credentials, "displayName").unwrap_or("").to_string(),
        email: cred_str(credentials, "email").unwrap_or("").to_string(),
        machine_id: Some(psd_str(credentials, "machineId").unwrap_or("").to_string()),
    }
}

async fn proxy_fetch_json(
    url: &str,
    method: &str,
    headers: &Headers,
    body: Option<String>,
    proxy_options: Option<&JsonValue>,
) -> Result<reqwest::Response, String> {
    if proxy_options.is_none() {
        let client = reqwest::Client::builder()
            .timeout(std::time::Duration::from_millis(FETCH_TIMEOUT_MS))
            .build()
            .map_err(|e| e.to_string())?;
        let mut request = match method {
            "POST" => client.post(url),
            _ => client.get(url),
        };
        if let Ok(map) = headers.to_header_map() {
            request = request.headers(map);
        }
        if let Some(b) = body {
            request = request.body(b);
        }
        return request.send().await.map_err(|e| e.to_string());
    }
    let opts = crate::open_sse_utils_proxy_fetch::ProxyAwareFetchOptions {
        method: Some(method.to_string()),
        headers: headers.clone(),
        body: body.map(|b| b.into_bytes()),
        ..Default::default()
    };
    let resolved = proxy_options
        .map(|v| crate::open_sse_utils_proxy_fetch::ProxyOptions::from_json(Some(v)));
    crate::open_sse_utils_proxy_fetch::proxy_aware_fetch(url, &opts, resolved.as_ref()).await
}

/// `exchangeJobToken(pat, proxyOptions, signal, region)` asal.
async fn exchange_job_token(
    pat: &str,
    proxy_options: Option<&JsonValue>,
    region: &str,
) -> Result<(String, String, u128), String> {
    let mut headers = Headers::new();
    headers.set("Content-Type", "application/json");
    headers.set("Accept", "application/json");
    headers.set("User-Agent", "qodercli/1.0.0");
    headers.set("Cosy-Version", QODER_IDE_VERSION);
    headers.set("Cosy-ClientType", QODER_CLIENT_TYPE);
    let body = serde_json::to_string(&json!({ "personal_token": pat })).unwrap_or_default();
    let url = qoder_job_token_exchange_url(Some(region));
    let res = proxy_fetch_json(&url, "POST", &headers, Some(body), proxy_options).await?;
    if !res.status().is_success() {
        let status = res.status().as_u16();
        let text = res.text().await.unwrap_or_default();
        let snippet: String = text.chars().take(200).collect();
        return Err(format!(
            "qoder PAT exchange failed: {status} {snippet}"
        ));
    }
    let data: JsonValue = res.json().await.map_err(|e| e.to_string())?;
    let token = data
        .get("token")
        .and_then(JsonValue::as_str)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| "qoder PAT exchange returned no job token".to_string())?
        .to_string();
    let mut expires_at = now_ms() + PAT_DEFAULT_TTL_MS;
    if let Some(expires_str) = data.get("expires_at").and_then(JsonValue::as_str) {
        if let Ok(parsed) =
            chrono::DateTime::parse_from_rfc3339(expires_str)
        {
            expires_at = parsed.timestamp_millis().max(0) as u128;
        }
    } else if let Some(n) = data.get("expires_in").and_then(JsonValue::as_f64) {
        if n > 0.0 {
            expires_at = now_ms() + n as u128;
        }
    }
    let refresh = data
        .get("refresh_token")
        .and_then(JsonValue::as_str)
        .unwrap_or("")
        .to_string();
    Ok((token, refresh, expires_at))
}

/// `fetchUserIdForJobToken(jobToken, proxyOptions, signal, region)` asal.
async fn fetch_user_id_for_job_token(
    job_token: &str,
    proxy_options: Option<&JsonValue>,
    region: &str,
) -> String {
    let mut headers = Headers::new();
    headers.set("Authorization", &format!("Bearer {job_token}"));
    headers.set("Accept", "application/json");
    headers.set("User-Agent", "qodercli/1.0.0");
    let url = qoder_user_info_url(Some(region));
    let res = match proxy_fetch_json(&url, "GET", &headers, None, proxy_options).await {
        Ok(r) => r,
        Err(_) => return String::new(),
    };
    if !res.status().is_success() {
        return String::new();
    }
    let data: JsonValue = res.json().await.unwrap_or_else(|_| json!({}));
    for key in ["id", "userId", "user_id"] {
        if let Some(s) = data.get(key).and_then(JsonValue::as_str) {
            if !s.is_empty() {
                return s.to_string();
            }
        }
        if let Some(n) = data.get(key).and_then(JsonValue::as_i64) {
            return n.to_string();
        }
    }
    String::new()
}

/// `resolvePatCredential(pat, proxyOptions, signal, region)` asal.
async fn resolve_pat_credential(
    pat: &str,
    proxy_options: Option<&JsonValue>,
    region: &str,
) -> Result<(String, String, u128), String> {
    let cache_key = format!("{region}:{pat}");
    {
        let guard = pat_job_cache().lock().unwrap_or_else(|e| e.into_inner());
        if let Some((token, user_id, expires_at)) = guard.get(&cache_key) {
            if *expires_at > now_ms() + PAT_REFRESH_BUFFER_MS {
                return Ok((token.clone(), user_id.clone(), *expires_at));
            }
        }
    }
    let (job_token, _refresh, expires_at) =
        exchange_job_token(pat, proxy_options, region).await?;
    let user_id = fetch_user_id_for_job_token(&job_token, proxy_options, region).await;
    pat_job_cache()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .insert(cache_key, (job_token.clone(), user_id.clone(), expires_at));
    Ok((job_token, user_id, expires_at))
}

/// `resolveQoderCredentials(credentials, proxyOptions, signal, region)` asal.
pub async fn resolve_qoder_credentials(
    credentials: Option<&JsonValue>,
    proxy_options: Option<&JsonValue>,
    region: Option<&str>,
) -> Result<Option<JsonValue>, String> {
    let raw = cred_str(credentials, "apiKey")
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .or_else(|| cred_str(credentials, "accessToken").map(str::to_string));
    let Some(raw_token) = raw else {
        return Ok(credentials.cloned());
    };
    if !is_qoder_pat(Some(&raw_token)) {
        return Ok(credentials.cloned());
    }
    let eff_region = region
        .map(str::to_string)
        .unwrap_or_else(|| qoder_region_of(cred_str(credentials, "provider")).to_string());
    let (job_token, user_id, _expires_at) =
        resolve_pat_credential(&raw_token, proxy_options, &eff_region).await?;
    let mut next = credentials.cloned().unwrap_or(JsonValue::Null);
    if let Some(obj) = next.as_object_mut() {
        obj.insert("accessToken".to_string(), json!(job_token));
        obj.remove("apiKey");
        let mut psd = Map::new();
        psd.insert("authMethod".to_string(), json!("pat"));
        if let Some(existing) = credentials
            .and_then(|c| c.get("providerSpecificData"))
            .and_then(JsonValue::as_object)
        {
            for (k, v) in existing {
                psd.insert(k.clone(), v.clone());
            }
        }
        let final_user_id = if !user_id.is_empty() {
            user_id
        } else {
            psd_str(credentials, "userId").unwrap_or("").to_string()
        };
        psd.insert("userId".to_string(), json!(final_user_id));
        psd.insert(
            "machineId".to_string(),
            json!(psd_str(credentials, "machineId").unwrap_or("")),
        );
        obj.insert("providerSpecificData".to_string(), JsonValue::Object(psd));
    }
    Ok(Some(next))
}

/// `fetchQoderCatalogRaw(credentials, signal, proxyOptions, region)` asal.
/// Mengembalikan `{models, rawConfigs}` atau `None` (asal `null`).
async fn fetch_qoder_catalog_raw(
    credentials: Option<&JsonValue>,
    proxy_options: Option<&JsonValue>,
    region: &str,
) -> Option<JsonValue> {
    let creds = cosy_creds_from_connection(credentials);
    if creds.user_id.is_empty() || creds.auth_token.is_empty() {
        return None;
    }
    let base = inference_base(credentials, Some(region));
    let model_list_url = format!("{base}/algo/api/v2/model/list");
    let cosy = build_cosy_headers(b"", &model_list_url, &creds, None).ok()?;
    let mut headers = Headers::new();
    headers.set("Accept", "application/json");
    headers.set("Accept-Encoding", "identity");
    headers.assign(&cosy);
    let res = proxy_fetch_json(&model_list_url, "GET", &headers, None, proxy_options)
        .await
        .ok()?;
    if !res.status().is_success() {
        return None;
    }
    let body: JsonValue = res.json().await.ok()?;
    let chat = body.get("chat")?.as_array()?;
    let mut models: Vec<JsonValue> = Vec::new();
    let mut raw_configs = Map::new();
    for entry in chat {
        if !entry.is_object() {
            continue;
        }
        let Some(key) = entry.get("key").and_then(JsonValue::as_str) else {
            continue;
        };
        if key.is_empty() {
            continue;
        }
        raw_configs.insert(key.to_string(), entry.clone());
        let display = entry
            .get("display_name")
            .and_then(JsonValue::as_str)
            .filter(|s| !s.is_empty())
            .unwrap_or(key);
        let ctx = entry
            .get("max_input_tokens")
            .and_then(JsonValue::as_f64)
            .filter(|n| *n != 0.0)
            .unwrap_or(131_072.0);
        let is_vl = entry.get("is_vl").and_then(JsonValue::as_bool).unwrap_or(false);
        let is_reasoning = entry
            .get("is_reasoning")
            .and_then(JsonValue::as_bool)
            .unwrap_or(false);
        let max_out = entry
            .get("max_output_tokens")
            .and_then(JsonValue::as_f64)
            .unwrap_or(0.0);
        models.push(json!({
            "id": key,
            "name": display,
            "contextLength": ctx,
            "isVL": is_vl,
            "isReasoning": is_reasoning,
            "maxOutputTokens": max_out,
            "description": entry.get("description").and_then(JsonValue::as_str).unwrap_or(""),
        }));
    }
    Some(json!({ "models": models, "rawConfigs": JsonValue::Object(raw_configs) }))
}

/// `resolveQoderModels(credentials, options)` asal (cache 1 jam).
/// `region` override = `options.region`, `force_refresh` = forceRefresh.
pub async fn resolve_qoder_models(
    credentials: Option<&JsonValue>,
    proxy_options: Option<&JsonValue>,
    region_override: Option<&str>,
    force_refresh: bool,
) -> Option<JsonValue> {
    let region = region_override
        .map(str::to_string)
        .unwrap_or_else(|| qoder_region_of(cred_str(credentials, "provider")).to_string());
    let resolved = match resolve_qoder_credentials(credentials, proxy_options, Some(&region)).await {
        Ok(r) => r,
        Err(e) => {
            tracing::warn!(target: "QODER", "PAT exchange failed: {e}");
            return None;
        }
    };
    let resolved = resolved?;
    let has_token = resolved
        .get("accessToken")
        .and_then(JsonValue::as_str)
        .map(|s| !s.is_empty())
        .unwrap_or(false);
    let has_user = resolved
        .get("providerSpecificData")
        .and_then(|d| d.get("userId"))
        .and_then(JsonValue::as_str)
        .map(|s| !s.is_empty())
        .unwrap_or(false);
    if !has_token || !has_user {
        return None;
    }
    let mut resolved = resolved;
    if resolved.get("provider").and_then(JsonValue::as_str).map(|s| s.is_empty()).unwrap_or(true) {
        if let Some(obj) = resolved.as_object_mut() {
            obj.insert(
                "provider".to_string(),
                json!(if region == "cn" { "qoder-cn" } else { "qoder" }),
            );
        }
    }
    let key = cache_key(Some(&resolved));
    let now = now_ms();
    if !force_refresh {
        let guard = catalog_cache().lock().unwrap_or_else(|e| e.into_inner());
        if let Some(entry) = guard.get(&key) {
            if entry.get("expiresAt").and_then(JsonValue::as_u64).map(|v| v as u128).unwrap_or(0) > now {
                return Some(entry.clone());
            }
        }
    }
    let fetched = fetch_qoder_catalog_raw(Some(&resolved), proxy_options, &region).await?;
    let entry = json!({
        "expiresAt": now_ms() + CACHE_TTL_MS,
        "models": fetched.get("models").cloned().unwrap_or(json!([])),
        "rawConfigs": fetched.get("rawConfigs").cloned().unwrap_or(json!({})),
        "fetched": true,
    });
    catalog_cache()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .insert(key, entry.clone());
    Some(entry)
}

/// `getQoderModelConfig(credentials, modelKey, options)` asal.
pub async fn get_qoder_model_config(
    credentials: Option<&JsonValue>,
    model_key: &str,
    proxy_options: Option<&JsonValue>,
    region_override: Option<&str>,
    force_refresh: bool,
) -> Option<JsonValue> {
    let cached = resolve_qoder_models(credentials, proxy_options, region_override, force_refresh).await?;
    let mut config = cached
        .get("rawConfigs")
        .and_then(|rc| rc.get(model_key))
        .cloned()?;
    if let Some(obj) = config.as_object_mut() {
        obj.insert("key".to_string(), json!(model_key));
    }
    Some(config)
}

/// `routableQoderModels(catalog)` asal.
pub fn routable_qoder_models(catalog: Option<&JsonValue>) -> Vec<JsonValue> {
    let Some(catalog) = catalog else {
        return Vec::new();
    };
    let mut out: Vec<JsonValue> = Vec::new();
    let mut seen: Vec<String> = Vec::new();
    let mut catalog_keys: Vec<String> = Vec::new();
    if let Some(models) = catalog.get("models").and_then(JsonValue::as_array) {
        for m in models {
            if let Some(id) = m.get("id").and_then(JsonValue::as_str) {
                catalog_keys.push(id.to_string());
            }
        }
    }
    if let Some(rc) = catalog.get("rawConfigs").and_then(JsonValue::as_object) {
        for k in rc.keys() {
            catalog_keys.push(k.clone());
        }
    }
    for (key, cfg) in qoder_static_model_configs() {
        if key.is_empty() || seen.iter().any(|s| s == key) || catalog_keys.iter().any(|s| s == key) {
            continue;
        }
        seen.push(key.to_string());
        let name = cfg
            .get("display_name")
            .and_then(JsonValue::as_str)
            .filter(|s| !s.is_empty())
            .unwrap_or(key);
        out.push(json!({ "id": key, "name": name, "hidden": false }));
    }
    if let Some(models) = catalog.get("models").and_then(JsonValue::as_array) {
        for m in models {
            let Some(id) = m.get("id").and_then(JsonValue::as_str) else {
                continue;
            };
            if id.is_empty() || seen.iter().any(|s| s == id) {
                continue;
            }
            seen.push(id.to_string());
            let name = m
                .get("name")
                .and_then(JsonValue::as_str)
                .filter(|s| !s.is_empty())
                .unwrap_or(id);
            out.push(json!({ "id": id, "name": name, "hidden": false }));
        }
    }
    if let Some(rc) = catalog.get("rawConfigs").and_then(JsonValue::as_object) {
        for (key, cfg) in rc {
            if key.is_empty() || seen.iter().any(|s| s == key) {
                continue;
            }
            seen.push(key.clone());
            let name = cfg
                .get("display_name")
                .and_then(JsonValue::as_str)
                .filter(|s| !s.is_empty())
                .unwrap_or(key.as_str());
            out.push(json!({ "id": key, "name": name, "hidden": true }));
        }
    }
    out
}

/// `invalidateQoderCatalog(credentials)` asal.
pub fn invalidate_qoder_catalog(credentials: Option<&JsonValue>) {
    if credentials.is_none() {
        return;
    }
    catalog_cache()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .remove(&cache_key(credentials));
}

/// `clearQoderCatalog()` asal.
pub fn clear_qoder_catalog() {
    catalog_cache().lock().unwrap_or_else(|e| e.into_inner()).clear();
}

pub fn module_name() -> &'static str {
    "open-sse/services/qoderModels.js"
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pat_detection() {
        assert!(is_qoder_pat(Some("pt-abc")));
        assert!(!is_qoder_pat(Some("jt-abc")));
        assert!(!is_qoder_pat(None));
    }

    #[test]
    fn routable_static_first_then_catalog_then_raw() {
        let catalog = json!({
            "models": [
                {"id": "smodel", "name": "Catalog Sonus"},
                {"id": "m1", "name": "M1"}
            ],
            "rawConfigs": {
                "m1": {"display_name": "M1 raw"},
                "hidden1": {"display_name": "Hidden One"}
            }
        });
        let out = routable_qoder_models(Some(&catalog));
        // smodel/cmodel static skipped (catalog has smodel key) -> cmodel first,
        // then catalog models, then raw hidden entries.
        assert_eq!(out[0]["id"], "cmodel");
        assert_eq!(out[0]["hidden"], false);
        assert!(out.iter().any(|m| m["id"] == "smodel" && m["name"] == "Catalog Sonus"));
        let hidden = out.iter().find(|m| m["id"] == "hidden1").expect("hidden1");
        assert_eq!(hidden["hidden"], true);
        assert_eq!(hidden["name"], "Hidden One");
        assert!(routable_qoder_models(None).is_empty());
    }

    #[test]
    fn routable_empty_catalog_gets_static() {
        let catalog = json!({"models": [], "rawConfigs": {}});
        let out = routable_qoder_models(Some(&catalog));
        assert_eq!(out.len(), 2);
        assert_eq!(out[0]["id"], "smodel");
        assert_eq!(out[1]["id"], "cmodel");
    }
}
