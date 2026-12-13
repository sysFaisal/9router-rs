//! Handler Axum port dari 9router `src/app/api/auth/reset-password/route.js`.
//! POST /api/auth/reset-password — hapus hash password (reset ke default).
//! Local-only (enforced by dashboardGuard di asal). Handler ini hanya
//! mengimplementasikan logika route; gate local-only ditegakkan middleware
//! koordinator di `src/proxy.rs` (lihat `resolve_local_request` di
//! `super::super`). Never returns the default literal.

use axum::extract::State;
use axum::http::StatusCode;
use axum::response::IntoResponse;
use axum::Json;
use serde_json::json;

use super::super::SettingsStore;

/// POST /api/auth/reset-password
pub async fn post<S: SettingsStore>(State(store): State<S>) -> impl IntoResponse {
    match store.update_settings(json!({ "password": null })).await {
        Ok(_) => (StatusCode::OK, Json(json!({ "success": true }))).into_response(),
        Err(e) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({ "error": e })),
        )
            .into_response(),
    }
}
