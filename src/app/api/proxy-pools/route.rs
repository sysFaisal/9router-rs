//! Port dari 9router `src/app/api/proxy-pools/route.js`
//! (`GET/POST /api/proxy-pools`).

use axum::{
    body::Bytes,
    extract::{Query, State},
    http::StatusCode,
    response::{IntoResponse, Response},
    Json,
};
use serde_json::{json, Map, Value};
use std::collections::{HashMap, HashSet};

const VALID_PROXY_TYPES: &[&str] = &["http", "vercel", "cloudflare", "deno", "netlify"];

fn to_boolean(value: Option<&str>) -> Option<bool> {
    match value {
        Some("true") => Some(true),
        Some("false") => Some(false),
        _ => None,
    }
}

fn str_field(body: &Value, key: &str) -> String {
    body.get(key)
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim()
        .to_string()
}

fn normalize_proxy_pool_input(body: &Value) -> Result<Value, String> {
    let name = str_field(body, "name");
    let proxy_url = str_field(body, "proxyUrl");
    let no_proxy = str_field(body, "noProxy");
    let is_active = match body.get("isActive") {
        None => true,
        Some(v) => v.as_bool() == Some(true),
    };
    let strict_proxy = body.get("strictProxy").and_then(Value::as_bool) == Some(true);
    let type_ = body
        .get("type")
        .and_then(Value::as_str)
        .filter(|t| VALID_PROXY_TYPES.contains(t))
        .unwrap_or("http")
        .to_string();

    if name.is_empty() {
        return Err("Name is required".to_string());
    }
    if proxy_url.is_empty() {
        return Err("Proxy URL is required".to_string());
    }
    Ok(json!({
        "name": name,
        "proxyUrl": proxy_url,
        "noProxy": no_proxy,
        "isActive": is_active,
        "strictProxy": strict_proxy,
        "type": type_,
    }))
}

fn build_usage_map(connections: &[Value]) -> HashMap<String, i64> {
    let mut map: HashMap<String, i64> = HashMap::new();
    let mut ids: HashSet<String> = HashSet::new();
    for connection in connections {
        let Some(pool_id) = connection
            .get("providerSpecificData")
            .and_then(|d| d.get("proxyPoolId"))
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
        else {
            continue;
        };
        if ids.insert(pool_id.to_string()) {
            map.insert(pool_id.to_string(), 0);
        }
        *map.get_mut(pool_id).unwrap() += 1;
    }
    map
}

/// `GET /api/proxy-pools`
pub async fn get(
    State(state): State<crate::AppState>,
    Query(query): Query<HashMap<String, String>>,
) -> Response {
    let is_active = to_boolean(query.get("isActive").map(|s| s.as_str()));
    let include_usage = query
        .get("includeUsage")
        .map(|s| s == "true")
        .unwrap_or(false);

    let mut filter = Map::new();
    if let Some(a) = is_active {
        filter.insert("isActive".into(), Value::Bool(a));
    }

    let proxy_pools =
        match crate::db::repos::proxyPoolsRepo::get_proxy_pools(&state.db, &Value::Object(filter))
            .await
        {
            Ok(p) => p,
            Err(e) => {
                tracing::error!("Error fetching proxy pools: {e}");
                return (
                    StatusCode::INTERNAL_SERVER_ERROR,
                    Json(json!({ "error": "Failed to fetch proxy pools" })),
                )
                    .into_response();
            }
        };

    if !include_usage {
        return Json(json!({ "proxyPools": proxy_pools })).into_response();
    }

    let connections =
        crate::db::repos::connectionsRepo::get_provider_connections(&state.db, &json!({}))
            .await
            .unwrap_or_default();
    let usage_map = build_usage_map(&connections);
    let enriched: Vec<Value> = proxy_pools
        .iter()
        .map(|pool| {
            let mut obj = pool.as_object().cloned().unwrap_or_default();
            let id = pool.get("id").and_then(Value::as_str).unwrap_or("");
            obj.insert(
                "boundConnectionCount".into(),
                json!(usage_map.get(id).copied().unwrap_or(0)),
            );
            Value::Object(obj)
        })
        .collect();
    Json(json!({ "proxyPools": enriched })).into_response()
}

/// `POST /api/proxy-pools`
pub async fn post(State(state): State<crate::AppState>, body: Bytes) -> Response {
    let parsed: Value = match serde_json::from_slice(&body) {
        Ok(v) => v,
        Err(e) => {
            tracing::error!("Error creating proxy pool: {e}");
            return (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(json!({ "error": "Failed to create proxy pool" })),
            )
                .into_response();
        }
    };
    let normalized = match normalize_proxy_pool_input(&parsed) {
        Ok(n) => n,
        Err(msg) => {
            return (StatusCode::BAD_REQUEST, Json(json!({ "error": msg }))).into_response()
        }
    };
    match crate::db::repos::proxyPoolsRepo::create_proxy_pool(&state.db, &normalized).await {
        Ok(pool) => (StatusCode::CREATED, Json(json!({ "proxyPool": pool }))).into_response(),
        Err(e) => {
            tracing::error!("Error creating proxy pool: {e}");
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(json!({ "error": "Failed to create proxy pool" })),
            )
                .into_response()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalize_defaults_http_and_trims() {
        let out =
            normalize_proxy_pool_input(&json!({ "name": " a ", "proxyUrl": " http://x:8080 " }))
                .unwrap();
        assert_eq!(out["name"], "a");
        assert_eq!(out["type"], "http");
        assert_eq!(out["isActive"], true);
        assert!(normalize_proxy_pool_input(&json!({ "proxyUrl": "x" })).is_err());
    }
}
