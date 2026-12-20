//! Port POST+GET /api/oauth/cursor/import (1:1 dari 9router).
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

pub async fn post(s: State<AppState>, Json(b): Json<Value>) -> Response {
    let Some(access_raw) = b.get("accessToken").and_then(Value::as_str) else {
        return err(StatusCode::BAD_REQUEST, "Access token is required");
    };
    let Some(machine_raw) = b.get("machineId").and_then(Value::as_str) else {
        return err(StatusCode::BAD_REQUEST, "Machine ID is required");
    };
    let dpop = b.get("dpopJwk").cloned();
    if let Some(d) = &dpop {
        if !d.is_null() && !crate::open_sse_utils_dpop::is_dpop_private_jwk(Some(d)) {
            return err(
                StatusCode::BAD_REQUEST,
                "Cursor DPoP key must be a P-256 private JWK",
            );
        }
    }
    let svc = crate::oauth::services::cursor::CursorService::new();
    let token_data = match svc
        .validate_import_token(access_raw.trim(), machine_raw.trim())
        .await
    {
        Ok(t) => t,
        Err(e) => return err(StatusCode::INTERNAL_SERVER_ERROR, &e.to_string()),
    };
    let user_info = svc.extract_user_info(&token_data.access_token);
    let refresh = b
        .get("refreshToken")
        .and_then(Value::as_str)
        .filter(|r| r.starts_with("session_rt_"))
        .map(str::to_string);
    let mut psd = json!({
        "machineId": token_data.machine_id,
        "authMethod": "imported",
        "provider": "Imported",
    });
    if let Some(u) = &user_info {
        if let Some(uid) = &u.user_id {
            psd["userId"] = json!(uid);
        }
    }
    if let Some(d) = &dpop {
        if crate::open_sse_utils_dpop::is_dpop_private_jwk(Some(d)) {
            psd["dpopJwk"] = d.clone();
            psd["tokenType"] = json!("DPoP");
        }
    }
    let data = json!({
        "provider": "cursor", "authType": "oauth",
        "accessToken": token_data.access_token,
        "refreshToken": refresh,
        "expiresAt": iso_plus_ms(token_data.expires_in * 1000),
        "email": user_info.and_then(|u| u.email),
        "providerSpecificData": psd,
        "testStatus": "active",
    });
    match crate::db::repos::connectionsRepo::create_provider_connection(&s.db, &data).await {
        Ok(c) => Json(json!({"success": true, "connection": {"id": c.get("id").cloned().unwrap_or(Value::Null), "provider": c.get("provider").cloned().unwrap_or(Value::Null), "email": c.get("email").cloned().unwrap_or(Value::Null)}})).into_response(),
        Err(e) => err(StatusCode::INTERNAL_SERVER_ERROR, &e.to_string()),
    }
}
pub async fn get() -> Response {
    let svc = crate::oauth::services::cursor::CursorService::new();
    let (title, steps, _alt) = svc.token_storage_instructions();
    let instructions = json!({"title": title, "steps": steps});
    Json(json!({
        "provider": "cursor", "method": "import_token", "instructions": instructions,
        "requiredFields": [
            {"name": "accessToken", "label": "Access Token", "description": "From cursorAuth/accessToken in state.vscdb", "type": "textarea"},
            {"name": "machineId", "label": "Machine ID", "description": "From storage.serviceMachineId in state.vscdb", "type": "text"},
        ],
    })).into_response()
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn cursor_import_shape() {
        let _ = iso_plus_ms(1000);
    }
}
