//! Scoped JSON key-value store backed by the `kv` table.
#![allow(dead_code)]

use anyhow::Result;
use serde_json::{Map, Value};
use sqlx::{Executor, Row, Sqlite};

use super::super::driver::DbPool;
use super::jsonCol::{parse_json, stringify_json};
use super::nullBytes::strip_null_bytes;

#[derive(Debug, Clone)]
pub struct KvStore {
    pub scope: String,
}

pub fn make_kv(scope: &str) -> KvStore {
    KvStore { scope: scope.to_string() }
}

impl KvStore {
    pub fn new(scope: &str) -> Self {
        make_kv(scope)
    }

    pub async fn get(&self, db: &DbPool, key: &str, fallback: Value) -> Result<Value> {
        let row = sqlx::query("SELECT value FROM kv WHERE scope = ? AND key = ?")
            .bind(strip_null_bytes(&self.scope))
            .bind(strip_null_bytes(key))
            .fetch_optional(db)
            .await?;
        Ok(match row {
            Some(r) => parse_json(Some(&r.get::<String, _>("value")), fallback),
            None => fallback,
        })
    }

    /// Return all `{ key: parsedValue }` entries in this scope.
    pub async fn get_all(&self, db: &DbPool) -> Result<Value> {
        let rows = sqlx::query("SELECT key, value FROM kv WHERE scope = ?")
            .bind(strip_null_bytes(&self.scope))
            .fetch_all(db)
            .await?;
        let mut out = Map::new();
        for r in rows {
            let k: String = r.get("key");
            let v: String = r.get("value");
            out.insert(k, parse_json(Some(&v), Value::Null));
        }
        Ok(Value::Object(out))
    }

    pub async fn set(&self, db: &DbPool, key: &str, value: &Value) -> Result<()> {
        sqlx::query("INSERT INTO kv(scope, key, value) VALUES(?, ?, ?) ON CONFLICT(scope, key) DO UPDATE SET value = excluded.value")
            .bind(strip_null_bytes(&self.scope))
            .bind(strip_null_bytes(key))
            .bind(strip_null_bytes(&stringify_json(value)))
            .execute(db)
            .await?;
        Ok(())
    }

    /// Write all entries from an object in a single transaction.
    pub async fn set_many(&self, db: &DbPool, obj: &Value) -> Result<()> {
        let mut tx = crate::db::driver::begin_immediate(db).await?;
        if let Some(m) = obj.as_object() {
            for (k, v) in m {
                upsert_kv(&mut *tx, &self.scope, k, &stringify_json(v)).await?;
            }
        }
        tx.commit().await?;
        Ok(())
    }

    pub async fn remove(&self, db: &DbPool, key: &str) -> Result<()> {
        sqlx::query("DELETE FROM kv WHERE scope = ? AND key = ?")
            .bind(strip_null_bytes(&self.scope))
            .bind(strip_null_bytes(key))
            .execute(db)
            .await?;
        Ok(())
    }

    pub async fn clear(&self, db: &DbPool) -> Result<()> {
        sqlx::query("DELETE FROM kv WHERE scope = ?")
            .bind(strip_null_bytes(&self.scope))
            .execute(db)
            .await?;
        Ok(())
    }
}

/// Generic upsert usable with either a pool or an active transaction.
pub async fn upsert_kv<'e, E>(exec: E, scope: &str, key: &str, value_json: &str) -> Result<()>
where
    E: Executor<'e, Database = Sqlite>,
{
    sqlx::query("INSERT INTO kv(scope, key, value) VALUES(?, ?, ?) ON CONFLICT(scope, key) DO UPDATE SET value = excluded.value")
        .bind(strip_null_bytes(scope))
        .bind(strip_null_bytes(key))
        .bind(strip_null_bytes(value_json))
        .execute(exec)
        .await?;
    Ok(())
}

pub fn module_name() -> &'static str {
    "src/lib/db/helpers/kvStore.js"
}
