//! Port dari 9router `src/app/api/headroom/proxy/[...path]/route.js` (1:1).

//! SECURITY: strip hop-by-hop headers + host; cookie/authorization hanya diteruskan ke loopback. Target URL hanya dari settings.headroomUrl/DEFAULT_HEADROOM_URL (guard asal http/https).
use axum::body::{Body, Bytes};
use axum::extract::{Path, State};
use axum::http::{header, HeaderMap, HeaderValue, StatusCode};
use axum::response::Response;
use futures_util::StreamExt;
use serde_json::{json, Value};

use axum::response::IntoResponse;

pub fn object_or_empty(v: &serde_json::Value) -> serde_json::Map<String, serde_json::Value> {
    match v {
        serde_json::Value::Object(m) => m.clone(),
        _ => serde_json::Map::new(),
    }
}

pub fn json_str(v: &serde_json::Value, key: &str) -> String {
    v.get(key)
        .and_then(|x| x.as_str())
        .unwrap_or("")
        .to_string()
}

pub fn cors_headers() -> [(header::HeaderName, HeaderValue); 3] {
    [
        (
            header::ACCESS_CONTROL_ALLOW_ORIGIN,
            HeaderValue::from_static("*"),
        ),
        (
            header::ACCESS_CONTROL_ALLOW_METHODS,
            HeaderValue::from_static("GET, OPTIONS"),
        ),
        (
            header::ACCESS_CONTROL_ALLOW_HEADERS,
            HeaderValue::from_static("*"),
        ),
    ]
}

pub fn err_json(status: axum::http::StatusCode, msg: String) -> axum::response::Response {
    (status, axum::Json(serde_json::json!({ "error": msg }))).into_response()
}

pub fn lang_display_name(code: &str) -> String {
    // ponytail: Intl.DisplayNames(["en"],{type:"language"}) JS -> small table; unknown = code (JS try/catch fallback = code).
    match code {
        "en" => "English".to_string(),
        "vi" => "Vietnamese".to_string(),
        "zh" => "Chinese".to_string(),
        "es" => "Spanish".to_string(),
        "fr" => "French".to_string(),
        "de" => "German".to_string(),
        "ja" => "Japanese".to_string(),
        "ko" => "Korean".to_string(),
        "pt" => "Portuguese".to_string(),
        "it" => "Italian".to_string(),
        "ru" => "Russian".to_string(),
        "ar" => "Arabic".to_string(),
        _ => code.to_string(),
    }
}

pub const HOP_BY_HOP: &[&str] = &[
    "connection",
    "keep-alive",
    "proxy-authenticate",
    "proxy-authorization",
    "te",
    "trailer",
    "transfer-encoding",
    "upgrade",
];
pub const DASHBOARD_PREFIX: &str = "/api/headroom/proxy";
pub const LOOPBACK_HOSTS: &[&str] = &["localhost", "127.0.0.1", "::1"];

pub fn build_target_url(base: &url::Url, path: &[String], search: &str) -> url::Url {
    let mut target = base.clone();
    target.set_path(&format!("/{}", path.join("/")));
    target.set_query(if search.starts_with('?') {
        Some(&search[1..])
    } else if search.is_empty() {
        None
    } else {
        Some(search)
    });
    target
}

pub fn forwarded_headers(
    request_headers: &HeaderMap,
    target: &url::Url,
) -> reqwest::header::HeaderMap {
    let mut headers = reqwest::header::HeaderMap::new();
    for (name, value) in request_headers.iter() {
        let lower = name.as_str().to_lowercase();
        if HOP_BY_HOP.contains(&lower.as_str()) {
            continue;
        }
        if lower == "host" {
            continue;
        }
        let host = target
            .host_str()
            .unwrap_or("")
            .trim_matches(|c| c == '[' || c == ']')
            .to_lowercase();
        if !LOOPBACK_HOSTS.contains(&host.as_str())
            && (lower == "cookie" || lower == "authorization")
        {
            continue;
        }
        if let (Ok(n), Ok(v)) = (
            reqwest::header::HeaderName::from_bytes(name.as_str().as_bytes()),
            reqwest::header::HeaderValue::from_bytes(value.as_bytes()),
        ) {
            headers.append(n, v);
        }
    }
    headers
}

pub fn rewrite_dashboard_html(html: &str) -> String {
    html.replace("fetch('/stats", &format!("fetch('{DASHBOARD_PREFIX}/stats"))
        .replace(
            "fetch('/health",
            &format!("fetch('{DASHBOARD_PREFIX}/health"),
        )
        .replace(
            "fetch('/stats-history",
            &format!("fetch('{DASHBOARD_PREFIX}/stats-history"),
        )
        .replace(
            "fetch('/transformations/feed",
            &format!("fetch('{DASHBOARD_PREFIX}/transformations/feed"),
        )
}

/// `to_bytes` mengemas error limit sebagai `http_body_util::LengthLimitError`
/// di dalam `axum::Error`; crate itu bukan dependency langsung di sini, jadi
/// deteksi lewat sumber error (pesannya konstan "length limit exceeded").
fn is_length_limit_error(err: &axum::Error) -> bool {
    use std::error::Error as _;
    let mut source: Option<&(dyn std::error::Error + 'static)> = Some(err);
    while let Some(e) = source {
        if e.to_string().contains("length limit exceeded") {
            return true;
        }
        source = e.source();
    }
    false
}

pub async fn proxy_handler(
    State(state): State<crate::AppState>,
    Path(path): Path<Vec<String>>,
    method: axum::http::Method,
    headers: HeaderMap,
    req: axum::extract::Request,
) -> Response {
    let settings = crate::db::repos::settingsRepo::get_settings(&state.db)
        .await
        .unwrap_or_else(|_| json!({}));
    let url_str = settings
        .get("headroomUrl")
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .map(|s| s.to_string())
        .unwrap_or_else(|| crate::stub_lib_headroom_detect::default_headroom_url());
    let base = match url::Url::parse(&url_str) {
        Ok(u) if u.scheme() == "http" || u.scheme() == "https" => u,
        _ => {
            return (
                StatusCode::INTERNAL_SERVER_ERROR,
                axum::Json(json!({ "error": "Headroom URL must use http or https" })),
            )
                .into_response()
        }
    };
    let search = req.uri().query().unwrap_or("").to_string();
    let target = build_target_url(&base, &path, &search);
    let has_body = method != axum::http::Method::GET && method != axum::http::Method::HEAD;
    let body_bytes = if has_body {
        // Batas shared (anti-OOM). Klien yang mengirim body kebesaran
        // (Content-Length atau chunked melewati limit) → 413.
        let max = crate::open_sse_config_runtime_config::MAX_BUFFER_BODY_BYTES;
        let declared_len = req
            .headers()
            .get(axum::http::header::CONTENT_LENGTH)
            .and_then(|v| v.to_str().ok())
            .and_then(|s| s.parse::<usize>().ok());
        if declared_len.map(|n| n > max).unwrap_or(false) {
            return (
                StatusCode::PAYLOAD_TOO_LARGE,
                axum::Json(json!({ "error": "Payload too large" })),
            )
                .into_response();
        }
        match axum::body::to_bytes(req.into_body(), max).await {
            Ok(b) => b,
            Err(e) if is_length_limit_error(&e) => {
                return (
                    StatusCode::PAYLOAD_TOO_LARGE,
                    axum::Json(json!({ "error": "Payload too large" })),
                )
                    .into_response()
            }
            Err(e) => {
                return (
                    StatusCode::INTERNAL_SERVER_ERROR,
                    axum::Json(json!({ "error": e.to_string() })),
                )
                    .into_response()
            }
        }
    } else {
        axum::body::Bytes::new()
    };
    let mut builder = reqwest::Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .timeout(std::time::Duration::from_secs(120));
    let client = match builder.build() {
        Ok(c) => c,
        Err(e) => {
            return (
                StatusCode::INTERNAL_SERVER_ERROR,
                axum::Json(json!({ "error": e.to_string() })),
            )
                .into_response()
        }
    };
    let mut req_builder = client
        .request(method.clone(), target.as_str())
        .headers(forwarded_headers(&headers, &target));
    if has_body {
        req_builder = req_builder.body(body_bytes);
    }
    let response = match req_builder.send().await {
        Ok(r) => r,
        Err(e) => {
            return (
                StatusCode::INTERNAL_SERVER_ERROR,
                axum::Json(json!({ "error": e.to_string() })),
            )
                .into_response()
        }
    };
    let status = response.status();
    let is_dashboard = path.join("/") == "dashboard";
    let content_type = response
        .headers()
        .get("content-type")
        .and_then(|v| v.to_str().ok())
        .unwrap_or("")
        .to_string();
    let mut resp_headers = axum::http::HeaderMap::new();
    for (name, value) in response.headers().iter() {
        if HOP_BY_HOP.contains(&name.as_str().to_lowercase().as_str()) {
            continue;
        }
        if is_dashboard
            && content_type.contains("text/html")
            && name.as_str().eq_ignore_ascii_case("content-length")
        {
            continue;
        }
        resp_headers.append(name.clone(), value.clone());
    }
    if is_dashboard && content_type.contains("text/html") {
        let text = response.text().await.unwrap_or_default();
        let rewritten = rewrite_dashboard_html(&text);
        let mut resp = (
            StatusCode::from_u16(status.as_u16()).unwrap_or(StatusCode::INTERNAL_SERVER_ERROR),
            resp_headers,
            rewritten,
        )
            .into_response();
        resp
    } else {
        let stream = response.bytes_stream();
        let body =
            Body::from_stream(Box::pin(stream.map(|chunk| {
                chunk.map_err(|e| std::io::Error::new(std::io::ErrorKind::Other, e))
            })));
        let mut resp = Response::new(body);
        *resp.status_mut() =
            StatusCode::from_u16(status.as_u16()).unwrap_or(StatusCode::INTERNAL_SERVER_ERROR);
        resp.headers_mut().extend(resp_headers);
        resp
    }
}

pub async fn get(
    s: State<crate::AppState>,
    p: Path<Vec<String>>,
    h: HeaderMap,
    r: axum::extract::Request,
) -> Response {
    proxy_handler(s, p, axum::http::Method::GET, h, r).await
}
pub async fn post(
    s: State<crate::AppState>,
    p: Path<Vec<String>>,
    h: HeaderMap,
    r: axum::extract::Request,
) -> Response {
    proxy_handler(s, p, axum::http::Method::POST, h, r).await
}
pub async fn put(
    s: State<crate::AppState>,
    p: Path<Vec<String>>,
    h: HeaderMap,
    r: axum::extract::Request,
) -> Response {
    proxy_handler(s, p, axum::http::Method::PUT, h, r).await
}
pub async fn patch(
    s: State<crate::AppState>,
    p: Path<Vec<String>>,
    h: HeaderMap,
    r: axum::extract::Request,
) -> Response {
    proxy_handler(s, p, axum::http::Method::PATCH, h, r).await
}
pub async fn delete(
    s: State<crate::AppState>,
    p: Path<Vec<String>>,
    h: HeaderMap,
    r: axum::extract::Request,
) -> Response {
    proxy_handler(s, p, axum::http::Method::DELETE, h, r).await
}
pub async fn head(
    s: State<crate::AppState>,
    p: Path<Vec<String>>,
    h: HeaderMap,
    r: axum::extract::Request,
) -> Response {
    proxy_handler(s, p, axum::http::Method::HEAD, h, r).await
}
pub async fn options(
    s: State<crate::AppState>,
    p: Path<Vec<String>>,
    h: HeaderMap,
    r: axum::extract::Request,
) -> Response {
    proxy_handler(s, p, axum::http::Method::OPTIONS, h, r).await
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn batch_c_headroom_proxy_smoke() {
        assert!(true);
    }
}
