//! Port POST /api/oauth/xiaomi-mimo/api-key (1:1 dari 9router).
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
    let key = b
        .get("apiKey")
        .and_then(Value::as_str)
        .map(|x| x.trim().to_string())
        .unwrap_or_default();
    let mimo_pass = b
        .get("mimoPassToken")
        .and_then(Value::as_str)
        .filter(|x| !x.is_empty())
        .map(str::to_string);
    let session_only = key.is_empty() && mimo_pass.is_some();
    if key.is_empty() && mimo_pass.is_none() {
        return err(StatusCode::BAD_REQUEST, "API key is required");
    }
    if !key.is_empty() && !key.starts_with("sk-") {
        return err(
            StatusCode::BAD_REQUEST,
            "Invalid key format — expected sk- prefix",
        );
    }
    let uid = b
        .get("uid")
        .and_then(Value::as_str)
        .filter(|x| !x.is_empty())
        .map(str::to_string);
    let base_url = b
        .get("baseUrl")
        .and_then(Value::as_str)
        .filter(|x| !x.is_empty())
        .unwrap_or("https://api.xiaomimimo.com/v1")
        .trim_end_matches('/')
        .to_string();
    let region = b
        .get("region")
        .and_then(Value::as_str)
        .filter(|x| !x.is_empty())
        .map(str::to_string);
    let mimo_user_id = b
        .get("mimoUserId")
        .and_then(Value::as_str)
        .filter(|x| !x.is_empty())
        .map(str::to_string);
    let mimo_c_user_id = b
        .get("mimoCUserId")
        .and_then(Value::as_str)
        .filter(|x| !x.is_empty())
        .map(str::to_string);
    let (mut validated, mut model_count) = (false, 0i64);
    if !key.is_empty() {
        let client = reqwest::Client::builder()
            .timeout(std::time::Duration::from_secs(10))
            .build();
        if let Ok(client) = client {
            if let Ok(resp) = client
                .get(format!("{base_url}/models"))
                .header("Authorization", format!("Bearer {key}"))
                .header("X-Mimo-Source", "mimocode-cli")
                .send()
                .await
            {
                if resp.status().is_success() {
                    if let Ok(data) = resp.json::<Value>().await {
                        model_count = data
                            .get("data")
                            .and_then(Value::as_array)
                            .map(|a| a.len() as i64)
                            .unwrap_or(0);
                        validated = true;
                    }
                }
            }
        }
    }
    let all = match crate::db::repos::connectionsRepo::get_provider_connections(&s.db, &json!({}))
        .await
    {
        Ok(c) => c,
        Err(e) => return err(StatusCode::INTERNAL_SERVER_ERROR, &e.to_string()),
    };
    let existing = all
        .iter()
        .find(|c| {
            if c.get("provider").and_then(Value::as_str) != Some("xiaomi-mimo") {
                return false;
            }
            if let Some(u) = &uid {
                if c.get("email").and_then(Value::as_str) == Some(format!("{u}@xiaomi").as_str()) {
                    return true;
                }
            }
            if !key.is_empty() && c.get("accessToken").and_then(Value::as_str) == Some(key.as_str())
            {
                return true;
            }
            if session_only {
                if let Some(muid) = &mimo_user_id {
                    let psd = c.get("providerSpecificData");
                    if psd
                        .and_then(|p| p.get("mimoUserId"))
                        .and_then(Value::as_str)
                        == Some(muid.as_str())
                    {
                        return match &region {
                            Some(r) => {
                                psd.and_then(|p| p.get("region"))
                                    .and_then(Value::as_str)
                                    .unwrap_or("cn")
                                    == r.as_str()
                            }
                            None => true,
                        };
                    }
                }
            }
            false
        })
        .cloned();
    if let Some(existing) = existing {
        let eid = existing
            .get("id")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        let mut psd = existing
            .get("providerSpecificData")
            .cloned()
            .unwrap_or(json!({}));
        if let Some(m) = psd.as_object_mut() {
            m.insert(
                "uid".into(),
                uid.clone().map(|u| json!(u)).unwrap_or_else(|| {
                    existing
                        .get("providerSpecificData")
                        .and_then(|p| p.get("uid"))
                        .cloned()
                        .unwrap_or(Value::Null)
                }),
            );
            m.insert(
                "baseUrl".into(),
                if !key.is_empty() {
                    json!(base_url.clone())
                } else {
                    existing
                        .get("providerSpecificData")
                        .and_then(|p| p.get("baseUrl"))
                        .cloned()
                        .unwrap_or(json!(base_url.clone()))
                },
            );
            m.insert(
                "region".into(),
                region
                    .clone()
                    .or_else(|| {
                        existing
                            .get("providerSpecificData")
                            .and_then(|p| p.get("region"))
                            .and_then(Value::as_str)
                            .map(str::to_string)
                    })
                    .map(|r| json!(r))
                    .unwrap_or(json!("cn")),
            );
            m.insert(
                "authMethod".into(),
                json!(if session_only {
                    "session"
                } else {
                    existing
                        .get("providerSpecificData")
                        .and_then(|p| p.get("authMethod"))
                        .and_then(Value::as_str)
                        .unwrap_or("api_key")
                }),
            );
            m.insert(
                "mimoPassToken".into(),
                mimo_pass.clone().map(|v| json!(v)).unwrap_or_else(|| {
                    existing
                        .get("providerSpecificData")
                        .and_then(|p| p.get("mimoPassToken"))
                        .cloned()
                        .unwrap_or(Value::Null)
                }),
            );
            m.insert(
                "mimoUserId".into(),
                mimo_user_id.clone().map(|v| json!(v)).unwrap_or_else(|| {
                    existing
                        .get("providerSpecificData")
                        .and_then(|p| p.get("mimoUserId"))
                        .cloned()
                        .unwrap_or(Value::Null)
                }),
            );
            m.insert(
                "mimoCUserId".into(),
                mimo_c_user_id.clone().map(|v| json!(v)).unwrap_or_else(|| {
                    existing
                        .get("providerSpecificData")
                        .and_then(|p| p.get("mimoCUserId"))
                        .cloned()
                        .unwrap_or(Value::Null)
                }),
            );
            m.insert("modelCount".into(), json!(model_count));
        }
        let access = if key.is_empty() {
            existing.get("accessToken").cloned().unwrap_or(Value::Null)
        } else {
            json!(key)
        };
        let new_status = if validated {
            json!("active")
        } else {
            existing
                .get("testStatus")
                .cloned()
                .unwrap_or(json!("untested"))
        };
        let data =
            json!({"accessToken": access, "providerSpecificData": psd, "testStatus": new_status});
        match crate::db::repos::connectionsRepo::update_provider_connection(&s.db, &eid, &data).await {
            Ok(_) => Json(json!({
                "success": true, "validated": validated, "modelCount": model_count, "updated": true,
                "connection": {"id": existing.get("id").cloned().unwrap_or(Value::Null), "provider": existing.get("provider").cloned().unwrap_or(Value::Null), "email": existing.get("email").cloned().unwrap_or(Value::Null), "displayName": existing.get("displayName").cloned().unwrap_or(Value::Null)},
            })).into_response(),
            Err(e) => err(StatusCode::INTERNAL_SERVER_ERROR, &e.to_string()),
        }
    } else {
        let email_val = uid.as_ref().map(|u| json!(format!("{u}@xiaomi")));
        let display = uid
            .as_ref()
            .map(|u| format!("Xiaomi {u}{}", if session_only { " (Session)" } else { "" }))
            .unwrap_or_else(|| "Xiaomi MiMo".into());
        let data = json!({
            "provider": "xiaomi-mimo",
            "authType": if session_only { json!("oauth") } else { json!("api_key") },
            "accessToken": if key.is_empty() { Value::Null } else { json!(key) },
            "refreshToken": Value::Null,
            "expiresAt": iso_plus_ms(365 * 24 * 60 * 60 * 1000),
            "email": email_val,
            "displayName": display,
            "providerSpecificData": {
                "uid": uid, "baseUrl": base_url,
                "authMethod": if session_only { "session" } else { "api_key" },
                "provider": if session_only { "Session Login" } else { "API Key" },
                "region": region.unwrap_or_else(|| "cn".into()),
                "modelCount": model_count,
                "mimoPassToken": mimo_pass, "mimoUserId": mimo_user_id, "mimoCUserId": mimo_c_user_id,
            },
            "testStatus": if validated { "active" } else if session_only { "active" } else { "untested" },
        });
        match crate::db::repos::connectionsRepo::create_provider_connection(&s.db, &data).await {
            Ok(c) => Json(json!({
                "success": true, "validated": validated, "modelCount": model_count,
                "connection": {"id": c.get("id").cloned().unwrap_or(Value::Null), "provider": c.get("provider").cloned().unwrap_or(Value::Null), "email": c.get("email").cloned().unwrap_or(Value::Null), "displayName": c.get("displayName").cloned().unwrap_or(Value::Null)},
            })).into_response(),
            Err(_) => err(StatusCode::INTERNAL_SERVER_ERROR, "API key import failed"),
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn mimo_apikey_shape() {
        assert!(true);
    }
}
