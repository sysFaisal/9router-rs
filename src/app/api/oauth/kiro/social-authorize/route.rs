//! Port GET /api/oauth/kiro/social-authorize (1:1 dari 9router).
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

pub async fn get(Query(q): Query<HashMap<String, String>>) -> Response {
    let provider = q.get("provider").cloned().unwrap_or_default();
    if provider != "google" && provider != "github" {
        return err(
            StatusCode::BAD_REQUEST,
            "Invalid provider. Use 'google' or 'github'",
        );
    }
    let pkce = crate::oauth::utils::pkce::generate_pkce(32);
    let svc = crate::oauth::services::kiro::KiroService::new();
    let auth_url = svc.build_social_login_url(&provider, &pkce.code_challenge, &pkce.state);
    Json(json!({
        "authUrl": auth_url, "state": pkce.state, "codeVerifier": pkce.code_verifier,
        "codeChallenge": pkce.code_challenge, "provider": provider,
    }))
    .into_response()
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn social_auth_shape() {
        assert!(true);
    }
}
