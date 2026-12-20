//! Port GET/PUT /api/providers/[id]/overrides (grup A 1:1 dari 9router).
use crate::AppState;
use axum::{
    extract::{Path, Query, State},
    http::StatusCode,
    response::{IntoResponse, Response},
    Json,
};
use serde_json::{json, Value};

const MAX_HEADERS: usize = 20;
const MAX_HEADER_VALUE_LENGTH: usize = 8192;
const BLOCKED_HEADERS: &[&str] = &[
    "host",
    "content-length",
    "content-type",
    "connection",
    "transfer-encoding",
    "authorization",
    "cookie",
];
fn err(s: StatusCode, m: &str) -> Response {
    (s, Json(json!({"error":m}))).into_response()
}
fn regjson(v: &crate::registry::Value) -> Value {
    match v {
        crate::registry::Value::Null => Value::Null,
        crate::registry::Value::Bool(b) => Value::Bool(*b),
        crate::registry::Value::Int(n) => json!(*n),
        crate::registry::Value::Float(f) => json!(*f),
        crate::registry::Value::Str(s) => Value::String(s.to_string()),
        crate::registry::Value::Arr(a) => Value::Array(a.iter().map(regjson).collect()),
        crate::registry::Value::Obj(o) => {
            let mut m = serde_json::Map::new();
            for (k, val) in *o {
                m.insert(k.to_string(), regjson(val));
            }
            Value::Object(m)
        }
    }
}
fn builtin(canonical: &str) -> Value {
    crate::registry::by_id(canonical)
        .and_then(|d| d.get("headers"))
        .map(regjson)
        .unwrap_or(json!({}))
}
fn normalize(body: &Value) -> Result<Option<Value>, String> {
    let headers = body.get("headers");
    let mut out: Option<Value> = None;
    if let Some(h) = headers {
        if h.is_null() {
        } else {
            let Some(obj) = h.as_object() else {
                return Err("headers must be an object".into());
            };
            let entries: Vec<(&String, &Value)> = obj
                .iter()
                .filter(|(_, v)| *v != &json!("") && !v.is_null())
                .collect();
            if entries.len() > MAX_HEADERS {
                return Err(format!("Too many headers (max {MAX_HEADERS})"));
            }
            let mut clean = serde_json::Map::new();
            for (name, value) in entries {
                if name.is_empty() || !name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
                {
                    return Err(format!("Invalid header name: {name}"));
                }
                let Some(v) = value.as_str() else {
                    return Err(format!("Invalid value for header {name}"));
                };
                if v.contains('\r') || v.contains('\n') {
                    return Err(format!("Invalid value for header {name}"));
                }
                if v.len() > MAX_HEADER_VALUE_LENGTH {
                    return Err(format!(
                        "Header {name} value too long (max {MAX_HEADER_VALUE_LENGTH})"
                    ));
                }
                if BLOCKED_HEADERS.contains(&name.to_lowercase().as_str()) {
                    return Err(format!("Header {name} cannot be overridden"));
                }
                clean.insert(name.clone(), json!(v));
            }
            if !clean.is_empty() {
                out = Some(json!({"headers":clean}));
            }
        }
    }
    Ok(out)
}
async fn read_overrides(db: &crate::db::driver::DbPool) -> Value {
    match crate::db::repos::settingsRepo::get_settings(db).await {
        Ok(s) => s.get("providerOverrides").cloned().unwrap_or(json!({})),
        Err(_) => json!({}),
    }
}
pub async fn get(s: State<AppState>, Path(id): Path<String>) -> Response {
    let canonical = crate::open_sse_services_model::resolve_provider_alias(&id);
    let all = read_overrides(&s.db).await;
    let ov = all.get(&canonical).cloned().unwrap_or(json!({}));
    Json(json!({"headers":ov.get("headers").cloned().unwrap_or(json!({})),"builtinHeaders":builtin(&canonical)})).into_response()
}
pub async fn put(s: State<AppState>, Path(id): Path<String>, Json(b): Json<Value>) -> Response {
    let canonical = crate::open_sse_services_model::resolve_provider_alias(&id);
    let ov = match normalize(&b) {
        Ok(v) => v,
        Err(e) => return err(StatusCode::BAD_REQUEST, &e),
    };
    let cur = read_overrides(&s.db).await;
    let mut next = cur.as_object().cloned().unwrap_or_default();
    match &ov {
        Some(v) => {
            next.insert(canonical.clone(), v.clone());
        }
        None => {
            next.remove(&canonical);
        }
    }
    if let Err(_) =
        crate::db::repos::settingsRepo::update_settings(&s.db, &json!({"providerOverrides":next}))
            .await
    {
        return err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to save overrides",
        );
    }
    Json(json!({"headers":ov.as_ref().and_then(|x|x.get("headers")).cloned().unwrap_or(json!({}))}))
        .into_response()
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn overrides_blocked() {
        assert!(normalize(&json!({"headers":{"Authorization":"x"}})).is_err());
        assert!(normalize(&json!({"headers":{"X-Test":"v"}}))
            .unwrap()
            .is_some());
    }
}
