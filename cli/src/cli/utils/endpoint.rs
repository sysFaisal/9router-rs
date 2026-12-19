//! Port dari 9router `cli/src/cli/utils/endpoint.js` v0.5.123.
//!
//! JS: `getEndpoint(port)` async -> `{ endpoint, tunnelEnabled }`;
//! `getEndpointColored(port)` async -> string (hijau bila tunnel aktif).
//!
//! Kontrak 9router-rs untuk `cli.rs`: versi sinkron [`get_endpoint`] /
//! [`get_endpoint_colored`] dengan signature persis
//! `fn(u16) -> EndpointInfo` / `fn(u16) -> String`. Versi async
//! [`get_endpoint_async`] / [`get_endpoint_colored_async`] dipertahankan
//! untuk menu masa depan; keduanya memakai probe HTTP langsung ke
//! `GET /api/tunnel/status` pada `127.0.0.1:<port>` (tanpa token,
//! best-effort: gagal = tunnel nonaktif, sama seperti cabang error JS).

use std::io::{Read, Write};
use std::net::{TcpStream, ToSocketAddrs};
use std::time::Duration;

pub fn module_name() -> &'static str {
    "cli/src/cli/utils/endpoint.js"
}

pub const COLOR_RESET: &str = "\x1b[0m";
pub const COLOR_GREEN: &str = "\x1b[32m";

/// Hasil JS: `{ endpoint: string, tunnelEnabled: boolean }`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EndpointInfo {
    pub endpoint: String,
    pub tunnel_enabled: bool,
}

/// Logika murni JS, terpisah dari I/O agar bisa di-test:
/// tunnel aktif + `publicUrl` ada -> `{publicUrl}/v1`, selain itu lokal.
pub fn endpoint_from_tunnel_status(port: u16, tunnel_enabled: bool, public_url: Option<&str>) -> EndpointInfo {
    let public_url = public_url.unwrap_or("").trim_end_matches('/');
    let endpoint = if tunnel_enabled && !public_url.is_empty() {
        format!("{public_url}/v1")
    } else {
        format!("http://localhost:{port}/v1")
    };
    EndpointInfo { endpoint, tunnel_enabled }
}

fn probe_tunnel_status(port: u16) -> (bool, Option<String>) {
    // GET /api/tunnel/status dengan timeout pendek; kegagalan apa pun
    // diperlakukan sebagai "tunnel nonaktif" (cabang error JS).
    let addr = match ("127.0.0.1", port).to_socket_addrs() {
        Ok(mut it) => match it.next() {
            Some(a) => a,
            None => return (false, None),
        },
        Err(_) => return (false, None),
    };
    let mut stream = match TcpStream::connect_timeout(&addr, Duration::from_millis(600)) {
        Ok(s) => s,
        Err(_) => return (false, None),
    };
    let _ = stream.set_read_timeout(Some(Duration::from_millis(600)));
    let _ = stream.set_write_timeout(Some(Duration::from_millis(600)));
    let request = format!(
        "GET /api/tunnel/status HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nAccept: application/json\r\nConnection: close\r\n\r\n"
    );
    if stream.write_all(request.as_bytes()).is_err() {
        return (false, None);
    }
    let mut raw = Vec::new();
    if stream.read_to_end(&mut raw).is_err() && raw.is_empty() {
        return (false, None);
    }
    let text = String::from_utf8_lossy(&raw).into_owned();
    let Some(body_start) = text.find("\r\n\r\n") else {
        return (false, None);
    };
    let mut body = text[body_start + 4..].to_string();
    // Chunked transfer-encoding: lepas header chunk secara kasar.
    if text.to_lowercase().contains("transfer-encoding: chunked") {
        let mut decoded = String::new();
        let mut rest = body.as_str();
        loop {
            let Some(nl) = rest.find("\r\n") else { break };
            let size_str = rest[..nl].trim();
            let Ok(size) = usize::from_str_radix(size_str, 16) else { break };
            if size == 0 {
                break;
            }
            let start = nl + 2;
            let end = (start + size).min(rest.len());
            decoded.push_str(&rest[start..end]);
            rest = &rest[end..];
            if let Some(stripped) = rest.strip_prefix("\r\n") {
                rest = stripped;
            }
        }
        body = decoded;
    }
    let Ok(value) = serde_json::from_str::<serde_json::Value>(&body) else {
        return (false, None);
    };
    let data = value.get("data").unwrap_or(&value);
    let enabled = data.get("enabled").and_then(|v| v.as_bool()).unwrap_or(false);
    let public = data
        .get("publicUrl")
        .and_then(|v| v.as_str())
        .map(|s| s.to_string())
        .filter(|s| !s.is_empty());
    (enabled, public)
}

/// Port sinkron `getEndpoint(port)` — signature kontrak 9router-rs.
pub fn get_endpoint(port: u16) -> EndpointInfo {
    let (enabled, public) = probe_tunnel_status(port);
    endpoint_from_tunnel_status(port, enabled, public.as_deref())
}

/// Port sinkron `getEndpointColored(port)` — signature kontrak 9router-rs.
pub fn get_endpoint_colored(port: u16) -> String {
    let info = get_endpoint(port);
    if info.tunnel_enabled {
        format!("{COLOR_GREEN}{}{COLOR_RESET}", info.endpoint)
    } else {
        info.endpoint
    }
}

/// Port async `getEndpoint(port)` untuk pemanggil masa depan.
/// ponytail: spawn_blocking atas probe sinkron; upgrade ke reqwest bila
/// menu async benar-benar membutuhkannya.
pub async fn get_endpoint_async(port: u16) -> EndpointInfo {
    // 9router-rs: URL live biasanya di localhost; port async mengikuti JS
    // (port server lokal), bukan port default CLI.
    tokio::task::spawn_blocking(move || get_endpoint(port))
        .await
        .unwrap_or_else(|_| endpoint_from_tunnel_status(port, false, None))
}

/// Port async `getEndpointColored(port)` untuk pemanggil masa depan.
pub async fn get_endpoint_colored_async(port: u16) -> String {
    let info = get_endpoint_async(port).await;
    if info.tunnel_enabled {
        format!("{COLOR_GREEN}{}{COLOR_RESET}", info.endpoint)
    } else {
        info.endpoint
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn local_fallback_when_tunnel_off() {
        let info = endpoint_from_tunnel_status(20228, false, Some("https://t.example"));
        assert_eq!(info.endpoint, "http://localhost:20228/v1");
        assert!(!info.tunnel_enabled);
    }

    #[test]
    fn tunnel_url_wins_and_trims_slash() {
        let info = endpoint_from_tunnel_status(20228, true, Some("https://t.example/"));
        assert_eq!(info.endpoint, "https://t.example/v1");
        assert!(info.tunnel_enabled);
    }

    #[test]
    fn tunnel_enabled_without_url_falls_back_but_keeps_flag() {
        // JS: endpoint lokal, tunnelEnabled tetap true (dipakai warna).
        let info = endpoint_from_tunnel_status(20228, true, None);
        assert_eq!(info.endpoint, "http://localhost:20228/v1");
        assert!(info.tunnel_enabled);
    }
}
