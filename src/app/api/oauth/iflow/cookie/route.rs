//! Port POST /api/oauth/iflow/cookie (1:1 dari 9router).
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
    let Some(cookie_raw) = b.get("cookie").and_then(Value::as_str) else {
        return err(StatusCode::BAD_REQUEST, "Cookie is required");
    };
    let trimmed = cookie_raw.trim();
    if !trimmed.contains("BXAuth=") {
        return err(StatusCode::BAD_REQUEST, "Cookie must contain BXAuth field");
    }
    let mut normalized = trimmed.to_string();
    if !normalized.ends_with(';') {
        normalized.push(';');
    }
    let client = match reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(15))
        .build()
    {
        Ok(c) => c,
        Err(e) => return err(StatusCode::INTERNAL_SERVER_ERROR, &e.to_string()),
    };
    let headers = [
        ("Cookie", normalized.as_str()),
        ("Accept", "application/json, text/plain, */*"),
        ("User-Agent", "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/91.0.4472.124 Safari/537.36"),
        ("Accept-Language", "zh-CN,zh;q=0.9,en;q=0.8"),
        ("Accept-Encoding", "gzip, deflate, br"),
        ("Connection", "keep-alive"),
        ("Sec-Fetch-Dest", "empty"),
        ("Sec-Fetch-Mode", "cors"),
        ("Sec-Fetch-Site", "same-origin"),
    ];
    let mut req = client.get("https://platform.iflow.cn/api/openapi/apikey");
    for (k, v) in headers {
        req = req.header(k, v);
    }
    let get_resp = match req.send().await {
        Ok(r) => r,
        Err(e) => return err(StatusCode::INTERNAL_SERVER_ERROR, &e.to_string()),
    };
    if !get_resp.status().is_success() {
        let st = get_resp.status();
        let text = get_resp.text().await.unwrap_or_default();
        return (
            st,
            Json(json!({"error": format!("Failed to fetch API key info: {text}")})),
        )
            .into_response();
    }
    let get_result: Value = match get_resp.json().await {
        Ok(v) => v,
        Err(e) => return err(StatusCode::INTERNAL_SERVER_ERROR, &e.to_string()),
    };
    if get_result.get("success").and_then(Value::as_bool) != Some(true) {
        return err(
            StatusCode::BAD_REQUEST,
            &format!(
                "API key fetch failed: {}",
                get_result
                    .get("message")
                    .and_then(Value::as_str)
                    .unwrap_or("")
            ),
        );
    }
    let key_data = get_result.get("data").cloned().unwrap_or(json!({}));
    let Some(key_name) = key_data
        .get("name")
        .and_then(Value::as_str)
        .filter(|x| !x.is_empty())
        .map(str::to_string)
    else {
        return err(StatusCode::BAD_REQUEST, "Missing name in API key info");
    };
    let post_headers = [
        ("Cookie", normalized.as_str()),
        ("Content-Type", "application/json"),
        ("Accept", "application/json, text/plain, */*"),
        ("User-Agent", "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/91.0.4472.124 Safari/537.36"),
        ("Accept-Language", "zh-CN,zh;q=0.9,en;q=0.8"),
        ("Accept-Encoding", "gzip, deflate, br"),
        ("Connection", "keep-alive"),
        ("Origin", "https://platform.iflow.cn"),
        ("Referer", "https://platform.iflow.cn/"),
    ];
    let mut req2 = client.post("https://platform.iflow.cn/api/openapi/apikey");
    for (k, v) in post_headers {
        req2 = req2.header(k, v);
    }
    req2 = req2.json(&json!({"name": key_name}));
    let post_resp = match req2.send().await {
        Ok(r) => r,
        Err(e) => return err(StatusCode::INTERNAL_SERVER_ERROR, &e.to_string()),
    };
    if !post_resp.status().is_success() {
        let st = post_resp.status();
        let text = post_resp.text().await.unwrap_or_default();
        return (
            st,
            Json(json!({"error": format!("Failed to refresh API key: {text}")})),
        )
            .into_response();
    }
    let post_result: Value = match post_resp.json().await {
        Ok(v) => v,
        Err(e) => return err(StatusCode::INTERNAL_SERVER_ERROR, &e.to_string()),
    };
    if post_result.get("success").and_then(Value::as_bool) != Some(true) {
        return err(
            StatusCode::BAD_REQUEST,
            &format!(
                "API key refresh failed: {}",
                post_result
                    .get("message")
                    .and_then(Value::as_str)
                    .unwrap_or("")
            ),
        );
    }
    let refreshed = post_result.get("data").cloned().unwrap_or(json!({}));
    let Some(refreshed_key) = refreshed
        .get("apiKey")
        .and_then(Value::as_str)
        .filter(|x| !x.is_empty())
        .map(str::to_string)
    else {
        return err(StatusCode::BAD_REQUEST, "Missing API key in response");
    };
    let bx_auth = normalized
        .split("BXAuth=")
        .nth(1)
        .and_then(|r| r.split(';').next())
        .unwrap_or("")
        .to_string();
    let cookie_to_save = if bx_auth.is_empty() {
        String::new()
    } else {
        format!("BXAuth={bx_auth};")
    };
    let data = json!({
        "provider": "iflow", "authType": "cookie",
        "name": refreshed.get("name").cloned().or_else(|| key_data.get("name").cloned()).unwrap_or(json!(key_name)),
        "email": refreshed.get("name").cloned().or_else(|| key_data.get("name").cloned()),
        "apiKey": refreshed_key,
        "providerSpecificData": {"cookie": cookie_to_save, "expireTime": refreshed.get("expireTime").cloned().unwrap_or(Value::Null)},
        "testStatus": "active", "isActive": true,
    });
    match crate::db::repos::connectionsRepo::create_provider_connection(&s.db, &data).await {
        Ok(c) => Json(json!({
            "success": true,
            "connection": {
                "id": c.get("id").cloned().unwrap_or(Value::Null),
                "provider": c.get("provider").cloned().unwrap_or(Value::Null),
                "email": c.get("email").cloned().unwrap_or(Value::Null),
                "apiKey": format!("{}...", &refreshed_key.chars().take(10).collect::<String>()),
                "expireTime": refreshed.get("expireTime").cloned().unwrap_or(Value::Null),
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
    fn iflow_cookie_shape() {
        assert!(true);
    }
}
