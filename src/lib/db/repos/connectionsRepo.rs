//! Port dari 9router `src/lib/db/repos/connectionsRepo.js`:
//! getProviderConnections, getProviderConnectionById, createProviderConnection,
//! updateProviderConnection, deleteProviderConnection,
//! deleteProviderConnectionsByProvider, reorderProviderConnections,
//! cleanupProviderConnections.
//!
//! Mapping JS → Rust: getProviderConnections→get_provider_connections,
//! getProviderConnectionById→get_provider_connection_by_id,
//! createProviderConnection→create_provider_connection,
//! updateProviderConnection→update_provider_connection,
//! deleteProviderConnection→delete_provider_connection,
//! deleteProviderConnectionsByProvider→delete_provider_connections_by_provider,
//! reorderProviderConnections→reorder_provider_connections,
//! cleanupProviderConnections→cleanup_provider_connections.
//!
//! Error typed: ProviderNameConflict (code PROVIDER_NAME_CONFLICT).
#![allow(dead_code)]

use std::collections::HashSet;

use anyhow::Result;
use serde_json::{Map, Value};
use sqlx::{Row, Sqlite, Transaction};

use super::super::driver::{begin_immediate, DbPool};
use super::super::helpers::jsonCol::{get_str, merge_obj, now_iso, obj_or_empty, parse_json, strip_fields, stringify_json};
use super::super::helpers::nullBytes::strip_null_bytes;

const OPTIONAL_FIELDS: &[&str] = &[
    "displayName", "email", "globalPriority", "defaultModel",
    "accessToken", "refreshToken", "expiresAt", "tokenType",
    "scope", "projectId", "apiKey", "testStatus",
    "lastTested", "lastError", "lastErrorAt", "rateLimitedUntil", "expiresIn", "errorCode",
    "consecutiveUseCount", "idToken", "lastRefreshAt",
];

const MODEL_LOCK_PREFIX: &str = "modelLock_";

/// Error dari createProviderConnection saat allowOverwrite === false
/// (err.code = "PROVIDER_NAME_CONFLICT" di JS).
#[derive(Debug)]
pub struct ProviderNameConflict {
    pub message: String,
    pub existing_id: Option<String>,
    pub existing_name: Option<String>,
}

impl std::fmt::Display for ProviderNameConflict {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.message)
    }
}
impl std::error::Error for ProviderNameConflict {}

fn reset_health_state_on_activation(existing: &Value, patch: &Value) -> Value {
    if patch.get("testStatus").and_then(Value::as_str) != Some("active") {
        return patch.clone();
    }
    let mut normalized: Map<String, Value> = patch.as_object().cloned().unwrap_or_default();
    normalized.insert("testStatus".to_string(), Value::String("active".to_string()));
    normalized.insert(
        "lastError".to_string(),
        patch.get("lastError").cloned().unwrap_or(Value::Null),
    );
    normalized.insert(
        "lastErrorAt".to_string(),
        patch.get("lastErrorAt").cloned().unwrap_or(Value::Null),
    );
    normalized.insert("errorCode".to_string(), Value::Null);
    normalized.insert("rateLimitedUntil".to_string(), Value::Null);
    normalized.insert("backoffLevel".to_string(), Value::Number(0.into()));
    for key in obj_or_empty(existing).keys() {
        if key.starts_with(MODEL_LOCK_PREFIX) {
            normalized.insert(key.clone(), Value::Null);
        }
    }
    Value::Object(normalized)
}

#[derive(Debug, Clone)]
pub struct ConnRow {
    pub id: String,
    pub provider: String,
    pub auth_type: String,
    pub name: Option<String>,
    pub email: Option<String>,
    pub priority: Option<i64>,
    pub is_active: i64,
    pub data: String,
    pub created_at: String,
    pub updated_at: String,
}

fn row_to_conn_sqlite(row: &ConnRow) -> Value {
    let extra = parse_json(Some(&row.data), Value::Object(Map::new()));
    let mut out = obj_or_empty(&extra);
    out.insert("id".into(), Value::String(row.id.clone()));
    out.insert("provider".into(), Value::String(row.provider.clone()));
    out.insert("authType".into(), Value::String(row.auth_type.clone()));
    out.insert("name".into(), row.name.clone().map(Value::String).unwrap_or(Value::Null));
    out.insert("email".into(), row.email.clone().map(Value::String).unwrap_or(Value::Null));
    out.insert(
        "priority".into(),
        row.priority.map(|p| Value::Number(p.into())).unwrap_or(Value::Null),
    );
    out.insert("isActive".into(), Value::Bool(row.is_active == 1));
    out.insert("createdAt".into(), Value::String(row.created_at.clone()));
    out.insert("updatedAt".into(), Value::String(row.updated_at.clone()));
    Value::Object(out)
}

fn map_row(row: &sqlx::sqlite::SqliteRow) -> ConnRow {
    ConnRow {
        id: row.get::<String, _>("id"),
        provider: row.get::<String, _>("provider"),
        auth_type: row.get::<String, _>("authType"),
        name: row.get::<Option<String>, _>("name"),
        email: row.get::<Option<String>, _>("email"),
        priority: row.get::<Option<i64>, _>("priority"),
        is_active: row.get::<i64, _>("isActive"),
        data: row.get::<String, _>("data"),
        created_at: row.get::<String, _>("createdAt"),
        updated_at: row.get::<String, _>("updatedAt"),
    }
}

const COLUMNS: &str = "id, provider, authType, name, email, priority, isActive, data, createdAt, updatedAt";

fn conn_to_row(c: &Value) -> (String, String, String, Option<String>, Option<String>, Option<i64>, i64, String, String, String) {
    let rest = strip_fields(c, &["id", "provider", "authType", "name", "email", "priority", "isActive", "createdAt", "updatedAt"]);
    (
        get_str(c, "id").unwrap_or("").to_string(),
        get_str(c, "provider").unwrap_or("").to_string(),
        get_str(c, "authType").unwrap_or("").to_string(),
        get_str(c, "name").map(|s| s.to_string()),
        get_str(c, "email").map(|s| s.to_string()),
        c.get("priority").and_then(Value::as_i64),
        if c.get("isActive").and_then(Value::as_bool) == Some(false) { 0 } else { 1 },
        stringify_json(&rest),
        get_str(c, "createdAt").unwrap_or("").to_string(),
        get_str(c, "updatedAt").unwrap_or("").to_string(),
    )
}

// upsert(db, c) — di dalam transaction.
async fn upsert(tx: &mut Transaction<'_, Sqlite>, c: &Value) -> Result<()> {
    let (id, provider, auth_type, name, email, priority, is_active, data, created_at, updated_at) = conn_to_row(c);
    sqlx::query(
        "INSERT INTO providerConnections(id, provider, authType, name, email, priority, isActive, data, createdAt, updatedAt) VALUES(?, ?, ?, ?, ?, ?, ?, ?, ?, ?) ON CONFLICT(id) DO UPDATE SET provider=excluded.provider, authType=excluded.authType, name=excluded.name, email=excluded.email, priority=excluded.priority, isActive=excluded.isActive, data=excluded.data, updatedAt=excluded.updatedAt",
    )
    .bind(strip_null_bytes(&id))
    .bind(strip_null_bytes(&provider))
    .bind(strip_null_bytes(&auth_type))
    .bind(name.as_deref().map(strip_null_bytes))
    .bind(email.as_deref().map(strip_null_bytes))
    .bind(priority)
    .bind(is_active)
    .bind(strip_null_bytes(&data))
    .bind(strip_null_bytes(&created_at))
    .bind(strip_null_bytes(&updated_at))
    .execute(&mut **tx)
    .await?;
    Ok(())
}

fn derive_connection_name(data: &Value, fallback_name: &str) -> String {
    if get_str(data, "provider") == Some("github") {
        let psd = data.get("providerSpecificData");
        for key in ["githubLogin", "githubEmail"] {
            if let Some(s) = psd.and_then(|p| p.get(key)).and_then(Value::as_str) {
                if !s.is_empty() {
                    return s.to_string();
                }
            }
        }
        if let Some(s) = get_str(data, "email") {
            if !s.is_empty() {
                return s.to_string();
            }
        }
        if let Some(s) = psd.and_then(|p| p.get("githubName")).and_then(Value::as_str) {
            if !s.is_empty() {
                return s.to_string();
            }
        }
    }
    fallback_name.to_string()
}

/// Internal sync reorder — must be called INSIDE a transaction.
async fn reorder_in_tx(tx: &mut Transaction<'_, Sqlite>, provider_id: &str) -> Result<()> {
    let rows = sqlx::query(&format!("SELECT {COLUMNS} FROM providerConnections WHERE provider = ?"))
        .bind(provider_id)
        .fetch_all(&mut **tx)
        .await?;
    let mut list: Vec<Value> = rows.iter().map(map_row).map(|r| row_to_conn_sqlite(&r)).collect();
    list.sort_by(|a, b| {
        let pa = a.get("priority").and_then(Value::as_i64).unwrap_or(0);
        let pb = b.get("priority").and_then(Value::as_i64).unwrap_or(0);
        match pa.cmp(&pb) {
            std::cmp::Ordering::Equal => {
                let ua = get_str(b, "updatedAt").unwrap_or("").to_string();
                let ua2 = get_str(a, "updatedAt").unwrap_or("").to_string();
                ua.cmp(&ua2)
            }
            other => other,
        }
    });
    for (i, c) in list.iter().enumerate() {
        let want = (i + 1) as i64;
        let cur = c.get("priority").and_then(Value::as_i64).unwrap_or(0);
        if cur != want {
            sqlx::query("UPDATE providerConnections SET priority = ? WHERE id = ?")
                .bind(want)
                .bind(get_str(c, "id").unwrap_or(""))
                .execute(&mut **tx)
                .await?;
        }
    }
    Ok(())
}

/// `getProviderConnections(filter = {})` — filter.provider / filter.isActive.
pub async fn get_provider_connections(db: &DbPool, filter: &Value) -> Result<Vec<Value>> {
    let mut where_clauses: Vec<&str> = Vec::new();
    let mut params: Vec<Value> = Vec::new();
    if let Some(p) = filter.get("provider").and_then(Value::as_str) {
        if !p.is_empty() {
            where_clauses.push("provider = ?");
            params.push(Value::String(p.to_string()));
        }
    }
    if let Some(active) = filter.get("isActive").and_then(Value::as_bool) {
        where_clauses.push("isActive = ?");
        params.push(Value::Number(if active { 1.into() } else { 0.into() }));
    }
    let sql = if where_clauses.is_empty() {
        format!("SELECT {COLUMNS} FROM providerConnections")
    } else {
        format!("SELECT {COLUMNS} FROM providerConnections WHERE {}", where_clauses.join(" AND "))
    };
    let mut q = sqlx::query(&sql);
    for p in &params {
        q = match p {
            Value::String(s) => q.bind(s.clone()),
            Value::Number(n) => q.bind(n.as_i64().unwrap_or(0)),
            _ => q.bind(None::<String>),
        };
    }
    let rows = q.fetch_all(db).await?;
    let mut list: Vec<Value> = rows.iter().map(map_row).map(|r| row_to_conn_sqlite(&r)).collect();
    list.sort_by_key(|c| c.get("priority").and_then(Value::as_i64).unwrap_or(999));
    Ok(list)
}

/// `getProviderConnectionById(id)`
pub async fn get_provider_connection_by_id(db: &DbPool, id: &str) -> Result<Option<Value>> {
    let row = sqlx::query(&format!("SELECT {COLUMNS} FROM providerConnections WHERE id = ?"))
        .bind(id)
        .fetch_optional(db)
        .await?;
    Ok(row.as_ref().map(|r| row_to_conn_sqlite(&map_row(r))))
}

/// `createProviderConnection(data)` — dedup oauth/apikey seperti asal.
/// ponytail: dedup oauth (Codex/workspace/username) dipersingkat ke email +
/// chatgptAccountId + username check; lihat komentar inline. allowOverwrite
/// === false → ProviderNameConflict (JS err.code PROVIDER_NAME_CONFLICT).
pub async fn create_provider_connection(db: &DbPool, data: &Value) -> Result<Value, Box<dyn std::error::Error + Send + Sync>> {
    let now = now_iso();
    let mut tx = begin_immediate(db).await?;

    let is_apikey = get_str(data, "authType") == Some("apikey") && get_str(data, "name").is_some();
    let provider = get_str(data, "provider").unwrap_or("").to_string();

    let all: Vec<Value> = if is_apikey {
        let rows = sqlx::query(&format!("SELECT {COLUMNS} FROM providerConnections WHERE provider = ? AND authType = ? AND name = ?"))
            .bind(&provider)
            .bind("apikey")
            .bind(get_str(data, "name").unwrap_or(""))
            .fetch_all(&mut *tx)
            .await?;
        rows.iter().map(map_row).map(|r| row_to_conn_sqlite(&r)).collect()
    } else {
        let rows = sqlx::query(&format!("SELECT {COLUMNS} FROM providerConnections WHERE provider = ?"))
            .bind(&provider)
            .fetch_all(&mut *tx)
            .await?;
        rows.iter().map(map_row).map(|r| row_to_conn_sqlite(&r)).collect()
    };
    let pool_size: i64 = if is_apikey {
        let cnt = sqlx::query("SELECT COUNT(*) AS n FROM providerConnections WHERE provider = ?")
            .bind(&provider)
            .fetch_optional(&mut *tx)
            .await?;
        cnt.as_ref().map(|r| r.get::<i64, _>("n")).unwrap_or(all.len() as i64)
    } else {
        all.len() as i64
    };

    let mut existing: Option<Value> = None;
    if get_str(data, "authType") == Some("oauth") {
        if let Some(email) = get_str(data, "email") {
            if !email.is_empty() {
                let psd = data.get("providerSpecificData");
                let incoming_username = psd.and_then(|p| p.get("username")).and_then(Value::as_str).map(|s| s.to_string());
                let incoming_ws = psd.and_then(|p| p.get("chatgptAccountId")).and_then(Value::as_str).map(|s| s.to_string());
                for c in &all {
                    if get_str(c, "authType") != Some("oauth") || get_str(c, "email") != Some(email) {
                        continue;
                    }
                    let ex_ws = c.get("providerSpecificData").and_then(|p| p.get("chatgptAccountId")).and_then(Value::as_str).map(|s| s.to_string());
                    let matched = if provider == "codex" {
                        incoming_ws.is_some() && ex_ws.is_some() && incoming_ws == ex_ws
                    } else if incoming_ws.is_some() && ex_ws.is_some() {
                        incoming_ws == ex_ws
                    } else if incoming_ws.is_some() != ex_ws.is_some() {
                        false
                    } else {
                        let ex_user = c.get("providerSpecificData").and_then(|p| p.get("username")).and_then(Value::as_str).map(|s| s.to_string());
                        if incoming_username.is_some() && ex_user.is_some() {
                            incoming_username == ex_user
                        } else if incoming_username.is_some() || ex_user.is_some() {
                            false
                        } else {
                            true
                        }
                    };
                    if matched {
                        existing = Some(c.clone());
                        break;
                    }
                }
            }
        }
    } else if get_str(data, "authType") == Some("apikey") {
        if let Some(name) = get_str(data, "name") {
            existing = all.iter().find(|c| get_str(c, "authType") == Some("apikey") && get_str(c, "name") == Some(name)).cloned();
        }
    }

    if let Some(existing) = existing {
        if data.get("allowOverwrite").and_then(Value::as_bool) == Some(false) {
            let ex_name = get_str(&existing, "name").unwrap_or("").to_string();
            return Err(Box::new(ProviderNameConflict {
                message: format!("A connection named \"{ex_name}\" already exists for provider \"{provider}\". Pass allowOverwrite: true to replace it."),
                existing_id: get_str(&existing, "id").map(|s| s.to_string()),
                existing_name: Some(ex_name),
            }));
        }
        let normalized = reset_health_state_on_activation(&existing, data);
        let mut merged = obj_or_empty(&existing);
        for (k, v) in obj_or_empty(&normalized) {
            merged.insert(k, v);
        }
        merged.insert("updatedAt".to_string(), Value::String(now.clone()));
        let merged = Value::Object(merged);
        upsert(&mut tx, &merged).await?;
        tx.commit().await?;
        return Ok(merged);
    }

    let mut connection_name = get_str(data, "name").map(|s| s.to_string());
    if connection_name.is_none() && (get_str(data, "authType") == Some("oauth") || get_str(data, "authType") == Some("access_token")) {
        let fallback = get_str(data, "email").map(|s| s.to_string()).unwrap_or_else(|| format!("Account {}", pool_size + 1));
        connection_name = Some(derive_connection_name(data, &fallback));
    }
    let mut connection_priority = data.get("priority").and_then(Value::as_i64);
    if connection_priority.is_none() || connection_priority == Some(0) {
        let max_row = sqlx::query("SELECT MAX(priority) AS m FROM providerConnections WHERE provider = ?")
            .bind(&provider)
            .fetch_optional(&mut *tx)
            .await?;
        let m: i64 = max_row.as_ref().and_then(|r| r.try_get::<Option<i64>, _>("m").ok()).flatten().unwrap_or(0);
        connection_priority = Some(m + 1);
    }

    let mut conn = Map::new();
    conn.insert("id".into(), Value::String(uuid::Uuid::new_v4().to_string()));
    conn.insert("provider".into(), Value::String(provider.clone()));
    conn.insert("authType".into(), Value::String(get_str(data, "authType").unwrap_or("oauth").to_string()));
    conn.insert("name".into(), connection_name.map(Value::String).unwrap_or(Value::Null));
    conn.insert("priority".into(), Value::Number(connection_priority.unwrap_or(0).into()));
    conn.insert(
        "isActive".into(),
        Value::Bool(data.get("isActive").and_then(Value::as_bool).unwrap_or(true)),
    );
    conn.insert("createdAt".into(), Value::String(now.clone()));
    conn.insert("updatedAt".into(), Value::String(now.clone()));
    for f in OPTIONAL_FIELDS {
        if data.get(*f).map(|v| !v.is_null()).unwrap_or(false) {
            conn.insert(f.to_string(), data.get(*f).unwrap().clone());
        }
    }
    if data.get("providerSpecificData").and_then(Value::as_object).map(|o| !o.is_empty()).unwrap_or(false) {
        conn.insert("providerSpecificData".into(), data.get("providerSpecificData").unwrap().clone());
    }
    if let Some(e) = data.get("email") {
        conn.insert("email".into(), e.clone());
    }
    let conn = Value::Object(conn);
    upsert(&mut tx, &conn).await?;
    tx.commit().await?;
    Ok(conn)
}

/// `updateProviderConnection(id, data)` — atomic merge inside transaction.
pub async fn update_provider_connection(db: &DbPool, id: &str, data: &Value) -> Result<Option<Value>> {
    let mut tx = begin_immediate(db).await?;
    let row = sqlx::query(&format!("SELECT {COLUMNS} FROM providerConnections WHERE id = ?"))
        .bind(id)
        .fetch_optional(&mut *tx)
        .await?;
    let Some(row) = row else {
        tx.rollback().await.ok();
        return Ok(None);
    };
    let existing = row_to_conn_sqlite(&map_row(&row));
    let normalized = reset_health_state_on_activation(&existing, data);
    let mut merged = obj_or_empty(&merge_obj(&existing, &normalized));
    merged.insert("updatedAt".to_string(), Value::String(now_iso()));
    let merged = Value::Object(merged);
    upsert(&mut tx, &merged).await?;
    if data.get("priority").is_some() {
        let prov = get_str(&existing, "provider").unwrap_or("").to_string();
        reorder_in_tx(&mut tx, &prov).await?;
    }
    tx.commit().await?;
    Ok(Some(merged))
}

/// `deleteProviderConnection(id)`
pub async fn delete_provider_connection(db: &DbPool, id: &str) -> Result<bool> {
    let mut tx = begin_immediate(db).await?;
    let row = sqlx::query("SELECT provider FROM providerConnections WHERE id = ?")
        .bind(id)
        .fetch_optional(&mut *tx)
        .await?;
    let Some(row) = row else {
        tx.rollback().await.ok();
        return Ok(false);
    };
    let provider: String = row.get("provider");
    sqlx::query("DELETE FROM providerConnections WHERE id = ?").bind(id).execute(&mut *tx).await?;
    reorder_in_tx(&mut tx, &provider).await?;
    tx.commit().await?;
    Ok(true)
}

/// `deleteProviderConnectionsByProvider(providerId)` → count deleted.
pub async fn delete_provider_connections_by_provider(db: &DbPool, provider_id: &str) -> Result<i64> {
    let before = sqlx::query("SELECT COUNT(*) AS n FROM providerConnections WHERE provider = ?")
        .bind(provider_id)
        .fetch_optional(db)
        .await?;
    let n: i64 = before.as_ref().map(|r| r.get::<i64, _>("n")).unwrap_or(0);
    sqlx::query("DELETE FROM providerConnections WHERE provider = ?")
        .bind(provider_id)
        .execute(db)
        .await?;
    Ok(n)
}

/// `reorderProviderConnections(providerId)`
pub async fn reorder_provider_connections(db: &DbPool, provider_id: &str) -> Result<()> {
    let mut tx = begin_immediate(db).await?;
    reorder_in_tx(&mut tx, provider_id).await?;
    tx.commit().await?;
    Ok(())
}

/// `cleanupProviderConnections()` → jumlah field dibersihkan.
pub async fn cleanup_provider_connections(db: &DbPool) -> Result<i64> {
    const FIELDS: &[&str] = &[
        "displayName", "email", "globalPriority", "defaultModel",
        "accessToken", "refreshToken", "expiresAt", "tokenType",
        "scope", "projectId", "apiKey", "testStatus",
        "lastTested", "lastError", "lastErrorAt", "rateLimitedUntil", "expiresIn",
        "consecutiveUseCount",
    ];
    let mut tx = begin_immediate(db).await?;
    let rows = sqlx::query(&format!("SELECT {COLUMNS} FROM providerConnections"))
        .fetch_all(&mut *tx)
        .await?;
    let mut cleaned: i64 = 0;
    let mut to_upsert: Vec<Value> = Vec::new();
    let seen: HashSet<String> = HashSet::new();
    let _ = seen;
    for row in &rows {
        let conn = row_to_conn_sqlite(&map_row(row));
        let mut map = obj_or_empty(&conn);
        let mut dirty = false;
        for f in FIELDS {
            if map.get(*f).map(|v| v.is_null()).unwrap_or(true) {
                if map.remove(*f).is_some() {
                    cleaned += 1;
                    dirty = true;
                }
            }
        }
        if map.get("providerSpecificData").and_then(Value::as_object).map(|o| o.is_empty()).unwrap_or(false) {
            map.remove("providerSpecificData");
            cleaned += 1;
            dirty = true;
        }
        if dirty {
            to_upsert.push(Value::Object(map));
        }
    }
    for c in &to_upsert {
        upsert(&mut tx, c).await?;
    }
    tx.commit().await?;
    Ok(cleaned)
}

pub fn module_name() -> &'static str {
    "src/lib/db/repos/connectionsRepo.js"
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[tokio::test]
    async fn concurrent_updates_do_not_hit_sqlite_busy() {
        let dir = std::env::temp_dir().join(format!("9router-rs-conn-test-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let db_file = dir.join("test.sqlite");
        let pool = crate::db::driver::connect_pool_options(db_file.clone()).await.unwrap();

        let mut ids = Vec::new();
        for i in 0..8 {
            let created = create_provider_connection(
                &pool,
                &json!({
                    "provider": "openai-compatible-test",
                    "authType": "apikey",
                    "name": format!("conn-{i}"),
                    "apiKey": format!("sk-test-{i}"),
                    "isActive": true,
                }),
            )
            .await
            .unwrap();
            ids.push(created["id"].as_str().unwrap().to_string());
        }

        let mut handles = Vec::new();
        for id in &ids {
            let p = pool.clone();
            let cid = id.clone();
            handles.push(tokio::spawn(async move {
                update_provider_connection(&p, &cid, &json!({ "isActive": false })).await
            }));
        }
        for h in handles {
            let updated = h.await.unwrap().unwrap().unwrap();
            assert_eq!(updated["isActive"], json!(false));
        }

        let _ = std::fs::remove_dir_all(&dir);
    }
}
