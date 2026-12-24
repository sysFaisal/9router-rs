//! One-time database migration: bootstrap `_meta`, pre-schema backup, additive
//! sync, and legacy JSON import guarded by `.migrated-from-json`.
//!
//! Uses a process-wide `MIGRATED` flag (switch to a per-pool set if multiple pools are added).
#![allow(dead_code)]

use std::collections::HashSet;
use std::sync::atomic::{AtomicBool, Ordering};

use anyhow::{Context, Result};
use serde_json::{Map, Value};
use sqlx::{Row, Sqlite, Transaction};

use super::backup::{backup_db_lite, backup_file, make_backup_dir, prune_old_backups};
use super::driver::DbPool;
use super::helpers::jsonCol::{get_str, now_iso, stringify_json};
use super::helpers::kvStore::upsert_kv;
use super::helpers::metaStore::{get_meta_sync, set_meta_sync};
use super::helpers::nullBytes::strip_null_bytes;
use super::migrations;
use super::paths;
use super::schema;
use super::version::get_app_version;

static MIGRATED: AtomicBool = AtomicBool::new(false);

/// Returned when a row-count check fails; rolls back and leaves legacy JSON/marker intact for retry.
#[derive(Debug)]
pub struct MigrationAborted {
    pub message: String,
    pub dropped_rows: Vec<Value>,
}

impl std::fmt::Display for MigrationAborted {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.message)
    }
}
impl std::error::Error for MigrationAborted {}

fn migrated_marker() -> std::path::PathBuf {
    paths::db_dir().join(".migrated-from-json")
}

/// Insert rows one by one and fail if COUNT(*) does not match `rows.len()`.
async fn import_with_assertion<F>(
    tx: &mut Transaction<'_, Sqlite>,
    table_name: &str,
    rows: &[Value],
    mut insert_fn: F,
) -> Result<(), MigrationAborted>
where
    F: AsyncFnMut(&mut Transaction<'_, Sqlite>, &Value) -> Result<(), String>,
{
    let mut dropped: Vec<Value> = Vec::new();
    for row in rows {
        match insert_fn(&mut *tx, row).await {
            Ok(()) => {}
            Err(reason) => {
                let mut meta = Map::new();
                for k in ["id", "provider", "name", "type"] {
                    if let Some(v) = row.get(k) {
                        meta.insert(k.to_string(), v.clone());
                    }
                }
                meta.insert("reason".to_string(), Value::String(reason));
                dropped.push(Value::Object(meta));
            }
        }
    }
    let count_sql = format!("SELECT COUNT(*) as c FROM {table_name}");
    let inserted: i64 = sqlx::query(&count_sql)
        .fetch_one(&mut **tx)
        .await
        .map(|r| r.get::<i64, _>("c"))
        .unwrap_or(0);
    if inserted as usize != rows.len() {
        eprintln!("[DB][migrate] {table_name} row-count mismatch: expected {}, got {}. Dropped: {dropped:?}", rows.len(), inserted);
        return Err(MigrationAborted {
            message: format!("{table_name} row-count mismatch: expected {}, got {inserted}", rows.len()),
            dropped_rows: dropped,
        });
    }
    Ok(())
}

fn read_json_safe(file: &std::path::Path) -> Option<Value> {
    let text = std::fs::read_to_string(file).ok()?;
    serde_json::from_str(&text).ok()
}

async fn is_fresh_db(db: &DbPool) -> bool {
    // _meta may not exist on a fresh DB.
    match sqlx::query("SELECT COUNT(*) as c FROM _meta").fetch_optional(db).await {
        Ok(Some(row)) => row.get::<i64, _>("c") == 0,
        _ => true,
    }
}

/// Run pending versioned migrations in order.
async fn run_versioned_migrations(db: &DbPool) -> Result<(usize, i64, i64)> {
    // Bootstrap _meta first so schemaVersion can be read.
    let meta_def = schema::tables().into_iter().find(|(n, _)| *n == "_meta").unwrap();
    sqlx::query(&schema::build_create_table_sql(meta_def.0, &meta_def.1))
        .execute(db)
        .await?;

    let current: i64 = get_meta_sync(db, "schemaVersion")
        .await?
        .and_then(|v| v.parse().ok())
        .unwrap_or(0);
    let target = migrations::latest_version();
    if current >= target {
        return Ok((0, current, current));
    }

    let pending: Vec<migrations::Migration> = migrations::migrations().into_iter().filter(|m| m.version > current).collect();
    let mut last_applied = current;
    for m in &pending {
        let mut tx = crate::db::driver::begin_immediate(db).await?;
        migrations::run_up(m.version, &mut tx).await?;
        set_meta_sync(&mut *tx, "schemaVersion", &m.version.to_string()).await?;
        tx.commit().await?;
        last_applied = m.version;
        println!("[DB][migrate] applied #{} {}", m.version, m.name);
    }
    Ok((pending.len(), current, last_applied))
}

/// Additively create missing tables, columns, and indexes.
pub async fn sync_schema_from_tables(db: &DbPool) -> Result<()> {
    for (table_name, def) in schema::tables() {
        // Create table if missing.
        sqlx::query(&schema::build_create_table_sql(table_name, &def)).execute(db).await?;

        // Add missing columns.
        let existing = sqlx::query(&format!("PRAGMA table_info({table_name})"))
            .fetch_all(db)
            .await?;
        let existing_names: HashSet<String> = existing.iter().map(|r| r.get::<String, _>("name")).collect();
        for (col_name, col_def) in &def.columns {
            if !existing_names.contains(*col_name) {
                // SQLite ADD COLUMN rejects PRIMARY KEY / UNIQUE constraints.
                let safe_def = strip_pk_unique(col_def);
                match sqlx::query(&format!("ALTER TABLE {table_name} ADD COLUMN {col_name} {safe_def}")).execute(db).await {
                    Ok(_) => println!("[DB][sync] +column {table_name}.{col_name}"),
                    Err(e) => eprintln!("[DB][sync] add column {table_name}.{col_name} failed: {e}"),
                }
            }
        }

        // Create missing indexes.
        for idx in &def.indexes {
            let _ = sqlx::query(idx).execute(db).await;
        }
    }
    Ok(())
}

fn strip_pk_unique(col_def: &str) -> String {
    // Strip PRIMARY KEY [AUTOINCREMENT] and UNIQUE clauses.
    let mut s = col_def.to_string();
    let lower = s.to_ascii_lowercase();
    if let Some(pos) = lower.find("primary key") {
        let mut end = pos + "primary key".len();
        if lower[end..].starts_with(" autoincrement") {
            end += " autoincrement".len();
        }
        s.replace_range(pos..end, "");
    }
    let lower = s.to_ascii_lowercase();
    if let Some(pos) = lower.find("unique") {
        s.replace_range(pos..pos + "unique".len(), "");
    }
    s.trim().to_string()
}

// Legacy JSON import (one-time)
fn strip_conn_fields(value: &Value) -> Map<String, Value> {
    super::helpers::jsonCol::strip_fields(value, &["id", "provider", "authType", "name", "email", "priority", "isActive", "createdAt", "updatedAt"])
        .as_object()
        .cloned()
        .unwrap_or_default()
}

async fn import_legacy_main(tx: &mut Transaction<'_, Sqlite>, data: &Value) -> Result<(), MigrationAborted> {
    if !data.is_object() {
        return Ok(());
    }
    if let Some(settings) = data.get("settings") {
        let _ = sqlx::query("INSERT INTO settings(id, data) VALUES(1, ?) ON CONFLICT(id) DO UPDATE SET data = excluded.data")
            .bind(strip_null_bytes(&stringify_json(settings)))
            .execute(&mut **tx)
            .await
            .map_err(|e| MigrationAborted { message: e.to_string(), dropped_rows: vec![] });
    }

    let now = now_iso();
    let rows_of = |key: &str| -> Vec<Value> {
        data.get(key).and_then(Value::as_array).cloned().unwrap_or_default()
    };

    import_with_assertion(tx, "providerConnections", &rows_of("providerConnections"), async |tx, c| {
        let rest = Value::Object(strip_conn_fields(c));
        let id = get_str(c, "id").unwrap_or("");
        let provider = get_str(c, "provider").unwrap_or("");
        sqlx::query("INSERT OR REPLACE INTO providerConnections(id, provider, authType, name, email, priority, isActive, data, createdAt, updatedAt) VALUES(?, ?, ?, ?, ?, ?, ?, ?, ?, ?)")
            .bind(id)
            .bind(provider)
            .bind(get_str(c, "authType").unwrap_or("oauth"))
            .bind(get_str(c, "name"))
            .bind(get_str(c, "email"))
            .bind(c.get("priority").and_then(Value::as_i64))
            .bind(if c.get("isActive").and_then(Value::as_bool) == Some(false) { 0 } else { 1 })
            .bind(stringify_json(&rest))
            .bind(get_str(c, "createdAt").unwrap_or(&now))
            .bind(get_str(c, "updatedAt").unwrap_or(&now))
            .execute(&mut **tx)
            .await
            .map(|_| ())
            .map_err(|e| e.to_string())
    })
    .await?;

    import_with_assertion(tx, "providerNodes", &rows_of("providerNodes"), async |tx, n| {
        let rest = Value::Object(super::helpers::jsonCol::strip_fields(n, &["id", "type", "name", "createdAt", "updatedAt"]).as_object().cloned().unwrap_or_default());
        sqlx::query("INSERT OR REPLACE INTO providerNodes(id, type, name, data, createdAt, updatedAt) VALUES(?, ?, ?, ?, ?, ?)")
            .bind(get_str(n, "id").unwrap_or(""))
            .bind(get_str(n, "type"))
            .bind(get_str(n, "name"))
            .bind(stringify_json(&rest))
            .bind(get_str(n, "createdAt").unwrap_or(&now))
            .bind(get_str(n, "updatedAt").unwrap_or(&now))
            .execute(&mut **tx)
            .await
            .map(|_| ())
            .map_err(|e| e.to_string())
    })
    .await?;

    import_with_assertion(tx, "proxyPools", &rows_of("proxyPools"), async |tx, p| {
        let rest = Value::Object(super::helpers::jsonCol::strip_fields(p, &["id", "isActive", "testStatus", "createdAt", "updatedAt"]).as_object().cloned().unwrap_or_default());
        sqlx::query("INSERT OR REPLACE INTO proxyPools(id, isActive, testStatus, data, createdAt, updatedAt) VALUES(?, ?, ?, ?, ?, ?)")
            .bind(get_str(p, "id").unwrap_or(""))
            .bind(if p.get("isActive").and_then(Value::as_bool) == Some(false) { 0 } else { 1 })
            .bind(get_str(p, "testStatus").unwrap_or("unknown"))
            .bind(stringify_json(&rest))
            .bind(get_str(p, "createdAt").unwrap_or(&now))
            .bind(get_str(p, "updatedAt").unwrap_or(&now))
            .execute(&mut **tx)
            .await
            .map(|_| ())
            .map_err(|e| e.to_string())
    })
    .await?;

    import_with_assertion(tx, "apiKeys", &rows_of("apiKeys"), async |tx, k| {
        sqlx::query("INSERT OR REPLACE INTO apiKeys(id, key, name, machineId, isActive, createdAt) VALUES(?, ?, ?, ?, ?, ?)")
            .bind(get_str(k, "id").unwrap_or(""))
            .bind(get_str(k, "key").unwrap_or(""))
            .bind(get_str(k, "name"))
            .bind(get_str(k, "machineId"))
            .bind(if k.get("isActive").and_then(Value::as_bool) == Some(false) { 0 } else { 1 })
            .bind(get_str(k, "createdAt").unwrap_or(&now))
            .execute(&mut **tx)
            .await
            .map(|_| ())
            .map_err(|e| e.to_string())
    })
    .await?;

    import_with_assertion(tx, "combos", &rows_of("combos"), async |tx, c| {
        let models = c.get("models").cloned().unwrap_or(Value::Array(vec![]));
        sqlx::query("INSERT OR REPLACE INTO combos(id, name, kind, models, createdAt, updatedAt) VALUES(?, ?, ?, ?, ?, ?)")
            .bind(get_str(c, "id").unwrap_or(""))
            .bind(get_str(c, "name").unwrap_or(""))
            .bind(get_str(c, "kind"))
            .bind(stringify_json(&models))
            .bind(get_str(c, "createdAt").unwrap_or(&now))
            .bind(get_str(c, "updatedAt").unwrap_or(&now))
            .execute(&mut **tx)
            .await
            .map(|_| ())
            .map_err(|e| e.to_string())
    })
    .await?;

    kv_import(tx, "modelAliases", data.get("modelAliases")).await.map_err(aborted)?;
    if let Some(arr) = data.get("customModels").and_then(Value::as_array) {
        for m in arr {
            let k = format!("{}|{}|{}", get_str(m, "providerAlias").unwrap_or(""), get_str(m, "id").unwrap_or(""), get_str(m, "type").unwrap_or("llm"));
            upsert_kv(&mut **tx, "customModels", &k, &stringify_json(m)).await.map_err(aborted)?;
        }
    }
    kv_import(tx, "mitmAlias", data.get("mitmAlias")).await.map_err(aborted)?;
    kv_import(tx, "pricing", data.get("pricing")).await.map_err(aborted)?;
    Ok(())
}

fn aborted(e: anyhow::Error) -> MigrationAborted {
    MigrationAborted { message: e.to_string(), dropped_rows: vec![] }
}

async fn kv_import(tx: &mut Transaction<'_, Sqlite>, scope: &str, obj: Option<&Value>) -> Result<()> {
    if let Some(m) = obj.and_then(Value::as_object) {
        for (k, v) in m {
            upsert_kv(&mut **tx, scope, k, &stringify_json(v)).await?;
        }
    }
    Ok(())
}

async fn import_legacy_usage(tx: &mut Transaction<'_, Sqlite>, data: &Value) -> Result<()> {
    if !data.is_object() {
        return Ok(());
    }
    let now = now_iso();
    if let Some(hist) = data.get("history").and_then(Value::as_array) {
        for e in hist {
            let t = e.get("tokens").cloned().unwrap_or(Value::Null);
            let prompt = t.get("prompt_tokens").and_then(Value::as_i64).or_else(|| t.get("input_tokens").and_then(Value::as_i64)).unwrap_or(0);
            let completion = t.get("completion_tokens").and_then(Value::as_i64).or_else(|| t.get("output_tokens").and_then(Value::as_i64)).unwrap_or(0);
            sqlx::query("INSERT INTO usageHistory(timestamp, provider, model, connectionId, apiKey, endpoint, promptTokens, completionTokens, cost, status, tokens, meta) VALUES(?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)")
                .bind(get_str(e, "timestamp").unwrap_or(&now))
                .bind(get_str(e, "provider"))
                .bind(get_str(e, "model"))
                .bind(get_str(e, "connectionId"))
                .bind(get_str(e, "apiKey"))
                .bind(get_str(e, "endpoint"))
                .bind(prompt)
                .bind(completion)
                .bind(e.get("cost").and_then(Value::as_f64).unwrap_or(0.0))
                .bind(get_str(e, "status").unwrap_or("ok"))
                .bind(stringify_json(&t))
                .bind(stringify_json(&Value::Object(Map::new())))
                .execute(&mut **tx)
                .await?;
        }
    }
    if let Some(daily) = data.get("dailySummary").and_then(Value::as_object) {
        for (date_key, day) in daily {
            upsert_daily(tx, date_key, day).await?;
        }
    }
    if let Some(n) = data.get("totalRequestsLifetime").and_then(Value::as_i64) {
        set_meta_sync(&mut **tx, "totalRequestsLifetime", &n.to_string()).await?;
    }
    Ok(())
}

async fn upsert_daily(tx: &mut Transaction<'_, Sqlite>, date_key: &str, day: &Value) -> Result<()> {
    sqlx::query("INSERT OR REPLACE INTO usageDaily(dateKey, data) VALUES(?, ?)")
        .bind(date_key)
        .bind(stringify_json(day))
        .execute(&mut **tx)
        .await?;
    Ok(())
}

async fn import_legacy_disabled(tx: &mut Transaction<'_, Sqlite>, data: &Value) -> Result<()> {
    let Some(disabled) = data.get("disabled").and_then(Value::as_object) else { return Ok(()) };
    for (provider, ids) in disabled {
        let arr = ids.as_array().cloned().unwrap_or_default();
        upsert_kv(&mut **tx, "disabledModels", provider, &stringify_json(&Value::Array(arr))).await?;
    }
    Ok(())
}

async fn import_legacy_details(tx: &mut Transaction<'_, Sqlite>, data: &Value) -> Result<()> {
    let Some(records) = data.get("records").and_then(Value::as_array) else { return Ok(()) };
    let now = now_iso();
    for r in records {
        sqlx::query("INSERT OR REPLACE INTO requestDetails(id, timestamp, provider, model, connectionId, status, data) VALUES(?, ?, ?, ?, ?, ?, ?)")
            .bind(get_str(r, "id").unwrap_or(""))
            .bind(get_str(r, "timestamp").unwrap_or(&now))
            .bind(get_str(r, "provider"))
            .bind(get_str(r, "model"))
            .bind(get_str(r, "connectionId"))
            .bind(get_str(r, "status"))
            .bind(stringify_json(r))
            .execute(&mut **tx)
            .await?;
    }
    Ok(())
}

/// Run migrations, additive schema sync, and optional legacy JSON import once.
pub async fn run_migration_once(db: &DbPool) -> Result<()> {
    if MIGRATED.swap(true, Ordering::SeqCst) {
        return Ok(());
    }

    // Check freshness before writing _meta.
    let fresh = is_fresh_db(db).await;

    // Prune stale backups on boot.
    prune_old_backups();

    // Bootstrap _meta to read backupSchemaVersion.
    let meta_def = schema::tables().into_iter().find(|(n, _)| *n == "_meta").unwrap();
    sqlx::query(&schema::build_create_table_sql(meta_def.0, &meta_def.1)).execute(db).await?;

    // Back up the DB before mutating an existing schema.
    let stored_schema_ver: i64 = get_meta_sync(db, "backupSchemaVersion")
        .await?
        .and_then(|v| v.parse().ok())
        .unwrap_or(0);
    let schema_changing = !fresh && stored_schema_ver < schema::SCHEMA_VERSION;
    if schema_changing {
        match make_backup_dir(&format!("schema-{stored_schema_ver}-to-{}", schema::SCHEMA_VERSION)) {
            dir => match backup_db_lite(db, &dir, "data.sqlite").await {
                Ok(_) => {
                    prune_old_backups();
                    println!("[DB][migrate] pre-schema backup {stored_schema_ver} → {}: {}", schema::SCHEMA_VERSION, dir.display());
                }
                Err(e) => eprintln!("[DB][migrate] pre-schema backup failed (continuing): {e}"),
            },
        }
    }

    // 1. Versioned migrations.
    let _mig_info = run_versioned_migrations(db).await?;

    // 2. Additive schema sync.
    sync_schema_from_tables(db).await?;

    // Refresh planner stats after schema changes or if sqlite_stat1 is missing.
    let has_stat1 = sqlx::query("SELECT 1 FROM sqlite_master WHERE type = 'table' AND name = 'sqlite_stat1'")
        .fetch_optional(db)
        .await
        .ok()
        .flatten()
        .is_some();
    if schema_changing || (!fresh && !has_stat1) {
        if let Err(e) = sqlx::query("ANALYZE").execute(db).await {
            eprintln!("[DB][migrate] ANALYZE failed (continuing): {e}");
        }
    }

    // Record schema version so subsequent boots skip the backup.
    set_meta_sync(db, "backupSchemaVersion", &schema::SCHEMA_VERSION.to_string()).await?;

    // 3. One-time legacy JSON import (fresh DB only).
    let legacy = paths::legacy_files();
    let already_imported = migrated_marker().exists();
    let legacy_main = read_json_safe(&legacy.main);
    let legacy_usage = read_json_safe(&legacy.usage);
    let legacy_disabled = read_json_safe(&legacy.disabled);
    let legacy_details = read_json_safe(&legacy.details);
    let has_legacy = legacy_main.is_some() || legacy_usage.is_some() || legacy_disabled.is_some() || legacy_details.is_some();

    if fresh && has_legacy && !already_imported {
        let t0 = std::time::Instant::now();
        let backup_dir = make_backup_dir("migrate-from-json");
        for f in [&legacy.main, &legacy.usage, &legacy.disabled, &legacy.details] {
            backup_file(f, &backup_dir, None);
        }

        let mut tx = crate::db::driver::begin_immediate(db).await?;
        let tx_result: Result<(), MigrationAborted> = async {
            if let Some(d) = &legacy_main {
                import_legacy_main(&mut tx, d).await?;
            }
            if let Some(d) = &legacy_usage {
                import_legacy_usage(&mut tx, d).await.map_err(aborted)?;
            }
            if let Some(d) = &legacy_disabled {
                import_legacy_disabled(&mut tx, d).await.map_err(aborted)?;
            }
            if let Some(d) = &legacy_details {
                import_legacy_details(&mut tx, d).await.map_err(aborted)?;
            }
            set_meta_sync(&mut *tx, "appVersion", get_app_version()).await.map_err(aborted)?;
            set_meta_sync(&mut *tx, "backupSchemaVersion", &schema::SCHEMA_VERSION.to_string()).await.map_err(aborted)?;
            set_meta_sync(&mut *tx, "migratedAt", &now_iso()).await.map_err(aborted)?;
            Ok(())
        }
        .await;

        match tx_result {
            Ok(()) => {
                tx.commit().await?;
                super::repos::settingsRepo::invalidate_settings_cache(db);
                let _ = std::fs::write(migrated_marker(), now_iso());
                prune_old_backups();
                println!("[DB][migrate] JSON → SQLite in {}ms | legacy JSON kept at DATA_DIR | backup: {}", t0.elapsed().as_millis(), backup_dir.display());
                return Ok(());
            }
            Err(e) => {
                // Roll back; keep legacy JSON and omit marker.
                let _ = tx.rollback().await;
                if e.message.contains("row-count mismatch") {
                    eprintln!("[DB][migrate] aborted: {} | legacy JSON kept | backup: {}", e.message, backup_dir.display());
                    return Ok(());
                }
                return Err(e).context("legacy JSON import failed");
            }
        }
    }

    // Informational only; app version bumps do not trigger backups.
    let new_ver = get_app_version();
    let old_ver = get_meta_sync(db, "appVersion").await?;
    if old_ver.as_deref() != Some(new_ver) {
        set_meta_sync(db, "appVersion", new_ver).await?;
    }
    Ok(())
}

pub fn reset_migrated_flag_for_tests() {
    MIGRATED.store(false, Ordering::SeqCst);
}

pub fn module_name() -> &'static str {
    "src/lib/db/migrate.js"
}
