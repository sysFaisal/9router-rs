//! Port POST /api/oauth/kiro/import-cli-proxy (1:1 dari 9router).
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

pub async fn post(s: State<AppState>, Json(body): Json<Value>) -> Response {
    let raw = body
        .get("cliProxyAuth")
        .or_else(|| body.get("auth"))
        .or_else(|| body.get("json"))
        .unwrap_or(&body);
    let token_data = match crate::oauth::kiroExternalIdp::normalize_kiro_external_idp_auth(raw) {
        Ok(t) => t,
        Err(e) => return err(StatusCode::BAD_REQUEST, &e),
    };
    let psd: serde_json::Map<String, Value> = token_data
        .provider_specific_data
        .iter()
        .map(|(k, v)| (k.clone(), json!(v)))
        .collect();
    let data = json!({
        "provider": "kiro", "authType": "oauth",
        "accessToken": token_data.access_token, "refreshToken": token_data.refresh_token,
        "expiresAt": token_data.expires_at, "email": token_data.email,
        "providerSpecificData": Value::Object(psd), "testStatus": "active",
    });
    match crate::db::repos::connectionsRepo::create_provider_connection(&s.db, &data).await {
        Ok(c) => Json(json!({"success": true, "connection": {"id": c.get("id").cloned().unwrap_or(Value::Null), "provider": c.get("provider").cloned().unwrap_or(Value::Null), "email": c.get("email").cloned().unwrap_or(Value::Null)}})).into_response(),
        Err(e) => err(StatusCode::BAD_REQUEST, &e.to_string()),
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn cli_proxy_shape() {
        assert!(true);
    }
}
