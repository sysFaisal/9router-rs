//! Initial schema bootstrap. Safe to run on an unstamped existing DB (uses IF NOT EXISTS).
#![allow(dead_code)]

use anyhow::Result;
use sqlx::{Sqlite, Transaction};

use super::super::driver::DbPool;
use super::super::schema;

pub const VERSION: i64 = 1;
pub const NAME: &str = "initial";

/// Create all tables and indexes inside the caller's transaction.
pub async fn up(tx: &mut Transaction<'_, Sqlite>) -> Result<()> {
    for (name, def) in schema::tables() {
        sqlx::query(&schema::build_create_table_sql(name, &def))
            .execute(&mut **tx)
            .await?;
        for idx in &def.indexes {
            sqlx::query(idx).execute(&mut **tx).await?;
        }
    }
    Ok(())
}

/// Run `up` in its own immediate transaction.
pub async fn up_pool(db: &DbPool) -> Result<()> {
    let mut tx = super::super::driver::begin_immediate(db).await?;
    up(&mut tx).await?;
    tx.commit().await?;
    Ok(())
}

pub fn module_name() -> &'static str {
    "src/lib/db/migrations/001-initial.js"
}
