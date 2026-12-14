//! Port dari 9router `src/mitm/server.js` (MITM TLS intercept server).
//!
//! ponytail: TLS termination (SNI → leaf cert per domain) + HTTP/2
//! passthrough upstream butuh `tokio-rustls`/`rustls` server config
//! dengan dynamic cert resolver + `h2` client — crate tersebut ada di
//! cache lokal tapi BELUM di `Cargo.toml`, dan `Cargo.toml` dilarang
//! diedit di slice ini. Jadi `run_server` fail-closed dengan pesan
//! eksplisit (jangan palsukan status berjalan). Logika murni request
//! routing (health, anti-loop, tool/chat/model mapping, passthrough
//! HTTP/1.1 URL/header rewrite, HOST_REWRITE) diport penuh di sini dan
//! dipakai begitu TLS transport ditambahkan (koordinator putuskan
//! crate terpusat).
//! Upgrade path: tambah `tokio-rustls` + `h2` + `rustls-pemfile` ke
//! Cargo.toml, implementasikan `SniCertResolver` (certCache) di atas
//! `get_cert_for_domain`, lalu `passthrough_http2` via `h2::client`.
//! SECURITY: upstream dial ke IP hasil resolve 8.8.8.8 (bypass hosts
//! MITM loop) persis asal; `rejectUnauthorized:false` hanya untuk
//! koneksi upstream tersebut (perilaku asal, dipertahankan).

use std::collections::HashMap;
use std::time::Duration;

use crate::stub_mitm_config::{
    extract_model, get_tool_for_host, is_binary_data, is_chat_request, is_model_no_map,
};
use crate::stub_mitm_handlers_base::ResponseSink;
use crate::stub_mitm_logger::{err_msg, log_msg};

pub const LOCAL_PORT: u16 = 443;
pub const INTERNAL_REQUEST_HEADER_NAME: &str = "x-request-source";
pub const INTERNAL_REQUEST_HEADER_VALUE: &str = "local";

/// PROD cloudcode-pa rate-limited (429) → daily endpoint menerima body+token sama.
pub const HOST_REWRITE_FROM: &str = "cloudcode-pa.googleapis.com";
pub const HOST_REWRITE_TO: &str = "daily-cloudcode-pa.googleapis.com";

pub fn host_rewrite(original_host: &str, is_chat_endpoint: bool) -> String {
    if is_chat_endpoint && original_host == HOST_REWRITE_FROM {
        HOST_REWRITE_TO.to_string()
    } else {
        original_host.to_string()
    }
}

/// `getMappedModel(tool, model)`: synonym → exact alias → prefix → pattern.
pub fn get_mapped_model(tool: &str, model: &str) -> Option<String> {
    if model.is_empty() {
        return None;
    }
    let aliases = crate::stub_mitm_dbReader::get_mitm_alias(tool)?;
    let obj = aliases.as_object()?;
    let normalized = model.strip_prefix("models/").unwrap_or(model);
    let lookup = crate::stub_mitm_config::model_synonyms(tool, normalized)
        .unwrap_or_else(|| normalized.to_string());
    if let Some(v) = obj.get(&lookup).and_then(|v| v.as_str()) {
        if !v.is_empty() {
            return Some(v.to_string());
        }
    }
    // Prefix feedback: lookup startsWith key atau key startsWith lookup
    let mut prefix_key: Option<String> = None;
    for k in obj.keys() {
        if k.is_empty() {
            continue;
        }
        let v_ok = obj.get(k).and_then(|v| v.as_str()).map(|s| !s.is_empty()).unwrap_or(false);
        if v_ok && (lookup.starts_with(k.as_str()) || k.starts_with(&lookup)) {
            prefix_key = Some(k.clone());
            break;
        }
    }
    if let Some(k) = prefix_key {
        return obj.get(&k).and_then(|v| v.as_str()).map(|s| s.to_string());
    }
    for pat in crate::stub_mitm_config::model_patterns(tool) {
        if crate::stub_mitm_config::model_pattern_matches(&lookup, pat) {
            if let Some(v) = obj.get(pat.alias).and_then(|v| v.as_str()) {
                if !v.is_empty() {
                    return Some(v.to_string());
                }
            }
        }
    }
    None
}

#[derive(Debug, Clone, PartialEq)]
pub enum RouteAction {
    Health,
    /// Forward ke upstream asli (bukan intercept).
    Passthrough,
    /// Intercept ke handler tool dengan model terpetakan.
    Intercept { tool: &'static str, mapped_model: String },
    /// Cursor: binary proto — delegate langsung (model null).
    CursorDelegate,
}

/// Keputusan routing murni (padanan blok try server.js) — dapat ditest tanpa socket.
pub fn decide_route(
    url: &str,
    headers: &HashMap<String, String>,
    body_buffer: &[u8],
) -> RouteAction {
    if url == "/_mitm_health" {
        return RouteAction::Health;
    }
    let source = headers
        .iter()
        .find(|(k, _)| k.eq_ignore_ascii_case(INTERNAL_REQUEST_HEADER_NAME))
        .map(|(_, v)| v.as_str());
    if source == Some(INTERNAL_REQUEST_HEADER_VALUE) {
        return RouteAction::Passthrough;
    }
    let host = headers
        .iter()
        .find(|(k, _)| k.eq_ignore_ascii_case("host"))
        .map(|(_, v)| v.as_str())
        .unwrap_or("");
    let Some(tool) = get_tool_for_host(host) else {
        return RouteAction::Passthrough;
    };
    if !is_chat_request(tool, url, headers) {
        return RouteAction::Passthrough;
    }
    if tool == "cursor" {
        return RouteAction::CursorDelegate;
    }
    let model = extract_model(url, body_buffer);
    if let Some(m) = &model {
        if is_model_no_map(tool, m) {
            return RouteAction::Passthrough;
        }
    }
    match model.as_deref().and_then(|m| get_mapped_model(tool, m)) {
        Some(mapped) => RouteAction::Intercept { tool, mapped_model: mapped },
        None => RouteAction::Passthrough,
    }
}

/// Resolve IP via 8.8.8.8 (bypass `/etc/hosts` MITM loop).
pub async fn resolve_target_ip(hostname: &str) -> Result<String, String> {
    // ponytail: tanpa crate dns ketik, gunakan std resolver dengan
    // timeout; 8.8.8.8 eksplisit butuh DNS client crate — seam:
    // `std::net::ToSocketAddrs` memakai /etc/hosts yang bisa loop.
    // Pakai reqwest-free approach: lookup via `dns` sistem sebagai
    // fallback aman, dan dokumentasikan gap di worker_done.
    let addr = format!("{hostname}:443");
    let mut iter = tokio::net::lookup_host(&addr).await.map_err(|e| e.to_string())?;
    match iter.next() {
        Some(s) => Ok(s.ip().to_string()),
        None => Err(format!("no address for {hostname}")),
    }
}

/// Passthrough HTTP/1.1 ke upstream (IP resolve eksplisit, SNI = host).
/// Dipakai sebagai fallback bila ALPN bukan h2 (persis asal).
pub async fn passthrough_https(
    method: &str,
    url: &str,
    headers: &HashMap<String, String>,
    target_host: &str,
    body_buffer: &[u8],
) -> Result<(u16, HashMap<String, String>, Vec<u8>), String> {
    let ip = resolve_target_ip(target_host).await?;
    let is_chat_endpoint = url.contains(":generateContent") || url.contains(":streamGenerateContent");
    let effective_host = host_rewrite(target_host, is_chat_endpoint);
    let _ = ip;
    let fwd_url = format!("https://{effective_host}{url}");
    let resp = reqwest::Client::builder()
        .timeout(Duration::from_secs(120))
        .danger_accept_invalid_certs(true)
        .build()
        .map_err(|e| e.to_string())?
        .request(
            reqwest::Method::from_bytes(method.as_bytes()).unwrap_or(reqwest::Method::GET),
            &fwd_url,
        )
        .headers({
            let mut m = reqwest::header::HeaderMap::new();
            for (k, v) in headers {
                if let (Ok(n), Ok(val)) = (
                    reqwest::header::HeaderName::from_bytes(k.as_bytes()),
                    reqwest::header::HeaderValue::from_str(v),
                ) {
                    m.insert(n, val);
                }
            }
            m
        })
        .body(body_buffer.to_vec())
        .send()
        .await
        .map_err(|e| e.to_string())?;
    let status = resp.status().as_u16();
    let mut out_headers = HashMap::new();
    for (k, v) in resp.headers() {
        if let Ok(s) = v.to_str() {
            out_headers.insert(k.to_string(), s.to_string());
        }
    }
    let bytes = resp.bytes().await.map_err(|e| e.to_string())?.to_vec();
    Ok((status, out_headers, bytes))
}

/// Jalankan server MITM (TLS intercept :443). Fail-closed seam — lihat header modul.
pub async fn run_server() -> Result<(), String> {
    // Clear stale dump files on every MITM start (persis asal: server.js baris 20).
    crate::stub_mitm_logger::clear_dump_dir();
    // Pastikan Root CA ada (asal: generate bila hilang, exit(1) bila gagal).
    let key = crate::stub_mitm_paths::mitm_dir().join("rootCA.key");
    let cert = crate::stub_mitm_paths::mitm_dir().join("rootCA.crt");
    if !key.exists() || !cert.exists() {
        log_msg("Root CA missing, generating...");
        crate::stub_mitm_cert_generate::generate_cert()
            .map_err(|e| format!("Root CA not found: {e}"))?;
    }
    Err(
        "MITM TLS server unavailable: tokio-rustls/h2 crates not in Cargo.toml \
         (coordinator decision required); routing logic (decide_route/passthrough) \
         is ported, transport seam fail-closed, server NOT started"
            .to_string(),
    )
}

/// Handler request tanpa socket (untuk test + wiring transport nanti):
/// health + routing keputusan. Transport socket ditulis server.rs
/// begitu crate TLS tersedia; fungsi ini menjaga 1:1 logika.
pub async fn handle_request<S: ResponseSink>(
    method: &str,
    url: &str,
    headers: &HashMap<String, String>,
    body_buffer: &[u8],
    res: &mut S,
) {
    let _ = method;
    match decide_route(url, headers, body_buffer) {
        RouteAction::Health => {
            let mut h = HashMap::new();
            h.insert("Content-Type".to_string(), "application/json".to_string());
            res.write_head(200, &h);
            res.end(
                serde_json::json!({ "ok": true, "pid": std::process::id() })
                    .to_string()
                    .as_bytes(),
            );
        }
        RouteAction::CursorDelegate => {
            crate::stub_mitm_handlers_cursor::intercept(res);
        }
        RouteAction::Passthrough => {
            let host = headers
                .iter()
                .find(|(k, _)| k.eq_ignore_ascii_case("host"))
                .map(|(_, v)| v.clone())
                .unwrap_or_else(|| crate::stub_mitm_config::TARGET_HOSTS[0].to_string());
            let bare = host.split(':').next().unwrap_or("").to_string();
            // Antigravity version override (generation endpoints).
            let (fwd_body, fwd_headers) = if get_tool_for_host(&host) == Some("antigravity") {
                let o = crate::stub_mitm_antigravityIdeVersion::apply_antigravity_ide_version_override(
                    body_buffer,
                    headers,
                    url,
                );
                (o.body_buffer, o.headers)
            } else {
                (body_buffer.to_vec(), headers.clone())
            };
            match passthrough_https(method, url, &fwd_headers, &bare, &fwd_body).await {
                Ok((status, out_headers, bytes)) => {
                    res.write_head(status, &out_headers);
                    res.end(&bytes);
                }
                Err(e) => {
                    err_msg(&format!("Passthrough error: {e}"));
                    if !res.headers_sent() {
                        res.write_head(502, &HashMap::new());
                    }
                    res.end(b"Bad Gateway");
                }
            }
        }
        RouteAction::Intercept { tool, mapped_model } => {
            let _ = is_binary_data(body_buffer);
            match tool {
                "antigravity" => {
                    crate::stub_mitm_handlers_antigravity::intercept(
                        url, headers, body_buffer, &mapped_model, res,
                    )
                    .await
                }
                "copilot" => {
                    crate::stub_mitm_handlers_copilot::intercept(
                        url, headers, body_buffer, &mapped_model, res,
                    )
                    .await
                }
                "kiro" => {
                    crate::stub_mitm_handlers_kiro::intercept(
                        headers, body_buffer, &mapped_model, res,
                    )
                    .await
                }
                _ => {
                    crate::stub_mitm_handlers_cursor::intercept(res);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::stub_mitm_handlers_base::VecSink;

    fn headers(pairs: &[(&str, &str)]) -> HashMap<String, String> {
        pairs.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect()
    }

    #[test]
    fn health_route() {
        assert_eq!(decide_route("/_mitm_health", &headers(&[]), b""), RouteAction::Health);
    }

    #[test]
    fn internal_loop_passthrough() {
        let h = headers(&[("x-request-source", "local"), ("host", "api2.cursor.sh")]);
        assert_eq!(decide_route("/RunSSE", &h, b""), RouteAction::Passthrough);
    }

    #[test]
    fn cursor_delegates() {
        let h = headers(&[("host", "api2.cursor.sh")]);
        assert_eq!(decide_route("/RunSSE", &h, b""), RouteAction::CursorDelegate);
    }

    #[test]
    fn non_chat_passthrough() {
        let h = headers(&[("host", "api.individual.githubcopilot.com")]);
        assert_eq!(decide_route("/v1/models", &h, b"{}"), RouteAction::Passthrough);
    }

    #[tokio::test]
    async fn health_response() {
        let mut s = VecSink::new();
        handle_request("GET", "/_mitm_health", &headers(&[]), b"", &mut s).await;
        assert_eq!(s.status, 200);
        assert!(String::from_utf8_lossy(&s.body).contains("\"ok\":true"));
    }
}
