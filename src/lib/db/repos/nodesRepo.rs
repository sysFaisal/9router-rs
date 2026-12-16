//! Port dari 9router `src/lib/db/repos/nodesRepo.js`:
//! getProviderNodes, getProviderNodeById, createProviderNode,
//! updateProviderNode, deleteProviderNode.
//! Mapping: getProviderNodes→get_provider_nodes, dst. (snake_case).
#![allow(dead_code)]

use anyhow::Result;
use serde_json::{Map, Value};
use sqlx::{Row, Sqlite, Transaction};

use super::super::driver::DbPool;
use super::super::helpers::jsonCol::{get_str, now_iso, obj_or_empty, parse_json, strip_fields, stringify_json};
use super::super::helpers::nullBytes::strip_null_bytes;

#[derive(Debug, Clone)]
pub struct NodeRow {
    pub id: String,
    pub node_type: Option<String>,
    pub name: Option<String>,
    pub data: String,
    pub created_at: String,
    pub updated_at: String,
}

fn map_row(row: &sqlx::sqlite::SqliteRow) -> NodeRow {
    NodeRow {
        id: row.get::<String, _>("id"),
        node_type: row.get::<Option<String>, _>("type"),
        name: row.get::<Option<String>, _>("name"),
        data: row.get::<String, _>("data"),
        created_at: row.get::<String, _>("createdAt"),
        updated_at: row.get::<String, _>("updatedAt"),
    }
}

fn row_to_node(row: &NodeRow) -> Value {
    let extra = parse_json(Some(&row.data), Value::Object(Map::new()));
    let mut out = obj_or_empty(&extra);
    out.insert("id".into(), Value::String(row.id.clone()));
    out.insert("type".into(), row.node_type.clone().map(Value::String).unwrap_or(Value::Null));
    out.insert("name".into(), row.name.clone().map(Value::String).unwrap_or(Value::Null));
    out.insert("createdAt".into(), Value::String(row.created_at.clone()));
    out.insert("updatedAt".into(), Value::String(row.updated_at.clone()));
    Value::Object(out)
}

async fn upsert(tx: &mut Transaction<'_, Sqlite>, n: &Value) -> Result<()> {
    let rest = strip_fields(n, &["id", "type", "name", "createdAt", "updatedAt"]);
    sqlx::query(
        "INSERT INTO providerNodes(id, type, name, data, createdAt, updatedAt) VALUES(?, ?, ?, ?, ?, ?) ON CONFLICT(id) DO UPDATE SET type=excluded.type, name=excluded.name, data=excluded.data, updatedAt=excluded.updatedAt",
    )
    .bind(strip_null_bytes(get_str(n, "id").unwrap_or("")))
    .bind(get_str(n, "type").map(strip_null_bytes))
    .bind(get_str(n, "name").map(strip_null_bytes))
    .bind(strip_null_bytes(&stringify_json(&rest)))
    .bind(strip_null_bytes(get_str(n, "createdAt").unwrap_or("")))
    .bind(strip_null_bytes(get_str(n, "updatedAt").unwrap_or("")))
    .execute(&mut **tx)
    .await?;
    Ok(())
}

const COLUMNS: &str = "id, type, name, data, createdAt, updatedAt";

/// `getProviderNodes(filter = {})` — filter.type.
pub async fn get_provider_nodes(db: &DbPool, filter: &Value) -> Result<Vec<Value>> {
    let (sql, rows) = if let Some(t) = filter.get("type").and_then(Value::as_str) {
        if !t.is_empty() {
            (format!("SELECT {COLUMNS} FROM providerNodes WHERE type = ?"), Some(t.to_string()))
        } else {
            (format!("SELECT {COLUMNS} FROM providerNodes"), None)
        }
    } else {
        (format!("SELECT {COLUMNS} FROM providerNodes"), None)
    };
    let mut q = sqlx::query(&sql);
    if let Some(t) = rows {
        q = q.bind(t);
    }
    let rows = q.fetch_all(db).await?;
    Ok(rows.iter().map(map_row).map(|r| row_to_node(&r)).collect())
}

/// `getProviderNodeById(id)`
pub async fn get_provider_node_by_id(db: &DbPool, id: &str) -> Result<Option<Value>> {
    let row = sqlx::query(&format!("SELECT {COLUMNS} FROM providerNodes WHERE id = ?"))
        .bind(id)
        .fetch_optional(db)
        .await?;
    Ok(row.as_ref().map(|r| row_to_node(&map_row(r))))
}

/// `createProviderNode(data)`
pub async fn create_provider_node(db: &DbPool, data: &Value) -> Result<Value> {
    let now = now_iso();
    let mut node = Map::new();
    node.insert(
        "id".into(),
        Value::String(get_str(data, "id").map(|s| s.to_string()).unwrap_or_else(|| uuid::Uuid::new_v4().to_string())),
    );
    node.insert("type".into(), data.get("type").cloned().unwrap_or(Value::Null));
    node.insert("name".into(), data.get("name").cloned().unwrap_or(Value::Null));
    node.insert("prefix".into(), data.get("prefix").cloned().unwrap_or(Value::Null));
    node.insert("apiType".into(), data.get("apiType").cloned().unwrap_or(Value::Null));
    node.insert("baseUrl".into(), data.get("baseUrl").cloned().unwrap_or(Value::Null));
    node.insert("createdAt".into(), Value::String(now.clone()));
    node.insert("updatedAt".into(), Value::String(now));
    let node = Value::Object(node);
    let mut tx = crate::db::driver::begin_immediate(db).await?;
    upsert(&mut tx, &node).await?;
    tx.commit().await?;
    Ok(node)
}

/// `updateProviderNode(id, data)`
pub async fn update_provider_node(db: &DbPool, id: &str, data: &Value) -> Result<Option<Value>> {
    let mut tx = crate::db::driver::begin_immediate(db).await?;
    let row = sqlx::query(&format!("SELECT {COLUMNS} FROM providerNodes WHERE id = ?"))
        .bind(id)
        .fetch_optional(&mut *tx)
        .await?;
    let Some(row) = row else {
        tx.rollback().await.ok();
        return Ok(None);
    };
    let existing = row_to_node(&map_row(&row));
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

/// `deleteProviderNode(id)` — juga hapus kv customModels milik node.
pub async fn delete_provider_node(db: &DbPool, id: &str) -> Result<Option<Value>> {
    let mut tx = crate::db::driver::begin_immediate(db).await?;
    let row = sqlx::query(&format!("SELECT {COLUMNS} FROM providerNodes WHERE id = ?"))
        .bind(id)
        .fetch_optional(&mut *tx)
        .await?;
    let Some(row) = row else {
        tx.rollback().await.ok();
        return Ok(None);
    };
    let removed = row_to_node(&map_row(&row));
    sqlx::query("DELETE FROM providerNodes WHERE id = ?").bind(id).execute(&mut *tx).await?;
    sqlx::query("DELETE FROM kv WHERE scope = 'customModels' AND key LIKE ?")
        .bind(format!("{id}|%"))
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    Ok(Some(removed))
}

pub fn module_name() -> &'static str {
    "src/lib/db/repos/nodesRepo.js"
}
