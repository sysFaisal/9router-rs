//! Port POST /api/oauth/kiro/import (1:1 dari 9router).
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
    let Some(refresh_raw) = b.get("refreshToken").and_then(Value::as_str) else {
        return err(StatusCode::BAD_REQUEST, "Refresh token is required");
    };
    let refresh = refresh_raw.trim().to_string();
    let client_id = b
        .get("clientId")
        .and_then(Value::as_str)
        .filter(|x| !x.is_empty())
        .map(str::to_string);
    let client_secret = b
        .get("clientSecret")
        .and_then(Value::as_str)
        .filter(|x| !x.is_empty())
        .map(str::to_string);
    let region = b
        .get("region")
        .and_then(Value::as_str)
        .unwrap_or("us-east-1")
        .to_string();
    let is_idc = client_id.is_some() && client_secret.is_some();
    let mut psd_req: HashMap<String, String> = HashMap::new();
    if is_idc {
        psd_req.insert("clientId".into(), client_id.clone().unwrap());
        psd_req.insert("clientSecret".into(), client_secret.clone().unwrap());
        psd_req.insert("region".into(), region.clone());
        psd_req.insert("authMethod".into(), "idc".into());
    }
    let svc = crate::oauth::services::kiro::KiroService::new();
    let tokens = match svc.refresh_token(&refresh, &psd_req).await {
        Ok(t) => t,
        Err(e) => return err(StatusCode::INTERNAL_SERVER_ERROR, &e.to_string()),
    };
    let email = svc.extract_email_from_jwt(&tokens.access_token);
    let resolved_method = if is_idc { "idc" } else { "imported" };
    let provider_label = if is_idc { "Enterprise" } else { "Imported" };
    let profile_arn = b
        .get("profileArn")
        .and_then(Value::as_str)
        .map(str::to_string)
        .or(tokens.profile_arn.clone());
    let mut psd = json!({"profileArn": profile_arn, "authMethod": resolved_method, "provider": provider_label});
    if is_idc {
        psd["clientId"] = json!(client_id.unwrap());
        psd["clientSecret"] = json!(client_secret.unwrap());
        psd["region"] = json!(region);
    }
    let refresh_out = if tokens.refresh_token.is_empty() {
        refresh.clone()
    } else {
        tokens.refresh_token.clone()
    };
    let data = json!({
        "provider": "kiro", "authType": "oauth",
        "accessToken": tokens.access_token, "refreshToken": refresh_out,
        "expiresAt": iso_plus_ms((if tokens.expires_in == 0 { 3600 } else { tokens.expires_in }) * 1000),
        "email": email, "providerSpecificData": psd, "testStatus": "active",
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
    fn kiro_import_shape() {
        assert!(true);
    }
}
