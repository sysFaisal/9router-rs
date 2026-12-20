//! Port dari 9router `src/app/api/usage/providers/route.js`
//! (`GET /api/usage/providers` — distinct provider dari request details +
//! nama node openai-compatible dari providerNodes).

use axum::{
    extract::State,
    http::StatusCode,
    response::{IntoResponse, Response},
    Json,
};
use serde_json::{json, Value};
use std::collections::HashSet;

/// `GET /api/usage/providers`
pub async fn get(State(state): State<crate::AppState>) -> Response {
    let providers =
        match crate::db::repos::requestDetailsRepo::get_distinct_providers(&state.db).await {
            Ok(v) => v,
            Err(e) => {
                tracing::error!("Failed to get providers: {e}");
                return (
                    StatusCode::INTERNAL_SERVER_ERROR,
                    Json(json!({ "error": "Failed to fetch providers" })),
                )
                    .into_response();
            }
        };

    let mut node_names: Vec<Value> = Vec::new();
    if let Ok(nodes) = crate::db::repos::nodesRepo::get_provider_nodes(&state.db, &json!({})).await
    {
        for node in nodes {
            let Some(id) = node
                .get("id")
                .and_then(Value::as_str)
                .filter(|s| !s.is_empty())
            else {
                continue;
            };
            let prefix = node
                .get("prefix")
                .and_then(Value::as_str)
                .map(str::to_string);
            let name = node.get("name").and_then(Value::as_str).map(str::to_string);
            if !id.starts_with("openai-compatible-")
                && !id.starts_with("anthropic-compatible-")
                && !id.starts_with("custom-embedding-")
            {
                continue;
            }
            node_names.push(json!({ "id": id, "prefix": prefix, "name": name }));
        }
    }

    let distinct: HashSet<&str> = node_names
        .iter()
        .filter_map(|n| n.get("id").and_then(Value::as_str))
        .collect();
    let _ = distinct;
    Json(json!({ "providers": providers, "nodeNames": node_names })).into_response()
}
