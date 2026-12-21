//! Port dari 9router `src/lib/db/repos/apiKeysRepo.js`:
//! getApiKeys, getApiKeyById, getApiKeyByKey, createApiKey, updateApiKey,
//! deleteApiKey, validateApiKey, getApiKeyPeriodUsage.
//! Mapping: getApiKeys→get_api_keys, getApiKeyById→get_api_key_by_id,
//! getApiKeyByKey→get_api_key_by_key, createApiKey→create_api_key,
//! updateApiKey→update_api_key, deleteApiKey→delete_api_key,
//! validateApiKey→validate_api_key,
//! getApiKeyPeriodUsage→get_api_key_period_usage.
//!
//! ponytail: generateApiKeyWithMachine (src/shared/utils/apiKey.js,
//! HMAC-SHA256 sk-{machineId}-{keyId}-{crc8}) di-inline di sini karena
//! folder db/ harus mandiri dan Cargo.toml tidak boleh diubah agent ini.
//! SHA-256 ditulis tangan (~80 baris) — format & secret sama persis.
#![allow(dead_code)]

use anyhow::{anyhow, Result};
use chrono::{Datelike, Duration, Local, NaiveDate, NaiveDateTime, TimeZone, Timelike};
use serde_json::{json, Map, Value};
use sqlx::Row;

use super::super::driver::DbPool;
use super::super::helpers::jsonCol::{get_str, now_iso, obj_or_empty};
use super::super::helpers::nullBytes::strip_null_bytes;
use super::keyAccess::{key_access_from_columns, key_access_to_columns, key_access_unrestricted};

#[derive(Debug, Clone)]
pub struct ApiKeyRow {
    pub id: String,
    pub key: String,
    pub name: Option<String>,
    pub machine_id: Option<String>,
    pub is_active: i64,
    pub created_at: String,
    pub access_restricted: Option<i64>,
    pub access_allow: Option<String>,
    pub note: Option<String>,
    pub limit_type: Option<String>,
    pub limit_value: Option<f64>,
    pub limit_reset: Option<String>,
    pub model_limits: Option<String>,
    pub expires_at: Option<String>,
}

fn limit_from_columns(row: &ApiKeyRow) -> Option<Value> {
    let limit_type = row.limit_type.as_ref()?;
    let limit_value = row.limit_value?;
    if !(limit_value > 0.0) {
        return None;
    }
    Some(json!({
        "type": limit_type,
        "value": limit_value,
        "reset": row.limit_reset.clone().unwrap_or_else(|| "never".to_string()),
    }))
}

/// `modelLimits` column (JSON TEXT) → array; null/invalid → [].
fn model_limits_from_json(raw: Option<&str>) -> Value {
    raw.and_then(|s| serde_json::from_str::<Value>(s).ok())
        .and_then(|v| v.as_array().cloned())
        .map(Value::Array)
        .unwrap_or_else(|| Value::Array(vec![]))
}

/// Entri model limit yang tersimpan di record (`modelLimits` array).
pub fn model_limits_from_record(record: &Value) -> Vec<Value> {
    record
        .get("modelLimits")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default()
}

fn row_to_key(row: &ApiKeyRow) -> Value {
    let mut out = Map::new();
    out.insert("id".into(), Value::String(row.id.clone()));
    out.insert("key".into(), Value::String(row.key.clone()));
    out.insert("name".into(), row.name.clone().map(Value::String).unwrap_or(Value::Null));
    out.insert(
        "note".into(),
        row.note.clone().filter(|s| !s.is_empty()).map(Value::String).unwrap_or(Value::Null),
    );
    out.insert("machineId".into(), row.machine_id.clone().map(Value::String).unwrap_or(Value::Null));
    out.insert("isActive".into(), Value::Bool(row.is_active == 1));
    out.insert("createdAt".into(), Value::String(row.created_at.clone()));
    out.insert(
        "access".into(),
        key_access_from_columns(row.access_restricted, row.access_allow.as_deref()),
    );
    out.insert("limit".into(), limit_from_columns(row).unwrap_or(Value::Null));
    out.insert("modelLimits".into(), model_limits_from_json(row.model_limits.as_deref()));
    out.insert(
        "expiresAt".into(),
        row.expires_at.clone().filter(|s| !s.is_empty()).map(Value::String).unwrap_or(Value::Null),
    );
    Value::Object(out)
}

fn map_row(row: &sqlx::sqlite::SqliteRow) -> ApiKeyRow {
    ApiKeyRow {
        id: row.get::<String, _>("id"),
        key: row.get::<String, _>("key"),
        name: row.get::<Option<String>, _>("name"),
        machine_id: row.get::<Option<String>, _>("machineId"),
        is_active: row.get::<i64, _>("isActive"),
        created_at: row.get::<String, _>("createdAt"),
        access_restricted: row.get::<Option<i64>, _>("accessRestricted"),
        access_allow: row.get::<Option<String>, _>("accessAllow"),
        note: row.get::<Option<String>, _>("note"),
        limit_type: row.get::<Option<String>, _>("limitType"),
        limit_value: row.get::<Option<f64>, _>("limitValue"),
        limit_reset: row.get::<Option<String>, _>("limitReset"),
        model_limits: row.get::<Option<String>, _>("modelLimits"),
        expires_at: row.get::<Option<String>, _>("expiresAt"),
    }
}

const COLUMNS: &str = "id, key, name, machineId, isActive, createdAt, accessRestricted, accessAllow, note, limitType, limitValue, limitReset, modelLimits, expiresAt";

/// `getApiKeys()` — ORDER BY createdAt ASC.
pub async fn get_api_keys(db: &DbPool) -> Result<Vec<Value>> {
    let rows = sqlx::query(&format!("SELECT {COLUMNS} FROM apiKeys ORDER BY createdAt ASC"))
        .fetch_all(db)
        .await?;
    Ok(rows.iter().map(map_row).map(|r| row_to_key(&r)).collect())
}

/// `getApiKeyById(id)`
pub async fn get_api_key_by_id(db: &DbPool, id: &str) -> Result<Option<Value>> {
    let row = sqlx::query(&format!("SELECT {COLUMNS} FROM apiKeys WHERE id = ?"))
        .bind(id)
        .fetch_optional(db)
        .await?;
    Ok(row.as_ref().map(|r| row_to_key(&map_row(r))))
}

/// `getApiKeyByKey(key)` — dipakai /v1 handlers.
pub async fn get_api_key_by_key(db: &DbPool, key: &str) -> Result<Option<Value>> {
    if key.is_empty() {
        return Ok(None);
    }
    let row = sqlx::query(&format!("SELECT {COLUMNS} FROM apiKeys WHERE key = ?"))
        .bind(key)
        .fetch_optional(db)
        .await?;
    Ok(row.as_ref().map(|r| row_to_key(&map_row(r))))
}

/// `createApiKey(name, machineId, limits = {})` — limits: {limit, expiresAt}.
pub async fn create_api_key(db: &DbPool, name: Option<&str>, machine_id: &str, limits: &Value) -> Result<Value> {
    if machine_id.is_empty() {
        return Err(anyhow!("machineId is required"));
    }
    let (key, _key_id) = generate_api_key_with_machine(machine_id);
    let limit = limits.get("limit").cloned().unwrap_or(Value::Null);
    let (limit_type, limit_value, limit_reset) = limit_to_columns(&limit);
    let model_limits = model_limits_to_column(limits);
    let expires_at = limits.get("expiresAt").cloned().unwrap_or(Value::Null);
    let expires_at_str: Option<String> = expires_at.as_str().map(|s| s.to_string());

    let id = uuid::Uuid::new_v4().to_string();
    let created_at = now_iso();
    let api_key = json!({
        "id": id,
        "name": name.map(|s| s.to_string()).unwrap_or_default(),
        "note": Value::Null,
        "key": key,
        "machineId": machine_id,
        "isActive": true,
        "createdAt": created_at,
        "access": { "restricted": false, "allow": [] },
        "limit": limit,
        "modelLimits": limits.get("modelLimits").cloned().unwrap_or_else(|| Value::Array(vec![])),
        "expiresAt": expires_at_str.clone().unwrap_or_default(),
    });
    // expiresAt null di JS bila tidak ada; samakan bentuk JSON kembalian:
    let mut api_key = api_key;
    if expires_at_str.is_none() {
        api_key.as_object_mut().unwrap().insert("expiresAt".into(), Value::Null);
    }
    let (restricted, allow) = key_access_to_columns(&key_access_unrestricted());
    sqlx::query("INSERT INTO apiKeys(id, key, name, machineId, isActive, createdAt, accessRestricted, accessAllow, note, limitType, limitValue, limitReset, modelLimits, expiresAt) VALUES(?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)")
        .bind(strip_null_bytes(&id))
        .bind(strip_null_bytes(&key))
        .bind(name.map(strip_null_bytes))
        .bind(strip_null_bytes(machine_id))
        .bind(1i64)
        .bind(strip_null_bytes(&created_at))
        .bind(restricted)
        .bind(strip_null_bytes(&allow))
        .bind(Option::<String>::None)
        .bind(limit_type.map(|s| strip_null_bytes(&s)))
        .bind(limit_value)
        .bind(limit_reset.map(|s| strip_null_bytes(&s)))
        .bind(model_limits.as_deref().map(strip_null_bytes))
        .bind(expires_at_str.as_deref().map(strip_null_bytes))
        .execute(db)
        .await?;
    Ok(api_key)
}

/// `modelLimits` (array) → JSON TEXT; empty/invalid → None (NULL).
fn model_limits_to_column(limits: &Value) -> Option<String> {
    let arr = limits.get("modelLimits").and_then(Value::as_array)?;
    if arr.is_empty() {
        return None;
    }
    serde_json::to_string(arr).ok()
}

fn limit_to_columns(limit: &Value) -> (Option<String>, Option<f64>, Option<String>) {
    if limit.is_null() || !limit.is_object() {
        return (None, None, None);
    }
    (
        get_str(limit, "type").map(|s| s.to_string()),
        limit.get("value").and_then(Value::as_f64),
        get_str(limit, "reset").map(|s| s.to_string()),
    )
}

/// `updateApiKey(id, data)` — merge { ...rowToKey, ...data }.
pub async fn update_api_key(db: &DbPool, id: &str, data: &Value) -> Result<Option<Value>> {
    let mut tx = crate::db::driver::begin_immediate(db).await?;
    let row = sqlx::query(&format!("SELECT {COLUMNS} FROM apiKeys WHERE id = ?"))
        .bind(id)
        .fetch_optional(&mut *tx)
        .await?;
    let Some(row) = row else {
        tx.rollback().await.ok();
        return Ok(None);
    };
    let mut merged = obj_or_empty(&row_to_key(&map_row(&row)));
    for (k, v) in obj_or_empty(data) {
        merged.insert(k, v);
    }
    let merged = Value::Object(merged);
    let access = merged.get("access").cloned().unwrap_or(Value::Null);
    let (restricted, allow) = key_access_to_columns(&access);
    let (limit_type, limit_value, limit_reset) = limit_to_columns(&merged.get("limit").cloned().unwrap_or(Value::Null));
    let model_limits = model_limits_to_column(&merged);
    sqlx::query("UPDATE apiKeys SET key = ?, name = ?, machineId = ?, isActive = ?, accessRestricted = ?, accessAllow = ?, note = ?, limitType = ?, limitValue = ?, limitReset = ?, modelLimits = ?, expiresAt = ? WHERE id = ?")
        .bind(get_str(&merged, "key").map(strip_null_bytes))
        .bind(get_str(&merged, "name").map(strip_null_bytes))
        .bind(get_str(&merged, "machineId").map(strip_null_bytes))
        .bind(if merged.get("isActive").and_then(Value::as_bool) == Some(true) { 1i64 } else { 0i64 })
        .bind(restricted)
        .bind(strip_null_bytes(&allow))
        .bind(merged.get("note").and_then(Value::as_str).map(strip_null_bytes))
        .bind(limit_type.as_deref().map(strip_null_bytes))
        .bind(limit_value)
        .bind(limit_reset.as_deref().map(strip_null_bytes))
        .bind(model_limits.as_deref().map(strip_null_bytes))
        .bind(merged.get("expiresAt").and_then(Value::as_str).map(strip_null_bytes))
        .bind(id)
        .execute(&mut *tx)
        .await?;
    let fresh = sqlx::query(&format!("SELECT {COLUMNS} FROM apiKeys WHERE id = ?"))
        .bind(id)
        .fetch_optional(&mut *tx)
        .await?;
    tx.commit().await?;
    Ok(fresh.as_ref().map(|r| row_to_key(&map_row(r))))
}

/// `deleteApiKey(id)` → bool (changes > 0).
pub async fn delete_api_key(db: &DbPool, id: &str) -> Result<bool> {
    let res = sqlx::query("DELETE FROM apiKeys WHERE id = ?").bind(id).execute(db).await?;
    Ok(res.rows_affected() > 0)
}

/// `isKeyExpired(key, now)` dari keyLimits.js — kini di modul upstream-nya
/// (`stub_shared_utils_keyLimits`); di sini hanya adaptor kolom DB.
fn is_key_expired(expires_at: Option<&str>) -> bool {
    let Some(s) = expires_at else { return false };
    let key = json!({ "expiresAt": s });
    crate::stub_shared_utils_keyLimits::is_key_expired_now(&key)
}

/// `validateApiKey(key)`
pub async fn validate_api_key(db: &DbPool, key: &str) -> Result<bool> {
    let row = sqlx::query("SELECT isActive, expiresAt FROM apiKeys WHERE key = ?")
        .bind(key)
        .fetch_optional(db)
        .await?;
    let Some(row) = row else { return Ok(false) };
    let expires: Option<String> = row.get("expiresAt");
    if is_key_expired(expires.as_deref()) {
        return Ok(false);
    }
    Ok(row.get::<i64, _>("isActive") == 1)
}

/// `limitPeriodBounds(reset, now)` dari keyLimits.js → start (ISO) atau None
/// untuk "never"/lainnya. Minggu dimulai Senin, waktu lokal server.
/// Kini memakai `limit_period_bounds` modul upstream
/// (`stub_shared_utils_keyLimits`) — start naive lokal diformat ISO UTC
/// sama seperti `start.toISOString()` asal.
fn limit_period_start_iso(reset: &str) -> Option<String> {
    let now = Local::now().naive_local();
    let (start, _) = crate::stub_shared_utils_keyLimits::limit_period_bounds(reset, now);
    let start = start?;
    // `start` adalah waktu dinding lokal; ubah ke instant UTC seperti
    // `new Date(...).toISOString()` upstream (bukan menempel "Z" apa adanya).
    let utc = Local.from_local_datetime(&start).earliest()?.with_timezone(&chrono::Utc);
    Some(utc.to_rfc3339_opts(chrono::SecondsFormat::Millis, true))
}

/// `getApiKeyPeriodUsage(key, reset, now)` → { cost, tokens }.
///
/// `SUM(cost)` dan `SUM(promptTokens + completionTokens)` bisa kembali REAL
/// atau INTEGER tergantung driver/afinitas kolom, dan `Row::get::<i64>` panic
/// ("mismatched types") bila nilainya REAL. Decode toleran: REAL dulu, lalu
/// INTEGER, terakhir 0.
fn agg_f64(row: &sqlx::sqlite::SqliteRow, name: &str) -> f64 {
    row.try_get::<f64, _>(name)
        .or_else(|_| row.try_get::<i64, _>(name).map(|v| v as f64))
        .unwrap_or(0.0)
}

pub async fn get_api_key_period_usage(db: &DbPool, key: &str, reset: &str) -> Result<Value> {
    let start = limit_period_start_iso(reset);
    let (cost, tokens): (f64, i64) = match &start {
        Some(s) => {
            let row = sqlx::query("SELECT COALESCE(SUM(cost), 0) AS cost, COALESCE(SUM(promptTokens + completionTokens), 0) AS tokens FROM usageHistory WHERE apiKey = ? AND timestamp >= ?")
                .bind(key)
                .bind(s)
                .fetch_optional(db)
                .await?;
            match row {
                Some(r) => (agg_f64(&r, "cost"), agg_f64(&r, "tokens").round() as i64),
                None => (0.0, 0),
            }
        }
        None => {
            let row = sqlx::query("SELECT COALESCE(SUM(cost), 0) AS cost, COALESCE(SUM(promptTokens + completionTokens), 0) AS tokens FROM usageHistory WHERE apiKey = ?")
                .bind(key)
                .fetch_optional(db)
                .await?;
            match row {
                Some(r) => (agg_f64(&r, "cost"), agg_f64(&r, "tokens").round() as i64),
                None => (0.0, 0),
            }
        }
    };
    Ok(json!({ "cost": cost, "tokens": tokens }))
}

/// `getApiKeyPeriodUsage` dibatasi ke model tertentu (per-model limit).
/// `models` = kandidat nama model (case-insensitive).
/// `provider` = bila `Some`, usage hanya dihitung untuk provider itu
/// (limit yang ditulis `provider/model` tidak boleh menjumlahkan model
/// berjenis sama dari provider lain). `None` = model-wide lintas provider.
pub async fn get_api_key_model_period_usage(
    db: &DbPool,
    key: &str,
    reset: &str,
    models: &[String],
    provider: Option<&str>,
) -> Result<Value> {
    let mut candidates: Vec<String> = models.iter().map(|m| m.trim().to_lowercase()).filter(|m| !m.is_empty()).collect();
    candidates.sort();
    candidates.dedup();
    if candidates.is_empty() {
        return Ok(json!({ "cost": 0.0, "tokens": 0 }));
    }
    let placeholders = vec!["?"; candidates.len()].join(", ");
    let provider_filter = provider.map(|p| p.trim().to_lowercase()).filter(|p| !p.is_empty());
    let start = limit_period_start_iso(reset);
    let mut sql = String::from(
        "SELECT COALESCE(SUM(cost), 0) AS cost, COALESCE(SUM(promptTokens + completionTokens), 0) AS tokens FROM usageHistory WHERE apiKey = ?",
    );
    let mut params: Vec<String> = vec![key.to_string()];
    if let Some(s) = &start {
        sql.push_str(" AND timestamp >= ?");
        params.push(s.clone());
    }
    if let Some(p) = provider_filter {
        sql.push_str(" AND LOWER(COALESCE(provider, '')) = ?");
        params.push(p);
    }
    sql.push_str(&format!(" AND LOWER(model) IN ({placeholders})"));
    params.extend(candidates.iter().cloned());
    let mut q = sqlx::query(&sql);
    for p in &params {
        q = q.bind(p);
    }
    let Some(row) = q.fetch_optional(db).await? else {
        return Ok(json!({ "cost": 0.0, "tokens": 0 }));
    };
    Ok(json!({ "cost": agg_f64(&row, "cost"), "tokens": agg_f64(&row, "tokens").round() as i64 }))
}

/// Usage agregat per (provider, model) dalam satu periode — dipakai listing
/// `/api/keys` supaya status semua `modelLimits` satu key cukup satu query per
/// jenis reset (bukan satu query per entri).
pub async fn get_api_key_usage_by_model_period(
    db: &DbPool,
    key: &str,
    reset: &str,
) -> Result<Vec<(String, String, f64, f64)>> {
    let start = limit_period_start_iso(reset);
    let mut sql = String::from(
        "SELECT LOWER(COALESCE(provider, '')) AS provider, LOWER(COALESCE(model, '')) AS model, \
         COALESCE(SUM(cost), 0) AS cost, COALESCE(SUM(promptTokens + completionTokens), 0) AS tokens \
         FROM usageHistory WHERE apiKey = ?",
    );
    let mut params: Vec<String> = vec![key.to_string()];
    if let Some(s) = &start {
        sql.push_str(" AND timestamp >= ?");
        params.push(s.clone());
    }
    sql.push_str(" GROUP BY LOWER(COALESCE(provider, '')), LOWER(COALESCE(model, ''))");
    let mut q = sqlx::query(&sql);
    for p in &params {
        q = q.bind(p);
    }
    let rows = q.fetch_all(db).await?;
    Ok(rows
        .iter()
        .map(|r| {
            (
                r.try_get::<String, _>("provider").unwrap_or_default(),
                r.try_get::<String, _>("model").unwrap_or_default(),
                agg_f64(r, "cost"),
                agg_f64(r, "tokens"),
            )
        })
        .collect())
}

// ─── generateApiKeyWithMachine (inline dari src/shared/utils/apiKey.js) ─
/// Format: sk-{machineId}-{keyId}-{crc8}; crc = HMAC-SHA256(secret,
/// machineId+keyId) hex 8 char pertama. Secret sama seperti asal:
/// env API_KEY_SECRET atau "endpoint-proxy-api-key-secret".
pub fn generate_api_key_with_machine(machine_id: &str) -> (String, String) {
    let key_id = generate_key_id();
    let crc = generate_crc(machine_id, &key_id);
    (format!("sk-{machine_id}-{key_id}-{crc}"), key_id)
}

fn generate_key_id() -> String {
    const CHARS: &[u8] = b"abcdefghijklmnopqrstuvwxyz0123456789";
    let mut s = String::with_capacity(6);
    for _ in 0..6 {
        // ponytail: Math.random() JS juga non-crypto; pakai waktu+pid mix.
        let n = (std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.subsec_nanos() as u64 ^ (d.as_secs() << 32) ^ std::process::id() as u64)
            .unwrap_or(0x9e3779b97f4a7c15))
            .wrapping_mul(0x2545F4914F6CDD1D)
            >> 32;
        s.push(CHARS[(n % 36) as usize] as char);
        std::thread::sleep(std::time::Duration::from_nanos(137));
    }
    s
}

fn generate_crc(machine_id: &str, key_id: &str) -> String {
    let secret = std::env::var("API_KEY_SECRET").unwrap_or_else(|_| "endpoint-proxy-api-key-secret".to_string());
    let digest = hmac_sha256(secret.as_bytes(), format!("{machine_id}{key_id}").as_bytes());
    let hex: String = digest.iter().map(|b| format!("{b:02x}")).collect();
    hex[..8].to_string()
}

fn hmac_sha256(key: &[u8], msg: &[u8]) -> [u8; 32] {
    let mut k: Vec<u8> = if key.len() > 64 { sha256(key).to_vec() } else { key.to_vec() };
    k.resize(64, 0);
    let ipad: Vec<u8> = k.iter().map(|b| b ^ 0x36).collect();
    let opad: Vec<u8> = k.iter().map(|b| b ^ 0x5c).collect();
    let mut inner = ipad;
    inner.extend_from_slice(msg);
    let inner_hash = sha256(&inner);
    let mut outer = opad;
    outer.extend_from_slice(&inner_hash);
    sha256(&outer)
}

// SHA-256 tangan (FIPS 180-4) — cukup untuk HMAC di atas.
fn sha256(data: &[u8]) -> [u8; 32] {
    const K: [u32; 64] = [
        0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4, 0xab1c5ed5,
        0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe, 0x9bdc06a7, 0xc19bf174,
        0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f, 0x4a7484aa, 0x5cb0a9dc, 0x76f988da,
        0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7, 0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967,
        0x27b70a85, 0x2e1b2138, 0x4d2c6dfc, 0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85,
        0xa2bfe8a1, 0xa81a664b, 0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070,
        0x19a4c116, 0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
        0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7, 0xc67178f2,
    ];
    let mut h: [u32; 8] = [0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab, 0x5be0cd19];
    let bit_len = (data.len() as u64).wrapping_mul(8);
    let mut msg = data.to_vec();
    msg.push(0x80);
    while msg.len() % 64 != 56 {
        msg.push(0);
    }
    msg.extend_from_slice(&bit_len.to_be_bytes());
    for chunk in msg.chunks_exact(64) {
        let mut w = [0u32; 64];
        for i in 0..16 {
            w[i] = u32::from_be_bytes([chunk[i * 4], chunk[i * 4 + 1], chunk[i * 4 + 2], chunk[i * 4 + 3]]);
        }
        for i in 16..64 {
            let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
            let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
            w[i] = w[i - 16].wrapping_add(s0).wrapping_add(w[i - 7]).wrapping_add(s1);
        }
        let (mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut hh) = (h[0], h[1], h[2], h[3], h[4], h[5], h[6], h[7]);
        for i in 0..64 {
            let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
            let ch = (e & f) ^ ((!e) & g);
            let t1 = hh.wrapping_add(s1).wrapping_add(ch).wrapping_add(K[i]).wrapping_add(w[i]);
            let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
            let maj = (a & b) ^ (a & c) ^ (b & c);
            let t2 = s0.wrapping_add(maj);
            hh = g; g = f; f = e; e = d.wrapping_add(t1); d = c; c = b; b = a; a = t1.wrapping_add(t2);
        }
        h[0] = h[0].wrapping_add(a); h[1] = h[1].wrapping_add(b); h[2] = h[2].wrapping_add(c); h[3] = h[3].wrapping_add(d);
        h[4] = h[4].wrapping_add(e); h[5] = h[5].wrapping_add(f); h[6] = h[6].wrapping_add(g); h[7] = h[7].wrapping_add(hh);
    }
    let mut out = [0u8; 32];
    for (i, v) in h.iter().enumerate() {
        out[i * 4..i * 4 + 4].copy_from_slice(&v.to_be_bytes());
    }
    out
}

pub fn module_name() -> &'static str {
    "src/lib/db/repos/apiKeysRepo.js"
}
