//! Public API barrel — port dari 9router `src/lib/db/index.js`
//! (getSettings, getProviderConnections, createProviderConnection,
//! getApiKeys, validateApiKey, getCombos, dst.).
//!
//! Semua fungsi publik menerima `&DbPool` sebagai argumen pertama
//! (pengganti getAdapter() global JS) — nama fungsi Rust snake_case,
//! mapping ke nama JS didokumentasikan per grup di bawah. exportDb /
//! importDb dipertahankan persis (wipe tables, urutan insert sama).
// ponytail: #![allow] inner attribute tidak valid di sini (modul db
// di-include via #[path] di main.rs, bukan crate root) — allow dipindah
// per-file bila perlu. File yang sudah punya #![allow(...)] di baris atas
// (schema/paths/dll, di bawah //! doc) tetap valid karena file itu modul
// daunnya sendiri.

// Subtree deklarasi (koordinator: satu `mod db` di main.rs via
// #[path = "lib/db/index.rs"]; path di dalam tree memakai super:: relatif).
#[path = "schema.rs"]
pub mod schema;
#[path = "paths.rs"]
pub mod paths;
#[path = "driver.rs"]
pub mod driver;
#[path = "migrate.rs"]
pub mod migrate;
#[path = "backup.rs"]
pub mod backup;
#[path = "version.rs"]
pub mod version;

#[path = "helpers"]
pub mod helpers {
    #[path = "jsonCol.rs"]
    pub mod jsonCol;
    #[path = "kvStore.rs"]
    pub mod kvStore;
    #[path = "metaStore.rs"]
    pub mod metaStore;
    #[path = "nullBytes.rs"]
    pub mod nullBytes;
}

#[path = "migrations"]
pub mod migrations {
    #[path = "001-initial.rs"]
    pub mod initial_001;
    #[path = "index.rs"]
    pub mod index;
    pub use self::index::{latest_version, migrations, run_up, Migration};
}

#[path = "repos"]
pub mod repos {
    #[path = "settingsRepo.rs"]
    pub mod settingsRepo;
    #[path = "connectionsRepo.rs"]
    pub mod connectionsRepo;
    #[path = "nodesRepo.rs"]
    pub mod nodesRepo;
    #[path = "proxyPoolsRepo.rs"]
    pub mod proxyPoolsRepo;
    #[path = "apiKeysRepo.rs"]
    pub mod apiKeysRepo;
    #[path = "combosRepo.rs"]
    pub mod combosRepo;
    #[path = "aliasRepo.rs"]
    pub mod aliasRepo;
    #[path = "pricingRepo.rs"]
    pub mod pricingRepo;
    #[path = "disabledModelsRepo.rs"]
    pub mod disabledModelsRepo;
    #[path = "usageRepo.rs"]
    pub mod usageRepo;
    #[path = "requestDetailsRepo.rs"]
    pub mod requestDetailsRepo;
    #[path = "keyAccess.rs"]
    pub mod keyAccess;
}

#[path = "adapters"]
pub mod adapters {
    #[path = "betterSqliteAdapter.rs"]
    pub mod betterSqliteAdapter;
    #[path = "bunSqliteAdapter.rs"]
    pub mod bunSqliteAdapter;
    #[path = "nodeSqliteAdapter.rs"]
    pub mod nodeSqliteAdapter;
    #[path = "sqljsAdapter.rs"]
    pub mod sqljsAdapter;
}

use anyhow::{anyhow, Result};
use serde_json::{json, Map, Value};
use sqlx::{Row, Sqlite, Transaction};

use self::driver::DbPool;
use self::helpers::jsonCol::{get_str, now_iso, parse_json, stringify_json};
use self::helpers::nullBytes::strip_null_bytes;
use self::repos::keyAccess::{key_access_from_columns, key_access_to_columns, key_access_unrestricted, validate_key_access_input};

// ── Settings (getSettings, updateSettings, isCloudEnabled, getCloudUrl, exportSettings)
pub use self::repos::settingsRepo::{export_settings, get_cloud_url, get_settings, is_cloud_enabled, update_settings};

// ── Provider connections
pub use self::repos::connectionsRepo::{
    cleanup_provider_connections, create_provider_connection, delete_provider_connection,
    delete_provider_connections_by_provider, get_provider_connection_by_id, get_provider_connections,
    reorder_provider_connections, update_provider_connection, ProviderNameConflict,
};

// ── Provider nodes
pub use self::repos::nodesRepo::{
    create_provider_node, delete_provider_node, get_provider_node_by_id, get_provider_nodes, update_provider_node,
};

// ── Proxy pools
pub use self::repos::proxyPoolsRepo::{
    create_proxy_pool, delete_proxy_pool, get_proxy_pool_by_id, get_proxy_pools, update_proxy_pool,
};

// ── API keys
pub use self::repos::apiKeysRepo::{
    create_api_key, delete_api_key, get_api_key_by_id, get_api_key_by_key, get_api_key_period_usage, get_api_keys,
    update_api_key, validate_api_key,
};

// ── Combos
pub use self::repos::combosRepo::{create_combo, delete_combo, get_combo_by_id, get_combo_by_name, get_combos, update_combo};

// ── Aliases (model + custom + mitm)
pub use self::repos::aliasRepo::{
    add_custom_model, delete_custom_model, delete_model_alias, get_custom_models, get_mitm_alias, get_model_aliases,
    set_mitm_alias_all, set_model_alias, NewCustomModel,
};

// ── Pricing (base_pricing = PROVIDER_PRICING statis; {} sampai Agent E selesai)
pub use self::repos::pricingRepo::{get_pricing, get_pricing_for_model, reset_all_pricing, reset_pricing, update_pricing};

// ── Disabled models
pub use self::repos::disabledModelsRepo::{disable_models, enable_models, get_disabled_by_provider, get_disabled_models};

// ── Usage (statsEmitter → stats_emitter())
pub use self::repos::usageRepo::{
    append_request_log, get_active_requests, get_chart_data, get_recent_logs, get_usage_history, get_usage_stats,
    save_request_usage, stats_emitter, track_pending_request,
};

// ── Request details
pub use self::repos::requestDetailsRepo::{
    get_distinct_providers, get_request_detail_by_id, get_request_details, save_request_detail, RequestDetailsFilter,
};

// ── Driver / init
pub use self::driver::{connect_options, connect_pool_options, get_adapter};

const CONN_COLUMNS: &str = "id, provider, authType, name, email, priority, isActive, data, createdAt, updatedAt";
const NODE_COLUMNS: &str = "id, type, name, data, createdAt, updatedAt";
const POOL_COLUMNS: &str = "id, isActive, testStatus, data, createdAt, updatedAt";
const KEY_COLUMNS_IMPORT: &str = "id, key, name, note, machineId, isActive, createdAt, accessRestricted, accessAllow";

fn extra_with_cols(row_data: &str, cols: &[(&str, Value)]) -> Value {
    let extra = parse_json(Some(row_data), json!({}));
    let mut out = extra.as_object().cloned().unwrap_or_default();
    for (k, v) in cols {
        out.insert(k.to_string(), v.clone());
    }
    Value::Object(out)
}

/// `exportDb()` — port 1:1 dari index.js asal.
pub async fn export_db(db: &DbPool) -> Result<Value> {
    let settings = export_settings(db).await?;

    let mut provider_connections: Vec<Value> = Vec::new();
    for r in sqlx::query(&format!("SELECT {CONN_COLUMNS} FROM providerConnections")).fetch_all(db).await? {
        let data: String = r.get("data");
        provider_connections.push(extra_with_cols(
            &data,
            &[
                ("id", Value::String(r.get::<String, _>("id"))),
                ("provider", Value::String(r.get::<String, _>("provider"))),
                ("authType", Value::String(r.get::<String, _>("authType"))),
                ("name", r.get::<Option<String>, _>("name").map(Value::String).unwrap_or(Value::Null)),
                ("email", r.get::<Option<String>, _>("email").map(Value::String).unwrap_or(Value::Null)),
                ("priority", r.get::<Option<i64>, _>("priority").map(|n| json!(n)).unwrap_or(Value::Null)),
                ("isActive", Value::Bool(r.get::<i64, _>("isActive") == 1)),
                ("createdAt", Value::String(r.get::<String, _>("createdAt"))),
                ("updatedAt", Value::String(r.get::<String, _>("updatedAt"))),
            ],
        ));
    }

    let mut provider_nodes: Vec<Value> = Vec::new();
    for r in sqlx::query(&format!("SELECT {NODE_COLUMNS} FROM providerNodes")).fetch_all(db).await? {
        let data: String = r.get("data");
        provider_nodes.push(extra_with_cols(
            &data,
            &[
                ("id", Value::String(r.get::<String, _>("id"))),
                ("type", r.get::<Option<String>, _>("type").map(Value::String).unwrap_or(Value::Null)),
                ("name", r.get::<Option<String>, _>("name").map(Value::String).unwrap_or(Value::Null)),
                ("createdAt", Value::String(r.get::<String, _>("createdAt"))),
                ("updatedAt", Value::String(r.get::<String, _>("updatedAt"))),
            ],
        ));
    }

    let mut proxy_pools: Vec<Value> = Vec::new();
    for r in sqlx::query(&format!("SELECT {POOL_COLUMNS} FROM proxyPools")).fetch_all(db).await? {
        let data: String = r.get("data");
        proxy_pools.push(extra_with_cols(
            &data,
            &[
                ("id", Value::String(r.get::<String, _>("id"))),
                ("isActive", Value::Bool(r.get::<i64, _>("isActive") == 1)),
                ("testStatus", r.get::<Option<String>, _>("testStatus").map(Value::String).unwrap_or(Value::Null)),
                ("createdAt", Value::String(r.get::<String, _>("createdAt"))),
                ("updatedAt", Value::String(r.get::<String, _>("updatedAt"))),
            ],
        ));
    }

    let mut api_keys: Vec<Value> = Vec::new();
    for r in sqlx::query("SELECT id, key, name, note, machineId, isActive, createdAt, accessRestricted, accessAllow, limitType, limitValue, limitReset, modelLimits, expiresAt FROM apiKeys").fetch_all(db).await? {
        let note = r.get::<Option<String>, _>("note").filter(|s| !s.is_empty());
        let limit = match (r.get::<Option<String>, _>("limitType"), r.get::<Option<f64>, _>("limitValue")) {
            (Some(typ), Some(value)) if value > 0.0 => json!({
                "type": typ,
                "value": value,
                "reset": r.get::<Option<String>, _>("limitReset").unwrap_or_else(|| "never".to_string()),
            }),
            _ => Value::Null,
        };
        api_keys.push(json!({
            "id": r.get::<String, _>("id"),
            "key": r.get::<String, _>("key"),
            "name": r.get::<Option<String>, _>("name"),
            "note": note,
            "machineId": r.get::<Option<String>, _>("machineId"),
            "isActive": r.get::<i64, _>("isActive") == 1,
            "createdAt": r.get::<String, _>("createdAt"),
            "access": key_access_from_columns(r.get::<Option<i64>, _>("accessRestricted"), r.get::<Option<String>, _>("accessAllow").as_deref()),
            "limit": limit,
            "modelLimits": parse_json(r.get::<Option<String>, _>("modelLimits").as_deref(), Value::Array(vec![])),
            "expiresAt": r.get::<Option<String>, _>("expiresAt"),
        }));
    }

    let mut combos: Vec<Value> = Vec::new();
    for r in sqlx::query("SELECT id, name, kind, models, createdAt, updatedAt FROM combos").fetch_all(db).await? {
        combos.push(json!({
            "id": r.get::<String, _>("id"),
            "name": r.get::<String, _>("name"),
            "kind": r.get::<Option<String>, _>("kind"),
            "models": parse_json(Some(&r.get::<String, _>("models")), Value::Array(vec![])),
            "createdAt": r.get::<String, _>("createdAt"),
            "updatedAt": r.get::<String, _>("updatedAt"),
        }));
    }

    let mut model_aliases = Map::new();
    for r in sqlx::query("SELECT key, value FROM kv WHERE scope = 'modelAliases'").fetch_all(db).await? {
        model_aliases.insert(r.get::<String, _>("key"), parse_json(Some(&r.get::<String, _>("value")), Value::Null));
    }
    let mut custom_models: Vec<Value> = Vec::new();
    for r in sqlx::query("SELECT key, value FROM kv WHERE scope = 'customModels'").fetch_all(db).await? {
        custom_models.push(parse_json(Some(&r.get::<String, _>("value")), Value::Null));
    }
    let mut mitm_alias = Map::new();
    for r in sqlx::query("SELECT key, value FROM kv WHERE scope = 'mitmAlias'").fetch_all(db).await? {
        mitm_alias.insert(r.get::<String, _>("key"), parse_json(Some(&r.get::<String, _>("value")), Value::Null));
    }
    let mut pricing = Map::new();
    for r in sqlx::query("SELECT key, value FROM kv WHERE scope = 'pricing'").fetch_all(db).await? {
        pricing.insert(r.get::<String, _>("key"), parse_json(Some(&r.get::<String, _>("value")), Value::Null));
    }

    Ok(json!({
        "settings": settings,
        "providerConnections": provider_connections,
        "providerNodes": provider_nodes,
        "proxyPools": proxy_pools,
        "apiKeys": api_keys,
        "combos": combos,
        "modelAliases": Value::Object(model_aliases),
        "customModels": custom_models,
        "mitmAlias": Value::Object(mitm_alias),
        "pricing": Value::Object(pricing),
    }))
}

fn strip_import_fields(v: &Value, fields: &[&str]) -> Map<String, Value> {
    self::helpers::jsonCol::strip_fields(v, fields).as_object().cloned().unwrap_or_default()
}

/// `importDb(payload)` — port 1:1; transaction wipe + insert, lalu exportDb().
pub async fn import_db(db: &DbPool, payload: &Value) -> Result<Value> {
    if !payload.is_object() {
        return Err(anyhow!("Invalid database payload"));
    }
    let mut tx: Transaction<'_, Sqlite> = crate::db::driver::begin_immediate(db).await?;

    sqlx::query("DELETE FROM settings").execute(&mut *tx).await?;
    sqlx::query("DELETE FROM providerConnections").execute(&mut *tx).await?;
    sqlx::query("DELETE FROM providerNodes").execute(&mut *tx).await?;
    sqlx::query("DELETE FROM proxyPools").execute(&mut *tx).await?;
    sqlx::query("DELETE FROM apiKeys").execute(&mut *tx).await?;
    sqlx::query("DELETE FROM combos").execute(&mut *tx).await?;
    sqlx::query("DELETE FROM kv WHERE scope IN ('modelAliases', 'customModels', 'mitmAlias', 'pricing')").execute(&mut *tx).await?;

    let now = now_iso();

    if let Some(settings) = payload.get("settings") {
        if !settings.is_null() {
            sqlx::query("INSERT INTO settings(id, data) VALUES(1, ?) ON CONFLICT(id) DO UPDATE SET data = excluded.data")
                .bind(strip_null_bytes(&stringify_json(settings)))
                .execute(&mut *tx)
                .await?;
        }
    }

    for c in payload.get("providerConnections").and_then(Value::as_array).cloned().unwrap_or_default() {
        let rest = Value::Object(strip_import_fields(&c, &["id", "provider", "authType", "name", "email", "priority", "isActive", "createdAt", "updatedAt"]));
        sqlx::query("INSERT OR REPLACE INTO providerConnections(id, provider, authType, name, email, priority, isActive, data, createdAt, updatedAt) VALUES(?, ?, ?, ?, ?, ?, ?, ?, ?, ?)")
            .bind(get_str(&c, "id").unwrap_or(""))
            .bind(get_str(&c, "provider").unwrap_or(""))
            .bind(get_str(&c, "authType").unwrap_or("oauth"))
            .bind(get_str(&c, "name"))
            .bind(get_str(&c, "email"))
            .bind(c.get("priority").and_then(Value::as_i64))
            .bind(if c.get("isActive").and_then(Value::as_bool) == Some(false) { 0 } else { 1 })
            .bind(stringify_json(&rest))
            .bind(get_str(&c, "createdAt").unwrap_or(&now))
            .bind(get_str(&c, "updatedAt").unwrap_or(&now))
            .execute(&mut *tx)
            .await?;
    }
    for n in payload.get("providerNodes").and_then(Value::as_array).cloned().unwrap_or_default() {
        let rest = Value::Object(strip_import_fields(&n, &["id", "type", "name", "createdAt", "updatedAt"]));
        sqlx::query("INSERT OR REPLACE INTO providerNodes(id, type, name, data, createdAt, updatedAt) VALUES(?, ?, ?, ?, ?, ?)")
            .bind(get_str(&n, "id").unwrap_or(""))
            .bind(get_str(&n, "type"))
            .bind(get_str(&n, "name"))
            .bind(stringify_json(&rest))
            .bind(get_str(&n, "createdAt").unwrap_or(&now))
            .bind(get_str(&n, "updatedAt").unwrap_or(&now))
            .execute(&mut *tx)
            .await?;
    }
    for p in payload.get("proxyPools").and_then(Value::as_array).cloned().unwrap_or_default() {
        let rest = Value::Object(strip_import_fields(&p, &["id", "isActive", "testStatus", "createdAt", "updatedAt"]));
        sqlx::query("INSERT OR REPLACE INTO proxyPools(id, isActive, testStatus, data, createdAt, updatedAt) VALUES(?, ?, ?, ?, ?, ?)")
            .bind(get_str(&p, "id").unwrap_or(""))
            .bind(if p.get("isActive").and_then(Value::as_bool) == Some(false) { 0 } else { 1 })
            .bind(get_str(&p, "testStatus").unwrap_or("unknown"))
            .bind(stringify_json(&rest))
            .bind(get_str(&p, "createdAt").unwrap_or(&now))
            .bind(get_str(&p, "updatedAt").unwrap_or(&now))
            .execute(&mut *tx)
            .await?;
    }
    for k in payload.get("apiKeys").and_then(Value::as_array).cloned().unwrap_or_default() {
        let mut access = key_access_unrestricted();
        if let Some(a) = k.get("access") {
            if !a.is_null() {
                match validate_key_access_input(a) {
                    Ok(v) => access = v,
                    Err(e) => {
                        tx.rollback().await.ok();
                        return Err(anyhow!("apiKeys {}: {e}", get_str(&k, "id").unwrap_or("")));
                    }
                }
            }
        }
        let (restricted, allow) = key_access_to_columns(&access);
        let limit = k.get("limit").cloned().unwrap_or(Value::Null);
        let (limit_type, limit_value, limit_reset) = match limit.as_object() {
            Some(obj) => (
                obj.get("type").and_then(Value::as_str).map(str::to_string),
                obj.get("value").and_then(Value::as_f64),
                obj.get("reset").and_then(Value::as_str).map(str::to_string),
            ),
            None => (None, None, None),
        };
        let model_limits = match k.get("modelLimits") {
            Some(v) => match crate::stub_shared_utils_keyLimits::parse_model_limits(v) {
                Ok(v) => v,
                Err(e) => {
                    tx.rollback().await.ok();
                    return Err(anyhow!("apiKeys {}: {e}", get_str(&k, "id").unwrap_or("")));
                }
            },
            None => Value::Array(vec![]),
        };
        let model_limits_json = match model_limits.as_array() {
            Some(arr) if !arr.is_empty() => Some(stringify_json(&model_limits)),
            _ => None,
        };
        sqlx::query("INSERT OR REPLACE INTO apiKeys(id, key, name, note, machineId, isActive, createdAt, accessRestricted, accessAllow, limitType, limitValue, limitReset, modelLimits, expiresAt) VALUES(?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)")
            .bind(get_str(&k, "id").unwrap_or(""))
            .bind(get_str(&k, "key").unwrap_or(""))
            .bind(get_str(&k, "name"))
            .bind(get_str(&k, "note"))
            .bind(get_str(&k, "machineId"))
            .bind(if k.get("isActive").and_then(Value::as_bool) == Some(false) { 0 } else { 1 })
            .bind(get_str(&k, "createdAt").unwrap_or(&now))
            .bind(restricted)
            .bind(allow)
            .bind(limit_type)
            .bind(limit_value)
            .bind(limit_reset)
            .bind(model_limits_json)
            .bind(get_str(&k, "expiresAt"))
            .execute(&mut *tx)
            .await?;
    }
    for c in payload.get("combos").and_then(Value::as_array).cloned().unwrap_or_default() {
        sqlx::query("INSERT OR REPLACE INTO combos(id, name, kind, models, createdAt, updatedAt) VALUES(?, ?, ?, ?, ?, ?)")
            .bind(get_str(&c, "id").unwrap_or(""))
            .bind(get_str(&c, "name").unwrap_or(""))
            .bind(get_str(&c, "kind"))
            .bind(stringify_json(&c.get("models").cloned().unwrap_or(Value::Array(vec![]))))
            .bind(get_str(&c, "createdAt").unwrap_or(&now))
            .bind(get_str(&c, "updatedAt").unwrap_or(&now))
            .execute(&mut *tx)
            .await?;
    }
    if let Some(obj) = payload.get("modelAliases").and_then(Value::as_object) {
        for (alias, model) in obj {
            sqlx::query("INSERT OR REPLACE INTO kv(scope, key, value) VALUES('modelAliases', ?, ?)")
                .bind(alias)
                .bind(stringify_json(model))
                .execute(&mut *tx)
                .await?;
        }
    }
    for m in payload.get("customModels").and_then(Value::as_array).cloned().unwrap_or_default() {
        let k = format!(
            "{}|{}|{}",
            get_str(&m, "providerAlias").unwrap_or(""),
            get_str(&m, "id").unwrap_or(""),
            get_str(&m, "type").unwrap_or("llm")
        );
        sqlx::query("INSERT OR REPLACE INTO kv(scope, key, value) VALUES('customModels', ?, ?)")
            .bind(k)
            .bind(stringify_json(&m))
            .execute(&mut *tx)
            .await?;
    }
    if let Some(obj) = payload.get("mitmAlias").and_then(Value::as_object) {
        for (tool, mappings) in obj {
            sqlx::query("INSERT OR REPLACE INTO kv(scope, key, value) VALUES('mitmAlias', ?, ?)")
                .bind(tool)
                .bind(stringify_json(&mappings.clone()))
                .execute(&mut *tx)
                .await?;
        }
    }
    if let Some(obj) = payload.get("pricing").and_then(Value::as_object) {
        for (provider, models) in obj {
            sqlx::query("INSERT OR REPLACE INTO kv(scope, key, value) VALUES('pricing', ?, ?)")
                .bind(provider)
                .bind(stringify_json(&models.clone()))
                .execute(&mut *tx)
                .await?;
        }
    }

    tx.commit().await?;
    export_db(db).await
}

/// `initDb()` — eager init helper (getAdapter).
pub async fn init_db(db: &DbPool) -> Result<()> {
    self::migrate::run_migration_once(db).await
}

pub fn module_name() -> &'static str {
    "src/lib/db/index.js"
}
