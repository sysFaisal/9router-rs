//! Migration registry. Versions must be unique and strictly increasing.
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

/// Run the `up` function for `version` inside the caller's transaction.
pub async fn run_up(version: i64, tx: &mut Transaction<'_, Sqlite>) -> Result<()> {
    match version {
        v if v == initial_001::VERSION => initial_001::up(tx).await,
        _ => Ok(()),
    }
}

pub fn module_name() -> &'static str {
    "src/lib/db/migrations/index.js"
}
