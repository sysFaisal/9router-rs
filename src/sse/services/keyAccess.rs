//! Port dari 9router `src/sse/services/keyAccess.js` — per-key access control
//! untuk endpoint `/v1/*`: limit (expired -> 401 `key_expired`, over-limit ->
//! 429 `quota_exceeded`, keduanya dengan `x-should-retry: false`) dan allow-list
//! restricted (combo/model/provider, exact case-insensitive pada identitas
//! ter-resolve).
//!
//! JS name mapping: extractClientApiKey -> extract_client_api_key,
//! checkKeyLimits -> check_key_limits, getKeyAccessContext ->
//! get_key_access_context, enforceKeyAccess -> enforce_key_access,
//! enforceKeyAccessResolved -> enforce_key_access_resolved,
//! enforceKeyAccessProvider -> enforce_key_access_provider,
//! filterAdapterModels -> filter_adapter_models,
//! filterModelsListForKey -> filter_models_list_for_key,
//! keyAccessDeniedResponse -> key_access_denied_response.
//!
//! Return type `Option<Response>` di JS menjadi `Option<DeniedResponse>`
//! (status + headers + body JSON) — pola repo (`open_sse_utils_error`), supaya
//! handler owner bisa mengubahnya ke `axum::Response`.
//!
//! Seam DB: JS memakai `getApiKeyByKey` / `getApiKeyPeriodUsage` / `getCombos`;
//! di sini `&DbPool` ditambahkan ke signature (pola `chat.rs`/`auth.rs`).
//!
//! Helper limit/expiry kini di modul upstream-nya
//! (`stub_shared_utils_keyLimits`: `is_key_expired`/`key_limit_status`/
//! `format_limit_amount`) dan konstanta di
//! `stub_shared_constants_keyAccess`; fungsi di bawah adalah re-export tipis
//! agar pemanggil lama tidak berubah. `check_key_limits` tetap di sini
//! (asalnya memang di file ini pada master upstream).

#![allow(dead_code)]

use anyhow::Result;
use axum::http::HeaderMap;
use serde_json::{json, Map, Value};

use crate::db::driver::DbPool;
use crate::db::repos::{apiKeysRepo, combosRepo};
use crate::sse_services::auth::resolve_provider_id;
use crate::sse_services::model::{get_combo_models, get_model_info};

/// Padanan `Response` deny asal (status + headers + body JSON).
#[derive(Debug, Clone)]
pub struct DeniedResponse {
    pub status: u16,
    pub headers: Vec<(String, String)>,
    pub body: Value,
}

impl DeniedResponse {
    pub fn to_axum(&self) -> axum::response::Response {
        use axum::response::IntoResponse;
        let mut resp = (
            axum::http::StatusCode::from_u16(self.status).unwrap_or(axum::http::StatusCode::BAD_GATEWAY),
            axum::Json(self.body.clone()),
        )
            .into_response();
        for (k, v) in &self.headers {
            if let (Ok(name), Ok(val)) = (
                axum::http::HeaderName::from_bytes(k.as_bytes()),
                axum::http::HeaderValue::from_str(v),
            ) {
                resp.headers_mut().insert(name, val);
            }
        }
        resp
    }
}

/// Re-export konstanta `shared/constants/keyAccess.js` asal — kini
/// didefinisikan di `stub_shared_constants_keyAccess` (satu sumber).
pub use crate::stub_shared_constants_keyAccess::{
    key_access_denied_message, KEY_ACCESS_COMBO_OWNER, KEY_ACCESS_PROVIDER_AS_MODEL_KINDS,
};

fn lower(s: &str) -> String {
    s.to_lowercase()
}

fn canonical_model(provider: &str, model: &str) -> String {
    lower(&format!("{provider}/{model}"))
}

/// `extractClientApiKey(request)` asal: Bearer -> x-api-key -> x-goog-api-key ->
/// `?key=`. Di sini `query_key` = nilai query `key` yang sudah diparse pemanggil
/// (axum route) — `None` bila tidak ada / tidak bisa diparse.
pub fn extract_client_api_key(headers: &HeaderMap, query_key: Option<&str>) -> Option<String> {
    if let Some(auth) = headers.get("Authorization").and_then(|v| v.to_str().ok()) {
        if let Some(key) = auth.strip_prefix("Bearer ") {
            return Some(key.to_string());
        }
    }
    if let Some(k) = headers.get("x-api-key").and_then(|v| v.to_str().ok()) {
        if !k.is_empty() {
            return Some(k.to_string());
        }
    }
    if let Some(k) = headers.get("x-goog-api-key").and_then(|v| v.to_str().ok()) {
        if !k.is_empty() {
            return Some(k.to_string());
        }
    }
    query_key.filter(|s| !s.is_empty()).map(str::to_string)
}

// --- keyLimits.js (modul upstream `stub_shared_utils_keyLimits`) ----------
//
// `limit_period_end_ms`/`key_limit_status`(lokal)/format manual lama kini
// digantikan pemanggilan modul upstream; `key_limit_response` dan
// `check_key_limits` tetap di sini persis asal master
// (`src/sse/services/keyAccess.js` menempatkannya di file ini).

fn now_ms() -> i64 {
    use chrono::TimeZone;
    // Kompatibilitas internal: batas periode dihitung dari komponen
    // kalender lokal (JS `new Date()` server-local), bukan UTC saja.
    chrono::Utc::now().timestamp_millis()
}

fn parse_iso_ms(s: &str) -> Option<i64> {
    chrono::DateTime::parse_from_rfc3339(s).ok().map(|d| d.timestamp_millis())
}

/// `isKeyExpired(key, now)` asal — kini di `stub_shared_utils_keyLimits`.
pub use crate::stub_shared_utils_keyLimits::{format_limit_amount, is_key_expired};

/// `limitPeriodBounds(reset, now)` asal — akhir periode dalam ms epoch.
/// Komponen kalender diambil dari waktu lokal (persis JS server-local).
fn limit_period_end_ms(reset: &str, now_ms: i64) -> Option<i64> {
    use chrono::TimeZone;
    // `now_ms` adalah instant epoch; komponen kalender harus diambil di zona
    // lokal server, bukan UTC (JS `new Date()` server-local).
    let local_now = chrono::DateTime::from_timestamp_millis(now_ms)?.with_timezone(&chrono::Local);
    let (_, end) = crate::stub_shared_utils_keyLimits::limit_period_bounds(reset, local_now.naive_local());
    let end = end?;
    // `end` adalah waktu dinding lokal; ubah ke instant UTC, bukan ditandai Z.
    chrono::Local.from_local_datetime(&end).earliest().map(|d| d.timestamp_millis())
}

/// Status limit ringkas untuk gate `check_key_limits` (subset
/// `keyLimitStatus` asal yang dipakai gate ini).
pub struct KeyLimitStatus {
    pub blocked: bool,
    pub used: f64,
    pub resets_at: Option<String>,
}

fn key_limit_status_sse(key: &Value, usage: &Value, now_ms: i64) -> Option<KeyLimitStatus> {
    let limit = key.get("limit").filter(|v| !v.is_null())?;
    let value = limit.get("value").and_then(Value::as_f64)?;
    let used = if limit.get("type").and_then(Value::as_str) == Some("tokens") {
        usage.get("tokens").and_then(Value::as_f64).unwrap_or(0.0)
    } else {
        usage.get("cost").and_then(Value::as_f64).unwrap_or(0.0)
    };
    let reset = limit.get("reset").and_then(Value::as_str).unwrap_or("");
    let resets_at = limit_period_end_ms(reset, now_ms)
        .map(|t| {
            chrono::DateTime::from_timestamp_millis(t)
                .map(|d| d.to_rfc3339_opts(chrono::SecondsFormat::Millis, true))
                .unwrap_or_default()
        });
    Some(KeyLimitStatus {
        blocked: used >= value,
        used,
        resets_at,
    })
}

// --- Denied responses ---------------------------------------------------------

fn key_limit_response(status: u16, typ: &str, code: &str, message: &str, retry_after_sec: Option<i64>) -> DeniedResponse {
    let mut headers = vec![
        ("Content-Type".to_string(), "application/json".to_string()),
        ("Access-Control-Allow-Origin".to_string(), "*".to_string()),
        ("x-should-retry".to_string(), "false".to_string()),
    ];
    if let Some(sec) = retry_after_sec {
        headers.push(("retry-after".to_string(), sec.to_string()));
    }
    DeniedResponse {
        status,
        headers,
        body: json!({ "type": "error", "error": { "type": typ, "code": code, "message": message } }),
    }
}

/// `checkKeyLimits(record)` asal: 401 expired / 429 over-limit / null.
pub async fn check_key_limits(db: &DbPool, record: &Value, now_ms: i64) -> Option<DeniedResponse> {
    let name = record.get("name").and_then(Value::as_str)
        .or_else(|| record.get("id").and_then(Value::as_str))
        .unwrap_or("");
    if is_key_expired(record, now_ms) {
        let expires_at = record.get("expiresAt").and_then(Value::as_str).unwrap_or("");
        tracing::warn!("[AUTH] key-limits: key \"{name}\" expired at {expires_at}");
        return Some(key_limit_response(
            401,
            "authentication_error",
            "key_expired",
            &format!("API key \"{name}\" expired at {expires_at}."),
            None,
        ));
    }
    let limit = record.get("limit").filter(|v| !v.is_null())?;
    let key_str = record.get("key").and_then(Value::as_str).unwrap_or("");
    let reset = limit.get("reset").and_then(Value::as_str).unwrap_or("");
    // ponytail: `getApiKeyPeriodUsage` asal menghitung usage per periode di DB.
    let usage = apiKeysRepo::get_api_key_period_usage(db, key_str, reset).await.ok().unwrap_or(Value::Null);
    let status = key_limit_status_sse(record, &usage, now_ms)?;
    if !status.blocked {
        return None;
    }
    let value = limit.get("value").and_then(Value::as_f64).unwrap_or(0.0);
    let typ = limit.get("type").and_then(Value::as_str).unwrap_or("");
    let period = if reset == "never" { "total" } else { reset };
    let used_s = format_limit_amount(typ, status.used);
    let limit_s = format_limit_amount(typ, value);
    tracing::warn!("[AUTH] key-limits: key \"{name}\" used {used_s} of its {period} limit {limit_s}");
    let (tail, retry_after_sec) = match &status.resets_at {
        Some(resets_at) => {
            let secs = parse_iso_ms(resets_at).map(|t| ((t - now_ms) as f64 / 1000.0).ceil().max(1.0) as i64);
            (format!(" Resets at {resets_at}."), secs)
        }
        None => (" Raise the limit in the dashboard to continue.".to_string(), None),
    };
    Some(key_limit_response(
        429,
        "rate_limit_error",
        "quota_exceeded",
        &format!("API key \"{name}\" reached its {period} limit of {limit_s} ({used_s} used).{tail}"),
        retry_after_sec,
    ))
}

/// Konteks akses per-request asal (`getKeyAccessContext` mengembalikan null
/// bila unrestricted + dalam limit).
#[derive(Debug, Clone)]
pub struct KeyAccessContext {
    pub key_id: String,
    pub key_name: String,
    /// Nilai key mentah — dipakai query usage per-model.
    pub key_str: String,
    pub restricted: bool,
    pub denied: Option<DeniedResponse>,
    pub allow: Vec<String>,
    /// `[{ model, type, value, reset }]` dari kolom modelLimits.
    pub model_limits: Vec<Value>,
    sets: Option<AllowSets>,
}

#[derive(Debug, Clone, Default)]
struct AllowSets {
    combos: std::collections::HashSet<String>,
    models: std::collections::HashSet<String>,
    providers: std::collections::HashSet<String>,
    /// Entri `provider/*` (wildcard semua model provider itu).
    provider_wildcards: std::collections::HashSet<String>,
}

fn has_valid_cli_token(headers: &HeaderMap) -> bool {
    use sha2::{Digest, Sha256};
    let Some(token) = headers.get("x-9r-cli-token").and_then(|v| v.to_str().ok()) else {
        return false;
    };
    if token.is_empty() {
        return false;
    }
    let expected = crate::stub_shared_utils_machineId::get_consistent_machine_id(Some("9r-cli-auth"));
    Sha256::digest(token.as_bytes()) == Sha256::digest(expected.as_bytes())
}

/// `getKeyAccessContext(request)` asal.
pub async fn get_key_access_context(
    db: &DbPool,
    headers: &HeaderMap,
    query_key: Option<&str>,
) -> Result<Option<KeyAccessContext>> {
    if has_valid_cli_token(headers) {
        return Ok(None);
    }
    let Some(api_key) = extract_client_api_key(headers, query_key) else {
        return Ok(None);
    };
    let Some(record) = apiKeysRepo::get_api_key_by_key(db, &api_key).await? else {
        return Ok(None);
    };
    let denied = check_key_limits(db, &record, now_ms()).await;
    let restricted = record.get("access").and_then(|a| a.get("restricted")).and_then(Value::as_bool) == Some(true);
    let model_limits = apiKeysRepo::model_limits_from_record(&record);
    if !restricted && denied.is_none() && model_limits.is_empty() {
        return Ok(None);
    }
    let id = record.get("id").and_then(Value::as_str).unwrap_or("").to_string();
    let name = record.get("name").and_then(Value::as_str)
        .or_else(|| record.get("id").and_then(Value::as_str))
        .unwrap_or("")
        .to_string();
    let key_str = record.get("key").and_then(Value::as_str).unwrap_or("").to_string();
    let allow: Vec<String> = record
        .get("access")
        .and_then(|a| a.get("allow"))
        .and_then(Value::as_array)
        .map(|arr| arr.iter().filter_map(|v| v.as_str().map(str::to_string)).collect())
        .unwrap_or_default();
    Ok(Some(KeyAccessContext {
        key_id: id,
        key_name: name,
        key_str,
        restricted,
        denied,
        allow,
        model_limits,
        sets: None,
    }))
}

async fn get_allow_sets(db: &DbPool, ctx: &mut KeyAccessContext) -> Result<AllowSets> {
    if let Some(s) = &ctx.sets {
        return Ok(s.clone());
    }
    let combos_data = combosRepo::get_combos(db).await?;
    let combo_names: std::collections::HashSet<String> = combos_data
        .iter()
        .filter_map(|c| c.get("name").and_then(Value::as_str).map(lower))
        .collect();
    let mut sets = AllowSets::default();
    for entry in ctx.allow.clone() {
        let key = lower(&entry);
        if combo_names.contains(&key) {
            sets.combos.insert(key);
            continue;
        }
        // `provider/*`: izinkan semua model provider itu (picker ModelSelectModal
        // mengirim bentuk ini saat nama provider diklik). Resolve juga prefix
        // custom node (mis. `natu/*` -> `openai-compatible-chat-...`).
        if let Some(provider) = wildcard_provider(&entry) {
            let resolved = resolve_provider_id(&provider);
            sets.provider_wildcards.insert(lower(&resolved));
            if let Ok(info) = get_model_info(db, &format!("{provider}/_")).await {
                if let Some(p) = info.provider {
                    sets.provider_wildcards.insert(lower(&resolve_provider_id(&p)));
                }
            }
            continue;
        }
        let info = get_model_info(db, &entry).await?;
        if let (Some(p), Some(m)) = (&info.provider, &info.model) {
            sets.models.insert(canonical_model(p, m));
        }
        if !entry.contains('/') {
            sets.providers.insert(lower(&resolve_provider_id(&entry)));
        }
    }
    ctx.sets = Some(sets.clone());
    Ok(sets)
}

/// Entri allowlist `provider/*` → provider (alias atau id).
fn wildcard_provider(entry: &str) -> Option<String> {
    let prefix = entry.strip_suffix("/*")?;
    if prefix.is_empty() {
        return None;
    }
    Some(prefix.to_string())
}

async fn is_model_string_allowed(db: &DbPool, ctx: &mut KeyAccessContext, requested: &str) -> Result<bool> {
    let sets = get_allow_sets(db, ctx).await?;
    let info = get_model_info(db, requested).await?;
    match (&info.provider, &info.model) {
        (Some(p), Some(m)) => Ok(sets.models.contains(&canonical_model(p, m))
            || sets.provider_wildcards.contains(&lower(&resolve_provider_id(p)))),
        _ => Ok(sets.combos.contains(&lower(requested))),
    }
}

/// `keyAccessDeniedResponse(ctx, requested)` asal.
pub fn key_access_denied_response(ctx: &KeyAccessContext, requested: &str) -> DeniedResponse {
    tracing::warn!("[AUTH] key-access: key \"{}\" denied \"{requested}\"", ctx.key_name);
    let err = crate::open_sse_utils_error::error_response(403, Some(&key_access_denied_message(requested)), None);
    DeniedResponse {
        status: err.status,
        headers: err.headers,
        body: err.body,
    }
}

/// Target satu entri `modelLimits` setelah di-resolve.
///
/// `provider: Some(..)` = limit khusus provider itu (entri `provider/model`
/// atau alias yang resolve ke provider tertentu); `provider: None` = limit
/// model-wide lintas provider (entri tanpa `/`).
struct ModelLimitTarget {
    raw: String,
    provider: Option<String>,
    model: String,
}

fn canonical_provider(provider: &str) -> String {
    lower(&resolve_provider_id(provider))
}

/// Provider yang sudah dikenal registry (id atau alias) — bisa dipakai tanpa
/// query katalog. Prefix custom node (mis. `natu/`) dikembalikan `None` dan
/// di-resolve lewat `get_model_info`.
fn known_provider_id(provider: &str) -> Option<String> {
    let canon = resolve_provider_id(provider);
    if canon != provider || crate::registry::by_id(provider).is_some() {
        Some(canon.to_lowercase())
    } else {
        None
    }
}

/// Resolve entri limit ke (provider, model) kanonik seperti yang disimpan
/// `usageHistory`. Entri tanpa `/` tetap model-wide (tidak di-resolve ke satu
/// provider) walau model itu ada di katalog.
async fn resolve_model_limit_target(db: &DbPool, raw: &str) -> ModelLimitTarget {
    let raw = raw.trim().to_string();
    let raw_lower = raw.to_lowercase();
    if let Some((provider, model)) = raw.split_once('/') {
        if !model.is_empty() {
            if let Some(pid) = known_provider_id(provider) {
                return ModelLimitTarget {
                    raw: raw_lower,
                    provider: Some(pid),
                    model: lower(model),
                };
            }
            if let Ok(info) = get_model_info(db, &raw).await {
                if let (Some(p), Some(m)) = (info.provider, info.model) {
                    if !p.is_empty() && !m.is_empty() {
                        return ModelLimitTarget {
                            raw: raw_lower,
                            provider: Some(lower(&p)),
                            model: lower(&m),
                        };
                    }
                }
            }
            return ModelLimitTarget {
                raw: raw_lower,
                provider: Some(lower(provider)),
                model: lower(model),
            };
        }
    }
    ModelLimitTarget {
        raw: raw_lower,
        provider: None,
        model: lower(&raw),
    }
}

/// Identitas model yang diminta (beberapa bentuk, untuk pencocokan
/// provider-aware dan lookup usageHistory).
#[derive(Debug, Default)]
struct RequestModelIds {
    pairs: std::collections::HashSet<(String, String)>,
    models: std::collections::HashSet<String>,
    raws: std::collections::HashSet<String>,
}

fn add_request_pair(ids: &mut RequestModelIds, provider: &str, model: &str) {
    let model = lower(model.trim());
    if model.is_empty() {
        return;
    }
    ids.models.insert(model.clone());
    ids.pairs.insert((lower(provider.trim()), model));
}

async fn request_model_ids(
    db: &DbPool,
    requested: &str,
    provider: Option<&str>,
    model: Option<&str>,
) -> RequestModelIds {
    let mut ids = RequestModelIds::default();
    let requested = requested.trim();
    if !requested.is_empty() {
        ids.raws.insert(requested.to_lowercase());
    }
    if let Some((p, m)) = requested.split_once('/') {
        if !m.is_empty() {
            add_request_pair(&mut ids, &canonical_provider(p), m);
            add_request_pair(&mut ids, p, m);
        }
    }
    if let (Some(p), Some(m)) = (provider, model) {
        add_request_pair(&mut ids, &canonical_provider(p), m);
        add_request_pair(&mut ids, p, m);
    } else if !requested.is_empty() {
        if let Ok(info) = get_model_info(db, requested).await {
            if let (Some(p), Some(m)) = (info.provider, info.model) {
                add_request_pair(&mut ids, &canonical_provider(&p), &m);
                add_request_pair(&mut ids, &p, &m);
            }
        }
    }
    ids
}

fn target_applies(target: &ModelLimitTarget, ids: &RequestModelIds) -> bool {
    if ids.raws.contains(&target.raw) {
        return true;
    }
    match &target.provider {
        Some(p) => ids.pairs.contains(&(p.clone(), target.model.clone())),
        None => ids.models.contains(&target.model),
    }
}

async fn target_usage(db: &DbPool, key: &str, reset: &str, target: &ModelLimitTarget) -> Value {
    apiKeysRepo::get_api_key_model_period_usage(db, key, reset, &[target.model.clone()], target.provider.as_deref())
        .await
        .ok()
        .unwrap_or(Value::Null)
}

/// `checkModelLimits` — limit per-model untuk key ini. `None` bila tidak ada
/// entri yang cocok atau belum terlampaui.
async fn check_model_limits(
    db: &DbPool,
    ctx: &KeyAccessContext,
    requested: &str,
    provider: Option<&str>,
    model: Option<&str>,
    now_ms: i64,
) -> Result<Option<DeniedResponse>> {
    if ctx.model_limits.is_empty() || ctx.key_str.is_empty() {
        return Ok(None);
    }
    let ids = request_model_ids(db, requested, provider, model).await;
    if ids.pairs.is_empty() && ids.models.is_empty() && ids.raws.is_empty() {
        return Ok(None);
    }
    for entry in &ctx.model_limits {
        let Some(obj) = entry.as_object() else { continue };
        let entry_model = obj.get("model").and_then(Value::as_str).unwrap_or("").trim();
        if entry_model.is_empty() {
            continue;
        }
        let target = resolve_model_limit_target(db, entry_model).await;
        if !target_applies(&target, &ids) {
            continue;
        }
        let limit_type = obj.get("type").and_then(Value::as_str).unwrap_or("usd");
        let value = obj.get("value").and_then(Value::as_f64).unwrap_or(0.0);
        if !(value > 0.0) {
            continue;
        }
        let reset = obj.get("reset").and_then(Value::as_str).unwrap_or("never");
        let usage = target_usage(db, &ctx.key_str, reset, &target).await;
        let used = if limit_type == "tokens" {
            usage.get("tokens").and_then(Value::as_f64).unwrap_or(0.0)
        } else {
            usage.get("cost").and_then(Value::as_f64).unwrap_or(0.0)
        };
        if used < value {
            continue;
        }
        let period = if reset == "never" { "total" } else { reset };
        let used_s = format_limit_amount(limit_type, used);
        let limit_s = format_limit_amount(limit_type, value);
        tracing::warn!(
            "[AUTH] key-limits: key \"{}\" reached its {period} limit {limit_s} for model \"{entry_model}\" ({used_s} used)",
            ctx.key_name
        );
        let (tail, retry_after_sec) = match limit_period_end_ms(reset, now_ms) {
            Some(end) => {
                let resets_at = chrono::DateTime::from_timestamp_millis(end)
                    .map(|d| d.to_rfc3339_opts(chrono::SecondsFormat::Millis, true))
                    .unwrap_or_default();
                let secs = ((end - now_ms) as f64 / 1000.0).ceil().max(1.0) as i64;
                (format!(" Resets at {resets_at}."), Some(secs))
            }
            None => (" Raise the limit in the dashboard to continue.".to_string(), None),
        };
        return Ok(Some(key_limit_response(
            429,
            "rate_limit_error",
            "model_quota_exceeded",
            &format!("API key \"{}\" reached its {period} limit of {limit_s} for model \"{entry_model}\" ({used_s} used).{tail}", ctx.key_name),
            retry_after_sec,
        )));
    }
    Ok(None)
}

/// Entry point untuk handler yang sudah me-resolve model (combo member,
/// adapter, image/video/stt) — hanya limit per-model, tanpa allow-list.
pub async fn enforce_model_limits(
    db: &DbPool,
    ctx: Option<&KeyAccessContext>,
    requested: &str,
    provider: Option<&str>,
    model: Option<&str>,
) -> Result<Option<DeniedResponse>> {
    let Some(ctx) = ctx else { return Ok(None) };
    if let Some(denied) = &ctx.denied {
        return Ok(Some(denied.clone()));
    }
    check_model_limits(db, ctx, requested, provider, model, now_ms()).await
}

/// Status semua entri `modelLimits` satu key (untuk listing `/api/keys`).
/// Usage diambil sekali per jenis reset (GROUP BY provider/model), bukan satu
/// query per entri.
pub async fn model_limit_statuses(db: &DbPool, record: &Value) -> Result<Vec<Value>> {
    let limits = apiKeysRepo::model_limits_from_record(record);
    if limits.is_empty() {
        return Ok(Vec::new());
    }
    let key_str = record.get("key").and_then(Value::as_str).unwrap_or("").to_string();
    if key_str.is_empty() {
        return Ok(Vec::new());
    }
    // reset -> (provider, model) -> (cost, tokens)
    let mut usage_by_reset: std::collections::HashMap<String, std::collections::HashMap<(String, String), (f64, f64)>> =
        std::collections::HashMap::new();
    for entry in &limits {
        let reset = entry.get("reset").and_then(Value::as_str).unwrap_or("");
        if !usage_by_reset.contains_key(reset) {
            let rows = apiKeysRepo::get_api_key_usage_by_model_period(db, &key_str, reset).await?;
            let map = rows
                .into_iter()
                .map(|(p, m, cost, tokens)| ((p, m), (cost, tokens)))
                .collect();
            usage_by_reset.insert(reset.to_string(), map);
        }
    }
    let mut out = Vec::with_capacity(limits.len());
    for entry in &limits {
        let Some(model) = entry.get("model").and_then(Value::as_str) else { continue };
        let reset = entry.get("reset").and_then(Value::as_str).unwrap_or("");
        let target = resolve_model_limit_target(db, model).await;
        let usage = match usage_by_reset.get(reset) {
            Some(map) => {
                let (cost, tokens) = match &target.provider {
                    Some(p) => map.get(&(p.clone(), target.model.clone())).copied().unwrap_or((0.0, 0.0)),
                    None => map
                        .iter()
                        .filter(|((_, m), _)| m == &target.model)
                        .fold((0.0, 0.0), |acc, (_, (c, t))| (acc.0 + c, acc.1 + t)),
                };
                json!({ "cost": cost, "tokens": tokens.round() as i64 })
            }
            None => json!({ "cost": 0.0, "tokens": 0 }),
        };
        let probe = json!({ "limit": entry, "expiresAt": Value::Null });
        let mut status = crate::stub_shared_utils_keyLimits::key_limit_status_now(&probe, Some(&usage));
        if let Some(obj) = status.as_object_mut() {
            obj.insert("model".into(), json!(model));
        }
        out.push(status);
    }
    Ok(out)
}

/// `enforceKeyAccess(ctx, requested)` asal — model bisa combo atau model.
pub async fn enforce_key_access(
    db: &DbPool,
    ctx: Option<&mut KeyAccessContext>,
    requested: &str,
) -> Result<Option<DeniedResponse>> {
    let Some(ctx) = ctx else { return Ok(None) };
    if let Some(denied) = &ctx.denied {
        return Ok(Some(denied.clone()));
    }
    if let Some(denied) = check_model_limits(db, ctx, requested, None, None, now_ms()).await? {
        return Ok(Some(denied));
    }
    if !ctx.restricted {
        return Ok(None);
    }
    if requested.is_empty() {
        return Ok(Some(key_access_denied_response(ctx, requested)));
    }
    let sets = get_allow_sets(db, ctx).await?;
    let combo_models = get_combo_models(db, requested).await?;
    let allowed = match combo_models {
        Some(_) => sets.combos.contains(&lower(requested)),
        None => is_model_string_allowed(db, ctx, requested).await?,
    };
    Ok(if allowed { None } else { Some(key_access_denied_response(ctx, requested)) })
}

/// `enforceKeyAccessResolved(ctx, requested, provider, model)` asal.
pub async fn enforce_key_access_resolved(
    db: &DbPool,
    ctx: Option<&mut KeyAccessContext>,
    requested: &str,
    provider: Option<&str>,
    model: Option<&str>,
) -> Result<Option<DeniedResponse>> {
    let Some(ctx) = ctx else { return Ok(None) };
    if let Some(denied) = &ctx.denied {
        return Ok(Some(denied.clone()));
    }
    if let Some(denied) = check_model_limits(db, ctx, requested, provider, model, now_ms()).await? {
        return Ok(Some(denied));
    }
    if !ctx.restricted {
        return Ok(None);
    }
    let label = if !requested.is_empty() {
        requested.to_string()
    } else {
        match provider {
            Some(p) => format!("{p}/{}", model.unwrap_or("")),
            None => String::new(),
        }
    };
    let (Some(p), Some(m)) = (provider, model) else {
        return Ok(Some(key_access_denied_response(ctx, &label)));
    };
    let sets = get_allow_sets(db, ctx).await?;
    Ok(if sets.models.contains(&canonical_model(p, m))
        || sets.provider_wildcards.contains(&lower(&resolve_provider_id(p)))
    {
        None
    } else {
        Some(key_access_denied_response(ctx, &label))
    })
}

/// `enforceKeyAccessProvider(ctx, requested, comboModels)` asal — provider
/// ADALAH model (search/fetch).
pub async fn enforce_key_access_provider(
    db: &DbPool,
    ctx: Option<&mut KeyAccessContext>,
    requested: &str,
    combo_models: Option<&[String]>,
) -> Result<Option<DeniedResponse>> {
    let Some(ctx) = ctx else { return Ok(None) };
    if let Some(denied) = &ctx.denied {
        return Ok(Some(denied.clone()));
    }
    if let Some(denied) = check_model_limits(db, ctx, requested, None, None, now_ms()).await? {
        return Ok(Some(denied));
    }
    if !ctx.restricted {
        return Ok(None);
    }
    if requested.is_empty() {
        return Ok(Some(key_access_denied_response(ctx, requested)));
    }
    let sets = get_allow_sets(db, ctx).await?;
    let allowed = if combo_models.is_some() {
        sets.combos.contains(&lower(requested))
    } else {
        sets.providers.contains(&lower(&resolve_provider_id(requested)))
    };
    Ok(if allowed { None } else { Some(key_access_denied_response(ctx, requested)) })
}

/// `filterAdapterModels(ctx, augmented, original)` asal.
pub async fn filter_adapter_models(
    db: &DbPool,
    mut ctx: Option<&mut KeyAccessContext>,
    augmented: Vec<String>,
    original: &[String],
) -> Result<Vec<String>> {
    let Some(ctx) = ctx.as_deref_mut() else { return Ok(augmented) };
    if !ctx.restricted {
        return Ok(augmented);
    }
    let keep: std::collections::HashSet<&str> = original.iter().map(|s| s.as_str()).collect();
    let mut out = Vec::new();
    for m in augmented {
        if keep.contains(m.as_str()) || is_model_string_allowed(db, ctx, &m).await? {
            out.push(m);
        } else {
            tracing::info!("[AUTH] key-access: key \"{}\" skips adapter model \"{m}\" (not allowed)", ctx.key_name);
        }
    }
    Ok(out)
}

/// `filterModelsListForKey(ctx, list)` asal — entri `/v1/models`.
pub async fn filter_models_list_for_key(
    db: &DbPool,
    mut ctx: Option<&mut KeyAccessContext>,
    list: Vec<Value>,
) -> Result<Vec<Value>> {
    let Some(ctx) = ctx.as_deref_mut() else { return Ok(list) };
    if !ctx.restricted {
        return Ok(list);
    }
    let sets = get_allow_sets(db, ctx).await?;
    let mut out = Vec::new();
    for entry in list {
        let Some(id) = entry.get("id").and_then(Value::as_str) else {
            continue;
        };
        if entry.get("owned_by").and_then(Value::as_str) == Some(KEY_ACCESS_COMBO_OWNER) {
            if sets.combos.contains(&lower(id)) {
                out.push(entry);
            }
            continue;
        }
        let info = get_model_info(db, id).await?;
        let Some(provider) = &info.provider else { continue };
        let kind = entry.get("kind").and_then(Value::as_str).unwrap_or("");
        if KEY_ACCESS_PROVIDER_AS_MODEL_KINDS.contains(&kind) {
            if sets.providers.contains(&lower(provider)) {
                out.push(entry);
            }
            continue;
        }
        if let Some(model) = &info.model {
            if sets.models.contains(&canonical_model(provider, model))
                || sets.provider_wildcards.contains(&lower(&resolve_provider_id(provider)))
            {
                out.push(entry);
            }
        }
    }
    Ok(out)
}

pub fn module_name() -> &'static str {
    "src/sse/services/keyAccess.js"
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn denied_message() {
        assert_eq!(
            key_access_denied_message("cx/gpt-5"),
            "This API key is not allowed to use model \"cx/gpt-5\""
        );
    }

    #[test]
    fn expired() {
        let k = json!({"expiresAt": "2000-01-01T00:00:00.000Z"});
        assert!(is_key_expired(&k, now_ms()));
        assert!(!key_clear());
    }

    fn key_clear() -> bool {
        let k = json!({});
        is_key_expired(&k, now_ms())
    }

    #[test]
    fn compact_fmt() {
        assert_eq!(format_limit_amount("tokens", 1_200_000.0), "1.2M tokens");
        assert_eq!(format_limit_amount("usd", 3.2), "$3.20");
    }

    #[test]
    fn wildcard_provider_entry() {
        assert_eq!(wildcard_provider("openrouter/*").as_deref(), Some("openrouter"));
        assert_eq!(wildcard_provider("/*"), None);
        assert_eq!(wildcard_provider("openrouter/openrouter/free"), None);
    }

    fn ids_with(pair: (&str, &str), raw: &str) -> RequestModelIds {
        let mut ids = RequestModelIds::default();
        ids.pairs.insert((pair.0.to_string(), pair.1.to_string()));
        ids.models.insert(pair.1.to_string());
        ids.raws.insert(raw.to_string());
        ids
    }

    #[test]
    fn model_limit_match_is_provider_aware() {
        let ids = ids_with(("openai", "gpt-5"), "openai/gpt-5");
        let qualified = ModelLimitTarget {
            raw: "openai/gpt-5".into(),
            provider: Some("openai".into()),
            model: "gpt-5".into(),
        };
        assert!(target_applies(&qualified, &ids));
        // Provider lain dengan model id sama tidak boleh terkena limit ini.
        let other_provider = ModelLimitTarget {
            raw: "azure/gpt-5".into(),
            provider: Some("azure".into()),
            model: "gpt-5".into(),
        };
        assert!(!target_applies(&other_provider, &ids));
        // Entri tanpa provider tetap model-wide.
        let model_wide = ModelLimitTarget {
            raw: "gpt-5".into(),
            provider: None,
            model: "gpt-5".into(),
        };
        assert!(target_applies(&model_wide, &ids));
    }

    #[test]
    fn model_limit_alias_entry_matches_raw_and_resolved() {
        // Custom node prefix: entri mentah sama dengan model yang diminta.
        let mut ids = ids_with(("node-abc", "deepseek-v4"), "natu/deepseek-v4");
        ids.pairs.insert(("natu".into(), "deepseek-v4".into()));
        let alias = ModelLimitTarget {
            raw: "natu/deepseek-v4".into(),
            provider: Some("node-abc".into()),
            model: "deepseek-v4".into(),
        };
        assert!(target_applies(&alias, &ids));
    }
}
