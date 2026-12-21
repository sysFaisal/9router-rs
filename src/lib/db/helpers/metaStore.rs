//! Key-value helpers for the `_meta` table. `*_sync` variants accept any executor (pool or transaction).
#![allow(dead_code)]

use anyhow::Result;
use sqlx::{Executor, Row, Sqlite};

use super::super::driver::DbPool;
use super::nullBytes::strip_null_bytes;

pub async fn get_meta(db: &DbPool, key: &str) -> Result<Option<String>> {
    get_meta_sync(db, key).await
}

pub async fn set_meta(db: &DbPool, key: &str, value: &str) -> Result<()> {
    set_meta_sync(db, key, value).await
}

pub async fn get_meta_sync<'e, E>(exec: E, key: &str) -> Result<Option<String>>
where
    E: Executor<'e, Database = Sqlite>,
{
    let row = sqlx::query("SELECT value FROM _meta WHERE key = ?")
        .bind(strip_null_bytes(key))
        .fetch_optional(exec)
        .await?;
    Ok(row.map(|r| r.get::<String, _>("value")))
}

pub async fn set_meta_sync<'e, E>(exec: E, key: &str, value: &str) -> Result<()>
where
    E: Executor<'e, Database = Sqlite>,
{
    sqlx::query("INSERT INTO _meta(key, value) VALUES(?, ?) ON CONFLICT(key) DO UPDATE SET value = excluded.value")
        .bind(strip_null_bytes(key))
        .bind(strip_null_bytes(value))
        .execute(exec)
        .await?;
    Ok(())
}

pub fn module_name() -> &'static str {
    "src/lib/db/helpers/metaStore.js"
}
