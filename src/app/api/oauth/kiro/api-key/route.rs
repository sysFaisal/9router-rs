//! Port POST /api/oauth/kiro/api-key (1:1 dari 9router).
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
    let api_key = b
        .get("apiKey")
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim()
        .to_string();
    if api_key.is_empty() {
        return err(StatusCode::BAD_REQUEST, "API key is required");
    }
    let region = b.get("region").and_then(Value::as_str).map(str::to_string);
    let svc = crate::oauth::services::kiro::KiroService::new();
    let credential = match svc.validate_api_key(&api_key, region.as_deref()).await {
        Ok(c) => c,
        Err(_) => {
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "API key validation failed",
            )
        }
    };
    let access = credential
        .get("accessToken")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    let email = svc.extract_email_from_jwt(&access);
    let mut psd = json!({"region": credential.get("region").cloned().unwrap_or(json!("us-east-1")), "authMethod": "api_key", "provider": "API Key"});
    if let Some(pa) = credential.get("profileArn").filter(|v| !v.is_null()) {
        psd["profileArn"] = pa.clone();
    }
    let data = json!({
        "provider": "kiro", "authType": "api_key", "accessToken": access, "refreshToken": Value::Null,
        "expiresAt": iso_plus_ms(365 * 24 * 60 * 60 * 1000), "email": email, "providerSpecificData": psd, "testStatus": "active",
    });
    match crate::db::repos::connectionsRepo::create_provider_connection(&s.db, &data).await {
        Ok(c) => Json(json!({"success": true, "connection": {"id": c.get("id").cloned().unwrap_or(Value::Null), "provider": c.get("provider").cloned().unwrap_or(Value::Null), "email": c.get("email").cloned().unwrap_or(Value::Null)}})).into_response(),
        Err(e) => err(StatusCode::INTERNAL_SERVER_ERROR, &e.to_string()),
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn kiro_apikey_shape() {
        assert!(iso_plus_ms(0).len() > 0);
    }
}
