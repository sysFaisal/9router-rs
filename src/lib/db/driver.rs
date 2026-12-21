//! Port dari 9router `src/lib/db/driver.js` — satu pool SQLx menggantikan
//! rantai adapter JS (bun:sqlite → better-sqlite3 → node:sqlite → sql.js).
//!
//! API: `get_adapter()` = getAdapter(), `DbPool` = adapter instance.
//! Pool dibuat sekali lewat `connect_pool()` / `connect_pool_options()`;
//! `run_migration_once(pool)` dipanggil tepat sekali saat init (port dari
//! initAdapter: ensureDirs → pilih driver → runMigrationOnce).
//!
//! ponytail: tanpa global hot-reload state (global._dbAdapter di JS hanya
//! untuk Next.js dev). Upgrade path: OnceLock<DbPool> bila pemanggil Fase 3
//! butuh singleton tanpa mengoper pool.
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

/// Opsi koneksi dengan PRAGMA_SQL persis dari schema asal. sqlx menerapkan
/// pragma per-koneksi lewat SqliteConnectOptions (bukan PRAGMA_SQL mentah),
/// nilainya identik: journal_mode=WAL, synchronous=NORMAL,
/// temp_store=MEMORY, mmap_size=30000000, cache_size=-64000,
/// foreign_keys=ON, busy_timeout=5000.
pub fn connect_options(file: &Path) -> SqliteConnectOptions {
    SqliteConnectOptions::new()
        .filename(file)
        .create_if_missing(true)
        .journal_mode(sqlx::sqlite::SqliteJournalMode::Wal)
        .synchronous(sqlx::sqlite::SqliteSynchronous::Normal)
        // ponytail: sqlx 0.8 tidak punya temp_store()/mmap_size()/cache_size()
        // typed setter — temp_store=MEMORY, mmap_size=30000000,
        // cache_size=-64000 diterapkan via pragma() generik (nilai identik).
        .pragma("temp_store", "MEMORY")
        .pragma("mmap_size", "30000000")
        .pragma("cache_size", "-64000")
        .foreign_keys(true)
        .busy_timeout(Duration::from_millis(5000))
        // Default sqlx-sqlite is 50 rows; raise to 2048 so multi-thousand-row
        // usage/chart reads don't stall the sqlite worker thread per batch.
        .row_buffer_size(2048)
}

/// `getAdapter()` — buat pool baru ke DATA_FILE default (paths::data_file)
/// lalu jalankan migrasi sekali. Untuk DATA_DIR custom pakai
/// `connect_pool_options`.
pub async fn get_adapter() -> Result<DbPool> {
    paths::ensure_dirs();
    connect_pool_options(paths::data_file()).await
}

/// Buat pool ke file eksplisit + `run_migration_once` (initAdapter asal).
pub async fn connect_pool_options(file: PathBuf) -> Result<DbPool> {
    let pool = opts_pool(file.clone()).await?;
    super::migrate::run_migration_once(&pool).await?;
    Ok(pool)
}

/// Pool polos tanpa migrasi — untuk test yang menyiapkan file DB sendiri
/// lalu menjalankan migrate secara eksplisit, dan untuk main.rs Fase 0
/// yang sudah membuka pool sendiri (pool itu bisa dilewatkan ke
/// `run_migration_once`).
pub async fn opts_pool(file: PathBuf) -> Result<DbPool> {
    if let Some(parent) = file.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    sqlx::sqlite::SqlitePoolOptions::new()
        // 9router memakai satu koneksi better-sqlite3 sinkron (cache_size 64MB
        // per koneksi), jadi tidak ada padanan pool async di upstream.
        // ponytail (deviation): 2 koneksi supaya query dashboard tidak
        // mengantre di belakang request gateway — WAL mengizinkan pembaca
        // paralel, penulis tetap diserialkan busy_timeout. Ingat cache_size
        // 64MB diterapkan per koneksi (lihat connect_options), jadi plafon
        // memori cache naik 64MB -> 128MB.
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
