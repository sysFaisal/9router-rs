//! Request details repository with buffered async flushing.
//!
//! Uses an in-process buffer flushed by a spawned Tokio task with no shutdown hook.
//! Observability config is cached for 5s.
#![allow(dead_code)]

use std::sync::Mutex;
use std::time::{Duration, Instant};

use anyhow::Result;
use serde_json::{json, Map, Value};
use sqlx::Row;

use super::super::driver::DbPool;
use super::super::helpers::jsonCol::{get_str, now_iso, parse_json, stringify_json};
use super::super::helpers::nullBytes::strip_null_bytes;
use super::settingsRepo;

const DEFAULT_MAX_RECORDS: i64 = 200;
const DEFAULT_BATCH_SIZE: usize = 20;
const DEFAULT_FLUSH_INTERVAL_MS: u64 = 5000;
const DEFAULT_MAX_JSON_SIZE: usize = 5 * 1024;
const CONFIG_CACHE_TTL: Duration = Duration::from_millis(5000);

#[derive(Debug, Clone)]
struct ObservabilityConfig {
    enabled: bool,
    max_records: i64,
    batch_size: usize,
    flush_interval_ms: u64,
    max_json_size: usize,
}

struct ConfigCache {
    value: Option<ObservabilityConfig>,
    cached_at: Option<Instant>,
}

static CONFIG_CACHE: Mutex<ConfigCache> = Mutex::new(ConfigCache { value: None, cached_at: None });
static WRITE_BUFFER: Mutex<Vec<Value>> = Mutex::new(Vec::new());
static FLUSH_SPAWNED: Mutex<bool> = Mutex::new(false);

fn env_int(name: &str, default: i64) -> i64 {
    std::env::var(name).ok().and_then(|v| v.parse().ok()).unwrap_or(default)
}

async fn get_observability_config(db: &DbPool) -> ObservabilityConfig {
    {
        let lock = CONFIG_CACHE.lock().unwrap();
        if let (Some(c), Some(at)) = (&lock.value, lock.cached_at) {
            if at.elapsed() < CONFIG_CACHE_TTL {
                return c.clone();
            }
        }
    }
    // On cache miss, a settings read error disables observability rather than failing.
    let config = match settingsRepo::get_settings(db).await {
        Ok(settings) => build_config(&settings),
        Err(_) => ObservabilityConfig {
            enabled: false,
            max_records: DEFAULT_MAX_RECORDS,
            batch_size: DEFAULT_BATCH_SIZE,
            flush_interval_ms: DEFAULT_FLUSH_INTERVAL_MS,
            max_json_size: DEFAULT_MAX_JSON_SIZE,
        },
    };
    if let Ok(mut c) = CONFIG_CACHE.lock() {
        c.value = Some(config.clone());
        c.cached_at = Some(Instant::now());
    }
    config
}

fn build_config(settings: &Value) -> ObservabilityConfig {
    let get = |k: &str| settings.get(k).and_then(Value::as_f64).map(|v| v as i64);
    if let Ok(v) = std::env::var("ENABLE_REQUEST_LOGS") {
        return ObservabilityConfig {
            enabled: v.to_lowercase() == "true",
            max_records: get("observabilityMaxRecords").filter(|n| *n != 0).unwrap_or_else(|| env_int("OBSERVABILITY_MAX_RECORDS", DEFAULT_MAX_RECORDS)),
            batch_size: get("observabilityBatchSize").filter(|n| *n != 0).unwrap_or_else(|| env_int("OBSERVABILITY_BATCH_SIZE", DEFAULT_BATCH_SIZE as i64)) as usize,
            flush_interval_ms: get("observabilityFlushIntervalMs").filter(|n| *n != 0).unwrap_or_else(|| env_int("OBSERVABILITY_FLUSH_INTERVAL_MS", DEFAULT_FLUSH_INTERVAL_MS as i64)) as u64,
            max_json_size: (get("observabilityMaxJsonSize").filter(|n| *n != 0).unwrap_or_else(|| env_int("OBSERVABILITY_MAX_JSON_SIZE", 5)) as usize) * 1024,
        };
    }
    let env_fallback = std::env::var("OBSERVABILITY_ENABLED").map(|v| v != "false").unwrap_or(true);
    let enabled = match settings.get("enableObservability").and_then(Value::as_bool) {
        Some(b) => b,
        None => env_fallback,
    };
    ObservabilityConfig {
        enabled,
        max_records: get("observabilityMaxRecords").filter(|n| *n != 0).unwrap_or_else(|| env_int("OBSERVABILITY_MAX_RECORDS", DEFAULT_MAX_RECORDS)),
        batch_size: get("observabilityBatchSize").filter(|n| *n != 0).unwrap_or_else(|| env_int("OBSERVABILITY_BATCH_SIZE", DEFAULT_BATCH_SIZE as i64)) as usize,
        flush_interval_ms: get("observabilityFlushIntervalMs").filter(|n| *n != 0).unwrap_or_else(|| env_int("OBSERVABILITY_FLUSH_INTERVAL_MS", DEFAULT_FLUSH_INTERVAL_MS as i64)) as u64,
        max_json_size: (get("observabilityMaxJsonSize").filter(|n| *n != 0).unwrap_or_else(|| env_int("OBSERVABILITY_MAX_JSON_SIZE", 5)) as usize) * 1024,
    }
}

/// Strips sensitive header keys before persistence.
pub fn sanitize_headers(headers: &Value) -> Value {
    let Some(obj) = headers.as_object() else { return json!({}) };
    let sensitive = ["authorization", "x-api-key", "cookie", "token", "api-key"];
    let mut out = Map::new();
    for (k, v) in obj {
        let lk = k.to_lowercase();
        if sensitive.iter().any(|s| lk.contains(s)) {
            continue;
        }
        out.insert(k.clone(), v.clone());
    }
    Value::Object(out)
}

fn generate_detail_id(model: Option<&str>) -> String {
    let timestamp = now_iso();
    let random = random36_6();
    let model_part = match model {
        Some(m) if !m.is_empty() => m.chars().map(|c| if c.is_ascii_alphanumeric() || c == '-' { c } else { '-' }).collect::<String>(),
        _ => "unknown".to_string(),
    };
    format!("{timestamp}-{random}-{model_part}")
}

fn random36_6() -> String {
    const CHARS: &[u8] = b"0123456789abcdefghijklmnopqrstuvwxyz";
    let mut n = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos() as u64 ^ (std::process::id() as u64) << 17)
        .unwrap_or(0x2545F491);
    let mut s = String::with_capacity(6);
    for _ in 0..6 {
        n = n.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        s.push(CHARS[((n >> 33) % 36) as usize] as char);
    }
    s
}

fn truncate_field(obj: &Value, max_size: usize) -> Value {
    let s = stringify_json(obj);
    if s.len() > max_size {
        json!({
            "_truncated": true,
            "_originalSize": s.len(),
            "_preview": s.chars().take(200).collect::<String>(),
        })
    } else {
        obj.clone()
    }
}

fn ensure_flush_task(db: DbPool, interval_ms: u64) {
    let mut spawned = FLUSH_SPAWNED.lock().unwrap();
    if *spawned {
        return;
    }
    *spawned = true;
    tokio::spawn(async move {
        loop {
            tokio::time::sleep(Duration::from_millis(interval_ms.max(50))).await;
            if let Err(e) = flush_to_database(&db).await {
                eprintln!("[requestDetailsRepo] flush err: {e}");
            }
        }
    });
}

async fn flush_to_database(db: &DbPool) -> Result<()> {
    // Drain entire buffer (loop in case more pushed during sleep)
    loop {
        let items: Vec<Value> = {
            let mut buf = WRITE_BUFFER.lock().unwrap();
            if buf.is_empty() {
                break;
            }
            std::mem::take(&mut *buf)
        };
        let config = get_observability_config(db).await;

        let mut tx = crate::db::driver::begin_immediate(db).await?;
        for item in &items {
            let mut item = item.clone();
            let id = match get_str(&item, "id") {
                Some(s) if !s.is_empty() => s.to_string(),
                _ => {
                    let v = generate_detail_id(get_str(&item, "model"));
                    item.as_object_mut().unwrap().insert("id".into(), Value::String(v.clone()));
                    v
                }
            };
            let timestamp = match get_str(&item, "timestamp") {
                Some(s) if !s.is_empty() => s.to_string(),
                _ => {
                    let v = now_iso();
                    item.as_object_mut().unwrap().insert("timestamp".into(), Value::String(v.clone()));
                    v
                }
            };
            if let Some(req) = item.get_mut("request").and_then(Value::as_object_mut) {
                if let Some(h) = req.get("headers").cloned() {
                    let clean = sanitize_headers(&h);
                    req.insert("headers".into(), clean);
                }
            }
            let null_if_missing = |k: &str| item.get(k).cloned().filter(|v| !v.is_null()).unwrap_or(Value::Null);
            let record = json!({
                "id": id,
                "provider": null_if_missing("provider"),
                "model": null_if_missing("model"),
                "connectionId": null_if_missing("connectionId"),
                "timestamp": timestamp,
                "status": null_if_missing("status"),
                "latency": item.get("latency").cloned().unwrap_or(json!({})),
                "tokens": item.get("tokens").cloned().unwrap_or(json!({})),
                "request": truncate_field(&item.get("request").cloned().unwrap_or(json!({})), config.max_json_size),
                "providerRequest": truncate_field(&item.get("providerRequest").cloned().unwrap_or(json!({})), config.max_json_size),
                "providerResponse": truncate_field(&item.get("providerResponse").cloned().unwrap_or(json!({})), config.max_json_size),
                "response": truncate_field(&item.get("response").cloned().unwrap_or(json!({})), config.max_json_size),
                "pxpipe": item.get("pxpipe").cloned().unwrap_or(Value::Null),
            });
            sqlx::query("INSERT INTO requestDetails(id, timestamp, provider, model, connectionId, status, data) VALUES(?, ?, ?, ?, ?, ?, ?) ON CONFLICT(id) DO UPDATE SET timestamp = excluded.timestamp, provider = excluded.provider, model = excluded.model, connectionId = excluded.connectionId, status = excluded.status, data = excluded.data")
                .bind(strip_null_bytes(record.get("id").unwrap().as_str().unwrap_or("")))
                .bind(strip_null_bytes(record.get("timestamp").unwrap().as_str().unwrap_or("")))
                .bind(record.get("provider").and_then(Value::as_str).map(strip_null_bytes))
                .bind(record.get("model").and_then(Value::as_str).map(strip_null_bytes))
                .bind(record.get("connectionId").and_then(Value::as_str).map(strip_null_bytes))
                .bind(record.get("status").and_then(Value::as_str).map(strip_null_bytes))
                .bind(strip_null_bytes(&stringify_json(&record)))
                .execute(&mut *tx)
                .await?;
        }
        let cnt = sqlx::query("SELECT COUNT(*) as c FROM requestDetails").fetch_optional(&mut *tx).await?;
        let count: i64 = cnt.as_ref().map(|r| r.get::<i64, _>("c")).unwrap_or(0);
        if count > config.max_records {
            sqlx::query("DELETE FROM requestDetails WHERE id IN (SELECT id FROM requestDetails ORDER BY timestamp ASC LIMIT ?)")
                .bind(count - config.max_records)
                .execute(&mut *tx)
                .await?;
        }
        tx.commit().await?;
    }
    Ok(())
}

/// Buffers a request detail record and flushes when batch size or interval is reached.
pub async fn save_request_detail(db: &DbPool, detail: &Value) -> Result<()> {
    let config = get_observability_config(db).await;
    if !config.enabled {
        return Ok(());
    }
    let len = {
        let mut buf = WRITE_BUFFER.lock().unwrap();
        buf.push(detail.clone());
        buf.len()
    };
    ensure_flush_task(db.clone(), config.flush_interval_ms);
    if len >= config.batch_size {
        flush_to_database(db).await?;
    }
    Ok(())
}

pub fn buffer_len_for_test() -> usize {
    WRITE_BUFFER.lock().unwrap().len()
}

/// Filter options for `get_request_details`.
#[derive(Debug, Clone, Default)]
pub struct RequestDetailsFilter {
    pub provider: Option<String>,
    pub model: Option<String>,
    pub connection_id: Option<String>,
    pub status: Option<String>,
    pub start_date: Option<String>,
    pub end_date: Option<String>,
    pub page: Option<i64>,
    pub page_size: Option<i64>,
}

/// Returns paginated request details (`{ details, pagination }`).
pub async fn get_request_details(db: &DbPool, filter: &RequestDetailsFilter) -> Result<Value> {
    let mut conds: Vec<String> = Vec::new();
    let mut binds: Vec<Value> = Vec::new();
    let mut add = |conds: &mut Vec<String>, binds: &mut Vec<Value>, clause: &str, val: &str| {
        conds.push(clause.to_string());
        binds.push(Value::String(val.to_string()));
    };
    if let Some(p) = &filter.provider {
        if !p.is_empty() { add(&mut conds, &mut binds, "provider = ?", p); }
    }
    if let Some(m) = &filter.model {
        if !m.is_empty() { add(&mut conds, &mut binds, "model = ?", m); }
    }
    if let Some(c) = &filter.connection_id {
        if !c.is_empty() { add(&mut conds, &mut binds, "connectionId = ?", c); }
    }
    if let Some(s) = &filter.status {
        if !s.is_empty() { add(&mut conds, &mut binds, "status = ?", s); }
    }
    if let Some(sd) = &filter.start_date {
        if !sd.is_empty() { add(&mut conds, &mut binds, "timestamp >= ?", sd); }
    }
    if let Some(ed) = &filter.end_date {
        if !ed.is_empty() { add(&mut conds, &mut binds, "timestamp <= ?", ed); }
    }
    let where_sql = if conds.is_empty() { String::new() } else { format!("WHERE {}", conds.join(" AND ")) };

    let count_sql = format!("SELECT COUNT(*) as c FROM requestDetails {where_sql}");
    let mut count_q = sqlx::query(&count_sql);
    for b in &binds {
        count_q = count_q.bind(b.as_str().unwrap_or(""));
    }
    let cnt_row = count_q.fetch_optional(db).await?;
    let total_items: i64 = cnt_row.as_ref().map(|r| r.get::<i64, _>("c")).unwrap_or(0);

    let page = filter.page.unwrap_or(1);
    let page_size = filter.page_size.unwrap_or(50);
    let total_pages = if page_size > 0 { (total_items + page_size - 1) / page_size } else { 0 };
    let offset = (page - 1) * page_size;

    let rows_sql = format!("SELECT data FROM requestDetails {where_sql} ORDER BY timestamp DESC LIMIT ? OFFSET ?");
    let mut rows_q = sqlx::query(&rows_sql);
    for b in &binds {
        rows_q = rows_q.bind(b.as_str().unwrap_or(""));
    }
    let rows = rows_q.bind(page_size).bind(offset).fetch_all(db).await?;
    let details: Vec<Value> = rows.iter().map(|r| parse_json(Some(&r.get::<String, _>("data")), json!({}))).collect();

    Ok(json!({
        "details": details,
        "pagination": {
            "page": page,
            "pageSize": page_size,
            "totalItems": total_items,
            "totalPages": total_pages,
            "hasNext": page < total_pages,
            "hasPrev": page > 1,
        },
    }))
}

/// Returns sorted distinct provider names from stored request details.
pub async fn get_distinct_providers(db: &DbPool) -> Result<Vec<String>> {
    let rows = sqlx::query("SELECT DISTINCT provider FROM requestDetails WHERE provider IS NOT NULL ORDER BY provider ASC")
        .fetch_all(db)
        .await?;
    Ok(rows.iter().map(|r| r.get::<String, _>("provider")).collect())
}

/// Returns a request detail record by ID.
pub async fn get_request_detail_by_id(db: &DbPool, id: &str) -> Result<Option<Value>> {
    let row = sqlx::query("SELECT data FROM requestDetails WHERE id = ?").bind(id).fetch_optional(db).await?;
    Ok(match row {
        Some(r) => Some(parse_json(Some(&r.get::<String, _>("data")), Value::Null)),
        None => None,
    })
}

pub fn module_name() -> &'static str {
    "src/lib/db/repos/requestDetailsRepo.js"
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Regression: request details must persist when observability is enabled
    /// (the chat path previously never wired `save_request_detail`).
    #[tokio::test]
    async fn save_request_detail_flushes_when_enabled() {
        let dir = std::env::temp_dir().join(format!("9r-rd-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let file = dir.join("data.sqlite");
        let db = crate::db::driver::opts_pool(file)
            .await
            .expect("open db");
        crate::db::migrate::sync_schema_from_tables(&db)
            .await
            .expect("sync schema");
        settingsRepo::update_settings(
            &db,
            &json!({
                "enableObservability": true,
                "observabilityFlushIntervalMs": 50,
            }),
        )
        .await
        .expect("enable observability");

        let detail = json!({
            "id": "test-detail-1",
            "provider": "test-provider",
            "model": "test-model",
            "connectionId": "test-conn",
            "timestamp": "2026-01-01T00:00:00.000Z",
            "status": "success",
            "latency": {"ttft": 1, "total": 2},
            "tokens": {"prompt_tokens": 3, "completion_tokens": 4},
            "request": {},
            "response": {},
        });
        save_request_detail(&db, &detail).await.expect("save detail");
        tokio::time::sleep(Duration::from_millis(400)).await;

        let count: i64 = sqlx::query("SELECT COUNT(*) as c FROM requestDetails")
            .fetch_one(&db)
            .await
            .expect("count")
            .get("c");
        assert_eq!(count, 1);

        let found = get_request_detail_by_id(&db, "test-detail-1")
            .await
            .expect("read")
            .expect("row");
        assert_eq!(found["model"], "test-model");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
