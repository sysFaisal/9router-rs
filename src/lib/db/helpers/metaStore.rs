//! Port dari 9router `src/lib/db/helpers/metaStore.js`:
//! getMeta/setMeta + getMetaSync/setMetaSync (di JS versi sync menerima
//! adapter langsung saat migration; di Rust semua async, executor generik
//! agar bisa dipakai pool maupun &mut Transaction).
#![allow(dead_code)]

use anyhow::Result;
use sqlx::{Executor, Row, Sqlite};

use super::super::driver::DbPool;
use super::nullBytes::strip_null_bytes;

/// `getMeta(key, fallback = null)` — pool.
pub async fn get_meta(db: &DbPool, key: &str) -> Result<Option<String>> {
    get_meta_sync(db, key).await
}

/// `setMeta(key, value)` — pool.
pub async fn set_meta(db: &DbPool, key: &str, value: &str) -> Result<()> {
    set_meta_sync(db, key, value).await
}

/// `getMetaSync(adapter, key, fallback = null)`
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

/// `setMetaSync(adapter, key, value)` — value selalu String(value) di JS.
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
