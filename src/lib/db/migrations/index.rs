//! Port dari 9router `src/lib/db/migrations/index.js`:
//! Migration registry — append new entries when schema changes.
//! Each migration: { version, name, up(db) }.
//! Versions MUST be unique and monotonically increasing.
#![allow(dead_code)]

use anyhow::Result;
use sqlx::{Sqlite, Transaction};

use super::initial_001;

pub struct Migration {
    pub version: i64,
    pub name: &'static str,
}

pub fn migrations() -> Vec<Migration> {
    vec![Migration { version: initial_001::VERSION, name: initial_001::NAME }]
}

pub fn latest_version() -> i64 {
    migrations().iter().map(|m| m.version).max().unwrap_or(0)
}

/// Jalankan `up` sesuai version (runner di migrate.rs memanggil ini
/// per-migration dalam transaction + stamp schemaVersion).
pub async fn run_up(version: i64, tx: &mut Transaction<'_, Sqlite>) -> Result<()> {
    match version {
        v if v == initial_001::VERSION => initial_001::up(tx).await,
        _ => Ok(()),
    }
}

pub fn module_name() -> &'static str {
    "src/lib/db/migrations/index.js"
}
