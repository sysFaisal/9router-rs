//! Port dari 9router `src/lib/db/migrations/001-initial.js`:
//! Initial schema bootstrap. For fresh DB this creates all tables/indexes.
//! For existing DB at version 0 (legacy unstamped), it's idempotent (IF NOT EXISTS).
#![allow(dead_code)]

use anyhow::Result;
use sqlx::{Sqlite, Transaction};

use super::super::driver::DbPool;
use super::super::schema;

pub const VERSION: i64 = 1;
pub const NAME: &str = "initial";

/// `up(db)` dari 001-initial.js — dijalankan di dalam transaction oleh
/// runner migrate.rs (adapter.transaction di JS).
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

/// Varian pool (transaction sendiri) untuk bootstrap langsung.
pub async fn up_pool(db: &DbPool) -> Result<()> {
    let mut tx = super::super::driver::begin_immediate(db).await?;
    up(&mut tx).await?;
    tx.commit().await?;
    Ok(())
}

pub fn module_name() -> &'static str {
    "src/lib/db/migrations/001-initial.js"
}
