//! Port dari 9router `src/app/api/models/availability/route.js`
//! (`GET/POST /api/models/availability`).

use axum::{
    body::Bytes,
    extract::State,
    http::StatusCode,
    response::{IntoResponse, Response},
    Json,
};
use serde_json::{json, Map, Value};

const MODEL_LOCK_PREFIX: &str = "modelLock_";

fn parse_ts_ms(v: &Value) -> Option<i64> {
    match v {
        Value::Number(n) => n.as_i64(),
        Value::String(s) => chrono::DateTime::parse_from_rfc3339(s)
            .ok()
            .map(|d| d.timestamp_millis()),
        _ => None,
    }
}

fn value_to_iso_string(v: &Value) -> Value {
    v.clone()
}

fn get_active_model_locks(connection: &Value, now_ms: i64) -> Vec<(String, String, Value)> {
    let mut locks = Vec::new();
    let Some(obj) = connection.as_object() else {
        return locks;
    };
    for (key, value) in obj {
        if !key.starts_with(MODEL_LOCK_PREFIX) || value.is_null() {
            continue;
        }
        let active = parse_ts_ms(value).is_some_and(|t| t > now_ms);
        if active {
            let model = key.strip_prefix(MODEL_LOCK_PREFIX).unwrap_or(key);
            locks.push((
                key.clone(),
                if model.is_empty() {
                    "__all".to_string()
                } else {
                    model.to_string()
                },
                value_to_iso_string(value),
            ));
        }
    }
    locks
}

/// `GET /api/models/availability`
pub async fn get(State(state): State<crate::AppState>) -> Response {
    let connections =
        match crate::db::repos::connectionsRepo::get_provider_connections(&state.db, &json!({}))
            .await
        {
            Ok(c) => c,
            Err(e) => {
                tracing::error!("Failed to get model availability: {e}");
                return (
                    StatusCode::INTERNAL_SERVER_ERROR,
                    Json(json!({ "error": "Failed to fetch model availability" })),
                )
                    .into_response();
            }
        };
    let now_ms = chrono::Utc::now().timestamp_millis();
    let mut models: Vec<Value> = Vec::new();

    for connection in &connections {
        let locks = get_active_model_locks(connection, now_ms);
        let provider = connection.get("provider").cloned().unwrap_or(Value::Null);
        let connection_id = connection.get("id").cloned().unwrap_or(Value::Null);
        let connection_name = connection
            .get("name")
            .filter(|v| !v.is_null())
            .or_else(|| connection.get("email").filter(|v| !v.is_null()))
            .cloned()
            .unwrap_or_else(|| connection_id.clone());
        let last_error = connection.get("lastError").cloned().unwrap_or(Value::Null);

        for (_key, model, until) in &locks {
            models.push(json!({
                "provider": provider,
                "model": model,
                "status": "cooldown",
                "until": until,
                "connectionId": connection_id,
                "connectionName": connection_name,
                "lastError": last_error,
            }));
        }

        if locks.is_empty()
            && connection.get("testStatus").and_then(Value::as_str) == Some("unavailable")
        {
            models.push(json!({
                "provider": provider,
                "model": "__all",
                "status": "unavailable",
                "connectionId": connection_id,
                "connectionName": connection_name,
                "lastError": last_error,
            }));
        }
    }

    Json(json!({ "models": models, "unavailableCount": models.len() })).into_response()
}

/// `POST /api/models/availability` — action `clearCooldown`.
pub async fn post(State(state): State<crate::AppState>, body: Bytes) -> Response {
    let parsed: Value = serde_json::from_slice(&body).unwrap_or(Value::Null);
    let action = parsed
        .get("action")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    let provider = parsed
        .get("provider")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    let model = parsed
        .get("model")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();

    if action != "clearCooldown" || provider.is_empty() || model.is_empty() {
        return (
            StatusCode::BAD_REQUEST,
            Json(json!({ "error": "Invalid request" })),
        )
            .into_response();
    }

    let connections = crate::db::repos::connectionsRepo::get_provider_connections(
        &state.db,
        &json!({ "provider": provider }),
    )
    .await
    .unwrap_or_default();
    let lock_key = format!("{MODEL_LOCK_PREFIX}{model}");

    for connection in &connections {
        let has_lock = connection.get(&lock_key).is_some_and(|v| !v.is_null());
        if !has_lock {
            continue;
        }
        let Some(conn_id) = connection.get("id").and_then(Value::as_str) else {
            continue;
        };
        let mut update = Map::new();
        update.insert(lock_key.clone(), Value::Null);
        if connection.get("testStatus").and_then(Value::as_str) == Some("unavailable") {
            update.insert("testStatus".into(), Value::String("active".into()));
            update.insert("lastError".into(), Value::Null);
            update.insert("lastErrorAt".into(), Value::Null);
            update.insert("backoffLevel".into(), json!(0));
        }
        let _ = crate::db::repos::connectionsRepo::update_provider_connection(
            &state.db,
            conn_id,
            &Value::Object(update),
        )
        .await;
    }

    Json(json!({ "ok": true })).into_response()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn active_locks_filter_expired() {
        let now = chrono::Utc::now().timestamp_millis();
        let future = chrono::DateTime::from_timestamp_millis(now + 60_000)
            .unwrap()
            .to_rfc3339_opts(chrono::SecondsFormat::Millis, true);
        let past = chrono::DateTime::from_timestamp_millis(now - 60_000)
            .unwrap()
            .to_rfc3339_opts(chrono::SecondsFormat::Millis, true);
        let conn =
            json!({ "modelLock_gpt-4": future, "modelLock_old": past, "modelLock_": future });
        let locks = get_active_model_locks(&conn, now);
        assert_eq!(locks.len(), 2);
        assert!(locks.iter().any(|(_, m, _)| m == "__all"));
    }
}
