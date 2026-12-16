//! Port dari 9router `src/lib/db/repos/combosRepo.js`:
//! getCombos, getComboById, getComboByName, createCombo, updateCombo,
//! deleteCombo. Mapping snake_case seperti repo lain.
#![allow(dead_code)]

use anyhow::Result;
use serde_json::{json, Map, Value};
use sqlx::Row;

use super::super::driver::DbPool;
use super::super::helpers::jsonCol::{get_str, now_iso, obj_or_empty, parse_json, stringify_json};
use super::super::helpers::nullBytes::strip_null_bytes;

fn row_to_combo(row: &sqlx::sqlite::SqliteRow) -> Value {
    let models_str: String = row.get("models");
    let mut out = Map::new();
    out.insert("id".into(), Value::String(row.get::<String, _>("id")));
    out.insert("name".into(), Value::String(row.get::<String, _>("name")));
    out.insert("kind".into(), row.get::<Option<String>, _>("kind").map(Value::String).unwrap_or(Value::Null));
    out.insert("models".into(), parse_json(Some(&models_str), Value::Array(vec![])));
    out.insert("createdAt".into(), Value::String(row.get::<String, _>("createdAt")));
    out.insert("updatedAt".into(), Value::String(row.get::<String, _>("updatedAt")));
    Value::Object(out)
}

const COLUMNS: &str = "id, name, kind, models, createdAt, updatedAt";

/// `getCombos()` — ORDER BY createdAt ASC.
pub async fn get_combos(db: &DbPool) -> Result<Vec<Value>> {
    let rows = sqlx::query(&format!("SELECT {COLUMNS} FROM combos ORDER BY createdAt ASC")).fetch_all(db).await?;
    Ok(rows.iter().map(row_to_combo).collect())
}

/// `getComboById(id)`
pub async fn get_combo_by_id(db: &DbPool, id: &str) -> Result<Option<Value>> {
    let row = sqlx::query(&format!("SELECT {COLUMNS} FROM combos WHERE id = ?")).bind(id).fetch_optional(db).await?;
    Ok(row.as_ref().map(row_to_combo))
}

/// `getComboByName(name)`
pub async fn get_combo_by_name(db: &DbPool, name: &str) -> Result<Option<Value>> {
    let row = sqlx::query(&format!("SELECT {COLUMNS} FROM combos WHERE name = ?")).bind(name).fetch_optional(db).await?;
    Ok(row.as_ref().map(row_to_combo))
}

/// `createCombo(data)`
pub async fn create_combo(db: &DbPool, data: &Value) -> Result<Value> {
    let now = now_iso();
    let combo = json!({
        "id": uuid::Uuid::new_v4().to_string(),
        "name": get_str(data, "name").unwrap_or(""),
        "kind": data.get("kind").cloned().unwrap_or(Value::Null),
        "models": data.get("models").cloned().unwrap_or(Value::Array(vec![])),
        "createdAt": now,
        "updatedAt": now,
    });
    sqlx::query("INSERT INTO combos(id, name, kind, models, createdAt, updatedAt) VALUES(?, ?, ?, ?, ?, ?)")
        .bind(strip_null_bytes(combo.get("id").unwrap().as_str().unwrap()))
        .bind(strip_null_bytes(combo.get("name").unwrap().as_str().unwrap()))
        .bind(combo.get("kind").and_then(Value::as_str).map(strip_null_bytes))
        .bind(strip_null_bytes(&stringify_json(combo.get("models").unwrap())))
        .bind(strip_null_bytes(combo.get("createdAt").unwrap().as_str().unwrap()))
        .bind(strip_null_bytes(combo.get("updatedAt").unwrap().as_str().unwrap()))
        .execute(db)
        .await?;
    Ok(combo)
}

/// `updateCombo(id, data)`
pub async fn update_combo(db: &DbPool, id: &str, data: &Value) -> Result<Option<Value>> {
    let mut tx = crate::db::driver::begin_immediate(db).await?;
    let row = sqlx::query(&format!("SELECT {COLUMNS} FROM combos WHERE id = ?")).bind(id).fetch_optional(&mut *tx).await?;
    let Some(row) = row else {
        tx.rollback().await.ok();
        return Ok(None);
    };
    let mut merged = obj_or_empty(&row_to_combo(&row));
    for (k, v) in obj_or_empty(data) {
        merged.insert(k, v);
    }
    merged.insert("updatedAt".into(), Value::String(now_iso()));
    let merged = Value::Object(merged);
    sqlx::query("UPDATE combos SET name = ?, kind = ?, models = ?, updatedAt = ? WHERE id = ?")
        .bind(get_str(&merged, "name").map(strip_null_bytes))
        .bind(get_str(&merged, "kind").map(strip_null_bytes))
        .bind(strip_null_bytes(&stringify_json(&merged.get("models").cloned().unwrap_or(Value::Array(vec![])))))
        .bind(strip_null_bytes(get_str(&merged, "updatedAt").unwrap_or("")))
        .bind(id)
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    Ok(Some(merged))
}

/// `deleteCombo(id)` → bool.
pub async fn delete_combo(db: &DbPool, id: &str) -> Result<bool> {
    let res = sqlx::query("DELETE FROM combos WHERE id = ?").bind(id).execute(db).await?;
    Ok(res.rows_affected() > 0)
}

pub fn module_name() -> &'static str {
    "src/lib/db/repos/combosRepo.js"
}
