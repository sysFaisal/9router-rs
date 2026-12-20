//! Port dari 9router `src/app/api/provider-nodes/route.js`
//! (`GET/POST /api/provider-nodes`).

use axum::{
    body::Bytes,
    extract::State,
    http::StatusCode,
    response::{IntoResponse, Response},
    Json,
};
use serde_json::{json, Value};

const OPENAI_COMPATIBLE_PREFIX: &str = "openai-compatible-";
const ANTHROPIC_COMPATIBLE_PREFIX: &str = "anthropic-compatible-";
const CUSTOM_EMBEDDING_PREFIX: &str = "custom-embedding-";

const OPENAI_COMPATIBLE_DEFAULTS_BASE_URL: &str = "https://api.openai.com/v1";
const ANTHROPIC_COMPATIBLE_DEFAULTS_BASE_URL: &str = "https://api.anthropic.com/v1";
const CUSTOM_EMBEDDING_DEFAULTS_BASE_URL: &str = "https://api.openai.com/v1";

fn body_str<'a>(body: &'a Value, key: &str) -> Option<&'a str> {
    body.get(key).and_then(Value::as_str)
}

fn trim_or_empty(s: Option<&str>) -> String {
    s.unwrap_or("").trim().to_string()
}

fn strip_one_trailing_slash(s: &str) -> String {
    s.strip_suffix('/').unwrap_or(s).to_string()
}

/// `GET /api/provider-nodes`
pub async fn get(State(state): State<crate::AppState>) -> Response {
    match crate::db::repos::nodesRepo::get_provider_nodes(&state.db, &json!({})).await {
        Ok(nodes) => Json(json!({ "nodes": nodes })).into_response(),
        Err(e) => {
            tracing::error!("Error fetching provider nodes: {e}");
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(json!({ "error": "Failed to fetch provider nodes" })),
            )
                .into_response()
        }
    }
}

/// `POST /api/provider-nodes`
pub async fn post(State(state): State<crate::AppState>, body: Bytes) -> Response {
    let parsed: Value = match serde_json::from_slice(&body) {
        Ok(v) => v,
        Err(e) => {
            tracing::error!("Error creating provider node: {e}");
            return (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(json!({ "error": "Failed to create provider node" })),
            )
                .into_response();
        }
    };
    let name = trim_or_empty(body_str(&parsed, "name"));
    let prefix = trim_or_empty(body_str(&parsed, "prefix"));
    let api_type = body_str(&parsed, "apiType").map(str::to_string);
    let base_url = body_str(&parsed, "baseUrl").map(str::to_string);
    let node_type = body_str(&parsed, "type")
        .unwrap_or("openai-compatible")
        .to_string();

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

    let new_node: Value = if node_type == "openai-compatible" {
        let Some(api_type) = api_type.clone().filter(|t| t == "chat" || t == "responses") else {
            return (
                StatusCode::BAD_REQUEST,
                Json(json!({ "error": "Invalid OpenAI compatible API type" })),
            )
                .into_response();
        };
        json!({
            "id": format!("{OPENAI_COMPATIBLE_PREFIX}{api_type}-{}", uuid::Uuid::new_v4()),
            "type": "openai-compatible",
            "prefix": prefix,
            "apiType": api_type,
            "baseUrl": trim_or_empty(base_url.as_deref()).if_empty_then(OPENAI_COMPATIBLE_DEFAULTS_BASE_URL),
            "name": name,
        })
    } else if node_type == "custom-embedding" {
        let mut sanitized = strip_one_trailing_slash(
            &trim_or_empty(base_url.as_deref()).if_empty_then(CUSTOM_EMBEDDING_DEFAULTS_BASE_URL),
        );
        if let Some(s) = sanitized.strip_suffix("/embeddings") {
            sanitized = s.to_string();
        }
        json!({
            "id": format!("{CUSTOM_EMBEDDING_PREFIX}{}", uuid::Uuid::new_v4()),
            "type": "custom-embedding",
            "prefix": prefix,
            "baseUrl": sanitized,
            "name": name,
        })
    } else if node_type == "anthropic-compatible" {
        let mut sanitized = strip_one_trailing_slash(
            &trim_or_empty(base_url.as_deref())
                .if_empty_then(ANTHROPIC_COMPATIBLE_DEFAULTS_BASE_URL),
        );
        if let Some(s) = sanitized.strip_suffix("/messages") {
            sanitized = s.to_string();
        }
        json!({
            "id": format!("{ANTHROPIC_COMPATIBLE_PREFIX}{}", uuid::Uuid::new_v4()),
            "type": "anthropic-compatible",
            "prefix": prefix,
            "baseUrl": sanitized,
            "name": name,
        })
    } else {
        return (
            StatusCode::BAD_REQUEST,
            Json(json!({ "error": "Invalid provider node type" })),
        )
            .into_response();
    };

    match crate::db::repos::nodesRepo::create_provider_node(&state.db, &new_node).await {
        Ok(node) => (StatusCode::CREATED, Json(json!({ "node": node }))).into_response(),
        Err(e) => {
            tracing::error!("Error creating provider node: {e}");
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(json!({ "error": "Failed to create provider node" })),
            )
                .into_response()
        }
    }
}

trait IfEmptyThen {
    fn if_empty_then(self, fallback: &str) -> String;
}
impl IfEmptyThen for String {
    fn if_empty_then(self, fallback: &str) -> String {
        if self.is_empty() {
            fallback.to_string()
        } else {
            self
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sanitizes_suffixes_like_js() {
        assert_eq!(strip_one_trailing_slash("https://x/v1/"), "https://x/v1");
    }
}
