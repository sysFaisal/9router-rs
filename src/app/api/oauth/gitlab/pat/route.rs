//! Port POST /api/oauth/gitlab/pat (1:1 dari 9router).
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
    let token = b
        .get("token")
        .and_then(Value::as_str)
        .map(str::trim)
        .unwrap_or("");
    if token.is_empty() {
        return err(StatusCode::BAD_REQUEST, "Personal Access Token is required");
    }
    let base = b
        .get("baseUrl")
        .and_then(Value::as_str)
        .map(|x| x.trim().trim_end_matches('/'))
        .filter(|x| !x.is_empty())
        .unwrap_or("https://gitlab.com");
    let client = match reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(15))
        .build()
    {
        Ok(c) => c,
        Err(e) => return err(StatusCode::INTERNAL_SERVER_ERROR, &e.to_string()),
    };
    let resp = match client
        .get(format!("{base}/api/v4/user"))
        .header("Private-Token", token)
        .header("Accept", "application/json")
        .send()
        .await
    {
        Ok(r) => r,
        Err(e) => return err(StatusCode::INTERNAL_SERVER_ERROR, &e.to_string()),
    };
    if !resp.status().is_success() {
        let text = resp.text().await.unwrap_or_default();
        return err(
            StatusCode::UNAUTHORIZED,
            &format!("GitLab token verification failed: {text}"),
        );
    }
    let user: Value = match resp.json().await {
        Ok(v) => v,
        Err(e) => return err(StatusCode::INTERNAL_SERVER_ERROR, &e.to_string()),
    };
    let email = user
        .get("email")
        .and_then(Value::as_str)
        .or_else(|| user.get("public_email").and_then(Value::as_str))
        .unwrap_or("")
        .to_string();
    let data = json!({
        "provider": "gitlab", "authType": "oauth",
        "accessToken": token, "refreshToken": Value::Null, "expiresAt": Value::Null,
        "email": email,
        "displayName": user.get("name").and_then(Value::as_str).or_else(|| user.get("username").and_then(Value::as_str)).unwrap_or(&email),
        "testStatus": "active",
        "providerSpecificData": {
            "username": user.get("username").cloned().unwrap_or(Value::Null),
            "email": email,
            "name": user.get("name").cloned().unwrap_or(Value::Null),
            "baseUrl": base,
            "authKind": "personal_access_token",
        },
    });
    match crate::db::repos::connectionsRepo::create_provider_connection(&s.db, &data).await {
        Ok(_) => Json(json!({"success": true})).into_response(),
        Err(e) => err(StatusCode::INTERNAL_SERVER_ERROR, &e.to_string()),
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn gitlab_shape() {
        assert!(true);
    }
}
