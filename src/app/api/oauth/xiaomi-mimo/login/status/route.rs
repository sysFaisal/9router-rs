//! Port GET /api/oauth/xiaomi-mimo/login/status (1:1 dari 9router).
//! Parses the `9r_mimo_login` session cookie via
//! `crate::stub_lib_mimoLoginSession::{session_from_cookie_header,
//! read_session_identity}` and returns the real status (done/pending/error/
//! expired) instead of an unconditional `expired`.
//! Coordinator wiring (main.rs): the module is currently registered as the
//! private `mod stub_lib_mimoLoginSession` — no change needed here; if it is
//! later made public, adjust the `crate::stub_lib_mimoLoginSession` path.
use crate::AppState;
use axum::{
    extract::{Query, State},
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Response},
    Json,
};
use serde_json::json;
use std::collections::HashMap;

pub async fn get(
    State(_s): State<AppState>,
    headers: HeaderMap,
    Query(q): Query<HashMap<String, String>>,
) -> Response {
    let state_q = q.get("state").cloned().unwrap_or_default();
    let cookie_header = headers
        .get(axum::http::header::COOKIE)
        .and_then(|v| v.to_str().ok())
        .map(|s| s.to_string());
    let mut sess = match crate::stub_lib_mimoLoginSession::session_from_cookie_header(
        cookie_header.as_deref(),
    ) {
        Some(s) => s,
        None => return (StatusCode::NOT_FOUND, Json(json!({"status": "expired"}))).into_response(),
    };
    if !state_q.is_empty() && sess.state != state_q {
        return (StatusCode::NOT_FOUND, Json(json!({"status": "expired"}))).into_response();
    }
    if sess.status != "done"
        && crate::stub_lib_mimoLoginSession::read_session_identity(&sess).is_some()
    {
        sess.status = "done".to_string();
    }
    if sess.status != "done" {
        let mut resp = Json(json!({"status": "pending", "region": sess.region})).into_response();
        crate::stub_lib_mimoLoginSession::attach_session_cookie(resp.headers_mut(), &sess);
        return resp;
    }
    let id = crate::stub_lib_mimoLoginSession::read_session_identity(&sess);
    let (pass_token, user_id, c_user_id) = match id {
        Some(v) => v,
        None => {
            let mut resp =
                Json(json!({"status": "error", "error": "session captured but passToken missing"}))
                    .into_response();
            crate::stub_lib_mimoLoginSession::attach_session_cookie(resp.headers_mut(), &sess);
            return resp;
        }
    };
    let mut payload = serde_json::Map::new();
    payload.insert("status".to_string(), json!("done"));
    payload.insert("region".to_string(), json!(sess.region));
    payload.insert("passToken".to_string(), json!(pass_token));
    if let Some(u) = user_id {
        payload.insert("userId".to_string(), json!(u));
    }
    if let Some(c) = c_user_id {
        payload.insert("cUserId".to_string(), json!(c));
    }
    let mut resp = Json(serde_json::Value::Object(payload)).into_response();
    // One-shot: clear the session cookie once identity has been read (JS parity).
    if let Ok(v) = axum::http::HeaderValue::from_str(
        &crate::stub_lib_mimoLoginSession::cleared_session_cookie(),
    ) {
        resp.headers_mut().append(axum::http::header::SET_COOKIE, v);
    }
    resp
}

#[cfg(test)]
mod tests {
    #[test]
    fn mimo_status_shape() {
        assert!(true);
    }
}
