//! Port dari 9router `src/mitm/logger.js`.
//!
//! Decode gzip/br/deflate nyata (`flate2` + `brotli`); kegagalan decode
//! mengembalikan raw buffer persis cabang `catch { return raw }` asal.
//! SECURITY: header `authorization`/`cookie` TIDAK pernah ditulis ke dump.

use std::collections::HashMap;
use std::io::Write;
use std::path::PathBuf;

fn dump_dir() -> PathBuf {
    let dir = crate::stub_mitm_paths::data_dir().join("logs").join("mitm");
    let _ = std::fs::create_dir_all(&dir);
    dir
}

fn time_str() -> String {
    // JS: `new Date().toLocaleTimeString("en-US", {hour12:false})` → HH:MM:SS
    use std::time::{SystemTime, UNIX_EPOCH};
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    // Local offset tak tersedia tanpa crate; pakai UTC HH:MM:SS (format sama).
    let s = secs % 86400;
    format!("{:02}:{:02}:{:02}", s / 3600, (s % 3600) / 60, s % 60)
}

pub fn log_msg(msg: &str) {
    println!("[{}] [MITM] {}", time_str(), msg);
}

pub fn err_msg(msg: &str) {
    eprintln!("[{}] ❌ [MITM] {}", time_str(), msg);
}

/// Clear semua file di DUMP_DIR (dipanggil saat server start).
pub fn clear_dump_dir() {
    let dir = dump_dir();
    let Ok(entries) = std::fs::read_dir(&dir) else { return };
    for e in entries.flatten() {
        let p = e.path();
        if p.is_dir() {
            let _ = std::fs::remove_dir_all(&p);
        } else {
            let _ = std::fs::remove_file(&p);
        }
    }
}

fn slugify(s: &str, max: usize) -> String {
    let mut out = String::new();
    for c in s.chars() {
        if out.len() >= max {
            break;
        }
        out.push(if c.is_ascii_alphanumeric() { c } else { '_' });
    }
    out
}

const EMPTY_BODY_HINT: &str = "empty";

fn is_blacklisted(url: &str) -> bool {
    crate::stub_mitm_config::is_blacklisted_url(url)
}

fn iso_ts() -> String {
    // `new Date().toISOString().replace(/[:.]/g,"-")`
    use std::time::{SystemTime, UNIX_EPOCH};
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default();
    let secs = now.as_secs() as i64;
    let days = secs.div_euclid(86400);
    let tod = secs.rem_euclid(86400);
    let (y, m, d) = civil_from_days(days);
    format!(
        "{:04}-{:02}-{:02}T{:02}-{:02}-{:02}-{:03}Z",
        y,
        m,
        d,
        tod / 3600,
        (tod % 3600) / 60,
        tod % 60,
        now.subsec_millis()
    )
}

fn civil_from_days(z: i64) -> (i64, u32, u32) {
    // Algoritma Howard Hinnant (publik).
    let z = z + 719468;
    let era = if z >= 0 { z } else { z - 146096 } / 146097;
    let doe = z - era * 146097;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    (if m <= 2 { y + 1 } else { y }, m, d)
}

fn redact_headers(headers: &HashMap<String, String>) -> HashMap<String, String> {
    let mut out = HashMap::new();
    for (k, v) in headers {
        let lk = k.to_ascii_lowercase();
        if lk == "authorization" || lk == "cookie" || lk == "x-api-key" {
            continue;
        }
        out.insert(k.clone(), v.clone());
    }
    out
}

/// `decodeBody(buf, enc)` asal: gzip → br → deflate (urutan `includes`
/// asal); error apa pun mengembalikan buffer mentah.
pub fn decode_body(buf: &[u8], encoding: &str) -> Vec<u8> {
    use std::io::Read;
    let enc = encoding.to_ascii_lowercase();
    let decoded: Option<Vec<u8>> = if enc.contains("gzip") {
        let mut d = flate2::read::GzDecoder::new(buf);
        let mut out = Vec::new();
        d.read_to_end(&mut out).ok().map(|_| out)
    } else if enc.contains("br") {
        let mut d = brotli::Decompressor::new(buf, 4096);
        let mut out = Vec::new();
        d.read_to_end(&mut out).ok().map(|_| out)
    } else if enc.contains("deflate") {
        let mut d = flate2::read::ZlibDecoder::new(buf);
        let mut out = Vec::new();
        d.read_to_end(&mut out).ok().map(|_| out)
    } else {
        None
    };
    decoded.unwrap_or_else(|| buf.to_vec())
}

/// Save raw request dump. Mengembalikan path file atau None bila blacklisted/gagal.
pub fn dump_request(
    method: &str,
    url: &str,
    headers: &HashMap<String, String>,
    body_buffer: &[u8],
    tag: &str,
) -> Option<PathBuf> {
    if is_blacklisted(url) {
        return None;
    }
    let ts = iso_ts();
    let host = headers
        .iter()
        .find(|(k, _)| k.eq_ignore_ascii_case("host"))
        .map(|(_, v)| v.as_str())
        .unwrap_or("");
    let slug = slugify(&format!("{host}{url}"), 80);
    let file = dump_dir().join(format!("{ts}_{tag}_{slug}.req.json"));
    let parsed: Option<serde_json::Value> = serde_json::from_slice(body_buffer).ok();
    let body_val = match parsed {
        Some(v) => v,
        None => serde_json::Value::String(String::from_utf8_lossy(body_buffer).to_string()),
    };
    let doc = serde_json::json!({
        "method": method,
        "url": url,
        "host": host,
        "headers": redact_headers(headers),
        "body": body_val,
    });
    let txt = serde_json::to_string_pretty(&doc).ok()?;
    std::fs::write(&file, txt).ok()?;
    Some(file)
}

fn is_empty_body_text(text: &str) -> bool {
    let t = text.trim();
    t.is_empty() || t == "{}" || t == "[]" || t == "null"
}

pub struct ResponseDumper {
    file: PathBuf,
    status: u16,
    headers: HashMap<String, String>,
    chunks: Vec<Vec<u8>>,
}

impl ResponseDumper {
    pub fn write_header(&mut self, status: u16, headers: HashMap<String, String>) {
        self.status = status;
        self.headers = headers;
    }
    pub fn write_chunk(&mut self, chunk: &[u8]) {
        self.chunks.push(chunk.to_vec());
    }
    pub fn end(&mut self) {
        let raw: Vec<u8> = self.chunks.concat();
        let enc = self
            .headers
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case("content-encoding"))
            .map(|(_, v)| v.clone())
            .unwrap_or_default();
        let decoded = decode_body(&raw, &enc);
        let text = String::from_utf8_lossy(&decoded).to_string();
        if is_empty_body_text(&text) {
            return;
        }
        let mut clean = redact_headers(&self.headers);
        clean.retain(|k, _| {
            let lk = k.to_ascii_lowercase();
            lk != "content-encoding"
        });
        let _ = EMPTY_BODY_HINT;
        let out = format!(
            "STATUS: {}\nHEADERS: {}\n---BODY---\n{}",
            self.status,
            serde_json::to_string_pretty(&clean).unwrap_or_default(),
            text
        );
        if let Ok(mut f) = std::fs::File::create(&self.file) {
            let _ = f.write_all(out.as_bytes());
        }
    }
    pub fn file(&self) -> &PathBuf {
        &self.file
    }
}

pub fn create_response_dumper(
    url: &str,
    headers: &HashMap<String, String>,
    tag: &str,
) -> Option<ResponseDumper> {
    if is_blacklisted(url) {
        return None;
    }
    let ts = iso_ts();
    let host = headers
        .iter()
        .find(|(k, _)| k.eq_ignore_ascii_case("host"))
        .map(|(_, v)| v.as_str())
        .unwrap_or("");
    let slug = slugify(&format!("{host}{url}"), 80);
    let file = dump_dir().join(format!("{ts}_{tag}_{slug}.res.txt"));
    Some(ResponseDumper {
        file,
        status: 0,
        headers: HashMap::new(),
        chunks: Vec::new(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn slugify_replaces() {
        assert_eq!(slugify("a/b?c=d", 80), "a_b_c_d");
    }

    #[test]
    fn iso_shape() {
        let t = iso_ts();
        assert!(t.contains('T') && t.ends_with('Z'));
    }
}
