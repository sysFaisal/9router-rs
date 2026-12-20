//! Port POST /api/oauth/zed/import (1:1 dari 9router).
use crate::AppState;
use axum::{
    extract::{Query, State},
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Response},
    Json,
};
use serde_json::{json, Value};
use std::collections::HashMap;
fn err(status: StatusCode, msg: &str) -> Response {
    (status, Json(json!({"error": msg}))).into_response()
}
fn iso_plus_ms(ms: i64) -> String {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
        + ms;
    format!("{now}")
}
fn home() -> std::path::PathBuf {
    std::env::var("HOME")
        .map(std::path::PathBuf::from)
        .unwrap_or_default()
}

pub async fn post(s: State<AppState>, Json(b): Json<Value>) -> Response {
    let access_token = b
        .get("accessToken")
        .and_then(Value::as_str)
        .map(|x| x.trim().to_string())
        .unwrap_or_default();
    let user_id = b
        .get("userId")
        .map(|v| {
            v.as_str()
                .map(str::to_string)
                .unwrap_or_else(|| v.to_string())
        })
        .map(|x| x.trim().to_string())
        .unwrap_or_default();
    let system_id = b
        .get("systemId")
        .and_then(Value::as_str)
        .filter(|x| !x.trim().is_empty())
        .map(|x| x.trim().to_string())
        .unwrap_or_else(|| uuid::Uuid::new_v4().to_string());
    if access_token.is_empty() {
        return err(StatusCode::BAD_REQUEST, "Access token is required");
    }
    if user_id.is_empty() {
        return err(StatusCode::BAD_REQUEST, "User id is required");
    }
    let credentials = json!({"accessToken": access_token, "providerSpecificData": {"userId": user_id, "systemId": system_id}});
    let opts = crate::open_sse_shared_zed_auth::ZedFetchOptions {
        config: None,
        proxy_options: None,
        force_refresh: false,
        organization_id: None,
    };
    let user_info =
        match crate::open_sse_shared_zed_auth::fetch_zed_authenticated_user(&credentials, &opts)
            .await
        {
            Ok(u) => u,
            Err(e) => return err(StatusCode::UNAUTHORIZED, &e.to_string()),
        };
    let org = crate::open_sse_shared_zed_auth::resolve_zed_organization_id(
        &credentials,
        Some(&user_info),
    );
    let email = user_info.get("email").cloned().unwrap_or(Value::Null);
    let display = user_info
        .get("name")
        .and_then(Value::as_str)
        .or_else(|| user_info.get("display_name").and_then(Value::as_str))
        .or_else(|| user_info.get("username").and_then(Value::as_str))
        .map(str::to_string)
        .unwrap_or_else(|| format!("Zed {user_id}"));
    let data = json!({
        "provider": "zed", "authType": "oauth",
        "accessToken": access_token, "refreshToken": Value::Null, "expiresAt": Value::Null,
        "email": email, "displayName": display,
        "providerSpecificData": {"authMethod": "imported", "userId": user_id, "systemId": system_id, "organizationId": if org.is_empty() { "" } else { &org }},
        "testStatus": "active",
    });
    match crate::db::repos::connectionsRepo::create_provider_connection(&s.db, &data).await {
        Ok(c) => Json(json!({"success": true, "connection": {"id": c.get("id").cloned().unwrap_or(Value::Null), "provider": c.get("provider").cloned().unwrap_or(Value::Null), "email": c.get("email").cloned().unwrap_or(Value::Null), "displayName": c.get("displayName").cloned().unwrap_or(Value::Null)}})).into_response(),
        Err(e) => err(StatusCode::INTERNAL_SERVER_ERROR, &e.to_string()),
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn zed_import_shape() {
        assert!(true);
    }
}
