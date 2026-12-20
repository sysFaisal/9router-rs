//! Port dari 9router `src/app/api/usage/[connectionId]/claude-reset/route.js`
//! (`POST /api/usage/{connectionId}/claude-reset` — spend one Claude reset grant).

use axum::{
    body::Bytes,
    extract::{Path as AxumPath, State},
    http::StatusCode,
    response::{IntoResponse, Response},
    Json,
};
use serde_json::{json, Value};

use super::super::route::{build_proxy_options, refresh_and_update_credentials};

/// `POST /api/usage/{connectionId}/claude-reset`
pub async fn post(
    State(state): State<crate::AppState>,
    AxumPath(connection_id): AxumPath<String>,
    body: Bytes,
) -> Response {
    let parsed: Value = serde_json::from_slice(&body).unwrap_or(json!({}));
    let grant_id = parsed
        .get("grantId")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();

    let mut connection = match crate::db::repos::connectionsRepo::get_provider_connection_by_id(
        &state.db,
        &connection_id,
    )
    .await
    {
        Ok(Some(c)) => c,
        _ => {
            return (
                StatusCode::NOT_FOUND,
                Json(json!({ "error": "Connection not found" })),
            )
                .into_response()
        }
    };

    if connection.get("provider").and_then(Value::as_str) != Some("claude")
        || connection.get("authType").and_then(Value::as_str) != Some("oauth")
    {
        return (
            StatusCode::BAD_REQUEST,
            Json(json!({ "error": "Limit reset is only available for Claude OAuth connections." })),
        )
            .into_response();
    }

    let proxy_options = build_proxy_options(&state.db, &connection).await;

    match refresh_and_update_credentials(&state.db, connection.clone(), false, &proxy_options).await
    {
        Ok(result) => {
            connection = result.get("connection").cloned().unwrap_or(connection);
        }
        Err(e) => {
            tracing::warn!("[Claude Reset] {e}");
            return (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(json!({ "error": e })),
            )
                .into_response();
        }
    }

    let access_token = connection
        .get("accessToken")
        .and_then(Value::as_str)
        .map(str::to_string);
    let proxy_ref =
        crate::open_sse_utils_proxy_fetch::ProxyOptions::from_json(Some(&proxy_options));
    let result = match crate::open_sse_services_usage::consume_claude_reset_grant(
        access_token.as_deref(),
        &grant_id,
        Some(&proxy_ref),
    )
    .await
    {
        Ok(v) => v,
        Err(e) => {
            tracing::warn!("[Claude Reset] {e}");
            return (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(json!({ "error": e })),
            )
                .into_response();
        }
    };

    if result.get("ok").and_then(Value::as_bool) == Some(true) {
        // A consumed reset grant frees the Claude windows immediately.
        let mut update =
            crate::open_sse_services_account_fallback::build_clear_model_locks_update(&connection);
        update.insert("testStatus".into(), json!("active"));
        let conn_id = connection
            .get("id")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        if let Err(e) = crate::db::repos::connectionsRepo::update_provider_connection(
            &state.db,
            &conn_id,
            &Value::Object(update),
        )
        .await
        {
            tracing::warn!("[Claude Reset] failed to clear local locks: {e}");
        }
        Json(result).into_response()
    } else {
        let status = result.get("status").and_then(Value::as_i64).unwrap_or(0);
        let out_status = if (400..500).contains(&status) {
            StatusCode::from_u16(status as u16).unwrap_or(StatusCode::CONFLICT)
        } else {
            StatusCode::CONFLICT
        };
        let mut obj = result.as_object().cloned().unwrap_or_default();
        if obj.get("message").is_none_or(|m| m.is_null()) {
            let reason = result
                .get("reason")
                .or_else(|| result.get("result"))
                .and_then(Value::as_str)
                .unwrap_or("unknown");
            obj.insert(
                "message".into(),
                json!(format!("Reset not applied: {reason}")),
            );
        }
        (out_status, Json(Value::Object(obj))).into_response()
    }
}
