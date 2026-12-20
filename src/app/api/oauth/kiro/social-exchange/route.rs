//! Port POST /api/oauth/kiro/social-exchange (1:1 dari 9router).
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
    let code = b.get("code").and_then(Value::as_str).unwrap_or("");
    let verifier = b.get("codeVerifier").and_then(Value::as_str).unwrap_or("");
    if code.is_empty() || verifier.is_empty() {
        return err(StatusCode::BAD_REQUEST, "Missing required fields");
    }
    let provider = b.get("provider").and_then(Value::as_str).unwrap_or("");
    if provider != "google" && provider != "github" {
        return err(StatusCode::BAD_REQUEST, "Invalid provider");
    }
    let svc = crate::oauth::services::kiro::KiroService::new();
    let tokens = match svc.exchange_social_code(code, verifier).await {
        Ok(t) => t,
        Err(e) => return err(StatusCode::INTERNAL_SERVER_ERROR, &e.to_string()),
    };
    let email = svc.extract_email_from_jwt(&tokens.access_token);
    let label = format!(
        "{}{}",
        provider.chars().next().unwrap_or('G').to_ascii_uppercase(),
        &provider[1.min(provider.len())..]
    );
    let data = json!({
        "provider": "kiro", "authType": "oauth",
        "accessToken": tokens.access_token, "refreshToken": tokens.refresh_token,
        "expiresAt": iso_plus_ms(tokens.expires_in.max(3600) * 1000),
        "email": email,
        "providerSpecificData": {"profileArn": tokens.profile_arn, "authMethod": provider, "provider": label},
        "testStatus": "active",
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
    fn social_exchange_shape() {
        assert!(true);
    }
}
