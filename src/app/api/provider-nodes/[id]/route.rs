//! Port dari 9router `src/app/api/provider-nodes/[id]/route.js`
//! (`PUT/DELETE /api/provider-nodes/{id}`).

use axum::{
    body::Bytes,
    extract::{Path as AxumPath, State},
    http::StatusCode,
    response::{IntoResponse, Response},
    Json,
};
use serde_json::{json, Map, Value};

fn trim(s: Option<&str>) -> String {
    s.unwrap_or("").trim().to_string()
}

/// `PUT /api/provider-nodes/{id}`
pub async fn put(
    State(state): State<crate::AppState>,
    AxumPath(id): AxumPath<String>,
    body: Bytes,
) -> Response {
    let parsed: Value = match serde_json::from_slice(&body) {
        Ok(v) => v,
        Err(e) => {
            tracing::error!("Error updating provider node: {e}");
            return (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(json!({ "error": "Failed to update provider node" })),
            )
                .into_response();
        }
    };
    let name = trim(parsed.get("name").and_then(Value::as_str));
    let prefix = trim(parsed.get("prefix").and_then(Value::as_str));
    let api_type = parsed
        .get("apiType")
        .and_then(Value::as_str)
        .map(str::to_string);
    let base_url_raw = trim(parsed.get("baseUrl").and_then(Value::as_str));

    let node = match crate::db::repos::nodesRepo::get_provider_node_by_id(&state.db, &id).await {
        Ok(Some(n)) => n,
        Ok(None) => {
            return (
                StatusCode::NOT_FOUND,
                Json(json!({ "error": "Provider node not found" })),
            )
                .into_response()
        }
        Err(e) => {
            tracing::error!("Error updating provider node: {e}");
            return (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(json!({ "error": "Failed to update provider node" })),
            )
                .into_response();
        }
    };

    if name.is_empty() {
        return (
            StatusCode::BAD_REQUEST,
            Json(json!({ "error": "Name is required" })),
        )
            .into_response();
    }
    if prefix.is_empty() {
        return (
            StatusCode::BAD_REQUEST,
            Json(json!({ "error": "Prefix is required" })),
        )
            .into_response();
    }

    let node_type = node
        .get("type")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    if node_type == "openai-compatible" {
        match &api_type {
            Some(t) if t == "chat" || t == "responses" => {}
            _ => {
                return (
                    StatusCode::BAD_REQUEST,
                    Json(json!({ "error": "Invalid OpenAI compatible API type" })),
                )
                    .into_response()
            }
        }
    }
    if base_url_raw.is_empty() {
        return (
            StatusCode::BAD_REQUEST,
            Json(json!({ "error": "Base URL is required" })),
        )
            .into_response();
    }

    let mut sanitized = base_url_raw;
    if node_type == "anthropic-compatible" {
        sanitized = sanitized
            .strip_suffix('/')
            .unwrap_or(&sanitized)
            .to_string();
        if let Some(s) = sanitized.strip_suffix("/messages") {
            sanitized = s.to_string();
        }
    }
    if node_type == "custom-embedding" {
        sanitized = sanitized
            .strip_suffix('/')
            .unwrap_or(&sanitized)
            .to_string();
        if let Some(s) = sanitized.strip_suffix("/embeddings") {
            sanitized = s.to_string();
        }
    }

    let mut updates = Map::new();
    updates.insert("name".into(), Value::String(name));
    updates.insert("prefix".into(), Value::String(prefix.clone()));
    updates.insert("baseUrl".into(), Value::String(sanitized.clone()));
    if node_type == "openai-compatible" {
        updates.insert("apiType".into(), json!(api_type.clone()));
    }

    let updated = match crate::db::repos::nodesRepo::update_provider_node(
        &state.db,
        &id,
        &Value::Object(updates),
    )
    .await
    {
        Ok(Some(u)) => u,
        Ok(None) => {
            return (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(json!({ "error": "Failed to update provider node" })),
            )
                .into_response()
        }
        Err(e) => {
            tracing::error!("Error updating provider node: {e}");
            return (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(json!({ "error": "Failed to update provider node" })),
            )
                .into_response();
        }
    };

    // Cascade ke semua koneksi provider ini, persis asal.
    let connections = crate::db::repos::connectionsRepo::get_provider_connections(
        &state.db,
        &json!({ "provider": id }),
    )
    .await
    .unwrap_or_default();
    for connection in &connections {
        let Some(conn_id) = connection.get("id").and_then(Value::as_str) else {
            continue;
        };
        let mut psd = connection
            .get("providerSpecificData")
            .and_then(Value::as_object)
            .cloned()
            .unwrap_or_default();
        psd.insert("prefix".into(), Value::String(prefix.clone()));
        psd.insert(
            "apiType".into(),
            if node_type == "openai-compatible" {
                json!(api_type.clone())
            } else {
                Value::Null
            },
        );
        psd.insert("baseUrl".into(), Value::String(sanitized.clone()));
        psd.insert(
            "nodeName".into(),
            updated.get("name").cloned().unwrap_or(Value::Null),
        );
        let _ = crate::db::repos::connectionsRepo::update_provider_connection(
            &state.db,
            conn_id,
            &json!({ "providerSpecificData": Value::Object(psd) }),
        )
        .await;
    }

    Json(json!({ "node": updated })).into_response()
}

/// `DELETE /api/provider-nodes/{id}`
pub async fn delete(
    State(state): State<crate::AppState>,
    AxumPath(id): AxumPath<String>,
) -> Response {
    match crate::db::repos::nodesRepo::get_provider_node_by_id(&state.db, &id).await {
        Ok(Some(_)) => {}
        Ok(None) => {
            return (
                StatusCode::NOT_FOUND,
                Json(json!({ "error": "Provider node not found" })),
            )
                .into_response()
        }
        Err(e) => {
            tracing::error!("Error deleting provider node: {e}");
            return (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(json!({ "error": "Failed to delete provider node" })),
            )
                .into_response();
        }
    }
    let _ =
        crate::db::repos::connectionsRepo::delete_provider_connections_by_provider(&state.db, &id)
            .await;
    match crate::db::repos::nodesRepo::delete_provider_node(&state.db, &id).await {
        Ok(_) => Json(json!({ "success": true })).into_response(),
        Err(e) => {
            tracing::error!("Error deleting provider node: {e}");
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(json!({ "error": "Failed to delete provider node" })),
            )
                .into_response()
        }
    }
}
