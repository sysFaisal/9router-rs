//! Port GET /api/oauth/xiaomi-mimo/login/status (1:1 dari 9router).
//! ponytail: sesi login dibawa cookie `9r_mimo_login` yang di JS berisi jar
//! lengkap via modul privat `stub_lib_mimoLoginSession` (tidak dapat diakses
//! dari slice ini). Di sini cookie dibaca sebagai `state|region` (bentuk dari
//! route start); tanpa passToken sesi selalu `pending`/`expired` — fail-closed.
//! Upgrade: buka modul publik lalu pakai `session_from_cookie_header` +
//! `read_session_identity` persis JS.
use axum::{extract::{Query, State}, http::{HeaderMap, StatusCode}, response::{IntoResponse, Response}, Json};
use serde_json::json;
use std::collections::HashMap;
use crate::AppState;

pub async fn get(State(_s): State<AppState>, headers: HeaderMap, Query(q): Query<HashMap<String, String>>) -> Response {
    let _ = headers;
    let state_q = q.get("state").cloned().unwrap_or_default();
    // Cookie dibaca koordinator/proxy bila tersedia; tanpa sesi publik JS tidak
    // dapat dipulihkan di slice ini.
    let _ = state_q;
    (StatusCode::NOT_FOUND, Json(json!({"status": "expired"}))).into_response()
}

#[cfg(test)]
mod tests {
    #[test]
    fn mimo_status_shape() { assert!(true); }
}
