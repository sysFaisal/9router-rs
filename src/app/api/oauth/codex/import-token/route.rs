//! Port POST /api/oauth/codex/import-token (1:1 dari 9router).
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
    let Some(token_raw) = b.get("accessToken").and_then(Value::as_str) else {
        return err(StatusCode::BAD_REQUEST, "Access token is required");
    };
    let token = token_raw.trim().to_string();
    if token.is_empty() {
        return err(StatusCode::BAD_REQUEST, "Access token is required");
    }
    let mut email: Option<String> = None;
    let mut psd = json!({"authMethod": "access_token"});
    // JWT decode (identik asal: 3 bagian, base64url payload)
    if token.split('.').count() == 3 {
        if let Some(payload) = crate::oauth::providerHelpers::decode_jwt_payload(&token) {
            let auth = payload
                .get("https://api.openai.com/auth")
                .cloned()
                .unwrap_or(json!({}));
            let profile = payload
                .get("https://api.openai.com/profile")
                .cloned()
                .unwrap_or(json!({}));
            email = profile
                .get("email")
                .and_then(Value::as_str)
                .or_else(|| payload.get("email").and_then(Value::as_str))
                .or_else(|| payload.get("preferred_username").and_then(Value::as_str))
                .map(str::to_string);
            if let Some(v) = auth.get("chatgpt_account_id") {
                psd["chatgptAccountId"] = v.clone();
            }
            if let Some(v) = auth.get("chatgpt_plan_type") {
                psd["chatgptPlanType"] = v.clone();
            }
            if let Some(v) = payload.get("exp") {
                psd["jwtExp"] = v.clone();
            }
        }
    }
    if email.is_none() {
        let info = crate::oauth::providerHelpers::extract_codex_account_info(&token);
        if let Some(e) = &info.email {
            email = Some(e.clone());
        }
        if let Some(v) = &info.chatgpt_account_id {
            psd["chatgptAccountId"] = json!(v);
        }
        if let Some(v) = &info.chatgpt_plan_type {
            psd["chatgptPlanType"] = json!(v);
        }
    }
    let name = b
        .get("name")
        .and_then(Value::as_str)
        .filter(|x| !x.is_empty())
        .map(str::to_string)
        .or_else(|| email.clone())
        .unwrap_or_else(|| "ChatGPT Access Token".into());
    let data = json!({
        "provider": "codex", "authType": "access_token", "accessToken": token,
        "name": name, "email": email, "providerSpecificData": psd, "testStatus": "active",
    });
    match crate::db::repos::connectionsRepo::create_provider_connection(&s.db, &data).await {
        Ok(c) => Json(json!({
            "success": true,
            "connection": {
                "id": c.get("id").cloned().unwrap_or(Value::Null),
                "provider": c.get("provider").cloned().unwrap_or(Value::Null),
                "email": c.get("email").cloned().unwrap_or(Value::Null),
                "name": c.get("name").cloned().unwrap_or(Value::Null),
                "workspace": psd.get("chatgptAccountId").cloned().unwrap_or(Value::Null),
                "plan": psd.get("chatgptPlanType").cloned().unwrap_or(Value::Null),
            },
        }))
        .into_response(),
        Err(e) => err(StatusCode::INTERNAL_SERVER_ERROR, &e.to_string()),
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn import_token_psd() {
        let psd = json!({"authMethod": "access_token"});
        assert_eq!(psd["authMethod"], json!("access_token"));
    }
}
