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

// Tree /api/settings + /api/version (handler):
// settings_api::{get, put}, version_api::get.
#[path = "app/api/settings/route.rs"]
pub mod settings_api;

#[path = "app/api/version/route.rs"]
pub mod version_api;
#[path = "app/api/version/shutdown/route.rs"]
pub mod version_shutdown_api;

// Tree /api/combos (handler): combos_api::route::{get, post},
// combos_api::id::route::{get, put, delete}.
#[path = "app/api/combos/mod.rs"]
pub mod combos_api;

// Tree /api/providers (handler): providers_api::route::{get, post},
// providers_api::id::route::{get, put, delete}.
#[path = "app/api/providers/mod.rs"]
pub mod providers_api;

// Tree /api/proxy-pools (handler): proxy_pools_api::route::{get, post},
// proxy_pools_api::id::route::{get, put, delete}.
#[path = "app/api/proxy-pools/mod.rs"]
pub mod proxy_pools_api;

// Tree /api/keys (handler): keys_api::route::{get, post},
// keys_api::id::route::{get, put, delete}.
#[path = "app/api/keys/mod.rs"]
pub mod keys_api;

// Tree /api/usage (handler): usage_api::route::{history, stats, providers}.
#[path = "app/api/usage/mod.rs"]
pub mod usage_api;

// Tree /api/models/* (handler): models_api::{alias, custom, disabled}::route::{get, post, delete}.
#[path = "app/api/models/mod.rs"]
pub mod models_api;

// Tree /api/connections (handler): connections_api::route::{get, post},
// connections_api::id::route::{get, put, delete}.
#[path = "app/api/connections/mod.rs"]
pub mod connections_api;

// Tree /api/pricing (handler): pricing_api::route::{get, put},
// pricing_api::{reset, reset_all}::route::post.
#[path = "app/api/pricing/mod.rs"]
pub mod pricing_api;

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
async fn chat_completions(
    State(state): State<AppState>,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    crate::sse_handlers::chat::handle_chat_with_db(&state.db, &headers, &body, "/v1/chat/completions").await
}

async fn messages(
    State(state): State<AppState>,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    crate::sse_handlers::chat::handle_chat_with_db(&state.db, &headers, &body, "/v1/messages").await
}

async fn responses(
    State(state): State<AppState>,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    crate::sse_handlers::chat::handle_chat_with_db(&state.db, &headers, &body, "/v1/responses").await
}

pub fn router(state: AppState) -> Router {
    // ponytail: static dir checked at startup; restart after `trunk build` to serve crates/frontend/dist/, fallback `vite build` to serve dist/.
    let frontend_dir = if Path::new("crates/frontend/dist/index.html").exists() {
        Some("crates/frontend/dist")
    } else if Path::new("dist/index.html").exists() {
        Some("dist")
    } else {
        None
    };
    let frontend: Router<AppState> = match frontend_dir {
        Some(dir) => Router::new().fallback_service(
            ServeDir::new(dir).fallback(ServeFile::new(Path::new(dir).join("index.html"))),
        ),
        None => Router::new().fallback(spa_not_built),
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

    let settings_routes = Router::new()
        .route(
            "/api/settings",
            get(settings_api::get::<auth_api::DbSettingsStore>)
                .put(settings_api::put::<auth_api::DbSettingsStore>),
        )
        .route(
            "/api/settings/require-login",
            axum::routing::post(settings_api::require_login::<auth_api::DbSettingsStore>),
        )
        .with_state(auth_api::DbSettingsStore(state.db.clone()));

    let db_routes = Router::new()
        .route(
            "/api/combos",
            get(combos_api::route::get)
                .post(combos_api::route::post),
        )
        .route(
            "/api/combos/{id}",
            get(combos_api::id::route::get)
                .put(combos_api::id::route::put)
                .delete(combos_api::id::route::delete),
        )
        .route(
            "/api/providers",
            get(providers_api::route::get)
                .post(providers_api::route::post),
        )
        .route(
            "/api/providers/{id}",
            get(providers_api::id::route::get)
                .put(providers_api::id::route::put)
                .delete(providers_api::id::route::delete),
        )
        .route(
            "/api/proxy-pools",
            get(proxy_pools_api::route::get)
                .post(proxy_pools_api::route::post),
        )
        .route(
            "/api/proxy-pools/{id}",
            get(proxy_pools_api::id::route::get)
                .put(proxy_pools_api::id::route::put)
                .delete(proxy_pools_api::id::route::delete),
        )
        .route(
            "/api/keys",
            get(keys_api::route::get::<auth_api::DbSettingsStore>)
                .post(keys_api::route::post::<auth_api::DbSettingsStore>),
        )
        .route(
            "/api/keys/{id}",
            get(keys_api::id::route::get::<auth_api::DbSettingsStore>)
                .put(keys_api::id::route::put::<auth_api::DbSettingsStore>)
                .delete(keys_api::id::route::delete::<auth_api::DbSettingsStore>),
        )
        .route("/api/usage/history", get(usage_api::route::history::<auth_api::DbSettingsStore>))
        .route("/api/usage/stats", get(usage_api::route::stats::<auth_api::DbSettingsStore>))
        .route("/api/usage/providers", get(usage_api::route::providers::<auth_api::DbSettingsStore>))
        .route("/api/usage/request-details", get(usage_api::request_details::get::<auth_api::DbSettingsStore>))
        .route("/api/usage/logs", get(usage_api::logs::get::<auth_api::DbSettingsStore>))
        .route("/api/usage/chart", get(usage_api::chart::get::<auth_api::DbSettingsStore>))
        .route(
            "/api/models/alias",
            get(models_api::alias::route::get)
                .post(models_api::alias::route::post)
                .delete(models_api::alias::route::delete),
        )
        .route(
            "/api/models/custom",
            get(models_api::custom::route::get)
                .post(models_api::custom::route::post)
                .delete(models_api::custom::route::delete),
        )
        .route(
            "/api/models/disabled",
            get(models_api::disabled::route::get)
                .post(models_api::disabled::route::post)
                .delete(models_api::disabled::route::delete),
        )
        .route(
            "/api/connections",
            get(connections_api::route::get)
                .post(connections_api::route::post),
        )
        .route(
            "/api/connections/{id}",
            get(connections_api::id::route::get)
                .put(connections_api::id::route::put)
                .delete(connections_api::id::route::delete),
        )
        .route(
            "/api/pricing",
            get(pricing_api::route::get)
                .put(pricing_api::route::put),
        )
        .route("/api/pricing/reset", axum::routing::post(pricing_api::reset::route::post))
        .route("/api/pricing/reset-all", axum::routing::post(pricing_api::reset_all::route::post))
        .route(
            "/api/provider-nodes",
            get(providers_api::route::get)
                .post(providers_api::route::post),
        )
        .route(
            "/api/provider-nodes/{id}",
            get(providers_api::id::route::get)
                .put(providers_api::id::route::put)
                .delete(providers_api::id::route::delete),
        )
        .with_state(auth_api::DbSettingsStore(state.db.clone()));

    Router::new()
        .merge(auth_routes)
        .merge(settings_routes)
        .merge(db_routes)
        .route("/api/version", get(version_api::get))
        .route("/api/version/shutdown", axum::routing::post(version_shutdown_api::post))
        .route("/api/health", get(health))
        .route("/api", any(|| async { not_implemented("api", "/api") }))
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

// ponytail: assert kecil bukti fallback — /api/* tak dikenal tetap JSON
// not_implemented (bukan index.html); /dashboard tetap jatuh ke frontend.
#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::{TcpListener, TcpStream};

    async fn request(base: &str, method: &str, path: &str, body: Option<&str>) -> (u16, String) {
        let mut s = TcpStream::connect(base).await.unwrap();
        let body = body.unwrap_or("");
        let content_length = if method == "GET" { String::new() } else { format!("content-length: {}\r\ncontent-type: application/json\r\n", body.len()) };
        s.write_all(
            format!("{method} {path} HTTP/1.1\r\nhost: x\r\nconnection: close\r\n{content_length}\r\n{body}")
                .as_bytes(),
        )
            .await
            .unwrap();
        let mut buf = String::new();
        s.read_to_string(&mut buf).await.unwrap();
        let status: u16 = buf
            .split_whitespace()
            .nth(1)
            .and_then(|c| c.parse().ok())
            .unwrap_or(0);
        let body = buf.split("\r\n\r\n").nth(1).unwrap_or("").to_string();
        (status, body)
    }

    async fn get(base: &str, path: &str) -> (u16, String) {
        request(base, "GET", path, None).await
    }

    #[tokio::test]
    async fn api_unknown_stays_json_dashboard_stays_frontend() {
        let db = sqlx::SqlitePool::connect("sqlite::memory:").await.unwrap();
        let state = AppState {
            db,
            config: crate::AppConfig {
                port: 0,
                data_dir: PathBuf::from("/tmp"),
            },
        };
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let base = format!("127.0.0.1:{}", listener.local_addr().unwrap().port());
        tokio::spawn(async move { axum::serve(listener, router(state)).await.unwrap() });

        let (status, body) = get(&base, "/api/tidak-ada").await;
        assert_eq!(status, 501, "body: {body}");
        assert!(body.contains("\"not_implemented\""), "body: {body}");

        let (status, body) = get(&base, "/api").await;
        assert_eq!(status, 501, "body: {body}");
        assert!(body.contains("\"not_implemented\""), "body: {body}");

        let (status, body) = get(&base, "/dashboard").await;
        assert_eq!(status, 200, "body: {body}");
        assert!(!body.contains("\"not_implemented\""), "body: {body}");
        assert!(
            body.contains("frontend belum di-build") || body.contains("<!doctype html"),
            "body: {body}"
        );
    }

    #[tokio::test]
    async fn settings_and_version_routes_roundtrip() {
        // Pool file temp lewat opts_pool (pola driver.rs untuk test), tabel
        // settings dengan DDL persis schema.rs; run_migration_once global
        // (flag proses) tidak dipakai agar test ini self-contained.
        let file = std::env::temp_dir().join(format!(
            "9road-settings-test-{}.sqlite",
            std::process::id()
        ));
        let _ = std::fs::remove_file(&file);
        let db = crate::db::driver::opts_pool(file.clone()).await.unwrap();
        sqlx::query(
            "CREATE TABLE IF NOT EXISTS settings (id INTEGER PRIMARY KEY CHECK (id = 1), data TEXT NOT NULL)",
        )
        .execute(&db)
        .await
        .unwrap();

        let state = AppState {
            db,
            config: crate::AppConfig {
                port: 0,
                data_dir: PathBuf::from("/tmp"),
            },
        };
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let base = format!("127.0.0.1:{}", listener.local_addr().unwrap().port());
        tokio::spawn(async move { axum::serve(listener, router(state)).await.unwrap() });

        let (status, body) = get(&base, "/api/settings").await;
        assert_eq!(status, 200, "body: {body}");
        assert!(body.contains("\"cloudEnabled\""), "body: {body}");

        let (status, body) = request(&base, "PUT", "/api/settings", Some(r#"{"requireLogin":false}"#)).await;
        assert_eq!(status, 200, "body: {body}");

        let (status, body) = get(&base, "/api/settings").await;
        assert_eq!(status, 200, "body: {body}");
        assert!(body.contains("\"requireLogin\":false"), "body: {body}");

        let (status, body) = get(&base, "/api/version").await;
        assert_eq!(status, 200, "body: {body}");
        assert!(body.contains("\"version\""), "body: {body}");

        let _ = std::fs::remove_file(&file);
    }

    #[tokio::test]
    async fn db_routes_all_areas_roundtrip() {
        let file = std::env::temp_dir().join(format!(
            "9road-dbroutes-test-{}.sqlite",
            std::process::id()
        ));
        let _ = std::fs::remove_file(&file);
        let db = crate::db::driver::opts_pool(file.clone()).await.unwrap();
        for ddl in [
            "CREATE TABLE IF NOT EXISTS settings (id INTEGER PRIMARY KEY CHECK (id = 1), data TEXT NOT NULL)",
            "CREATE TABLE IF NOT EXISTS combos (id TEXT PRIMARY KEY, name TEXT UNIQUE NOT NULL, kind TEXT, models TEXT NOT NULL, createdAt TEXT NOT NULL, updatedAt TEXT NOT NULL)",
            "CREATE TABLE IF NOT EXISTS providerNodes (id TEXT PRIMARY KEY, type TEXT, name TEXT, data TEXT NOT NULL, createdAt TEXT NOT NULL, updatedAt TEXT NOT NULL)",
            "CREATE TABLE IF NOT EXISTS proxyPools (id TEXT PRIMARY KEY, isActive INTEGER DEFAULT 1, testStatus TEXT, data TEXT NOT NULL, createdAt TEXT NOT NULL, updatedAt TEXT NOT NULL)",
            "CREATE TABLE IF NOT EXISTS apiKeys (id TEXT PRIMARY KEY, key TEXT UNIQUE NOT NULL, name TEXT, machineId TEXT, isActive INTEGER DEFAULT 1, createdAt TEXT NOT NULL, accessRestricted INTEGER DEFAULT 0, accessAllow TEXT, note TEXT, limitType TEXT, limitValue REAL, limitReset TEXT, expiresAt TEXT)",
            "CREATE TABLE IF NOT EXISTS usageHistory (id INTEGER PRIMARY KEY AUTOINCREMENT, timestamp TEXT NOT NULL, provider TEXT, model TEXT, connectionId TEXT, apiKey TEXT, endpoint TEXT, promptTokens INTEGER DEFAULT 0, completionTokens INTEGER DEFAULT 0, cost REAL DEFAULT 0, status TEXT, tokens TEXT, meta TEXT)",
            "CREATE TABLE IF NOT EXISTS usageDaily (dateKey TEXT PRIMARY KEY, data TEXT NOT NULL)",
            "CREATE TABLE IF NOT EXISTS requestDetails (id TEXT PRIMARY KEY, timestamp TEXT NOT NULL, provider TEXT, model TEXT, connectionId TEXT, status TEXT, data TEXT NOT NULL)",
            "CREATE TABLE IF NOT EXISTS kv (scope TEXT NOT NULL, key TEXT NOT NULL, value TEXT NOT NULL, PRIMARY KEY (scope, key))",
            "CREATE TABLE IF NOT EXISTS providerConnections (id TEXT PRIMARY KEY, provider TEXT NOT NULL, authType TEXT NOT NULL, name TEXT, email TEXT, priority INTEGER, isActive INTEGER DEFAULT 1, data TEXT NOT NULL, createdAt TEXT NOT NULL, updatedAt TEXT NOT NULL)",
        ] {
            sqlx::query(ddl).execute(&db).await.unwrap();
        }

        let state = AppState {
            db,
            config: crate::AppConfig {
                port: 0,
                data_dir: PathBuf::from("/tmp"),
            },
        };
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let base = format!("127.0.0.1:{}", listener.local_addr().unwrap().port());
        tokio::spawn(async move { axum::serve(listener, router(state)).await.unwrap() });

        // combos: POST 201 -> GET 200 berisi name -> DELETE 204.
        let (status, body) = request(&base, "POST", "/api/combos", Some(r#"{"name":"t"}"#)).await;
        assert_eq!(status, 201, "body: {body}");
        let created: serde_json::Value = serde_json::from_str(&body).unwrap();
        let combo_id = created["id"].as_str().unwrap().to_string();
        let (status, body) = get(&base, &format!("/api/combos/{combo_id}")).await;
        assert_eq!(status, 200, "body: {body}");
        assert!(body.contains("\"name\":\"t\""), "body: {body}");
        let (status, _body) = request(&base, "DELETE", &format!("/api/combos/{combo_id}"), None).await;
        assert_eq!(status, 204);

        // providers: list array 200; POST body minimal {} (repo menerima semua field opsional) 201.
        let (status, body) = get(&base, "/api/providers").await;
        assert_eq!(status, 200, "body: {body}");
        assert!(body.trim_start().starts_with('['), "body: {body}");
        let (status, body) = request(&base, "POST", "/api/providers", Some("{}")).await;
        assert_eq!(status, 201, "body: {body}");

        // proxy-pools: list array 200.
        let (status, body) = get(&base, "/api/proxy-pools").await;
        assert_eq!(status, 200, "body: {body}");
        assert!(body.trim_start().starts_with('['), "body: {body}");

        // keys ringkas: POST {name:"test"} 201 dengan key mentah -> DELETE 204.
        let (status, body) = request(&base, "POST", "/api/keys", Some(r#"{"name":"test"}"#)).await;
        assert_eq!(status, 201, "body: {body}");
        let created: serde_json::Value = serde_json::from_str(&body).unwrap();
        let key_id = created["id"].as_str().unwrap().to_string();
        assert!(!key_id.is_empty(), "id harus ada, body: {body}");
        assert!(created["key"].as_str().map(|k| !k.is_empty() && !k.contains("***")).unwrap_or(false), "key harus mentah non-kosong tanpa ***, body: {body}");
        let (status, _body) = request(&base, "DELETE", &format!("/api/keys/{key_id}"), None).await;
        assert_eq!(status, 204);

        // usage: stats 200, providers array 200.
        let (status, body) = get(&base, "/api/usage/stats").await;
        assert_eq!(status, 200, "body: {body}");
        let (status, body) = get(&base, "/api/usage/providers").await;
        assert_eq!(status, 200, "body: {body}");
        assert!(body.trim_start().starts_with('['), "body: {body}");
        let (status, body) = get(&base, "/api/usage/request-details").await;
        assert_eq!(status, 200, "body: {body}");
        let (status, body) = get(&base, "/api/usage/logs").await;
        assert_eq!(status, 200, "body: {body}");
        let (status, body) = get(&base, "/api/usage/chart").await;
        assert_eq!(status, 200, "body: {body}");

        // models tipis: alias GET 200, POST 200, custom GET 200.
        let (status, body) = get(&base, "/api/models/alias").await;
        assert_eq!(status, 200, "body: {body}");
        let (status, body) = request(&base, "POST", "/api/models/alias", Some(r#"{"alias":"t","model":"m"}"#)).await;
        assert_eq!(status, 200, "body: {body}");
        let (status, body) = get(&base, "/api/models/custom").await;
        assert_eq!(status, 200, "body: {body}");

        // pricing (kv scope pricing): GET 200, PUT {} 200, reset-all 200.
        let (status, body) = get(&base, "/api/pricing").await;
        assert_eq!(status, 200, "body: {body}");
        let (status, body) = request(&base, "PUT", "/api/pricing", Some("{}")).await;
        assert_eq!(status, 200, "body: {body}");
        let (status, body) = request(&base, "POST", "/api/pricing/reset-all", Some("{}")).await;
        assert_eq!(status, 200, "body: {body}");

        // connections: list array 200.
        let (status, body) = get(&base, "/api/connections").await;
        assert_eq!(status, 200, "body: {body}");
        assert!(body.trim_start().starts_with('['), "body: {body}");

        // alias provider-nodes: sama handler providers, list array 200.
        let (status, body) = get(&base, "/api/provider-nodes").await;
        assert_eq!(status, 200, "body: {body}");
        assert!(body.trim_start().starts_with('['), "body: {body}");

        // require-login: POST false -> 200, GET settings menunjukkan false.
        let (status, body) = request(&base, "POST", "/api/settings/require-login", Some(r#"{"requireLogin":false}"#)).await;
        assert_eq!(status, 200, "body: {body}");
        let (status, body) = get(&base, "/api/settings").await;
        assert_eq!(status, 200, "body: {body}");
        assert!(body.contains("\"requireLogin\":false"), "body: {body}");

        let _ = std::fs::remove_file(&file);
    }
}
