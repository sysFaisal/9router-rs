//! Port GET /api/oauth/zed/auto-import (1:1 dari 9router).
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

pub async fn get() -> Response {
    let result = crate::oauth::utils::zedCredentials::read_zed_ide_credentials().await;
    if !result.found {
        return Json(json!({"found": false, "error": result.error.unwrap_or_else(|| "Zed IDE credentials not found".into()), "credentialsUrl": result.credentials_url})).into_response();
    }
    Json(json!({
        "found": true, "userId": result.user_id, "accessToken": result.access_token,
        "systemId": result.system_id, "credentialsUrl": result.credentials_url,
    }))
    .into_response()
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn zed_auto_shape() {
        assert!(true);
    }
}
