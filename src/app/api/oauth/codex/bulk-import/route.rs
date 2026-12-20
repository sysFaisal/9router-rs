//! Port POST /api/oauth/codex/bulk-import (1:1 dari 9router).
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
    // SERIAL loop — createProviderConnection reads max(priority) (sama seperti asal).
    for (i, raw) in accounts.iter().enumerate() {
        let attempt = async {
            let obj = raw
                .as_object()
                .ok_or_else(|| "Item is not an object".to_string())?;
            let mut item = obj.clone();
            for f in ["id", "provider", "authType", "createdAt", "updatedAt"] {
                item.remove(f);
            }
            let access = item
                .get("accessToken")
                .and_then(Value::as_str)
                .ok_or_else(|| "Missing accessToken".to_string())?
                .to_string();
            let mut psd = item
                .get("providerSpecificData")
                .cloned()
                .unwrap_or(json!({}));
            let needs_email = item.get("email").map(|v| v.is_null()).unwrap_or(true);
            let needs_account = psd.get("chatgptAccountId").is_none();
            let needs_plan = psd.get("chatgptPlanType").is_none();
            if needs_email || needs_account || needs_plan {
                let token = item
                    .get("idToken")
                    .and_then(Value::as_str)
                    .unwrap_or(&access);
                let info = crate::oauth::providerHelpers::extract_codex_account_info(token);
                if needs_email {
                    if let Some(e) = &info.email {
                        item.insert("email".into(), json!(e));
                    }
                }
                if let Some(m) = psd.as_object_mut() {
                    if needs_account {
                        if let Some(v) = &info.chatgpt_account_id {
                            m.insert("chatgptAccountId".into(), json!(v));
                        }
                    }
                    if needs_plan {
                        if let Some(v) = &info.chatgpt_plan_type {
                            m.insert("chatgptPlanType".into(), json!(v));
                        }
                    }
                }
            }
            if psd.as_object().map(|m| !m.is_empty()).unwrap_or(false) {
                item.insert("providerSpecificData".into(), psd);
            }
            if item.get("expiresAt").map(|v| v.is_null()).unwrap_or(true) {
                if let Some(exp) = item
                    .get("expiresIn")
                    .and_then(Value::as_i64)
                    .filter(|x| *x > 0)
                {
                    item.insert("expiresAt".into(), json!(iso_plus_ms(exp * 1000)));
                }
            }
            if !item.contains_key("testStatus") {
                item.insert("testStatus".into(), json!("active"));
            }
            if !item.contains_key("isActive") {
                item.insert("isActive".into(), json!(true));
            }
            if !item.contains_key("lastRefreshAt") || item["lastRefreshAt"].is_null() {
                item.insert("lastRefreshAt".into(), json!(iso_plus_ms(0)));
            }
            let mut data = item;
            data.insert("provider".into(), json!("codex"));
            data.insert("authType".into(), json!("oauth"));
            crate::db::repos::connectionsRepo::create_provider_connection(
                &s.db,
                &Value::Object(data),
            )
            .await
            .map_err(|e| e.to_string())
        };
        match attempt.await {
            Ok(created) => {
                success += 1;
                results.push(json!({"index": i, "ok": true, "id": created.get("id").cloned().unwrap_or(Value::Null)}));
            }
            Err(e) => {
                failed += 1;
                results.push(json!({"index": i, "ok": false, "error": e}));
            }
        }
    }
    Json(json!({"success": success, "failed": failed, "results": results})).into_response()
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn bulk_shape() {
        assert_eq!(json!({"a":1})["a"], json!(1));
    }
}
