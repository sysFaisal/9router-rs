//! Frontend statis (`vue-dist/`) di-embed ke binary lewat `rust-embed`.
//!
//! `serve_asset` menggantikan `tower_http::services::ServeDir`: satu binary
//! mandiri tanpa folder dist di disk. Servis tetap menghormati varian
//! precompressed hasil plugin Vite (`precompress-assets` di vite.config.js):
//! `.br` dipilih sebelum `.gz` sesuai `Accept-Encoding`, plus `Vary`.
//!
//! ponytail: rust-embed (bukan include_dir!) karena build debug otomatis
//! membaca folder dari disk (hot reload), release menanam bytes.

use axum::{
    extract::State,
    http::{header, HeaderMap, HeaderValue, StatusCode, Uri},
    response::{IntoResponse, Response},
    Json,
};
use rust_embed::RustEmbed;
use serde_json::json;

use crate::AppState;

#[derive(RustEmbed)]
#[folder = "vue-dist/"]
pub struct FrontendAssets;

/// Apakah build frontend ikut ter-embed (dipakai proxy.rs memilih router).
pub fn has_index() -> bool {
    FrontendAssets::get("index.html").is_some()
}

fn content_type(path: &str) -> HeaderValue {
    let ext = path.rsplit('.').next().unwrap_or("").to_ascii_lowercase();
    let mime = match ext.as_str() {
        "html" | "htm" => "text/html; charset=utf-8",
        "js" | "mjs" => "text/javascript; charset=utf-8",
        "css" => "text/css; charset=utf-8",
        "svg" => "image/svg+xml",
        "woff2" => "font/woff2",
        "woff" => "font/woff",
        "ttf" => "font/ttf",
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "webp" => "image/webp",
        "gif" => "image/gif",
        "json" | "map" => "application/json; charset=utf-8",
        "webmanifest" => "application/manifest+json",
        "ico" => "image/x-icon",
        "txt" => "text/plain; charset=utf-8",
        "wasm" => "application/wasm",
        _ => "application/octet-stream",
    };
    HeaderValue::from_static(mime)
}

/// Token `Accept-Encoding` yang q-nya bukan 0.
fn accepts(accept: &str, encoding: &str) -> bool {
    accept.split(',').any(|part| {
        let mut it = part.split(';');
        let name = it.next().unwrap_or("").trim();
        if !name.eq_ignore_ascii_case(encoding) {
            return false;
        }
        !it.any(|p| {
            let p = p.trim();
            p.strip_prefix("q=")
                .or_else(|| p.strip_prefix("Q="))
                .map(|q| q.trim().parse::<f32>().map(|v| v == 0.0).unwrap_or(false))
                .unwrap_or(false)
        })
    })
}

fn respond(path: &str, data: Vec<u8>, encoding: Option<&'static str>, no_cache: bool) -> Response {
    let mut res = Response::new(axum::body::Body::from(data));
    let h = res.headers_mut();
    h.insert(header::CONTENT_TYPE, content_type(path));
    h.insert(header::VARY, HeaderValue::from_static("Accept-Encoding"));
    if let Some(enc) = encoding {
        h.insert(
            header::CONTENT_ENCODING,
            HeaderValue::from_static(match enc {
                "br" => "br",
                _ => "gzip",
            }),
        );
    }
    if no_cache {
        h.insert(
            header::CACHE_CONTROL,
            HeaderValue::from_static("no-cache"),
        );
    }
    res
}

fn not_found(path: &str) -> Response {
    (
        StatusCode::NOT_FOUND,
        Json(json!({ "error": "not_found", "message": format!("No such asset: /{path}") })),
    )
        .into_response()
}

fn serve_embedded(rel: &str, accept: &str, no_cache: bool) -> Option<Response> {
    // Precompressed: `.br` didahulukan, lalu `.gz` (sama seperti ServeDir).
    let mut key = rel.to_string();
    let mut encoding: Option<&'static str> = None;
    if accepts(accept, "br") {
        if FrontendAssets::get(&format!("{rel}.br")).is_some() {
            key = format!("{rel}.br");
            encoding = Some("br");
        }
    }
    if encoding.is_none() && accepts(accept, "gzip") {
        if FrontendAssets::get(&format!("{rel}.gz")).is_some() {
            key = format!("{rel}.gz");
            encoding = Some("gzip");
        }
    }
    let asset = FrontendAssets::get(&key)?;
    Some(respond(rel, asset.data.into_owned(), encoding, no_cache))
}

/// Fallback catch-all router frontend.
///
/// - path ada → serve (precompressed sesuai `Accept-Encoding`, `Vary` selalu).
/// - path tanpa ekstensi tidak ada (`/dashboard/providers`) → SPA fallback
///   `index.html` + `Cache-Control: no-cache`.
/// - path ber-ekstensi tidak ada (`/assets/x.js`, `/favicon.svg`) → 404 JSON,
///   bukan index.html (parity perilaku sebelumnya agar aset hilang tidak
///   menyamar sebagai HTML 200).
pub async fn serve_asset(
    State(_state): State<AppState>,
    uri: Uri,
    headers: HeaderMap,
) -> Response {
    let rel = uri.path().trim_start_matches('/');
    let rel = if rel.is_empty() { "index.html" } else { rel };
    // rust-embed sudah menolak key yang tidak ada; tolak traversal eksplisit.
    if rel.split('/').any(|seg| seg == "..") {
        return not_found(rel);
    }
    let accept = headers
        .get(header::ACCEPT_ENCODING)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("");

    if let Some(res) = serve_embedded(rel, accept, rel == "index.html") {
        return res;
    }

    let last = rel.rsplit('/').next().unwrap_or(rel);
    // `/assets/*` tanpa ekstensi tetap 404 (bukan SPA), sesuai kontrak aset.
    if !last.contains('.') && !rel.starts_with("assets/") {
        if let Some(res) = serve_embedded("index.html", accept, true) {
            return res;
        }
    }
    not_found(rel)
}
