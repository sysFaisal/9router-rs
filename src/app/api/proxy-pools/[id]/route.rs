//! Port dari 9router `src/app/api/proxy-pools/[id]/route.js`
//! (`GET/PUT/DELETE /api/proxy-pools/{id}`).

use axum::{
    body::Bytes,
    extract::{Path as AxumPath, State},
    http::StatusCode,
    response::{IntoResponse, Response},
    Json,
};
use serde_json::{json, Map, Value};

fn str_field(body: &Value, key: &str) -> String {
    body.get(key)
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim()
        .to_string()
}

fn normalize_proxy_pool_update(body: &Value) -> Result<Value, String> {
    let mut updates = Map::new();
    let obj = body.as_object().cloned().unwrap_or_default();

    if obj.contains_key("name") {
        let name = str_field(body, "name");
        if name.is_empty() {
            return Err("Name is required".to_string());
        }
        updates.insert("name".into(), Value::String(name));
    }
    if obj.contains_key("proxyUrl") {
        let proxy_url = str_field(body, "proxyUrl");
        if proxy_url.is_empty() {
            return Err("Proxy URL is required".to_string());
        }
        updates.insert("proxyUrl".into(), Value::String(proxy_url));
    }
    if obj.contains_key("noProxy") {
        updates.insert("noProxy".into(), Value::String(str_field(body, "noProxy")));
    }
    if obj.contains_key("isActive") {
        updates.insert(
            "isActive".into(),
            Value::Bool(body.get("isActive").and_then(Value::as_bool) == Some(true)),
        );
    }
    if obj.contains_key("strictProxy") {
        updates.insert(
            "strictProxy".into(),
            Value::Bool(body.get("strictProxy").and_then(Value::as_bool) == Some(true)),
        );
    }
    if obj.contains_key("type") {
        let valid = ["http", "vercel", "cloudflare", "deno", "netlify"];
        let t = body
            .get("type")
            .and_then(Value::as_str)
            .filter(|v| valid.contains(v))
            .unwrap_or("http");
        updates.insert("type".into(), Value::String(t.to_string()));
    }
    Ok(Value::Object(updates))
}

fn count_bound(connections: &[Value], pool_id: &str) -> i64 {
    connections
        .iter()
        .filter(|c| {
            c.get("providerSpecificData")
                .and_then(|d| d.get("proxyPoolId"))
                .and_then(Value::as_str)
                == Some(pool_id)
        })
        .count() as i64
}

/// `GET /api/proxy-pools/{id}`
pub async fn get(State(state): State<crate::AppState>, AxumPath(id): AxumPath<String>) -> Response {
    match crate::db::repos::proxyPoolsRepo::get_proxy_pool_by_id(&state.db, &id).await {
        Ok(Some(pool)) => Json(json!({ "proxyPool": pool })).into_response(),
        Ok(None) => (
            StatusCode::NOT_FOUND,
            Json(json!({ "error": "Proxy pool not found" })),
        )
            .into_response(),
        Err(e) => {
            tracing::error!("Error fetching proxy pool: {e}");
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(json!({ "error": "Failed to fetch proxy pool" })),
            )
                .into_response()
        }
    }
}

/// `PUT /api/proxy-pools/{id}`
pub async fn put(
    State(state): State<crate::AppState>,
    AxumPath(id): AxumPath<String>,
    body: Bytes,
) -> Response {
    let existing =
        match crate::db::repos::proxyPoolsRepo::get_proxy_pool_by_id(&state.db, &id).await {
            Ok(Some(p)) => p,
            Ok(None) => {
                return (
                    StatusCode::NOT_FOUND,
                    Json(json!({ "error": "Proxy pool not found" })),
                )
                    .into_response()
            }
            Err(e) => {
                tracing::error!("Error updating proxy pool: {e}");
                return (
                    StatusCode::INTERNAL_SERVER_ERROR,
                    Json(json!({ "error": "Failed to update proxy pool" })),
                )
                    .into_response();
            }
        };
    let _ = existing;

    let parsed: Value = serde_json::from_slice(&body).unwrap_or(Value::Null);
    let updates = match normalize_proxy_pool_update(&parsed) {
        Ok(u) => u,
        Err(msg) => {
            return (StatusCode::BAD_REQUEST, Json(json!({ "error": msg }))).into_response()
        }
    };

    match crate::db::repos::proxyPoolsRepo::update_proxy_pool(&state.db, &id, &updates).await {
        Ok(Some(updated)) => Json(json!({ "proxyPool": updated })).into_response(),
        _ => (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({ "error": "Failed to update proxy pool" })),
        )
            .into_response(),
    }
}

/// `DELETE /api/proxy-pools/{id}` — 409 bila masih terpakai.
pub async fn delete(
    State(state): State<crate::AppState>,
    AxumPath(id): AxumPath<String>,
) -> Response {
    match crate::db::repos::proxyPoolsRepo::get_proxy_pool_by_id(&state.db, &id).await {
        Ok(Some(_)) => {}
        Ok(None) => {
            return (
                StatusCode::NOT_FOUND,
                Json(json!({ "error": "Proxy pool not found" })),
            )
                .into_response()
        }
        Err(e) => {
            tracing::error!("Error deleting proxy pool: {e}");
            return (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(json!({ "error": "Failed to delete proxy pool" })),
            )
                .into_response();
        }
    }
    let connections =
        crate::db::repos::connectionsRepo::get_provider_connections(&state.db, &json!({}))
            .await
            .unwrap_or_default();
    let bound = count_bound(&connections, &id);
    if bound > 0 {
        return (
            StatusCode::CONFLICT,
            Json(
                json!({ "error": "Proxy pool is currently in use", "boundConnectionCount": bound }),
            ),
        )
            .into_response();
    }
    match crate::db::repos::proxyPoolsRepo::delete_proxy_pool(&state.db, &id).await {
        Ok(_) => Json(json!({ "success": true })).into_response(),
        Err(e) => {
            tracing::error!("Error deleting proxy pool: {e}");
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(json!({ "error": "Failed to delete proxy pool" })),
            )
                .into_response()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn update_normalizes_only_present_keys() {
        let out =
            normalize_proxy_pool_update(&json!({ "isActive": true, "type": "bogus" })).unwrap();
        assert_eq!(out["type"], "http");
        assert_eq!(out["isActive"], true);
        assert!(out.get("name").is_none());
        assert!(normalize_proxy_pool_update(&json!({ "name": "  " })).is_err());
    }
}
