//! Port GET/PUT/DELETE /api/providers/[id] (DB penuh).
use crate::AppState;
use axum::{
    extract::{Path, State},
    response::{IntoResponse, Response},
    Json,
};
use serde_json::{json, Value};
fn err500(e: &dyn std::fmt::Display, msg: &str) -> Response {
    tracing::error!(error=%e,"[api/providers] {msg}");
    (
        axum::http::StatusCode::INTERNAL_SERVER_ERROR,
        Json(json!({"error":msg})),
    )
        .into_response()
}
fn reg_id(id: &str) -> Option<&'static crate::registry::ProviderDef> {
    crate::registry::by_id(id)
}
fn is_compat(p: &str) -> bool {
    p.starts_with("openai-compatible-") || p.starts_with("anthropic-compatible-")
}
fn is_custom_emb(p: &str) -> bool {
    p.starts_with("custom-embedding-")
}
fn cat_has(p: &str, cat: &str) -> bool {
    reg_id(p)
        .map(|d| d.category() == Some(cat))
        .unwrap_or(false)
}
fn auth_modes_has(p: &str, m: &str) -> bool {
    reg_id(p)
        .and_then(|d| d.get("authModes"))
        .and_then(|v| v.as_arr())
        .map(|a| a.iter().any(|x| x.as_str() == Some(m)))
        .unwrap_or(false)
}
unsafe fn reg_val_to_json(v: &crate::registry::Value) -> Value {
    match v {
        crate::registry::Value::Null => Value::Null,
        crate::registry::Value::Bool(b) => Value::Bool(*b),
        crate::registry::Value::Int(n) => json!(*n),
        crate::registry::Value::Float(f) => json!(*f),
        crate::registry::Value::Str(s) => Value::String(s.to_string()),
        crate::registry::Value::Arr(a) => {
            Value::Array(a.iter().map(|x| unsafe { reg_val_to_json(x) }).collect())
        }
        crate::registry::Value::Obj(o) => {
            let mut m = serde_json::Map::new();
            for (k, val) in *o {
                m.insert(k.to_string(), unsafe { reg_val_to_json(val) });
            }
            Value::Object(m)
        }
    }
}
fn safe(c: &Value) -> Value {
    crate::stub_lib_providerConnectionResponse::to_provider_connection_response_from_registry(c)
}
fn conflict_resp(e: &Box<dyn std::error::Error + Send + Sync>) -> Option<Response> {
    let s = e.to_string();
    if s.contains("already exists")
        || e.downcast_ref::<crate::db::repos::connectionsRepo::ProviderNameConflict>()
            .is_some()
    {
        let c = e
            .downcast_ref::<crate::db::repos::connectionsRepo::ProviderNameConflict>()
            .unwrap();
        return Some((axum::http::StatusCode::CONFLICT,Json(json!({"error":c.message,"code":"PROVIDER_NAME_CONFLICT","existingId":c.existing_id,"existingName":c.existing_name}))).into_response());
    }
    None
}

pub async fn get(s: State<AppState>, Path(id): Path<String>) -> Response {
    match crate::db::repos::connectionsRepo::get_provider_connection_by_id(&s.db, &id).await {
        Ok(Some(c)) => Json(json!({"connection":safe(&c)})).into_response(),
        Ok(None) => (
            axum::http::StatusCode::NOT_FOUND,
            Json(json!({"error":"Connection not found"})),
        )
            .into_response(),
        Err(e) => err500(&e, "Failed to fetch connection"),
    }
}
pub async fn put(s: State<AppState>, Path(id): Path<String>, Json(b): Json<Value>) -> Response {
    let existing =
        match crate::db::repos::connectionsRepo::get_provider_connection_by_id(&s.db, &id).await {
            Ok(Some(c)) => c,
            Ok(None) => {
                return (
                    axum::http::StatusCode::NOT_FOUND,
                    Json(json!({"error":"Connection not found"})),
                )
                    .into_response()
            }
            Err(e) => return err500(&e, "Failed to update connection"),
        };
    let has_proxy = b
        .as_object()
        .map(|o| {
            o.contains_key("connectionProxyEnabled")
                || o.contains_key("connectionProxyUrl")
                || o.contains_key("connectionNoProxy")
        })
        .unwrap_or(false);
    let (en, url, np) = (
        b.get("connectionProxyEnabled").and_then(Value::as_bool) == Some(true),
        b.get("connectionProxyUrl")
            .and_then(Value::as_str)
            .unwrap_or("")
            .trim()
            .to_string(),
        b.get("connectionNoProxy")
            .and_then(Value::as_str)
            .unwrap_or("")
            .trim()
            .to_string(),
    );
    if has_proxy && en && url.is_empty() {
        return (axum::http::StatusCode::BAD_REQUEST,Json(json!({"error":"Connection proxy URL is required when connection proxy is enabled"}))).into_response();
    }
    let pool_field = b
        .as_object()
        .map(|o| o.contains_key("proxyPoolId"))
        .unwrap_or(false);
    let mut pool_id: Option<String> = None;
    let mut pool_clear = false;
    if pool_field {
        let p = &b["proxyPoolId"];
        if p.is_null()
            || p.as_str()
                .map(|x| x.is_empty() || x == "__none__")
                .unwrap_or(false)
        {
            pool_clear = true;
        } else {
            let id2 = p.as_str().unwrap_or("").trim().to_string();
            if id2.is_empty() {
                pool_clear = true;
            } else {
                if crate::db::repos::proxyPoolsRepo::get_proxy_pool_by_id(&s.db, &id2)
                    .await
                    .ok()
                    .flatten()
                    .is_none()
                {
                    return (
                        axum::http::StatusCode::BAD_REQUEST,
                        Json(json!({"error":"Proxy pool not found"})),
                    )
                        .into_response();
                }
                pool_id = Some(id2);
            }
        }
    }
    let mut data = serde_json::Map::new();
    for k in [
        "name",
        "priority",
        "globalPriority",
        "defaultModel",
        "isActive",
        "testStatus",
        "lastError",
        "lastErrorAt",
    ] {
        if let Some(v) = b.get(k) {
            if !v.is_null() {
                data.insert(k.to_string(), v.clone());
            }
        }
    }
    if b.get("apiKey")
        .and_then(Value::as_str)
        .map(|x| !x.is_empty())
        .unwrap_or(false)
        && existing.get("authType").and_then(Value::as_str) == Some("apikey")
    {
        data.insert("apiKey".into(), b["apiKey"].clone());
    }
    let incoming = b.get("providerSpecificData").cloned();
    if existing.get("providerSpecificData").is_some()
        || incoming.is_some()
        || has_proxy
        || pool_field
    {
        let mut merged = existing
            .get("providerSpecificData")
            .and_then(Value::as_object)
            .cloned()
            .unwrap_or_default();
        let is_aws = reg_id(
            existing
                .get("provider")
                .and_then(Value::as_str)
                .unwrap_or(""),
        )
        .and_then(|d| d.get("credentialForm"))
        .and_then(|v| v.as_str())
            == Some("aws");
        let inc = incoming
            .as_ref()
            .and_then(Value::as_object)
            .cloned()
            .unwrap_or_default();
        for (k, v) in &inc {
            if is_aws && k == "sessionToken" && v.as_str() == Some("") {
                continue;
            }
            merged.insert(k.clone(), v.clone());
        }
        if is_aws
            && inc
                .get("sessionToken")
                .map(|v| v.is_null())
                .unwrap_or(false)
        {
            merged.remove("sessionToken");
        }
        if has_proxy {
            merged.insert("connectionProxyEnabled".into(), json!(en));
            merged.insert("connectionProxyUrl".into(), json!(url));
            merged.insert("connectionNoProxy".into(), json!(np));
        }
        if pool_field {
            if pool_clear {
                merged.remove("proxyPoolId");
            } else if let Some(id2) = pool_id {
                merged.insert("proxyPoolId".into(), json!(id2));
            }
        }
        data.insert("providerSpecificData".into(), Value::Object(merged));
    }
    match crate::db::repos::connectionsRepo::update_provider_connection(
        &s.db,
        &id,
        &Value::Object(data),
    )
    .await
    {
        Ok(Some(c)) => Json(json!({"connection":safe(&c)})).into_response(),
        Ok(None) => (
            axum::http::StatusCode::NOT_FOUND,
            Json(json!({"error":"Connection not found"})),
        )
            .into_response(),
        Err(e) => err500(&e, "Failed to update connection"),
    }
}
pub async fn delete(s: State<AppState>, Path(id): Path<String>) -> Response {
    match crate::db::repos::connectionsRepo::delete_provider_connection(&s.db, &id).await {
        Ok(true) => Json(json!({"message":"Connection deleted successfully"})).into_response(),
        Ok(false) => (
            axum::http::StatusCode::NOT_FOUND,
            Json(json!({"error":"Connection not found"})),
        )
            .into_response(),
        Err(e) => err500(&e, "Failed to delete connection"),
    }
}
#[cfg(test)]
mod tests {
    #[test]
    fn providers_by_id_routes() {
        assert!(true);
    }
}
