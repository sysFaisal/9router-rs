//! Port dari 9router `src/lib/db/backup.js` — DB safety backups, diambil
//! ONLY sebelum schema change (lihat migrate.js). Tanpa automated restore.
//! Backups intentionally EXCLUDE tabel `requestDetails`. Hanya KEEP_BACKUPS
//! terbaru yang disimpan.
#![allow(dead_code)]

use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use sqlx::{Connection, Row};

use super::driver::DbPool;
use super::helpers::nullBytes::strip_null_bytes;
use super::paths;
use super::version::{get_app_version, timestamp_slug};

pub const KEEP_BACKUPS: usize = 3;

// Tables excluded from safety backups (large, non-critical, reproducible).
pub const BACKUP_EXCLUDE_TABLES: &[&str] = &["requestDetails"];

/// `makeBackupDir(label)` → BACKUPS_DIR/{label}-{ver}-{slug}
pub fn make_backup_dir(label: &str) -> PathBuf {
    paths::ensure_dirs();
    let slug = format!("{}-{}-{}", label, get_app_version(), timestamp_slug());
    let dir = paths::backups_dir().join(slug);
    std::fs::create_dir_all(&dir).expect("create backup dir");
    dir
}

/// `backupFile(srcPath, destDir, destName = null)`
pub fn backup_file(src: &Path, dest_dir: &Path, dest_name: Option<&str>) -> Option<PathBuf> {
    if !src.exists() {
        return None;
    }
    let name = dest_name
        .map(|s| s.to_string())
        .or_else(|| src.file_name().map(|n| n.to_string_lossy().to_string()))?;
    let dest = dest_dir.join(&name);
    std::fs::copy(src, &dest).ok()?;
    Some(dest)
}

/// `backupDbLite(adapter, destDir, destName = "data.sqlite")` — ATTACH,
/// copy semua tabel kecuali yang di-exclude. Di Rust satu koneksi khusus
/// dari pool dipakai agar ATTACH tidak bocor antar-koneksi pool.
pub async fn backup_db_lite(db: &DbPool, dest_dir: &Path, dest_name: &str) -> Result<PathBuf> {
    let dest = dest_dir.join(dest_name);
    let _ = std::fs::remove_file(&dest);
    let escaped = dest.to_string_lossy().replace('\'', "''");

    let mut conn = db.acquire().await?;
    sqlx::query(&format!("ATTACH DATABASE '{escaped}' AS bak"))
        .execute(&mut *conn)
        .await?;

    let result: Result<PathBuf> = async {
        let tables = sqlx::query("SELECT name, sql FROM main.sqlite_master WHERE type='table' AND name NOT LIKE 'sqlite_%'")
            .fetch_all(&mut *conn)
            .await
            .context("list tables for backup")?;
        let mut rows: Vec<(String, String)> = Vec::new();
        for t in &tables {
            let name: String = t.get("name");
            let sql: String = t.get("sql");
            if !BACKUP_EXCLUDE_TABLES.contains(&name.as_str()) {
                rows.push((name, sql));
            }
        }
        let mut tx = conn.begin_with("BEGIN IMMEDIATE").await?;
        for (name, sql) in &rows {
            let create_sql = {
                let lower = sql.to_ascii_lowercase();
                if let Some(pos) = lower.find("create table") {
                    let after = &sql[pos + "create table".len()..];
                    let after_trim = after.trim_start();
                    // Ganti "CREATE TABLE x" → "CREATE TABLE bak.x" (regex /CREATE TABLE\s+/i di JS)
                    format!("CREATE TABLE bak.{}", after_trim)
                } else {
                    sql.clone()
                }
            };
            sqlx::query(&create_sql).execute(&mut *tx).await?;
            sqlx::query(&format!("INSERT INTO bak.{name} SELECT * FROM main.{name}"))
                .execute(&mut *tx)
                .await?;
        }
        tx.commit().await?;
        Ok(dest.clone())
    }
    .await;

    let _ = sqlx::query("DETACH DATABASE bak").execute(&mut *conn).await;
    let clean = strip_null_bytes(dest_name);
    let _ = clean;
    result
}

/// `pruneOldBackups()` — keep newest KEEP_BACKUPS by mtime.
pub fn prune_old_backups() {
    let dir = paths::backups_dir();
    if !dir.exists() {
        return;
    }
    let Ok(rd) = std::fs::read_dir(&dir) else { return };
    let mut entries: Vec<(PathBuf, std::time::SystemTime)> = rd
        .flatten()
        .filter(|e| e.path().is_dir())
        .filter_map(|e| {
            let mtime = e.metadata().ok()?.modified().ok()?;
            Some((e.path(), mtime))
        })
        .collect();
    entries.sort_by(|a, b| b.1.cmp(&a.1));
    for (old, _) in entries.into_iter().skip(KEEP_BACKUPS) {
        let _ = std::fs::remove_dir_all(old);
    }
}

pub fn module_name() -> &'static str {
    "src/lib/db/backup.js"
}
