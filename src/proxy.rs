//! Fase 0 scaffold router. Later phases register real /api and /v1 handlers here.
//! ponytail: skeleton only -- no auth/gateway/OAuth; unimplemented routes return 501 JSON.

use std::path::Path;

use axum::{
    extract::Path as AxumPath,
    http::StatusCode,
    response::{IntoResponse, Json},
    routing::{any, get},
    Router,
};
use serde_json::json;
use tower_http::{
    cors::CorsLayer,
    services::{ServeDir, ServeFile},
    trace::TraceLayer,
};

use crate::AppState;

// Satu mod tree auth API (Agent B). Path handler aktual:
// auth_api::login::post, auth_api::logout::post, auth_api::status::get,
// auth_api::reset_password::post, auth_api::oidc_start::get, dst.
#[path = "app/api/auth/index.rs"]
pub mod auth_api;

fn not_implemented(kind: &str, path: &str) -> impl IntoResponse {
    (
        StatusCode::NOT_IMPLEMENTED,
        Json(json!({
            "error": "not_implemented",
            "message": format!("{kind} endpoint '{path}' is not implemented yet (Fase 0 scaffold)"),
        })),
    )
}

async fn health() -> impl IntoResponse {
    Json(json!({ "status": "ok" }))
}

async fn spa_not_built() -> impl IntoResponse {
    (StatusCode::OK, "frontend belum di-build")
}

pub fn router(state: AppState) -> Router {
    // ponytail: static dir checked at startup; restart after `vite build` to serve dist/.
    let frontend: Router<AppState> = if Path::new("dist/index.html").exists() {
        Router::new().fallback_service(
            ServeDir::new("dist").fallback(ServeFile::new("dist/index.html")),
        )
    } else {
        Router::new().fallback(spa_not_built)
    };

    let auth_routes = Router::new()
        .route("/api/auth/login", axum::routing::post(auth_api::login::post::<auth_api::DbSettingsStore>))
        .route("/api/auth/logout", axum::routing::post(auth_api::logout::post))
        .route("/api/auth/status", get(auth_api::status::get::<auth_api::DbSettingsStore>))
        .route("/api/auth/reset-password", axum::routing::post(auth_api::reset_password::post::<auth_api::DbSettingsStore>))
        .route("/api/auth/oidc/start", get(auth_api::oidc_start::get::<auth_api::DbSettingsStore>))
        .route("/api/auth/oidc/callback", get(auth_api::oidc_callback::get::<auth_api::DbSettingsStore>))
        .route("/api/auth/oidc/test", axum::routing::post(auth_api::oidc_test::post::<auth_api::DbSettingsStore>))
        .route("/api/auth/saml/start", get(auth_api::saml_start::get::<auth_api::DbSettingsStore>))
        .route("/api/auth/saml/acs", axum::routing::post(auth_api::saml_acs::post::<auth_api::DbSettingsStore>))
        .route("/api/auth/saml/metadata", get(auth_api::saml_metadata::get::<auth_api::DbSettingsStore>))
        .route("/api/auth/saml/test", axum::routing::post(auth_api::saml_test::post::<auth_api::DbSettingsStore>))
        .with_state(auth_api::DbSettingsStore(state.db.clone()));

    Router::new()
        .merge(auth_routes)
        .route("/api/health", get(health))
        .route(
            "/api/v1/{*path}",
            any(|AxumPath(path): AxumPath<String>| async move {
                not_implemented("api", &format!("/api/v1/{path}"))
            }),
        )
        .route(
            "/api/{*path}",
            any(|AxumPath(path): AxumPath<String>| async move {
                not_implemented("api", &format!("/api/{path}"))
            }),
        )
        .route(
            "/v1/{*path}",
            any(|AxumPath(path): AxumPath<String>| async move {
                not_implemented("gateway", &format!("/v1/{path}"))
            }),
        )
        .route("/v1", any(|| async { not_implemented("gateway", "/v1") }))
        // ponytail: permissive CORS is for local dev only in this scaffold.
        // Tighten origins before any non-local deployment.
        .layer(CorsLayer::permissive())
        .layer(TraceLayer::new_for_http())
        .merge(frontend)
        .with_state(state)
}
