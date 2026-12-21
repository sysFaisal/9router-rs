//! Single SQLx SQLite pool. No global hot-reload state.
#![allow(dead_code)]

use std::path::{Path, PathBuf};
use std::time::Duration;

use anyhow::{Context, Result};
use sqlx::sqlite::{SqliteConnectOptions, SqlitePool};

use super::paths;

pub type DbPool = SqlitePool;

/// Start a `BEGIN IMMEDIATE` SQLite transaction on the pool so concurrent
/// read-then-write transactions wait up to `busy_timeout` instead of failing
/// immediately with `SQLITE_BUSY_SNAPSHOT`.
pub async fn begin_immediate(
    db: &DbPool,
) -> std::result::Result<sqlx::Transaction<'_, sqlx::Sqlite>, sqlx::Error> {
    db.begin_with("BEGIN IMMEDIATE").await
}

/// SQLite connect options (WAL, NORMAL, MEMORY temp store, 30MB mmap, 64MB cache, FK on, 5s busy timeout).
pub fn connect_options(file: &Path) -> SqliteConnectOptions {
    SqliteConnectOptions::new()
        .filename(file)
        .create_if_missing(true)
        .journal_mode(sqlx::sqlite::SqliteJournalMode::Wal)
        .synchronous(sqlx::sqlite::SqliteSynchronous::Normal)
        // sqlx 0.8 has no typed setters for these pragmas.
        .pragma("temp_store", "MEMORY")
        .pragma("mmap_size", "30000000")
        .pragma("cache_size", "-64000")
        .foreign_keys(true)
        .busy_timeout(Duration::from_millis(5000))
        // Default sqlx-sqlite is 50 rows; raise to 2048 so multi-thousand-row
        // usage/chart reads don't stall the sqlite worker thread per batch.
        .row_buffer_size(2048)
}

/// Open the default data file pool and run migrations once.
pub async fn get_adapter() -> Result<DbPool> {
    paths::ensure_dirs();
    connect_pool_options(paths::data_file()).await
}

/// Open an explicit SQLite file pool and run migrations once.
pub async fn connect_pool_options(file: PathBuf) -> Result<DbPool> {
    let pool = opts_pool(file.clone()).await?;
    super::migrate::run_migration_once(&pool).await?;
    Ok(pool)
}

/// Open a pool without running migrations (for tests or manual setup).
pub async fn opts_pool(file: PathBuf) -> Result<DbPool> {
    if let Some(parent) = file.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    sqlx::sqlite::SqlitePoolOptions::new()
        // Use 2 connections so dashboard reads don't queue behind gateway writes (WAL allows parallel reads).
        // cache_size (64MB) applies per connection, so the cache ceiling is 128MB.
        .max_connections(2)
        // Keep both connections warm so their 64MB page caches and PRAGMAs
        // aren't thrown away after default 10m idle timeout.
        .idle_timeout(None)
        .connect_with(connect_options(&file))
        .await
        .with_context(|| format!("[DB] open sqlite: {}", file.display()))
        .map_err(|e| e)
}

pub fn module_name() -> &'static str {
    "src/lib/db/driver.js"
}
