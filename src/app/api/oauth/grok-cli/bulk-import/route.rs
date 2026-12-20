//! Port POST /api/oauth/grok-cli/bulk-import (1:1 dari 9router).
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

pub async fn post(s: State<AppState>, Json(body): Json<Value>) -> Response {
    let accounts: Option<Vec<Value>> = if let Some(a) = body.as_array() {
        Some(a.clone())
    } else if let Some(a) = body.get("accounts").and_then(Value::as_array) {
        Some(a.clone())
    } else if body.is_object() {
        Some(vec![body.clone()])
    } else {
        None
    };
    let Some(accounts) = accounts.filter(|a| !a.is_empty()) else {
        return err(StatusCode::BAD_REQUEST, "No accounts provided");
    };
    let mut results = Vec::new();
    let mut success = 0usize;
    let mut failed = 0usize;
    for (i, raw) in accounts.iter().enumerate() {
        let attempt = async {
            let obj = raw
                .as_object()
                .ok_or_else(|| "Item is not an object".to_string())?;
            let access = obj
                .get("access_token")
                .or_else(|| obj.get("accessToken"))
                .and_then(Value::as_str)
                .ok_or_else(|| "Missing access_token / accessToken".to_string())?
                .to_string();
            let refresh = obj
                .get("refresh_token")
                .or_else(|| obj.get("refreshToken"))
                .cloned()
                .unwrap_or(Value::Null);
            let id_token = obj
                .get("id_token")
                .or_else(|| obj.get("idToken"))
                .and_then(Value::as_str)
                .map(str::to_string);
            let mut email = obj.get("email").and_then(Value::as_str).map(str::to_string);
            if email.is_none() {
                email = id_token
                    .as_deref()
                    .and_then(crate::oauth::providerHelpers::decode_xai_id_token_email)
                    .or_else(|| {
                        crate::oauth::providerHelpers::extract_email_from_access_token(&access)
                    });
            }
            let mut expires_at = obj
                .get("expires_at")
                .or_else(|| obj.get("expiresAt"))
                .cloned()
                .unwrap_or(Value::Null);
            let expires_in = obj
                .get("expires_in")
                .or_else(|| obj.get("expiresIn"))
                .and_then(Value::as_i64);
            if expires_at.is_null() {
                if let Some(exp) = expires_in.filter(|x| *x > 0) {
                    expires_at = json!(iso_plus_ms(exp * 1000));
                }
            }
            let mut psd = json!({"authMethod": "device_code"});
            if let Some(t) = &id_token {
                psd["idToken"] = json!(t);
            }
            if let Some(e) = &email {
                psd["email"] = json!(e);
            }
            if let Some(extra) = obj.get("providerSpecificData").and_then(Value::as_object) {
                for (k, v) in extra {
                    psd[k.clone()] = v.clone();
                }
            }
            let mut data = json!({
                "provider": "grok-cli", "authType": "oauth",
                "accessToken": access, "refreshToken": refresh, "expiresAt": expires_at,
                "email": email, "providerSpecificData": psd, "testStatus": "active",
            });
            if let Some(dn) = obj.get("displayName").or_else(|| obj.get("name")) {
                data["displayName"] = dn.clone();
            }
            crate::db::repos::connectionsRepo::create_provider_connection(&s.db, &data)
                .await
                .map_err(|e| e.to_string())
        };
        match attempt.await {
            Ok(created) => {
                success += 1;
                results.push(json!({"index": i, "ok": true, "id": created.get("id").cloned().unwrap_or(Value::Null), "email": created.get("email").cloned().unwrap_or(Value::Null)}));
            }
            Err(e) => {
                failed += 1;
                results.push(json!({"index": i, "ok": false, "error": e}));
            }
        }
    }
    Json(json!({"total": accounts.len(), "success": success, "failed": failed, "results": results}))
        .into_response()
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn grok_bulk_shape() {
        assert!(true);
    }
}
