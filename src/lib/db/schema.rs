//! Port 1:1 dari 9router `src/lib/db/schema.js` — salin persis TABLES +
//! PRAGMA_SQL + buildCreateTableSql + SCHEMA_VERSION. Nama tabel/kolom/index
//! camelCase dipertahankan apa adanya (nama kolom SQLite, bukan gaya Rust).
#![allow(dead_code)]

// ⚠️ AGENT/DEV: Bump this by +1 EVERY TIME you change the schema below
// (add/remove/alter a table, column, or index in TABLES). It drives the
// pre-change safety backup in migrate.js: when the stored version is lower,
// one lightweight DB backup is taken before applying schema changes. Forgetting
// to bump only skips that backup — it does NOT break the additive auto-sync.
pub const SCHEMA_VERSION: i64 = 5;

pub const PRAGMA_SQL: &str = "\
PRAGMA journal_mode = WAL;
PRAGMA synchronous = NORMAL;
PRAGMA temp_store = MEMORY;
PRAGMA mmap_size = 30000000;
PRAGMA cache_size = -64000;
PRAGMA foreign_keys = ON;
PRAGMA busy_timeout = 5000;
";

#[derive(Debug, Clone)]
pub struct TableDef {
    pub columns: Vec<(&'static str, &'static str)>,
    pub primary_key: Option<&'static str>,
    pub indexes: Vec<&'static str>,
}

// Declarative current schema. Used by syncSchemaFromTables() to
// auto-add missing tables/columns/indexes after versioned migrations.
// For destructive changes (drop/rename/type-change), write a migration file.
pub fn tables() -> Vec<(&'static str, TableDef)> {
    vec![
        ("_meta", TableDef {
            columns: vec![("key", "TEXT PRIMARY KEY"), ("value", "TEXT NOT NULL")],
            primary_key: None,
            indexes: vec![],
        }),
        ("settings", TableDef {
            columns: vec![("id", "INTEGER PRIMARY KEY CHECK (id = 1)"), ("data", "TEXT NOT NULL")],
            primary_key: None,
            indexes: vec![],
        }),
        ("providerConnections", TableDef {
            columns: vec![
                ("id", "TEXT PRIMARY KEY"),
                ("provider", "TEXT NOT NULL"),
                ("authType", "TEXT NOT NULL"),
                ("name", "TEXT"),
                ("email", "TEXT"),
                ("priority", "INTEGER"),
                ("isActive", "INTEGER DEFAULT 1"),
                ("data", "TEXT NOT NULL"),
                ("createdAt", "TEXT NOT NULL"),
                ("updatedAt", "TEXT NOT NULL"),
            ],
            primary_key: None,
            indexes: vec![
                "CREATE INDEX IF NOT EXISTS idx_pc_provider ON providerConnections(provider)",
                "CREATE INDEX IF NOT EXISTS idx_pc_provider_active ON providerConnections(provider, isActive)",
                "CREATE INDEX IF NOT EXISTS idx_pc_priority ON providerConnections(provider, priority)",
            ],
        }),
        ("providerNodes", TableDef {
            columns: vec![
                ("id", "TEXT PRIMARY KEY"),
                ("type", "TEXT"),
                ("name", "TEXT"),
                ("data", "TEXT NOT NULL"),
                ("createdAt", "TEXT NOT NULL"),
                ("updatedAt", "TEXT NOT NULL"),
            ],
            primary_key: None,
            indexes: vec!["CREATE INDEX IF NOT EXISTS idx_pn_type ON providerNodes(type)"],
        }),
        ("proxyPools", TableDef {
            columns: vec![
                ("id", "TEXT PRIMARY KEY"),
                ("isActive", "INTEGER DEFAULT 1"),
                ("testStatus", "TEXT"),
                ("data", "TEXT NOT NULL"),
                ("createdAt", "TEXT NOT NULL"),
                ("updatedAt", "TEXT NOT NULL"),
            ],
            primary_key: None,
            indexes: vec![
                "CREATE INDEX IF NOT EXISTS idx_pp_active ON proxyPools(isActive)",
                "CREATE INDEX IF NOT EXISTS idx_pp_status ON proxyPools(testStatus)",
            ],
        }),
        ("apiKeys", TableDef {
            columns: vec![
                ("id", "TEXT PRIMARY KEY"),
                ("key", "TEXT UNIQUE NOT NULL"),
                ("name", "TEXT"),
                ("machineId", "TEXT"),
                ("isActive", "INTEGER DEFAULT 1"),
                ("createdAt", "TEXT NOT NULL"),
                // Per-key access control. Additive columns, picked up by
                // syncSchemaFromTables() on boot; existing rows read as unrestricted (0).
                ("accessRestricted", "INTEGER DEFAULT 0"),
                ("accessAllow", "TEXT"),
                ("note", "TEXT"),
                // Per-key usage limit (USD or tokens per reset period) + expiry; null = none.
                ("limitType", "TEXT"),
                ("limitValue", "REAL"),
                ("limitReset", "TEXT"),
                // Per-key per-model limits (JSON array: [{model,type,value,reset}]).
                ("modelLimits", "TEXT"),
                ("expiresAt", "TEXT"),
            ],
            primary_key: None,
            indexes: vec!["CREATE INDEX IF NOT EXISTS idx_ak_key ON apiKeys(key)"],
        }),
        ("combos", TableDef {
            columns: vec![
                ("id", "TEXT PRIMARY KEY"),
                ("name", "TEXT UNIQUE NOT NULL"),
                ("kind", "TEXT"),
                ("models", "TEXT NOT NULL"),
                ("createdAt", "TEXT NOT NULL"),
                ("updatedAt", "TEXT NOT NULL"),
            ],
            primary_key: None,
            indexes: vec!["CREATE INDEX IF NOT EXISTS idx_combo_name ON combos(name)"],
        }),
        ("kv", TableDef {
            columns: vec![("scope", "TEXT NOT NULL"), ("key", "TEXT NOT NULL"), ("value", "TEXT NOT NULL")],
            primary_key: Some("PRIMARY KEY (scope, key)"),
            indexes: vec!["CREATE INDEX IF NOT EXISTS idx_kv_scope ON kv(scope)"],
        }),
        ("usageHistory", TableDef {
            columns: vec![
                ("id", "INTEGER PRIMARY KEY AUTOINCREMENT"),
                ("timestamp", "TEXT NOT NULL"),
                ("provider", "TEXT"),
                ("model", "TEXT"),
                ("connectionId", "TEXT"),
                ("apiKey", "TEXT"),
                ("endpoint", "TEXT"),
                ("promptTokens", "INTEGER DEFAULT 0"),
                ("completionTokens", "INTEGER DEFAULT 0"),
                ("cost", "REAL DEFAULT 0"),
                ("status", "TEXT"),
                ("tokens", "TEXT"),
                ("meta", "TEXT"),
            ],
            primary_key: None,
            indexes: vec![
                "CREATE INDEX IF NOT EXISTS idx_uh_ts ON usageHistory(timestamp DESC)",
                "CREATE INDEX IF NOT EXISTS idx_uh_ts_cover ON usageHistory(timestamp, provider, model, connectionId, apiKey, endpoint)",
                "CREATE INDEX IF NOT EXISTS idx_uh_ts_chart ON usageHistory(timestamp, promptTokens, completionTokens, cost)",
                "CREATE INDEX IF NOT EXISTS idx_uh_provider ON usageHistory(provider)",
                "CREATE INDEX IF NOT EXISTS idx_uh_model ON usageHistory(model)",
                "CREATE INDEX IF NOT EXISTS idx_uh_conn ON usageHistory(connectionId)",
                "CREATE INDEX IF NOT EXISTS idx_uh_key_ts ON usageHistory(apiKey, timestamp)",
                "CREATE INDEX IF NOT EXISTS idx_uh_key_ts_cover ON usageHistory(apiKey, timestamp, cost, promptTokens, completionTokens, provider, model)",
            ],
        }),
        ("usageDaily", TableDef {
            columns: vec![("dateKey", "TEXT PRIMARY KEY"), ("data", "TEXT NOT NULL")],
            primary_key: None,
            indexes: vec![],
        }),
        ("requestDetails", TableDef {
            columns: vec![
                ("id", "TEXT PRIMARY KEY"),
                ("timestamp", "TEXT NOT NULL"),
                ("provider", "TEXT"),
                ("model", "TEXT"),
                ("connectionId", "TEXT"),
                ("status", "TEXT"),
                ("data", "TEXT NOT NULL"),
            ],
            primary_key: None,
            indexes: vec![
                "CREATE INDEX IF NOT EXISTS idx_rd_ts ON requestDetails(timestamp DESC)",
                "CREATE INDEX IF NOT EXISTS idx_rd_provider ON requestDetails(provider)",
                "CREATE INDEX IF NOT EXISTS idx_rd_model ON requestDetails(model)",
                "CREATE INDEX IF NOT EXISTS idx_rd_conn ON requestDetails(connectionId)",
            ],
        }),
    ]
}

pub fn build_create_table_sql(name: &str, def: &TableDef) -> String {
    let mut cols: Vec<String> = def.columns.iter().map(|(k, v)| format!("{k} {v}")).collect();
    if let Some(pk) = def.primary_key {
        cols.push(pk.to_string());
    }
    format!("CREATE TABLE IF NOT EXISTS {name} ({})", cols.join(", "))
}

pub fn module_name() -> &'static str {
    "src/lib/db/schema.js"
}

#[cfg(test)]
mod tests {
    use super::*;
    use sqlx::Row;

    #[tokio::test]
    async fn usage_history_covering_indexes_cover_overlay_and_chart_queries() {
        let dir = std::env::temp_dir().join(format!("9road-schema-idx-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let db = crate::db::driver::opts_pool(dir.join("data.sqlite")).await.unwrap();

        let (name, def) = tables()
            .into_iter()
            .find(|(n, _)| *n == "usageHistory")
            .unwrap();
        sqlx::query(&build_create_table_sql(name, &def))
            .execute(&db)
            .await
            .unwrap();
        for idx in &def.indexes {
            sqlx::query(idx).execute(&db).await.unwrap();
        }
        sqlx::query("ANALYZE").execute(&db).await.unwrap();

        let overlay_plan: Vec<String> = sqlx::query(
            "EXPLAIN QUERY PLAN SELECT provider, model, connectionId, apiKey, endpoint, MAX(timestamp) AS lastTs \
             FROM usageHistory WHERE timestamp >= '2026-12-19T00:00:00.000Z' \
             GROUP BY provider, model, connectionId, apiKey, endpoint",
        )
        .fetch_all(&db)
        .await
        .unwrap()
        .iter()
        .map(|r| r.get::<String, _>("detail"))
        .collect();
        assert!(
            overlay_plan.iter().any(|d| d.contains("COVERING INDEX idx_uh_ts_cover")),
            "expected COVERING INDEX idx_uh_ts_cover, got: {overlay_plan:?}"
        );

        let chart_plan: Vec<String> = sqlx::query(
            "EXPLAIN QUERY PLAN SELECT timestamp, promptTokens, completionTokens, cost \
             FROM usageHistory WHERE timestamp >= '2026-12-20T17:00:00.000Z'",
        )
        .fetch_all(&db)
        .await
        .unwrap()
        .iter()
        .map(|r| r.get::<String, _>("detail"))
        .collect();
        assert!(
            chart_plan.iter().any(|d| d.contains("COVERING INDEX idx_uh_ts_chart")),
            "expected COVERING INDEX idx_uh_ts_chart, got: {chart_plan:?}"
        );

        let key_period_plan: Vec<String> = sqlx::query(
            "EXPLAIN QUERY PLAN SELECT COALESCE(SUM(cost), 0), COALESCE(SUM(promptTokens + completionTokens), 0) \
             FROM usageHistory WHERE apiKey = 'sk-test' AND timestamp >= '2026-12-20T00:00:00.000Z'",
        )
        .fetch_all(&db)
        .await
        .unwrap()
        .iter()
        .map(|r| r.get::<String, _>("detail"))
        .collect();
        assert!(
            key_period_plan
                .iter()
                .any(|d| d.contains("COVERING INDEX idx_uh_key_ts_cover")),
            "expected COVERING INDEX idx_uh_key_ts_cover, got: {key_period_plan:?}"
        );

        let key_model_plan: Vec<String> = sqlx::query(
            "EXPLAIN QUERY PLAN SELECT LOWER(COALESCE(provider, '')), LOWER(COALESCE(model, '')), \
             COALESCE(SUM(cost), 0), COALESCE(SUM(promptTokens + completionTokens), 0) \
             FROM usageHistory WHERE apiKey = 'sk-test' AND timestamp >= '2026-12-20T00:00:00.000Z' \
             GROUP BY LOWER(COALESCE(provider, '')), LOWER(COALESCE(model, ''))",
        )
        .fetch_all(&db)
        .await
        .unwrap()
        .iter()
        .map(|r| r.get::<String, _>("detail"))
        .collect();
        assert!(
            key_model_plan
                .iter()
                .any(|d| d.contains("COVERING INDEX idx_uh_key_ts_cover")),
            "expected COVERING INDEX idx_uh_key_ts_cover for model query, got: {key_model_plan:?}"
        );

        let _ = std::fs::remove_dir_all(&dir);
    }
}
