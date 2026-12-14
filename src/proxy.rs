//! Fase 0 scaffold router. Later phases register real /api and /v1 handlers here.
//! ponytail: skeleton only -- no auth/gateway/OAuth; unimplemented routes return 501 JSON.

use std::path::Path;

use axum::{
    body::Bytes,
    extract::{Path as AxumPath, State},
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Json, Response},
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

// Tree /v1/models (Agent D slice 2, 8b2e727). Handler:
// v1_models::route::get, v1_models::info::route::get,
// v1_models::catchall::route::get.
#[path = "app/api/v1/models/index.rs"]
pub mod v1_models;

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

fn cookie_value(headers: &HeaderMap, name: &str) -> Option<String> {
    let raw = headers.get("cookie")?.to_str().ok()?;
    for part in raw.split(';') {
        let part = part.trim();
        if let Some((k, v)) = part.split_once('=') {
            if k.trim() == name {
                return Some(v.trim().to_string());
            }
        }
    }
    None
}

// Gate local-only setara dashboardGuard.js canAccessLocalOnlyRoute:
// CLI token valid ATAU (isLocalRequest + authenticated).
// Cabang CLI token memakai getConsistentMachineId("9r-cli-auth") 1:1 asal
// (machineId terport di a577015). Route LOCAL_ONLY_PATHS lain menyusul
// bersama wiring-nya.
async fn reset_password_gated(
    State(store): State<auth_api::DbSettingsStore>,
    headers: HeaderMap,
) -> impl IntoResponse {
    use auth_api::SettingsStore as _;
    // CLI token: header x-9r-cli-token == getConsistentMachineId("9r-cli-auth").
    // SECURITY: bandingkan hash SHA-256 kedua sisi agar waktu perbandingan
    // tidak membocorkan token yang benar (timing side-channel).
    let cli_token_ok = headers
        .get("x-9r-cli-token")
        .and_then(|v| v.to_str().ok())
        .map(|t| {
            use sha2::{Digest, Sha256};
            let expected =
                crate::stub_shared_utils_machineId::get_consistent_machine_id(Some("9r-cli-auth"));
            !t.is_empty() && Sha256::digest(t.as_bytes()) == Sha256::digest(expected.as_bytes())
        })
        .unwrap_or(false);
    let jwt_ok = crate::auth::dashboardSession::verify_dashboard_auth_token(
        cookie_value(&headers, crate::auth::dashboardSession::AUTH_TOKEN_COOKIE).as_deref(),
    );
    let authenticated = jwt_ok
        || store
            .get_settings()
            .await
            .ok()
            .and_then(|s| s.get("requireLogin").and_then(|v| v.as_bool()))
            .map(|b| !b)
            .unwrap_or(false);
    let local_ok = auth_api::resolve_local_request(&headers) && authenticated;
    if cli_token_ok || local_ok {
        auth_api::reset_password::post(State(store)).await.into_response()
    } else {
        (
            StatusCode::FORBIDDEN,
            Json(json!({ "error": "Local only: CLI token required" })),
        )
            .into_response()
    }
}

async fn spa_not_built() -> impl IntoResponse {
    (StatusCode::OK, "frontend belum di-build")
}

// Gateway Fase 3 (855362a). Route asal src/app/api/v1/{chat/completions, messages,
// responses}/route.js semuanya memanggil handleChat(request); endpoint diteruskan
// ke chatCore.detect_format. MVP: format non-openai dibalas unsupported_format 400
// di chatCore sampai translator diport (Fase 4+). /v1/models tetap 501 di bawah.
fn raw_headers_value(headers: &HeaderMap) -> serde_json::Value {
    let mut map = serde_json::Map::new();
    for (name, value) in headers.iter() {
        if let Ok(v) = value.to_str() {
            map.insert(name.as_str().to_string(), serde_json::Value::String(v.to_string()));
        }
    }
    serde_json::Value::Object(map)
}

async fn chat_completions(
    State(state): State<AppState>,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    crate::sse_handlers::chat::handle_chat_with_db_and_raw_headers(
        &state.db,
        &headers,
        &body,
        "/v1/chat/completions",
        Some(raw_headers_value(&headers)),
    )
    .await
}

async fn messages(
    State(state): State<AppState>,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    crate::sse_handlers::chat::handle_chat_with_db_and_raw_headers(
        &state.db,
        &headers,
        &body,
        "/v1/messages",
        Some(raw_headers_value(&headers)),
    )
    .await
}

async fn responses(
    State(state): State<AppState>,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    crate::sse_handlers::chat::handle_chat_with_db_and_raw_headers(
        &state.db,
        &headers,
        &body,
        "/v1/responses",
        Some(raw_headers_value(&headers)),
    )
    .await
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
        .route("/api/auth/reset-password", axum::routing::post(reset_password_gated))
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
        .route("/v1/chat/completions", axum::routing::post(chat_completions))
        .route("/v1/messages", axum::routing::post(messages))
        .route("/v1/responses", axum::routing::post(responses))
        .route("/v1/models", get(v1_models::route::get).options(v1_models::route::options))
        .route("/v1/models/info", get(v1_models::info::route::get).options(v1_models::info::route::options))
        .route("/v1/models/{*rest}", get(v1_models::catchall::route::get).options(v1_models::catchall::route::options))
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
