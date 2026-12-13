//! Helper HTTP kecil bersama untuk services (pengganti fetch() berulang di JS asal).
//! ponytail: satu Client per panggilan (sama seperti fetch() JS); pool global bila perlu.

use anyhow::{anyhow, Result};

/// GET JSON; error bodies dibaca sebagai teks (sam persis pesan error JS `Failed to ...: ${error}`).
pub async fn get_json(url: &str, headers: &[(&str, String)]) -> Result<serde_json::Value> {
    let mut req = reqwest::Client::new().get(url).header("Accept", "application/json");
    for (k, v) in headers { req = req.header(*k, v.clone()); }
    let resp = req.send().await?;
    if !resp.status().is_success() {
        let t = resp.text().await.unwrap_or_default();
        return Err(anyhow!("{}", t));
    }
    Ok(resp.json().await?)
}

/// POST form-urlencoded; kembalikan JSON atau teks error.
pub async fn post_form(url: &str, form: &[(&str, String)], extra_headers: &[(&str, String)]) -> Result<serde_json::Value> {
    let mut req = reqwest::Client::new().post(url)
        .header("Content-Type", "application/x-www-form-urlencoded")
        .header("Accept", "application/json")
        .form(form);
    for (k, v) in extra_headers { req = req.header(*k, v.clone()); }
    let resp = req.send().await?;
    if !resp.status().is_success() {
        let t = resp.text().await.unwrap_or_default();
        return Err(anyhow!("{}", t));
    }
    Ok(resp.json().await?)
}

/// POST JSON; kembalikan JSON atau teks error.
pub async fn post_json_req(url: &str, body: &serde_json::Value, headers: &[(&str, String)]) -> Result<serde_json::Value> {
    let mut req = reqwest::Client::new().post(url)
        .header("Content-Type", "application/json")
        .header("Accept", "application/json")
        .json(body);
    for (k, v) in headers { req = req.header(*k, v.clone()); }
    let resp = req.send().await?;
    if !resp.status().is_success() {
        let t = resp.text().await.unwrap_or_default();
        return Err(anyhow!("{}", t));
    }
    Ok(resp.json().await?)
}

/// URLSearchParams.toString() JS: encodeURIComponent per pasangan, join '&'.
/// (Ruang menjadi %20, bukan '+' — perilaku yang disengaja di codex/xai asal.)
pub fn encode_query(params: &[(&str, String)]) -> String {
    params.iter()
        .map(|(k, v)| format!("{}={}", url_encode_component(k), url_encode_component(v)))
        .collect::<Vec<_>>().join("&")
}

pub fn url_encode_component(s: &str) -> String {
    let mut out = String::new();
    for &b in s.as_bytes() {
        match b {
            b'A'..=b'z' if b.is_ascii_alphanumeric() => out.push(b as char),
            b'-' | b'_' | b'.' | b'~' | b'!' | b'\'' | b'(' | b')' | b'*' => out.push(b as char),
            _ => out.push_str(&format!("%{:02X}", b)),
        }
    }
    out
}

/// base64 standar (Buffer.from().toString("base64")) untuk header Basic iFlow.
pub fn base64_std(data: &[u8]) -> String {
    const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::new();
    for chunk in data.chunks(3) {
        let b = [chunk[0], *chunk.get(1).unwrap_or(&0), *chunk.get(2).unwrap_or(&0)];
        out.push(T[(b[0] >> 2) as usize] as char);
        out.push(T[(((b[0] & 3) << 4) | (b[1] >> 4)) as usize] as char);
        out.push(if chunk.len() > 1 { T[(((b[1] & 15) << 2) | (b[2] >> 6)) as usize] as char } else { '=' });
        out.push(if chunk.len() > 2 { T[(b[2] & 63) as usize] as char } else { '=' });
    }
    out
}
