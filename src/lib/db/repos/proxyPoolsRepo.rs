//! Port dari 9router `src/lib/db/repos/proxyPoolsRepo.js`:
//! getProxyPools, getProxyPoolById, createProxyPool, updateProxyPool,
//! deleteProxyPool. Mapping snake_case seperti repo lain.
#![allow(dead_code)]

use anyhow::Result;
use serde_json::{Map, Value};
use sqlx::{Row, Sqlite, Transaction};

use super::super::driver::DbPool;
use super::super::helpers::jsonCol::{get_str, now_iso, obj_or_empty, parse_json, strip_fields, stringify_json};
use super::super::helpers::nullBytes::strip_null_bytes;

#[derive(Debug, Clone)]
pub struct PoolRow {
    pub id: String,
    pub is_active: i64,
    pub test_status: Option<String>,
    pub data: String,
    pub created_at: String,
    pub updated_at: String,
}

fn map_row(row: &sqlx::sqlite::SqliteRow) -> PoolRow {
    PoolRow {
        id: row.get::<String, _>("id"),
        is_active: row.get::<i64, _>("isActive"),
        test_status: row.get::<Option<String>, _>("testStatus"),
        data: row.get::<String, _>("data"),
        created_at: row.get::<String, _>("createdAt"),
        updated_at: row.get::<String, _>("updatedAt"),
    }
}

fn row_to_pool(row: &PoolRow) -> Value {
    let extra = parse_json(Some(&row.data), Value::Object(Map::new()));
    let mut out = obj_or_empty(&extra);
    out.insert("id".into(), Value::String(row.id.clone()));
    out.insert("isActive".into(), Value::Bool(row.is_active == 1));
    out.insert("testStatus".into(), row.test_status.clone().map(Value::String).unwrap_or(Value::Null));
    out.insert("createdAt".into(), Value::String(row.created_at.clone()));
    out.insert("updatedAt".into(), Value::String(row.updated_at.clone()));
    Value::Object(out)
}

async fn upsert(tx: &mut Transaction<'_, Sqlite>, p: &Value) -> Result<()> {
    let rest = strip_fields(p, &["id", "isActive", "testStatus", "createdAt", "updatedAt"]);
    sqlx::query(
        "INSERT INTO proxyPools(id, isActive, testStatus, data, createdAt, updatedAt) VALUES(?, ?, ?, ?, ?, ?) ON CONFLICT(id) DO UPDATE SET isActive=excluded.isActive, testStatus=excluded.testStatus, data=excluded.data, updatedAt=excluded.updatedAt",
    )
    .bind(strip_null_bytes(get_str(p, "id").unwrap_or("")))
    .bind(if p.get("isActive").and_then(Value::as_bool) == Some(false) { 0 } else { 1 })
    .bind(get_str(p, "testStatus").map(strip_null_bytes))
    .bind(strip_null_bytes(&stringify_json(&rest)))
    .bind(strip_null_bytes(get_str(p, "createdAt").unwrap_or("")))
    .bind(strip_null_bytes(get_str(p, "updatedAt").unwrap_or("")))
    .execute(&mut **tx)
    .await?;
    Ok(())
}

const COLUMNS: &str = "id, isActive, testStatus, data, createdAt, updatedAt";

/// `getProxyPools(filter = {})` — isActive / testStatus; sort updatedAt DESC.
pub async fn get_proxy_pools(db: &DbPool, filter: &Value) -> Result<Vec<Value>> {
    let mut where_clauses: Vec<&str> = Vec::new();
    let mut binds: Vec<Value> = Vec::new();
    if let Some(a) = filter.get("isActive").and_then(Value::as_bool) {
        where_clauses.push("isActive = ?");
        binds.push(Value::Number(if a { 1.into() } else { 0.into() }));
    }
    if let Some(t) = filter.get("testStatus").and_then(Value::as_str) {
        if !t.is_empty() {
            where_clauses.push("testStatus = ?");
            binds.push(Value::String(t.to_string()));
        }
    }
    let sql = if where_clauses.is_empty() {
        format!("SELECT {COLUMNS} FROM proxyPools")
    } else {
        format!("SELECT {COLUMNS} FROM proxyPools WHERE {}", where_clauses.join(" AND "))
    };
    let mut q = sqlx::query(&sql);
    for b in &binds {
        q = match b {
            Value::String(s) => q.bind(s.clone()),
            Value::Number(n) => q.bind(n.as_i64().unwrap_or(0)),
            _ => q.bind(None::<String>),
        };
    }
    let rows = q.fetch_all(db).await?;
    let mut list: Vec<Value> = rows.iter().map(map_row).map(|r| row_to_pool(&r)).collect();
    list.sort_by(|a, b| {
        get_str(b, "updatedAt").unwrap_or("").cmp(get_str(a, "updatedAt").unwrap_or(""))
    });
    Ok(list)
}

/// `getProxyPoolById(id)`
pub async fn get_proxy_pool_by_id(db: &DbPool, id: &str) -> Result<Option<Value>> {
    let row = sqlx::query(&format!("SELECT {COLUMNS} FROM proxyPools WHERE id = ?"))
        .bind(id)
        .fetch_optional(db)
        .await?;
    Ok(row.as_ref().map(|r| row_to_pool(&map_row(r))))
}

/// `createProxyPool(data)`
pub async fn create_proxy_pool(db: &DbPool, data: &Value) -> Result<Value> {
    let now = now_iso();
    let mut pool = Map::new();
    pool.insert(
        "id".into(),
        Value::String(get_str(data, "id").map(|s| s.to_string()).unwrap_or_else(|| uuid::Uuid::new_v4().to_string())),
    );
    pool.insert("name".into(), data.get("name").cloned().unwrap_or(Value::Null));
    pool.insert("proxyUrl".into(), data.get("proxyUrl").cloned().unwrap_or(Value::Null));
    pool.insert(
        "noProxy".into(),
        Value::String(get_str(data, "noProxy").unwrap_or("").to_string()),
    );
    pool.insert(
        "type".into(),
        Value::String(get_str(data, "type").unwrap_or("http").to_string()),
    );
    pool.insert(
        "isActive".into(),
        Value::Bool(data.get("isActive").and_then(Value::as_bool).unwrap_or(true)),
    );
    pool.insert(
        "strictProxy".into(),
        Value::Bool(data.get("strictProxy").and_then(Value::as_bool) == Some(true)),
    );
    pool.insert(
        "testStatus".into(),
        Value::String(get_str(data, "testStatus").unwrap_or("unknown").to_string()),
    );
    pool.insert("lastTestedAt".into(), data.get("lastTestedAt").cloned().unwrap_or(Value::Null));
    pool.insert("lastError".into(), data.get("lastError").cloned().unwrap_or(Value::Null));
    pool.insert("createdAt".into(), Value::String(now.clone()));
    pool.insert("updatedAt".into(), Value::String(now));
    let pool = Value::Object(pool);
    let mut tx = crate::db::driver::begin_immediate(db).await?;
    upsert(&mut tx, &pool).await?;
    tx.commit().await?;
    Ok(pool)
}

/// `updateProxyPool(id, data)`
pub async fn update_proxy_pool(db: &DbPool, id: &str, data: &Value) -> Result<Option<Value>> {
    let mut tx = crate::db::driver::begin_immediate(db).await?;
    let row = sqlx::query(&format!("SELECT {COLUMNS} FROM proxyPools WHERE id = ?"))
        .bind(id)
        .fetch_optional(&mut *tx)
        .await?;
    let Some(row) = row else {
        tx.rollback().await.ok();
        return Ok(None);
    };
    let existing = row_to_pool(&map_row(&row));
    let mut merged = obj_or_empty(&existing);
    for (k, v) in obj_or_empty(data) {
        merged.insert(k, v);
    }
    merged.insert("updatedAt".into(), Value::String(now_iso()));
    let merged = Value::Object(merged);
    upsert(&mut tx, &merged).await?;
    tx.commit().await?;
    Ok(Some(merged))
}

/// `deleteProxyPool(id)`
pub async fn delete_proxy_pool(db: &DbPool, id: &str) -> Result<Option<Value>> {
    let mut tx = crate::db::driver::begin_immediate(db).await?;
    let row = sqlx::query(&format!("SELECT {COLUMNS} FROM proxyPools WHERE id = ?"))
        .bind(id)
        .fetch_optional(&mut *tx)
        .await?;
    let Some(row) = row else {
        tx.rollback().await.ok();
        return Ok(None);
    };
    let removed = row_to_pool(&map_row(&row));
    sqlx::query("DELETE FROM proxyPools WHERE id = ?").bind(id).execute(&mut *tx).await?;
    tx.commit().await?;
    Ok(Some(removed))
}

pub fn module_name() -> &'static str {
    "src/lib/db/repos/proxyPoolsRepo.js"
}
