//! Router utama: registrasi route `/api` dan `/v1` (lihat `.route(`
//! entries di bawah). Auth/gateway/OAuth hidup di handler/service
//! yang diregistrasikan; route yang belum terimplementasi jatuh ke
//! fallback 501 JSON di akhir registrasi.

use std::path::Path;

use axum::{
    body::Bytes,
    extract::{ConnectInfo, Path as AxumPath, Request, State},
    http::{HeaderMap, StatusCode},
    middleware::{self, Next},
    response::{IntoResponse, Json, Response},
    routing::{any, get},
    Router,
};
use std::net::SocketAddr;
use std::sync::OnceLock;
use serde_json::json;
use sha2::{Digest, Sha256};
use tower_http::{
    cors::{AllowHeaders, AllowMethods, AllowOrigin, Any, CorsLayer},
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

// Batch 5: tree dashboard API (grup A/B/C) + v1/v1beta. Handler dipetakan
// di router() bawah; guard dashboardGuard middleware di layer terluar.
#[path = "app/api/v1/index.rs"]
pub mod v1_api;
#[path = "app/api/v1beta/index.rs"]
pub mod v1beta_api;
#[path = "app/api/proxy-pools/index.rs"]
pub mod proxy_pools_api;
#[path = "app/api/models/index.rs"]
pub mod models_api;
#[path = "app/api/usage/index.rs"]
pub mod usage_api;
#[path = "app/api/provider-nodes/index.rs"]
pub mod provider_nodes_api;
#[path = "app/api/combos/index.rs"]
pub mod combos_api;
#[path = "app/api/media-providers/index.rs"]
pub mod media_providers_api;
#[path = "app/api/translator/index.rs"]
pub mod translator_api;
#[path = "app/api/headroom/index.rs"]
pub mod headroom_api;
#[path = "app/api/settings/index.rs"]
pub mod settings_api;
#[path = "app/api/tunnel/index.rs"]
pub mod tunnel_api;
#[path = "app/api/pxpipe/index.rs"]
pub mod pxpipe_api;
#[path = "app/api/keys/index.rs"]
pub mod keys_api;
#[path = "app/api/pricing/index.rs"]
pub mod pricing_api;
#[path = "app/api/version/index.rs"]
pub mod version_api;
#[path = "app/api/mcp/index.rs"]
pub mod mcp_api;
#[path = "app/api/tags/index.rs"]
pub mod tags_api;
#[path = "app/api/locale/index.rs"]
pub mod locale_api;
#[path = "app/api/shutdown/index.rs"]
pub mod shutdown_api;
#[path = "app/api/init/index.rs"]
pub mod init_api;
#[path = "app/api/health/index.rs"]
pub mod health_api;
#[path = "app/api/cli-tools/index.rs"]
pub mod cli_tools_api;
#[path = "app/api/providers/index.rs"]
pub mod providers_api;
#[path = "app/api/oauth/index.rs"]
pub mod oauth_api;

// Tree /api/connections (dari branch leptos): handler memakai state
// DbSettingsStore(pool) seperti auth_routes, bukan AppState.
#[path = "app/api/connections/mod.rs"]
pub mod connections_api;

// ── Peer lokal (setara custom-server.js) ──────────────────────────────────
// custom-server.js di JS men-stamp header dari socket TCP. Di binary Rust
// tidak ada wrapper eksternal, jadi stamp dilakukan di middleware dari
// ConnectInfo peer addr (axum serve dengan into_make_service_with_connect_info).
// x-9r-real-ip di-stamp dari socket TCP dan dibuktikan dengan token proses
// NINEROUTER_PEER_TOKEN — pola trustedPeer persis. SECURITY: header
// x-9r-real-ip / x-9r-peer-token / x-9r-via-proxy / x-forwarded-for / x-real-ip
// dari klien SELALU di-strip; x-forwarded-for/x-real-ip yang terdeteksi hanya
// menjadi flag x-9r-via-proxy (is_local_request menolaknya). Dengan cara ini
// is_local_request di dashboardGuard tidak bisa dipalsukan klien.

fn peer_ip_is_loopback(ip: &std::net::IpAddr) -> bool {
    match ip {
        std::net::IpAddr::V4(v4) => v4.is_loopback(),
        std::net::IpAddr::V6(v6) => v6.is_loopback()
            || v6.to_ipv4_mapped().is_some_and(|v4| v4.is_loopback()),
    }
}

fn peer_token() -> &'static str {
    static TOKEN: OnceLock<String> = OnceLock::new();
    TOKEN.get_or_init(|| {
        // Sekali per proses seperti PEER_TOKEN custom-server.js asal; nilai
        // env yang sudah ada dihormati, selain itu generate 24 byte hex.
        // Nilai hasil generate WAJIB ditulis balik ke env proses karena
        // has_trusted_peer_headers() membandingkan header terhadap env
        // NINEROUTER_PEER_TOKEN (trustedPeer.js: process.env.PEER_TOKEN).
        // Tanpa set_var ini, header yang di-stamp tidak pernah cocok.
        let token = match std::env::var("NINEROUTER_PEER_TOKEN") {
            Ok(t) if !t.is_empty() => t,
            _ => crate::auth::dashboardSession::random_bytes_for_test(24)
                .iter()
                .map(|b| format!("{:02x}", b))
                .collect(),
        };
        std::env::set_var("NINEROUTER_PEER_TOKEN", &token);
        token
    })
}

/// Stamp/replace peer headers from TCP socket peer (setara custom-server.js).
async fn stamp_peer_headers(
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    mut req: Request,
    next: Next,
) -> Response {
    {
        let h = req.headers_mut();
        let via_proxy = h.contains_key("x-forwarded-for") || h.contains_key("x-real-ip");
        // x-forwarded-proto/-host hanya dipercaya dari reverse proxy
        // loopback yang membawa token peer proses (pola x-9r-via-proxy):
        // selain itu header klien selalu di-strip (host-header poisoning).
        let fwd_proto_ok = peer_ip_is_loopback(&peer.ip())
            && h.get("x-9r-via-proxy").is_some()
            && h.get("x-9r-peer-token")
                .and_then(|v| v.to_str().ok())
                .map(|v| v == peer_token())
                .unwrap_or(false);
        if !fwd_proto_ok {
            h.remove("x-forwarded-proto");
            h.remove("x-forwarded-host");
        }
        h.remove("x-9r-real-ip");
        h.remove("x-9r-peer-token");
        h.remove("x-9r-via-proxy");
        h.remove("x-forwarded-for");
        h.remove("x-real-ip");
        // Forwarding headers dari klien tidak pernah dipercaya: IP yang
        // di-stamp selalu dari socket TCP; keberadaan forwarding hanya
        // menjadi flag via-proxy yang ditolak is_local_request.
        let _ = peer_ip_is_loopback(&peer.ip());
        if let Ok(v) = axum::http::HeaderValue::from_str(&peer.ip().to_string()) {
            h.insert("x-9r-real-ip", v);
        }
        if let Ok(v) = axum::http::HeaderValue::from_str(peer_token()) {
            h.insert("x-9r-peer-token", v);
        }
        if via_proxy {
            if let Ok(v) = axum::http::HeaderValue::from_str("1") {
                h.insert("x-9r-via-proxy", v);
            }
        }
    }
    next.run(req).await
}

// ── Dashboard guard (setara middleware.ts + dashboardGuard.js) ────────────
// All live request paths run through `dashboard_guard_gate` → `proxy_with_db`
// asynchronously via `.await`. Only the sync `get_consistent_machine_id` hook
// is wired here so CLI token verification uses the strong persistent
// `cli-secret` (`src/shared/utils/machineId.rs`). Sync DB hooks stay
// fail-closed defaults (never spawn a nested Tokio runtime per request).

/// Wire dashboard guard hooks (called once from `main`).
pub fn init_dashboard_guard() {
    crate::dashboardGuard::set_dashboard_guard_hooks(
        crate::dashboardGuard::DashboardGuardHooks {
            get_settings: || None,
            validate_api_key: |_| false,
            get_consistent_machine_id: |salt| {
                // Strong variant (`src/shared/utils/machineId.rs`): mixes the
                // persistent cli-secret for salt "9r-cli-auth" instead of the
                // world-readable machine-id-only variant in open-sse.
                crate::shared_utils_machineId::get_consistent_machine_id(Some(salt))
            },
            verify_dashboard_auth_token: None,
        },
    );
}

/// Evaluate whether an HTTP `Origin` header is allowed by CORS policy.
///
/// - If `CORS_ALLOWED_ORIGINS` is set to `*`, every origin is allowed
///   (credentials stay disabled).
/// - If `CORS_ALLOWED_ORIGINS` is a comma-separated list of origins, only
///   exact matches (case-insensitive) are allowed.
/// - Otherwise (unset/empty), only loopback origins (`localhost`, `127.0.0.1`,
///   `[::1]`, including `::ffff:127.0.0.1`) on any port/scheme are allowed.
fn parse_cors_allowed_origins(raw: Option<&str>) -> Option<Vec<String>> {
    let raw = raw?.trim();
    if raw.is_empty() {
        return None;
    }
    let list: Vec<String> = raw
        .split(',')
        .map(|s| s.trim().trim_end_matches('/').to_lowercase())
        .filter(|s| !s.is_empty())
        .collect();
    if list.is_empty() {
        None
    } else {
        Some(list)
    }
}

fn cors_origin_allowed(origin: &str, allowed: Option<&[String]>) -> bool {
    let normalized = origin.trim().trim_end_matches('/').to_lowercase();
    if normalized.is_empty() {
        return false;
    }
    if let Some(list) = allowed {
        return list.iter().any(|entry| entry == "*" || entry == &normalized);
    }
    match url::Url::parse(origin) {
        Ok(u) => {
            matches!(u.scheme(), "http" | "https")
                && u.host_str()
                    .is_some_and(crate::dashboardGuard::is_loopback_hostname)
        }
        Err(_) => false,
    }
}

fn build_cors_layer() -> CorsLayer {
    let raw = std::env::var("CORS_ALLOWED_ORIGINS").ok();
    let allowed = parse_cors_allowed_origins(raw.as_deref());
    let wildcard = allowed
        .as_deref()
        .is_some_and(|list| list.iter().any(|o| o == "*"));
    if wildcard {
        return CorsLayer::new()
            .allow_origin(Any)
            .allow_methods(Any)
            .allow_headers(Any);
    }
    CorsLayer::new()
        .allow_origin(AllowOrigin::predicate(move |origin, _req_parts| {
            origin
                .to_str()
                .map(|s| cors_origin_allowed(s, allowed.as_deref()))
                .unwrap_or(false)
        }))
        .allow_methods(AllowMethods::mirror_request())
        .allow_headers(AllowHeaders::mirror_request())
        .allow_credentials(true)
}

/// Gate request dengan keputusan dashboardGuard::proxy_with_db (async, fail-closed).
async fn dashboard_guard_gate(
    State(state): State<AppState>,
    req: Request,
    next: Next,
) -> Response {
    let pathname = req.uri().path().to_string();
    let search = req.uri().query().map(str::to_string);
    let headers = req.headers().clone();
    let decision = crate::dashboardGuard::proxy_with_db(
        &state.db,
        &pathname,
        &headers,
        search.as_deref(),
        &pathname,
    )
    .await;
    match decision {
        crate::dashboardGuard::GuardDecision::Next => next.run(req).await,
        crate::dashboardGuard::GuardDecision::Json { status, body } => {
            (StatusCode::from_u16(status).unwrap_or(StatusCode::INTERNAL_SERVER_ERROR), Json(body))
                .into_response()
        }
        crate::dashboardGuard::GuardDecision::Redirect { location } => {
            let mut resp = Response::new(axum::body::Body::empty());
            *resp.status_mut() =
                StatusCode::from_u16(unwrap_redirect_status(&location)).unwrap_or(StatusCode::FOUND);
            if let Ok(v) = axum::http::HeaderValue::from_str(&location) {
                resp.headers_mut().insert(axum::http::header::LOCATION, v);
            }
            resp
        }
    }
}

fn unwrap_redirect_status(_location: &str) -> u16 {
    307
}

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
                crate::shared_utils_machineId::get_consistent_machine_id(Some("9r-cli-auth"));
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

/// Catch-all terakhir SEBELUM merge SPA: prefix /api/* tak terdaftar dibalas
/// JSON 404, bukan HTML index dari fallback ServeDir (yang menyamarkan
/// endpoint hilang sebagai sukses 200). Path frontend (non-/api, non-/v1)
/// tetap jatuh ke fallback SPA di router() — tidak diubah di sini.
/// Route /v1/{*path} nyata (501 gateway) terdaftar lebih dulu, tak tersentuh.
async fn api_not_found(AxumPath(path): AxumPath<String>) -> impl IntoResponse {
    (
        StatusCode::NOT_FOUND,
        Json(json!({
            "error": "not_found",
            "message": format!("No such API route: /api/{path}"),
        })),
    )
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

// Aset statis berhash (nama berisi -<hash>. milik Vite/Next) tidak berubah
// isinya; cache immutable 1 tahun seperti asal Next. index.html (SPA fallback)
// tidak berhash, jadi tetap revalidate. Tanpa header ini browser download
// ulang ~1,9 MB JS+CSS tiap navigasi penuh.
async fn static_cache_headers(req: Request, next: Next) -> Response {
    let path = req.uri().path().to_string();
    let mut res = next.run(req).await;
    // Nama file build Vite/Trunk punya segmen hash >= 6 char campuran
    // (angka atau huruf besar); nama biasa (index, material, 9router-rs)
    // tidak. Stem diekstrak dulu agar ekstensi tidak ikut teruji.
    let hashed = path.rsplit('/').next().is_some_and(|file| {
        let stem = file.split('.').next().unwrap_or(file);
        stem.split('-').any(|seg| {
            seg.len() >= 6
                && seg.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
                && (seg.bytes().any(|b| b.is_ascii_digit()) || seg.bytes().any(|b| b.is_ascii_uppercase()))
        })
    });
    if hashed {
        res.headers_mut().insert(
            axum::http::header::CACHE_CONTROL,
            axum::http::HeaderValue::from_static("public, max-age=31536000, immutable"),
        );
    }
    // ponytail: ikon provider (/providers/*.png) statis bundled, isi tidak berubah antar deploy; tanpa header ini browser revalidate ~70 ikon tiap klik Providers. Upgrade path: hash di nama file bila ikon berubah tanpa deploy.
    if path.starts_with("/providers/") {
        res.headers_mut().insert(
            axum::http::header::CACHE_CONTROL,
            axum::http::HeaderValue::from_static("public, max-age=86400"),
        );
    }
    res
}

/// Compute a weak ETag (`W/"<16-hex>"`) from a serialized payload.
pub(crate) fn compute_weak_etag(bytes: &[u8]) -> String {
    let digest = Sha256::digest(bytes);
    let mut hex = String::with_capacity(16);
    for b in &digest[..8] {
        use std::fmt::Write;
        let _ = write!(hex, "{b:02x}");
    }
    format!("W/\"{hex}\"")
}

/// Serve pre-serialized JSON `Bytes` with `ETag` / `If-None-Match` (`304 Not Modified`).
pub(crate) fn etag_json_response(headers: &HeaderMap, body: Bytes, etag: &str) -> Response {
    let matched = headers
        .get(axum::http::header::IF_NONE_MATCH)
        .and_then(|v| v.to_str().ok())
        .is_some_and(|raw| {
            raw.split(',').any(|part| {
                let t = part.trim();
                t == "*"
                    || t == etag
                    || t.strip_prefix("W/") == Some(etag)
                    || etag.strip_prefix("W/") == Some(t)
            })
        });
    let cache_ctrl = axum::http::HeaderValue::from_static("private, no-cache");
    let etag_val = axum::http::HeaderValue::from_str(etag)
        .unwrap_or_else(|_| axum::http::HeaderValue::from_static("W/\"0\""));
    if matched {
        return (
            StatusCode::NOT_MODIFIED,
            [
                (axum::http::header::ETAG, etag_val),
                (axum::http::header::CACHE_CONTROL, cache_ctrl),
            ],
        )
            .into_response();
    }
    (
        StatusCode::OK,
        [
            (
                axum::http::header::CONTENT_TYPE,
                axum::http::HeaderValue::from_static("application/json"),
            ),
            (axum::http::header::ETAG, etag_val),
            (axum::http::header::CACHE_CONTROL, cache_ctrl),
        ],
        body,
    )
        .into_response()
}

fn serve_spa_dir(dir: &str) -> Router<AppState> {
    let index = format!("{dir}/index.html");
    Router::new().fallback_service(
        ServeDir::new(dir)
            .precompressed_br()
            .precompressed_gzip()
            .fallback(
                ServeFile::new(index)
                    .precompressed_br()
                    .precompressed_gzip(),
            ),
    )
}

/// Frontend statis dari disk (bukan di-embed). Folder dipilih dari env
/// `FRONTEND_DIR`, lalu kandidat lokasi standar. `vue-dist/` harus ikut
/// terdistribusi bersama binary (Dockerfile & paket CLI sudah menyalinnya).
fn frontend_router() -> Router<AppState> {
    let mut candidates: Vec<String> = Vec::new();
    if let Ok(dir) = std::env::var("FRONTEND_DIR") {
        if !dir.trim().is_empty() {
            candidates.push(dir);
        }
    }
    candidates.extend(
        ["vue-dist", "crates/frontend/dist", "dist"]
            .iter()
            .map(|s| s.to_string()),
    );
    for dir in candidates {
        if Path::new(&format!("{dir}/index.html")).exists() {
            return serve_spa_dir(&dir);
        }
    }
    Router::new().fallback(spa_not_built)
}

/// Route gateway `/v1` di bawah `base` (`""` untuk `/v1/*`, `"/api"` untuk
/// alias `/api/v1/*`, `"/v1"` untuk alias `/v1/v1/*` — parity rewrites
/// Next.js asal, termasuk `/v1/v1/:path*` → `/api/v1/:path*` #1529/#1572).
fn gateway_v1_routes(router: Router<AppState>, base: &str) -> Router<AppState> {
    let v1 = format!("{base}/v1");
    let catchall_base = v1.clone();
    let bare_base = v1.clone();
    router
        .route(&format!("{v1}/api/chat"), axum::routing::post(v1_api::api_chat::route::post).options(v1_api::api_chat::route::options))
        .route(&format!("{v1}/audio/speech"), axum::routing::post(v1_api::audio_speech::route::post).options(v1_api::audio_speech::route::options))
        .route(&format!("{v1}/audio/transcriptions"), axum::routing::post(v1_api::audio_transcriptions::route::post).options(v1_api::audio_transcriptions::route::options))
        .route(&format!("{v1}/audio/voices"), axum::routing::get(v1_api::audio_voices::route::get).options(v1_api::audio_voices::route::options))
        .route(&format!("{v1}/chat/completions"), axum::routing::post(v1_api::chat_completions::route::post).options(v1_api::chat_completions::route::options))
        .route(&format!("{v1}/embeddings"), axum::routing::post(v1_api::embeddings::route::post).options(v1_api::embeddings::route::options))
        .route(&format!("{v1}/images/generations"), axum::routing::post(v1_api::images_generations::route::post).options(v1_api::images_generations::route::options))
        .route(&format!("{v1}/messages"), axum::routing::post(v1_api::messages::route::post).options(v1_api::messages::route::options))
        .route(&format!("{v1}/messages/count_tokens"), axum::routing::post(v1_api::messages_count_tokens::route::post).options(v1_api::messages_count_tokens::route::options))
        .route(&format!("{v1}/responses"), axum::routing::post(v1_api::responses::route::post).options(v1_api::responses::route::options))
        .route(&format!("{v1}/responses/compact"), axum::routing::post(v1_api::responses_compact::route::post).options(v1_api::responses_compact::route::options))
        .route(&format!("{v1}/search"), axum::routing::post(v1_api::search::route::post).options(v1_api::search::route::options))
        .route(&format!("{v1}/systemone"), axum::routing::post(v1_api::systemone::route::post).options(v1_api::systemone::route::options))
        .route(&format!("{v1}/videos/edits"), axum::routing::post(v1_api::videos_edits::route::post).options(v1_api::videos_edits::route::options))
        .route(&format!("{v1}/videos/extensions"), axum::routing::post(v1_api::videos_extensions::route::post).options(v1_api::videos_extensions::route::options))
        .route(&format!("{v1}/videos/generations"), axum::routing::post(v1_api::videos_generations::route::post).options(v1_api::videos_generations::route::options))
        .route(&format!("{v1}/videos/{{id}}"), axum::routing::get(v1_api::videos_id::route::get).options(v1_api::videos_id::route::options))
        .route(&format!("{v1}/web/fetch"), axum::routing::post(v1_api::web_fetch::route::post).options(v1_api::web_fetch::route::options))
        .route(&format!("{v1}/models"), get(v1_models::route::get).options(v1_models::route::options))
        .route(&format!("{v1}/models/info"), get(v1_models::info::route::get).options(v1_models::info::route::options))
        .route(&format!("{v1}/models/{{*rest}}"), get(v1_models::catchall::route::get).options(v1_models::catchall::route::options))
        .route(
            &format!("{v1}/{{*path}}"),
            any(move |AxumPath(path): AxumPath<String>| {
                let base = catchall_base.clone();
                async move { not_implemented("gateway", &format!("{base}/{path}")) }
            }),
        )
        .route(&format!("{v1}"), any(move || {
            let base = bare_base.clone();
            async move { not_implemented("gateway", &base) }
        }))
}

/// Route `/v1beta` di bawah `base` (parity rewrite `/v1beta/:path*`).
fn gateway_v1beta_routes(router: Router<AppState>, base: &str) -> Router<AppState> {
    let v1beta = format!("{base}/v1beta");
    router
        .route(&format!("{v1beta}/models"), axum::routing::get(v1beta_api::models::route::get).options(v1beta_api::models::route::options))
        .route(&format!("{v1beta}/models/{{*path}}"), axum::routing::post(v1beta_api::models_path::route::post).options(v1beta_api::models_path::route::options))
}

/// Route gateway `/v1` + `/v1beta` di bawah `base` (`""` untuk `/v1/*`,
/// `"/api"` untuk alias `/api/v1/*` — parity PUBLIC_PREFIXES di Next.js asal).
fn gateway_routes(router: Router<AppState>, base: &str) -> Router<AppState> {
    gateway_v1beta_routes(gateway_v1_routes(router, base), base)
}

pub fn router(state: AppState) -> Router {
    // Frontend statis selalu dari disk (`vue-dist/` atau `FRONTEND_DIR`),
    // tidak lagi di-embed ke binary.
    let frontend: Router<AppState> = frontend_router();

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

    let connections_routes = Router::new()
        .route("/api/connections", axum::routing::get(connections_api::route::get).post(connections_api::route::post))
        .route("/api/connections/{id}", axum::routing::get(connections_api::id::route::get).put(connections_api::id::route::put).delete(connections_api::id::route::delete))
        .with_state(auth_api::DbSettingsStore(state.db.clone()));

    // reset/reset-all memakai DbSettingsStore seperti connections (bukan
    // AppState seperti route::get/patch/delete di atas).
    let pricing_reset_routes = Router::new()
        .route("/api/pricing/reset", axum::routing::post(pricing_api::reset::route::post))
        .route("/api/pricing/reset-all", axum::routing::post(pricing_api::reset_all::route::post))
        .with_state(auth_api::DbSettingsStore(state.db.clone()));

    Router::new()
        .merge(auth_routes)
        .merge(connections_routes)
        .route("/api/cli-tools/all-statuses", axum::routing::get(cli_tools_api::all_statuses::route::get))
        .route("/api/cli-tools/antigravity-mitm", axum::routing::get(cli_tools_api::antigravity_mitm::route::get).post(cli_tools_api::antigravity_mitm::route::post).patch(cli_tools_api::antigravity_mitm::route::patch).delete(cli_tools_api::antigravity_mitm::route::delete))
        .route("/api/cli-tools/antigravity-mitm/alias", axum::routing::get(cli_tools_api::antigravity_mitm::alias::route::get).put(cli_tools_api::antigravity_mitm::alias::route::put))
        .route("/api/cli-tools/claude-settings", axum::routing::get(cli_tools_api::claude_settings::route::get).post(cli_tools_api::claude_settings::route::post).delete(cli_tools_api::claude_settings::route::delete))
        .route("/api/cli-tools/cline-settings", axum::routing::get(cli_tools_api::cline_settings::route::get).post(cli_tools_api::cline_settings::route::post).delete(cli_tools_api::cline_settings::route::delete))
        .route("/api/cli-tools/codewhale-settings", axum::routing::get(cli_tools_api::codewhale_settings::route::get).post(cli_tools_api::codewhale_settings::route::post).delete(cli_tools_api::codewhale_settings::route::delete))
        .route("/api/cli-tools/codex-profiles", axum::routing::get(cli_tools_api::codex_profiles::route::get).post(cli_tools_api::codex_profiles::route::post).delete(cli_tools_api::codex_profiles::route::delete))
        .route("/api/cli-tools/codex-settings", axum::routing::get(cli_tools_api::codex_settings::route::get).post(cli_tools_api::codex_settings::route::post).delete(cli_tools_api::codex_settings::route::delete))
        .route("/api/cli-tools/copilot-settings", axum::routing::get(cli_tools_api::copilot_settings::route::get).post(cli_tools_api::copilot_settings::route::post).delete(cli_tools_api::copilot_settings::route::delete))
        .route("/api/cli-tools/cowork-mcp-registry", axum::routing::get(cli_tools_api::cowork_mcp_registry::route::get))
        .route("/api/cli-tools/cowork-mcp-tools", axum::routing::post(cli_tools_api::cowork_mcp_tools::route::post))
        .route("/api/cli-tools/cowork-settings", axum::routing::get(cli_tools_api::cowork_settings::route::get).post(cli_tools_api::cowork_settings::route::post).delete(cli_tools_api::cowork_settings::route::delete))
        .route("/api/cli-tools/crush-settings", axum::routing::get(cli_tools_api::crush_settings::route::get).post(cli_tools_api::crush_settings::route::post).delete(cli_tools_api::crush_settings::route::delete))
        .route("/api/cli-tools/deepseek-tui-settings", axum::routing::get(cli_tools_api::deepseek_tui_settings::route::get).post(cli_tools_api::deepseek_tui_settings::route::post).delete(cli_tools_api::deepseek_tui_settings::route::delete))
        .route("/api/cli-tools/devin-settings", axum::routing::get(cli_tools_api::devin_settings::route::get))
        .route("/api/cli-tools/droid-settings", axum::routing::get(cli_tools_api::droid_settings::route::get).post(cli_tools_api::droid_settings::route::post).delete(cli_tools_api::droid_settings::route::delete))
        .route("/api/cli-tools/forge-settings", axum::routing::get(cli_tools_api::forge_settings::route::get).post(cli_tools_api::forge_settings::route::post).delete(cli_tools_api::forge_settings::route::delete))
        .route("/api/cli-tools/grok-build-settings", axum::routing::get(cli_tools_api::grok_build_settings::route::get).post(cli_tools_api::grok_build_settings::route::post).delete(cli_tools_api::grok_build_settings::route::delete))
        .route("/api/cli-tools/hermes-profiles", axum::routing::get(cli_tools_api::hermes_profiles::route::get))
        .route("/api/cli-tools/hermes-settings", axum::routing::get(cli_tools_api::hermes_settings::route::get).post(cli_tools_api::hermes_settings::route::post).delete(cli_tools_api::hermes_settings::route::delete))
        .route("/api/cli-tools/jcode-settings", axum::routing::get(cli_tools_api::jcode_settings::route::get).post(cli_tools_api::jcode_settings::route::post).delete(cli_tools_api::jcode_settings::route::delete))
        .route("/api/cli-tools/kilo-settings", axum::routing::get(cli_tools_api::kilo_settings::route::get).post(cli_tools_api::kilo_settings::route::post).delete(cli_tools_api::kilo_settings::route::delete))
        .route("/api/cli-tools/omp-settings", axum::routing::get(cli_tools_api::omp_settings::route::get).post(cli_tools_api::omp_settings::route::post).delete(cli_tools_api::omp_settings::route::delete))
        .route("/api/cli-tools/openclaw-settings", axum::routing::get(cli_tools_api::openclaw_settings::route::get).post(cli_tools_api::openclaw_settings::route::post).delete(cli_tools_api::openclaw_settings::route::delete))
        .route("/api/cli-tools/opencode-settings", axum::routing::get(cli_tools_api::opencode_settings::route::get).post(cli_tools_api::opencode_settings::route::post).patch(cli_tools_api::opencode_settings::route::patch).delete(cli_tools_api::opencode_settings::route::delete))
        .route("/api/cli-tools/pi-settings", axum::routing::get(cli_tools_api::pi_settings::route::get).post(cli_tools_api::pi_settings::route::post).delete(cli_tools_api::pi_settings::route::delete))
        .route("/api/cli-tools/smelt-settings", axum::routing::get(cli_tools_api::smelt_settings::route::get).post(cli_tools_api::smelt_settings::route::post).delete(cli_tools_api::smelt_settings::route::delete))
        .route("/api/combos", axum::routing::get(combos_api::route::get).post(combos_api::route::post))
        .route("/api/combos/presets", axum::routing::get(combos_api::presets::route::get).post(combos_api::presets::route::post))
        .route("/api/combos/{id}", axum::routing::get(combos_api::id::route::get).put(combos_api::id::route::put).delete(combos_api::id::route::delete))
        .route("/api/headroom/extras", axum::routing::get(headroom_api::extras::route::get).post(headroom_api::extras::route::post).delete(headroom_api::extras::route::delete))
        .route("/api/headroom/proxy/{*path}", axum::routing::get(headroom_api::proxy::route::get).post(headroom_api::proxy::route::post).put(headroom_api::proxy::route::put).patch(headroom_api::proxy::route::patch).delete(headroom_api::proxy::route::delete).head(headroom_api::proxy::route::head).options(headroom_api::proxy::route::options))
        .route("/api/headroom/restart", axum::routing::post(headroom_api::restart::route::post))
        .route("/api/headroom/start", axum::routing::post(headroom_api::start::route::post))
        .route("/api/headroom/status", axum::routing::get(headroom_api::status::route::get))
        .route("/api/headroom/stop", axum::routing::post(headroom_api::stop::route::post))
        .route("/api/health", axum::routing::get(health_api::route::get).options(health_api::route::options))
        .route("/api/init", axum::routing::get(init_api::route::get))
        .route("/api/keys", axum::routing::get(keys_api::route::get).post(keys_api::route::post))
        .route("/api/keys/{id}", axum::routing::get(keys_api::id::route::get).put(keys_api::id::route::put).delete(keys_api::id::route::delete))
        .route("/api/locale", axum::routing::post(locale_api::route::post))
        .route("/api/mcp/{plugin}/message", axum::routing::post(mcp_api::plugin::message::route::post))
        .route("/api/mcp/{plugin}/sse", axum::routing::get(mcp_api::plugin::sse::route::get))
        .route("/api/media-providers/tts/deepgram/voices", axum::routing::get(media_providers_api::tts::deepgram::voices::route::get))
        .route("/api/media-providers/tts/elevenlabs/models", axum::routing::get(media_providers_api::tts::elevenlabs::models::route::get))
        .route("/api/media-providers/tts/elevenlabs/voices", axum::routing::get(media_providers_api::tts::elevenlabs::voices::route::get))
        .route("/api/media-providers/tts/inworld/voices", axum::routing::get(media_providers_api::tts::inworld::voices::route::get))
        .route("/api/media-providers/tts/minimax/voices", axum::routing::get(media_providers_api::tts::minimax::voices::route::get))
        .route("/api/media-providers/tts/voices", axum::routing::get(media_providers_api::tts::voices::route::get))
        .route("/api/models", axum::routing::get(models_api::root::get).put(models_api::root::put))
        .route("/api/models/alias", axum::routing::get(models_api::alias::route::get).put(models_api::alias::route::put).delete(models_api::alias::route::delete))
        .route("/api/models/availability", axum::routing::get(models_api::availability::route::get).post(models_api::availability::route::post))
        .route("/api/models/catalog-sync", axum::routing::get(models_api::catalog_sync::route::get).post(models_api::catalog_sync::route::post))
        .route("/api/models/custom", axum::routing::get(models_api::custom::route::get).post(models_api::custom::route::post).delete(models_api::custom::route::delete))
        .route("/api/models/disabled", axum::routing::get(models_api::disabled::route::get).post(models_api::disabled::route::post).delete(models_api::disabled::route::delete))
        .route("/api/models/test", axum::routing::post(models_api::test::route::post))
        .route("/api/oauth/codex/bulk-import", axum::routing::post(oauth_api::codex::bulk_import::route::post))
        .route("/api/oauth/codex/import-token", axum::routing::post(oauth_api::codex::import_token::route::post))
        .route("/api/oauth/commandcode/auto-import", axum::routing::get(oauth_api::commandcode::auto_import::route::get))
        .route("/api/oauth/cursor/auto-import", axum::routing::get(oauth_api::cursor::auto_import::route::get))
        .route("/api/oauth/cursor/import", axum::routing::get(oauth_api::cursor::import::route::get).post(oauth_api::cursor::import::route::post))
        .route("/api/oauth/gitlab/pat", axum::routing::post(oauth_api::gitlab::pat::route::post))
        .route("/api/oauth/grok-cli/bulk-import", axum::routing::post(oauth_api::grok_cli::bulk_import::route::post))
        .route("/api/oauth/iflow/cookie", axum::routing::post(oauth_api::iflow::cookie::route::post))
        .route("/api/oauth/kiro/api-key", axum::routing::post(oauth_api::kiro::api_key::route::post))
        .route("/api/oauth/kiro/auto-import", axum::routing::get(oauth_api::kiro::auto_import::route::get))
        .route("/api/oauth/kiro/import", axum::routing::post(oauth_api::kiro::import::route::post))
        .route("/api/oauth/kiro/import-cli-proxy", axum::routing::post(oauth_api::kiro::import_cli_proxy::route::post))
        .route("/api/oauth/kiro/social-authorize", axum::routing::get(oauth_api::kiro::social_authorize::route::get))
        .route("/api/oauth/kiro/social-exchange", axum::routing::post(oauth_api::kiro::social_exchange::route::post))
        .route("/api/oauth/xiaomi-mimo/api-key", axum::routing::post(oauth_api::xiaomi_mimo::api_key::route::post))
        .route("/api/oauth/xiaomi-mimo/auto-import", axum::routing::get(oauth_api::xiaomi_mimo::auto_import::route::get))
        .route("/api/oauth/xiaomi-mimo/login/start", axum::routing::post(oauth_api::xiaomi_mimo::login::start::route::post))
        .route("/api/oauth/xiaomi-mimo/login/status", axum::routing::get(oauth_api::xiaomi_mimo::login::status::route::get))
        .route("/api/oauth/zed/auto-import", axum::routing::get(oauth_api::zed::auto_import::route::get))
        .route("/api/oauth/zed/import", axum::routing::post(oauth_api::zed::import::route::post))
        .route("/api/oauth/{provider}/{action}", axum::routing::get(oauth_api::dynamic_provider::dynamic_action::route::get).post(oauth_api::dynamic_provider::dynamic_action::route::post))
        .route("/api/pricing", axum::routing::get(pricing_api::route::get).patch(pricing_api::route::patch).delete(pricing_api::route::delete))
        .merge(pricing_reset_routes)
        .route("/api/provider-nodes", axum::routing::get(provider_nodes_api::root::get).post(provider_nodes_api::root::post))
        .route("/api/provider-nodes/validate", axum::routing::post(provider_nodes_api::validate::route::post))
        .route("/api/provider-nodes/{id}", axum::routing::put(provider_nodes_api::id::route::put).delete(provider_nodes_api::id::route::delete))
        .route("/api/providers", axum::routing::get(providers_api::route::get).post(providers_api::route::post))
        .route("/api/providers/catalog", axum::routing::get(providers_api::catalog::route::get))
        .route("/api/providers/client", axum::routing::get(providers_api::client::route::get))
        .route("/api/providers/kilo/free-models", axum::routing::get(providers_api::kilo::free_models::route::get))
        .route("/api/providers/suggested-models", axum::routing::get(providers_api::suggested_models::route::get))
        .route("/api/providers/test-batch", axum::routing::post(providers_api::test_batch::route::post))
        .route("/api/providers/validate", axum::routing::post(providers_api::validate::route::post))
        .route("/api/providers/web-login", axum::routing::get(providers_api::web_login::route::get).post(providers_api::web_login::route::post).delete(providers_api::web_login::route::delete))
        .route("/api/providers/{id}", axum::routing::get(providers_api::by_id::route::get).put(providers_api::by_id::route::put).delete(providers_api::by_id::route::delete))
        .route("/api/providers/{id}/models", axum::routing::get(providers_api::by_id::models::route::get))
        .route("/api/providers/{id}/overrides", axum::routing::get(providers_api::by_id::overrides::route::get).put(providers_api::by_id::overrides::route::put))
        .route("/api/providers/{id}/test", axum::routing::post(providers_api::by_id::test::route::post))
        .route("/api/providers/{id}/test-models", axum::routing::post(providers_api::by_id::test_models::route::post))
        .route("/api/proxy-pools", axum::routing::get(proxy_pools_api::root::get).post(proxy_pools_api::root::post))
        .route("/api/proxy-pools/cloudflare-deploy", axum::routing::post(proxy_pools_api::cloudflare_deploy::route::post))
        .route("/api/proxy-pools/deno-deploy", axum::routing::post(proxy_pools_api::deno_deploy::route::post))
        .route("/api/proxy-pools/netlify-deploy", axum::routing::post(proxy_pools_api::netlify_deploy::route::post))
        .route("/api/proxy-pools/vercel-deploy", axum::routing::post(proxy_pools_api::vercel_deploy::route::post))
        .route("/api/proxy-pools/{id}", axum::routing::get(proxy_pools_api::id::route::get).put(proxy_pools_api::id::route::put).delete(proxy_pools_api::id::route::delete))
        .route("/api/proxy-pools/{id}/test", axum::routing::post(proxy_pools_api::id_test::route::post))
        .route("/api/pxpipe/health", axum::routing::get(pxpipe_api::health::route::get).post(pxpipe_api::health::route::post))
        .route("/api/pxpipe/install", axum::routing::post(pxpipe_api::install::route::post))
        .route("/api/pxpipe/logs", axum::routing::get(pxpipe_api::logs::route::get))
        .route("/api/pxpipe/restart", axum::routing::post(pxpipe_api::restart::route::post))
        .route("/api/pxpipe/start", axum::routing::post(pxpipe_api::start::route::post))
        .route("/api/pxpipe/stats", axum::routing::get(pxpipe_api::stats::route::get))
        .route("/api/pxpipe/status", axum::routing::get(pxpipe_api::status::route::get))
        .route("/api/pxpipe/stop", axum::routing::post(pxpipe_api::stop::route::post))
        .route("/api/settings", axum::routing::get(settings_api::route::get).patch(settings_api::route::patch))
        .route("/api/settings/database", axum::routing::get(settings_api::database::route::get).post(settings_api::database::route::post))
        .route("/api/settings/proxy-test", axum::routing::post(settings_api::proxy_test::route::post))
        .route("/api/settings/require-login", axum::routing::get(settings_api::require_login::route::get))
        .route("/api/shutdown", axum::routing::post(shutdown_api::route::post))
        .route("/api/tags", axum::routing::get(tags_api::route::get).options(tags_api::route::options))
        .route("/api/translator/console-logs", axum::routing::get(translator_api::console_logs::route::get).delete(translator_api::console_logs::route::delete))
        .route("/api/translator/console-logs/stream", axum::routing::get(translator_api::console_logs::stream::route::get))
        .route("/api/translator/load", axum::routing::get(translator_api::load::route::get))
        .route("/api/translator/save", axum::routing::post(translator_api::save::route::post))
        .route("/api/translator/send", axum::routing::post(translator_api::send::route::post))
        .route("/api/translator/translate", axum::routing::post(translator_api::translate::route::post))
        .route("/api/tunnel/disable", axum::routing::post(tunnel_api::disable::route::post))
        .route("/api/tunnel/enable", axum::routing::post(tunnel_api::enable::route::post))
        .route("/api/tunnel/status", axum::routing::get(tunnel_api::status::route::get))
        .route("/api/tunnel/tailscale-check", axum::routing::get(tunnel_api::tailscale_check::route::get))
        .route("/api/tunnel/tailscale-disable", axum::routing::post(tunnel_api::tailscale_disable::route::post))
        .route("/api/tunnel/tailscale-enable", axum::routing::post(tunnel_api::tailscale_enable::route::post))
        .route("/api/tunnel/tailscale-install", axum::routing::post(tunnel_api::tailscale_install::route::post))
        .route("/api/usage/chart", axum::routing::get(usage_api::chart::route::get))
        .route("/api/usage/history", axum::routing::get(usage_api::history::route::get))
        .route("/api/usage/logs", axum::routing::get(usage_api::logs::route::get))
        .route("/api/usage/providers", axum::routing::get(usage_api::providers::route::get))
        .route("/api/usage/request-details", axum::routing::get(usage_api::request_details::route::get))
        .route("/api/usage/request-logs", axum::routing::get(usage_api::request_logs::route::get))
        .route("/api/usage/stats", axum::routing::get(usage_api::stats::route::get))
        .route("/api/usage/stream", axum::routing::get(usage_api::stream::route::get))
        .route("/api/usage/{connectionId}", axum::routing::get(usage_api::connection_id::route::get))
        .route("/api/usage/{connectionId}/claude-reset", axum::routing::post(usage_api::connection_id::claude_reset::route::post))
        .route("/api/usage/{connectionId}/codex-reset-credits", axum::routing::get(usage_api::connection_id::codex_reset_credits::route::get).post(usage_api::connection_id::codex_reset_credits::route::post))
        .route("/api/version", axum::routing::get(version_api::route::get))
        .route("/api/version/shutdown", axum::routing::post(version_api::shutdown::route::post))
        .route("/api/version/update", axum::routing::post(version_api::update::route::post))
        .merge(gateway_routes(Router::new(), ""))
        .merge(gateway_routes(Router::new(), "/api"))
        // Parity rewrites next.config.mjs: `/v1/v1/:path*` → `/api/v1/:path*`
        // (#1529/#1572) — Claude Code menempelkan `/v1/messages` ke
        // ANTHROPIC_BASE_URL yang justru sudah berakhiran `/v1`.
        .merge(gateway_v1_routes(Router::new(), "/v1"))
        // Parity rewrites bare: `/responses`, `/systemone`, `/codex/:path*`.
        .route("/responses", axum::routing::post(v1_api::responses::route::post).options(v1_api::responses::route::options))
        .route("/systemone", axum::routing::post(v1_api::systemone::route::post).options(v1_api::systemone::route::options))
        .route("/codex/{*path}", axum::routing::post(v1_api::responses::route::post).options(v1_api::responses::route::options))
        .route("/api", any(|| async {
            (
                StatusCode::NOT_FOUND,
                Json(json!({ "error": "not_found", "message": "No such API route: /api" })),
            )
        }))
        .route("/api/{*path}", any(api_not_found))
        // CORS defaults to loopback origins only; override with CORS_ALLOWED_ORIGINS.
        // Layer order (outermost = last): cache → compression → stamp peer →
        // trace → CORS → guard. Guard sits innermost so CORS preflight and
        // tracing still run before auth.
        .layer(middleware::from_fn_with_state(state.clone(), dashboard_guard_gate))
        // Frontend di-merge SETELAH guard: guard sengaja hanya menjaga /api,
        // /v1, dan route lain; kalau static ikut guard, `/` → /dashboard dan
        // /dashboard/* → /login (menu SPA tidak akan pernah tampil). Aset
        // statis tidak sensitif — auth tetap di API. Merge di sini (sebelum
        // CORS/trace/stamp/compression/cache) agar middleware itu ikut
        // meng-cover aset embedded.
        .merge(frontend)
        .layer(build_cors_layer())
        .layer(TraceLayer::new_for_http())
        .layer(middleware::from_fn(stamp_peer_headers))
        // ponytail: gzip/br/deflate respons API JSON & aset statis; DefaultPredicate tower-http tetap melewatkan SSE text/event-stream dan gambar.
        .layer(tower_http::compression::CompressionLayer::new())
        .layer(middleware::from_fn(static_cache_headers))
        .with_state(state)
}

#[cfg(test)]
mod gateway_alias_tests {
    use super::*;
    use crate::{AppConfig, AppState};
    use axum::body::Body;
    use tower::ServiceExt;

    fn test_app() -> Router {
        let db = sqlx::sqlite::SqlitePoolOptions::new()
            .max_connections(1)
            .connect_lazy("sqlite::memory:")
            .expect("in-memory pool");
        super::router(AppState {
            db,
            config: AppConfig {
                port: 0,
                data_dir: std::env::temp_dir().join("9router-rs-test"),
            },
        })
    }

    async fn body_of(path: &str) -> (StatusCode, String) {
        let res = test_app()
            .oneshot(
                Request::builder()
                    .uri(path)
                    .method("POST")
                    .header("content-type", "application/json")
                    .extension(axum::extract::ConnectInfo(
                        std::net::SocketAddr::from(([127, 0, 0, 1], 0)),
                    ))
                    .body(Body::from("{}"))
                    .unwrap(),
            )
            .await
            .unwrap();
        let status = res.status();
        let bytes = axum::body::to_bytes(res.into_body(), 64 * 1024).await.unwrap();
        (status, String::from_utf8_lossy(&bytes).to_string())
    }

    /// `/api/v1…` harus jatuh ke catchall gateway (501 not_implemented),
    /// bukan fallback dashboard API (`404 not_found`).
    #[tokio::test]
    async fn api_v1_aliases_reach_gateway_catchall() {
        let (v1_status, v1_body) = body_of("/v1/__unknown").await;
        let (alias_status, alias_body) = body_of("/api/v1/__unknown").await;

        assert!(v1_body.contains("gateway"), "catchall /v1: {v1_body}");
        assert_eq!(alias_status, v1_status, "/api/v1 alias harus sama dengan /v1");
        assert!(alias_body.contains("gateway"), "/api/v1 alias: {alias_body}");
        // /v1beta: tidak ada catchall (sama dengan asal); yang penting route
        // /v1beta/models/{*path} yang sama tersedia via alias /api/v1beta.
        let (plain_beta_status, _) = body_of("/v1beta/models/__alias_probe").await;
        let (beta_status, _) = body_of("/api/v1beta/models/__alias_probe").await;
        assert_eq!(beta_status, plain_beta_status, "/api/v1beta alias harus sama dengan /v1beta");

        // Dashboard API biasa tidak boleh tertangkap catchall gateway (guard 401/404).
        let (_, plain_body) = body_of("/api/__unknown").await;
        assert!(!plain_body.contains("gateway"), "fallback /api: {plain_body}");
        let (_, similar_body) = body_of("/api/v1betaX/__unknown").await;
        assert!(!similar_body.contains("gateway"), "/api/v1betaX bukan gateway: {similar_body}");
    }

    /// Parity rewrite `/v1/v1/:path*` → `/api/v1/:path*`: Claude Code dengan
    /// `ANTHROPIC_BASE_URL` berakhiran `/v1` mengirim `/v1/v1/messages`; harus
    /// sampai ke handler, bukan catchall 501.
    #[tokio::test]
    async fn doubled_v1_prefix_reaches_handler() {
        let (status, body) = body_of("/v1/v1/messages").await;
        assert!(!body.contains("not_implemented"), "/v1/v1/messages: {body}");
        assert_eq!(status, body_of("/v1/messages").await.0);

        let (count_status, count_body) = body_of("/v1/v1/messages/count_tokens").await;
        assert!(!count_body.contains("not_implemented"), "count_tokens: {count_body}");
        assert_eq!(count_status, body_of("/v1/messages/count_tokens").await.0);
    }

    /// Parity rewrites bare `/responses`, `/systemone`, `/codex/:path*`.
    #[tokio::test]
    async fn bare_alias_paths_reach_handler() {
        for path in ["/responses", "/systemone", "/codex/v1/responses"] {
            let (status, body) = body_of(path).await;
            assert!(!body.contains("not_implemented"), "{path}: {body}");
            assert_eq!(status, body_of("/v1/responses").await.0, "{path}");
        }
    }

    #[test]
    fn cors_defaults_to_loopback_and_honors_allowlist() {
        assert!(cors_origin_allowed("http://localhost:5173", None));
        assert!(cors_origin_allowed("http://127.0.0.1:20228", None));
        assert!(cors_origin_allowed("http://[::1]:20228", None));
        assert!(cors_origin_allowed("https://localhost:20228", None));
        assert!(!cors_origin_allowed("https://evil.example", None));
        assert!(!cors_origin_allowed("javascript:alert(1)", None));
        assert!(!cors_origin_allowed("", None));

        let allow = parse_cors_allowed_origins(Some("https://dash.example.com/, http://10.0.0.5:3000"));
        assert!(cors_origin_allowed("https://dash.example.com", allow.as_deref()));
        assert!(cors_origin_allowed("HTTP://10.0.0.5:3000/", allow.as_deref()));
        assert!(!cors_origin_allowed("http://localhost:5173", allow.as_deref()));

        let star = parse_cors_allowed_origins(Some("*"));
        assert!(cors_origin_allowed("https://any.example", star.as_deref()));
    }
}
