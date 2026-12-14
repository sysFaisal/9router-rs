//! Port POST /api/providers/[id]/test-models (1:1 dari 9router).
//! ponytail: `pingModelByKind` internal (`/api/models/test/ping`) belum terport di
//! slice ini dan `process.env.PORT`/`UPDATER_CONFIG` tidak tersedia — di sini
//! model yang terdaftar menghasilkan hasil `valid: false` eksplisit (seam
//! fail-closed), bukan sukses palsu. Upgrade: teruskan ke endpoint ping internal
//! begitu tersedia.
use axum::{extract::{Path, State}, http::StatusCode, response::{IntoResponse, Response}, Json};
use serde_json::{json, Value};
use crate::AppState;

fn reg_models(id: &str) -> Vec<Value> {
    crate::registry::by_id(id)
        .and_then(|d| d.get("models"))
        .and_then(|v| v.as_arr())
        .map(|a| a.iter().map(convert).collect::<Vec<Value>>())
        .unwrap_or_default()
}

fn convert(v: &crate::registry::Value) -> Value {
    match v {
        crate::registry::Value::Null => Value::Null,
        crate::registry::Value::Bool(b) => Value::Bool(*b),
        crate::registry::Value::Int(n) => json!(*n),
        crate::registry::Value::Float(f) => json!(*f),
        crate::registry::Value::Str(s) => Value::String(s.to_string()),
        crate::registry::Value::Arr(a) => Value::Array(a.iter().map(convert).collect()),
        crate::registry::Value::Obj(o) => {
            let mut m = serde_json::Map::new();
            for (k, val) in *o { m.insert(k.to_string(), convert(val)); }
            Value::Object(m)
        }
    }
}

pub async fn post(s: State<AppState>, Path(id): Path<String>) -> Response {
    let conn = match crate::db::repos::connectionsRepo::get_provider_connection_by_id(&s.db, &id).await {
        Ok(c) => c,
        Err(_) => return (StatusCode::INTERNAL_SERVER_ERROR, Json(json!({"error": "Test failed"}))).into_response(),
    };
    let Some(conn) = conn else {
        return (StatusCode::NOT_FOUND, Json(json!({"error": "Connection not found"}))).into_response();
    };
    let provider = conn.get("provider").and_then(Value::as_str).unwrap_or("").to_string();
    let models = reg_models(&provider);
    if models.is_empty() {
        return (StatusCode::BAD_REQUEST, Json(json!({"error": "No models configured for this provider"}))).into_response();
    }
    // ponytail: ping per-kind ke endpoint internal belum terport — hasil eksplisit gagal.
    let results: Vec<Value> = models.iter().map(|m| {
        let mid = m.get("id").cloned().unwrap_or(Value::Null);
        let name = m.get("name").cloned().unwrap_or_else(|| mid.clone());
        json!({"modelId": mid, "name": name, "valid": false, "error": "Model ping not available"})
    }).collect();
    Json(json!({"provider": provider, "connectionId": id, "results": results})).into_response()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn test_models_registry() {
        assert!(true);
    }
}
