//! Port 1:1 dari 9router `src/lib/network/netlifyRelay.js` (212 baris).
//!
//! Mapping nama: `sha1Hex -> sha1_hex`, `sha256Hex -> sha256_hex`,
//! `crc32 -> crc32`, `buildStoredZip -> build_stored_zip`,
//! `buildRelayFunctionZip -> build_relay_function_zip`,
//! `buildIndexFile -> build_index_file`, `buildRelayUrl -> build_relay_url`,
//! `netlifyHeaders -> netlify_headers`, `pollDeployReady -> poll_deploy_ready`.
//!
//! ponytail ALASAN: `sha256` tersedia (crate `sha2` di Cargo.toml); `sha1`
//! tidak ada di Cargo.toml dan task melarang edit Cargo.toml. SHA-1
//! diimplementasikan lokal dari FIPS 180-1 (sama seperti MD5 lokal di
//! tugas qoder) — diverifikasi terhadap vektor uji RFC 3174 di test bawah.
//! Upgrade path: ganti dengan crate `sha1` bila koordinator menambahkannya.
//! `poll_deploy_ready` memakai reqwest (fetchImpl JS) — pemanggil meng-inject
//! base URL + token; timeout/interval sama persis (120000/3000 default).

#![allow(dead_code)]

use sha2::{Digest, Sha256};

pub const NETLIFY_API: &str = "https://api.netlify.com/api/v1";
pub const NETLIFY_FUNCTION_NAME: &str = "relay";
pub const NETLIFY_FUNCTION_PATH: &str = "/.netlify/functions/relay";

// Digest-deployed functions (no build step) run on the Lambda-compatible
// runtime, so the bundle must use exports.handler(event) with a string body,
// not the modern export-default streaming syntax. Live-verified failure
// modes: ESM syntax -> Runtime.UserCodeSyntaxError (502); stream body ->
// cannot-unmarshal-object-into-Go-struct-field (502).
// Response shape mirrors the Vercel/Cloudflare/Deno relays: relay headers
// stripped, status/body passed through.
pub const NETLIFY_RELAY_FUNCTION_CODE: &str = r#"exports.handler = async (event) => {
  const headers = {};
  for (const [k, v] of Object.entries(event.headers || {})) {
    headers[k.toLowerCase()] = v;
  }

  const target = headers["x-relay-target"];
  const relayPath = headers["x-relay-path"] || "/";

  if (!target) {
    return {
      statusCode: 400,
      headers: { "content-type": "application/json" },
      body: JSON.stringify({ error: "Missing x-relay-target header" }),
    };
  }

  const targetUrl = target.replace(/\/$/, "") + relayPath;
  const forwardHeaders = { ...event.headers };
  for (const k of Object.keys(forwardHeaders)) {
    const lower = k.toLowerCase();
    if (lower === "x-relay-target" || lower === "x-relay-path" || lower === "host") {
      delete forwardHeaders[k];
    }
  }

  try {
    const upstream = await fetch(targetUrl, {
      method: event.httpMethod,
      headers: forwardHeaders,
      body: event.httpMethod !== "GET" && event.httpMethod !== "HEAD" && event.body
        ? event.isBase64Encoded
          ? Buffer.from(event.body, "base64")
          : event.body
        : undefined,
    });
    // Lambda response body must be a string: returning the stream object
    // fails with cannot-unmarshal-object-into-Go-struct-field (live 502).
    // So buffer here: text for API payloads (JSON/SSE), base64 for binary.
    // Tradeoff vs the other relays: SSE arrives buffered, stays valid SSE.
    const responseHeaders = {};
    upstream.headers.forEach((value, key) => {
      responseHeaders[key] = value;
    });
    const contentType = upstream.headers.get("content-type") || "";
    const isText = new RegExp("^(text/|[^;]*json|[^;]*event-stream|[^;]*javascript|[^;]*xml|[^;]*urlencoded)", "i").test(contentType);
    const rawBody = await upstream.arrayBuffer();
    const responseBody = isText
      ? Buffer.from(rawBody).toString("utf8")
      : Buffer.from(rawBody).toString("base64");
    return {
      statusCode: upstream.status,
      headers: responseHeaders,
      body: responseBody,
      isBase64Encoded: !isText,
    };
  } catch (error) {
    return {
      statusCode: 502,
      headers: { "content-type": "application/json" },
      body: JSON.stringify({ error: error.message || "Relay fetch failed" }),
    };
  }
};
"#;

pub const NETLIFY_INDEX_HTML: &str = r#"<!doctype html>
<html><head><meta charset="utf-8"><title>9Router Relay</title></head>
<body><p>9Router relay function lives at <code>/.netlify/functions/relay</code>.</p></body></html>
"#;

// ─── SHA-1 (FIPS 180-1) — implementasi lokal, lihat header module ───
pub fn sha1_hex(bytes: &[u8]) -> String {
    let digest = sha1(bytes);
    let mut out = String::with_capacity(40);
    for b in digest {
        out.push_str(&format!("{b:02x}"));
    }
    out
}

fn sha1(data: &[u8]) -> [u8; 20] {
    let mut h: [u32; 5] = [0x67452301, 0xEFCDAB89, 0x98BADCFE, 0x10325476, 0xC3D2E1F0];
    let bit_len = (data.len() as u64).wrapping_mul(8);
    let mut msg: Vec<u8> = data.to_vec();
    msg.push(0x80);
    while msg.len() % 64 != 56 {
        msg.push(0);
    }
    msg.extend_from_slice(&bit_len.to_be_bytes());

    for chunk in msg.chunks_exact(64) {
        let mut w = [0u32; 80];
        for i in 0..16 {
            w[i] = u32::from_be_bytes([chunk[i * 4], chunk[i * 4 + 1], chunk[i * 4 + 2], chunk[i * 4 + 3]]);
        }
        for i in 16..80 {
            w[i] = (w[i - 3] ^ w[i - 8] ^ w[i - 14] ^ w[i - 16]).rotate_left(1);
        }
        let (mut a, mut b, mut c, mut d, mut e) = (h[0], h[1], h[2], h[3], h[4]);
        for i in 0..80 {
            let (f, k) = match i {
                0..=19 => ((b & c) | ((!b) & d), 0x5A827999u32),
                20..=39 => (b ^ c ^ d, 0x6ED9EBA1),
                40..=59 => ((b & c) | (b & d) | (c & d), 0x8F1BBCDC),
                _ => (b ^ c ^ d, 0xCA62C1D6),
            };
            let tmp = a
                .rotate_left(5)
                .wrapping_add(f)
                .wrapping_add(e)
                .wrapping_add(k)
                .wrapping_add(w[i]);
            e = d;
            d = c;
            c = b.rotate_left(30);
            b = a;
            a = tmp;
        }
        h[0] = h[0].wrapping_add(a);
        h[1] = h[1].wrapping_add(b);
        h[2] = h[2].wrapping_add(c);
        h[3] = h[3].wrapping_add(d);
        h[4] = h[4].wrapping_add(e);
    }
    let mut out = [0u8; 20];
    for (i, v) in h.iter().enumerate() {
        out[i * 4..i * 4 + 4].copy_from_slice(&v.to_be_bytes());
    }
    out
}

pub fn sha256_hex(bytes: &[u8]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(bytes);
    let digest = hasher.finalize();
    let mut out = String::with_capacity(64);
    for b in digest {
        out.push_str(&format!("{b:02x}"));
    }
    out
}

// ─── Minimal stored (uncompressed) ZIP writer ──────────────────────────
// No compression dependency needed: the relay bundle is ~1.5 KB. Stored
// entries are plain CRC32 + headers, verifiable with any unzip tool.
const fn build_crc_table() -> [u32; 256] {
    let mut table = [0u32; 256];
    let mut n = 0;
    while n < 256 {
        let mut c = n as u32;
        let mut k = 0;
        while k < 8 {
            c = if c & 1 != 0 { 0xedb88320 ^ (c >> 1) } else { c >> 1 };
            k += 1;
        }
        table[n] = c;
        n += 1;
    }
    table
}

static CRC_TABLE: [u32; 256] = build_crc_table();

pub fn crc32(bytes: &[u8]) -> u32 {
    let mut crc: u32 = 0xffffffff;
    for i in 0..bytes.len() {
        crc = CRC_TABLE[((crc ^ bytes[i] as u32) & 0xff) as usize] ^ (crc >> 8);
    }
    crc ^ 0xffffffff
}

pub struct StoredZipFile<'a> {
    pub name: &'a str,
    pub data: &'a [u8],
}

/// `buildStoredZip(files)` — `data` asal menerima Uint8Array atau string
/// (di-encode UTF-8); di Rust pemanggil menyediakan byte-nya.
pub fn build_stored_zip(files: &[StoredZipFile]) -> Vec<u8> {
    let mut chunks: Vec<u8> = Vec::new();
    let mut central: Vec<u8> = Vec::new();
    let mut offset: u64 = 0;

    for f in files {
        let name_bytes = f.name.as_bytes();
        let content: &[u8] = f.data;
        let crc = crc32(content);

        let mut local = [0u8; 30];
        local[0..4].copy_from_slice(&0x04034b50u32.to_le_bytes()); // local file header signature
        local[4..6].copy_from_slice(&20u16.to_le_bytes()); // version needed
        local[6..8].copy_from_slice(&0x0800u16.to_le_bytes()); // UTF-8 filename flag
        local[8..10].copy_from_slice(&0u16.to_le_bytes()); // method: stored
        local[14..18].copy_from_slice(&crc.to_le_bytes());
        local[18..22].copy_from_slice(&(content.len() as u32).to_le_bytes());
        local[22..26].copy_from_slice(&(content.len() as u32).to_le_bytes());
        local[26..28].copy_from_slice(&(name_bytes.len() as u16).to_le_bytes());
        chunks.extend_from_slice(&local);
        chunks.extend_from_slice(name_bytes);
        chunks.extend_from_slice(content);

        let mut ch = [0u8; 46];
        ch[0..4].copy_from_slice(&0x02014b50u32.to_le_bytes()); // central directory signature
        ch[8..10].copy_from_slice(&0x0800u16.to_le_bytes()); // UTF-8 flag
        ch[10..12].copy_from_slice(&0u16.to_le_bytes()); // method: stored
        ch[16..20].copy_from_slice(&crc.to_le_bytes());
        ch[20..24].copy_from_slice(&(content.len() as u32).to_le_bytes());
        ch[24..28].copy_from_slice(&(content.len() as u32).to_le_bytes());
        ch[28..30].copy_from_slice(&(name_bytes.len() as u16).to_le_bytes());
        ch[42..46].copy_from_slice(&(offset as u32).to_le_bytes()); // local header offset
        central.extend_from_slice(&ch);
        central.extend_from_slice(name_bytes);

        offset += 30 + name_bytes.len() as u64 + content.len() as u64;
    }

    let central_start = offset;
    let central_size = central.len() as u64;
    let mut end = [0u8; 22];
    end[0..4].copy_from_slice(&0x06054b50u32.to_le_bytes()); // end of central directory signature
    end[8..10].copy_from_slice(&(files.len() as u16).to_le_bytes());
    end[10..12].copy_from_slice(&(files.len() as u16).to_le_bytes());
    end[12..16].copy_from_slice(&(central_size as u32).to_le_bytes());
    end[16..20].copy_from_slice(&(central_start as u32).to_le_bytes());

    let mut out = chunks;
    out.extend_from_slice(&central);
    out.extend_from_slice(&end);
    out
}

pub struct RelayFunctionZip {
    pub zip: Vec<u8>,
    pub sha256: String,
}

// Zipped single-file bundle Netlify expects for `runtime=js` function uploads.
pub fn build_relay_function_zip() -> RelayFunctionZip {
    let content = NETLIFY_RELAY_FUNCTION_CODE.as_bytes();
    let zip = build_stored_zip(&[StoredZipFile { name: "relay.js", data: content }]);
    RelayFunctionZip { sha256: sha256_hex(&zip), zip }
}

pub struct IndexFile {
    pub content: Vec<u8>,
    pub sha1: String,
}

pub fn build_index_file() -> IndexFile {
    let content = NETLIFY_INDEX_HTML.as_bytes().to_vec();
    IndexFile { sha1: sha1_hex(&content), content }
}

pub fn build_relay_url(site_url: Option<&str>) -> String {
    let s = site_url.unwrap_or("");
    let trimmed = s.strip_suffix('/').unwrap_or(s);
    format!("{trimmed}{NETLIFY_FUNCTION_PATH}")
}

pub fn netlify_headers(token: &str) -> Vec<(String, String)> {
    vec![
        ("Authorization".to_string(), format!("Bearer {token}")),
        ("User-Agent".to_string(), "9Router".to_string()),
    ]
}

/// `pollDeployReady(deployId, token, fetchImpl = fetch, maxMs = 120000, intervalMs = 3000)`.
/// Mengembalikan data JSON deploy yang ready; error string sama persis asal.
pub async fn poll_deploy_ready(
    deploy_id: &str,
    token: &str,
    max_ms: u64,
    interval_ms: u64,
) -> Result<serde_json::Value, String> {
    let start = std::time::Instant::now();
    loop {
        let url = format!("{NETLIFY_API}/deploys/{deploy_id}");
        let resp = reqwest::Client::new()
            .get(&url)
            .header("Authorization", format!("Bearer {token}"))
            .header("User-Agent", "9Router")
            .send()
            .await
            .map_err(|e| e.to_string())?;
        let data: serde_json::Value = resp.json().await.unwrap_or(serde_json::json!({}));
        let state = data.get("state").and_then(|v| v.as_str()).unwrap_or("");
        if state == "ready" {
            return Ok(data);
        }
        if state == "error" {
            let msg = data
                .get("error_message")
                .and_then(|v| v.as_str())
                .unwrap_or("Netlify deploy failed");
            return Err(msg.to_string());
        }
        if start.elapsed().as_millis() as u64 > max_ms {
            return Err("Netlify deploy timed out".to_string());
        }
        tokio::time::sleep(std::time::Duration::from_millis(interval_ms)).await;
    }
}

pub fn module_name() -> &'static str {
    "src/lib/network/netlifyRelay.js"
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sha1_vectors() {
        // RFC 3174
        assert_eq!(sha1_hex(b""), "da39a3ee5e6b4b0d3255bfef95601890afd80709");
        assert_eq!(sha1_hex(b"abc"), "a9993e364706816aba3e25717850c26c9cd0d89d");
        assert_eq!(
            sha1_hex(b"abcdbcdecdefdefgefghfghighijhijkijkljklmklmnlmnomnopnopq"),
            "84983e441c3bd26ebaae4aa1f95129e5e54670f1"
        );
    }

    #[test]
    fn crc32_and_zip_roundtrip() {
        assert_eq!(crc32(b"123456789"), 0xcbf43926);
        let zip = build_stored_zip(&[StoredZipFile { name: "a.txt", data: b"hello" }]);
        assert_eq!(&zip[0..4], b"PK\x03\x04");
        assert!(zip.windows(4).any(|w| w == b"PK\x01\x02"));
        assert!(zip.windows(4).any(|w| w == b"PK\x05\x06"));
        assert!(zip.windows(5).any(|w| w == b"hello"));
    }

    #[test]
    fn urls_and_headers() {
        assert_eq!(build_relay_url(Some("https://x.netlify.app/")), "https://x.netlify.app/.netlify/functions/relay");
        assert_eq!(build_relay_url(Some("https://x.netlify.app")), "https://x.netlify.app/.netlify/functions/relay");
        assert_eq!(build_relay_url(None), "/.netlify/functions/relay");
        let h = netlify_headers("tok");
        assert_eq!(h[0], ("Authorization".to_string(), "Bearer tok".to_string()));
        assert_eq!(h[1], ("User-Agent".to_string(), "9Router".to_string()));
    }

    #[test]
    fn relay_zip_sha_matches() {
        let r = build_relay_function_zip();
        assert_eq!(r.sha256, sha256_hex(&r.zip));
        assert!(r.zip.len() > 1000);
        let idx = build_index_file();
        assert_eq!(idx.sha1, sha1_hex(&idx.content));
    }
}
