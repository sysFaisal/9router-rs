//! Transport HTTP/2 klien bersama (TLS rustls ALPN `h2`, tanpa proxy).
//!
//! ponytail: dipakai unary ([`http2_post_proto`]) dan streaming agent
//! Cursor ([`open_http2_stream`]). Proxy strict TIDAK didukung di sini:
//! pemanggil wajib fail-closed sebelum membuka koneksi langsung (pola
//! asal `openAgentHttp2Stream`: duplex tidak bisa naik proxy). Timeout
//! per operasi dari pemanggil.

#![allow(dead_code)]

use std::collections::HashMap;
use std::time::Duration;

use futures_util::StreamExt;
use http::Request;

/// Buka koneksi h2 ke `host:port` melalui TLS dengan ALPN `h2`.
/// Mengembalikan `(send_request, stream)`.
pub struct H2Conn {
    pub sender: h2::client::SendRequest<bytes::Bytes>,
    pub conn: h2::client::Connection<tokio_rustls::client::TlsStream<tokio::net::TcpStream>>,
}

pub async fn connect_h2(host: &str, port: u16) -> Result<H2Conn, String> {
    let tcp = tokio::net::TcpStream::connect((host, port))
        .await
        .map_err(|e| e.to_string())?;
    let mut roots = rustls::RootCertStore::empty();
    roots.extend(webpki_roots::TLS_SERVER_ROOTS.iter().cloned());
    let mut cfg = rustls::ClientConfig::builder()
        .with_root_certificates(roots)
        .with_no_client_auth();
    cfg.alpn_protocols = vec![b"h2".to_vec()];
    let connector = tokio_rustls::TlsConnector::from(std::sync::Arc::new(cfg));
    let server_name = rustls::pki_types::ServerName::try_from(host.to_string())
        .map_err(|e| e.to_string())?;
    let tls = connector
        .connect(server_name, tcp)
        .await
        .map_err(|e| e.to_string())?;
    let (sender, conn) = h2::client::handshake(tls)
        .await
        .map_err(|e| e.to_string())?;
    Ok(H2Conn { sender, conn })
}

fn pseudo_headers(method: &str, path: &str, authority: &str) -> Vec<(String, String)> {
    vec![
        (":method".into(), method.into()),
        (":path".into(), path.into()),
        (":authority".into(), authority.into()),
        (":scheme".into(), "https".into()),
    ]
}

/// `http2PostProto(url, headers, body, timeoutMs)` asal: POST unary
/// protobuf tanpa frame. Mengembalikan `(status, headers, body)`.
pub async fn http2_post_proto(
    url: &str,
    headers: &[(String, String)],
    body: &[u8],
    timeout_ms: u64,
) -> Result<(u16, HashMap<String, String>, Vec<u8>), String> {
    let u = url::Url::parse(url).map_err(|e| e.to_string())?;
    let host = u.host_str().unwrap_or("").to_string();
    let port = u.port_or_known_default().unwrap_or(443);
    let authority = if port == 443 { host.clone() } else { format!("{host}:{port}") };
    let path = if u.path().is_empty() { "/".to_string() } else { u.path().to_string() };

    let work = async {
        let mut conn = connect_h2(&host, port).await?;
        let mut sender = conn.sender.clone();
        tokio::spawn(async move { let _ = conn.conn.await; });
        let mut req = Request::builder()
            .method("POST")
            .uri(&path)
            .header(":authority", &authority);
        for (k, v) in pseudo_headers_headers(headers) {
            req = req.header(k, v);
        }
        let req = req.body(()).map_err(|e| e.to_string())?;
        let (resp_fut, send_stream) = sender.send_request(req, false).map_err(|e| e.to_string())?;
        let mut send_stream = send_stream;
        if !body.is_empty() {
            send_stream.send_data(bytes::Bytes::copy_from_slice(body), false).map_err(|e| e.to_string())?;
        }
        send_stream.send_data(bytes::Bytes::new(), true).map_err(|e| e.to_string())?;
        let resp = resp_fut.await.map_err(|e| e.to_string())?;
        let status = resp.status().as_u16();
        let hdrs: HashMap<String, String> = resp
            .headers()
            .iter()
            .map(|(k, v)| (k.as_str().to_string(), v.to_str().unwrap_or("").to_string()))
            .collect();
        let mut stream = resp.into_body();
        let mut chunks = Vec::new();
        while let Some(frame) = stream.next().await {
            let frame = frame.map_err(|e| e.to_string())?;
            chunks.extend_from_slice(&frame);
        }
        Ok::<_, String>((status, hdrs, chunks))
    };
    tokio::time::timeout(Duration::from_millis(timeout_ms), work)
        .await
        .map_err(|_| "timed out".to_string())?
}

fn pseudo_headers_headers(headers: &[(String, String)]) -> Vec<(String, String)> {
    headers.to_vec()
}

/// Duplex h2 untuk [`open_agent_http2_stream`] asal (`cursor.js`):
/// response headers dibaca eager saat buka sesi (node meng-resolve
/// `responseHeaders` pada event `:status` pertama), data dibaca per
/// chunk HTTP/2, frame balasan (ack KV / exec) ditulis via [`H2Duplex::write`].
pub struct H2Duplex {
    send_stream: h2::SendStream<bytes::Bytes>,
    recv_stream: h2::RecvStream,
    pub status: u16,
    pub headers: HashMap<String, String>,
}

/// `openAgentHttp2Stream(url, headers, signal)` asal: buka sesi duplex,
/// kirim `initial_frame`, lalu tunggu response headers (timeout
/// `headers_timeout_ms`, pesan error asal di titik pemanggil).
pub async fn open_http2_duplex(
    url: &str,
    headers: &[(String, String)],
    initial_frame: &[u8],
    initial_eos: bool,
    headers_timeout_ms: u64,
) -> Result<H2Duplex, String> {
    let u = url::Url::parse(url).map_err(|e| e.to_string())?;
    let host = u.host_str().unwrap_or("").to_string();
    let port = u.port_or_known_default().unwrap_or(443);
    let authority = if port == 443 { host.clone() } else { format!("{host}:{port}") };
    let path = if u.path().is_empty() { "/".to_string() } else { u.path().to_string() };

    let work = async {
        let mut conn = connect_h2(&host, port).await?;
        let mut sender = conn.sender.clone();
        tokio::spawn(async move { let _ = conn.conn.await; });
        let mut req = Request::builder()
            .method("POST")
            .uri(&path)
            .header(":authority", &authority);
        for (k, v) in headers {
            req = req.header(k.as_str(), v.as_str());
        }
        let req = req.body(()).map_err(|e| e.to_string())?;
        let (resp_fut, send_stream) = sender.send_request(req, false).map_err(|e| e.to_string())?;
        let mut send_stream = send_stream;
        if !initial_frame.is_empty() {
            send_stream
                .send_data(bytes::Bytes::copy_from_slice(initial_frame), initial_eos)
                .map_err(|e| e.to_string())?;
        } else if initial_eos {
            send_stream
                .send_data(bytes::Bytes::new(), true)
                .map_err(|e| e.to_string())?;
        }
        let resp = resp_fut.await.map_err(|e| e.to_string())?;
        let status = resp.status().as_u16();
        let hdrs: HashMap<String, String> = resp
            .headers()
            .iter()
            .map(|(k, v)| (k.as_str().to_string(), v.to_str().unwrap_or("").to_string()))
            .collect();
        Ok::<_, String>(H2Duplex {
            send_stream,
            recv_stream: resp.into_body(),
            status,
            headers: hdrs,
        })
    };
    tokio::time::timeout(Duration::from_millis(headers_timeout_ms), work)
        .await
        .map_err(|_| "timed out".to_string())?
}

impl H2Duplex {
    /// Tulis satu frame balasan ke stream request (JS `session.write(frame)`).
    pub fn write(&mut self, frame: &[u8]) {
        let _ = self.send_stream.send_data(bytes::Bytes::copy_from_slice(frame), false);
    }

    /// Akhiri sisi kirim (JS `session.end()`): END_STREAM kosong.
    pub fn end(&mut self) {
        let _ = self.send_stream.send_data(bytes::Bytes::new(), true);
    }

    /// Baca satu chunk data; `Ok(None)` = akhir stream (JS `session.read`).
    pub async fn read_chunk(&mut self) -> Result<Option<Vec<u8>>, String> {
        match self.recv_stream.next().await {
            Some(Ok(frame)) => Ok(Some(frame.to_vec())),
            Some(Err(e)) => Err(e.to_string()),
            None => Ok(None),
        }
    }
}
