//! ponytail: klien minimal, belum ada retry/auth header; naikkan ke store sesi saat halaman login dihubungkan.

use std::fmt;

use gloo_net::http::Request;
use serde_json::Value;

#[derive(Debug)]
pub enum ApiError {
    Status(u16, String),
    Network(String),
    Decode(String),
}

impl fmt::Display for ApiError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ApiError::Status(code, body) => write!(f, "HTTP {code}: {body}"),
            ApiError::Network(msg) => write!(f, "network: {msg}"),
            ApiError::Decode(msg) => write!(f, "decode: {msg}"),
        }
    }
}

impl std::error::Error for ApiError {}

async fn finish(resp: gloo_net::http::Response) -> Result<Value, ApiError> {
    let status = resp.status();
    if (200..300).contains(&status) {
        resp.json::<Value>()
            .await
            .map_err(|e| ApiError::Decode(e.to_string()))
    } else {
        let body = resp.text().await.unwrap_or_default();
        Err(ApiError::Status(status, body))
    }
}

pub async fn get_json(path: &str) -> Result<Value, ApiError> {
    let resp = Request::get(path)
        .send()
        .await
        .map_err(|e| ApiError::Network(e.to_string()))?;
    finish(resp).await
}

/// Array dari respons: array langsung, atau objek dengan field `key`.
/// ponytail: backend membalas bentuk campuran (`[]` vs `{"combos":[...]}`); helper ini menyatukannya.
pub async fn get_array(path: &str, key: &str) -> Result<Vec<Value>, ApiError> {
    let v = get_json(path).await?;
    match v {
        Value::Array(items) => Ok(items),
        Value::Object(mut m) => match m.remove(key) {
            Some(Value::Array(items)) => Ok(items),
            _ => Ok(Vec::new()),
        },
        _ => Ok(Vec::new()),
    }
}

pub async fn post_json(path: &str, body: &Value) -> Result<Value, ApiError> {
    let resp = Request::post(path)
        .header("content-type", "application/json")
        .json(body)
        .map_err(|e| ApiError::Network(e.to_string()))?
        .send()
        .await
        .map_err(|e| ApiError::Network(e.to_string()))?;
    finish(resp).await
}

pub async fn put_json(path: &str, body: &Value) -> Result<Value, ApiError> {
    let resp = Request::put(path)
        .header("content-type", "application/json")
        .json(body)
        .map_err(|e| ApiError::Network(e.to_string()))?
        .send()
        .await
        .map_err(|e| ApiError::Network(e.to_string()))?;
    finish(resp).await
}

pub async fn delete_json(path: &str) -> Result<Value, ApiError> {
    let resp = Request::delete(path)
        .send()
        .await
        .map_err(|e| ApiError::Network(e.to_string()))?;
    finish(resp).await
}

/// Stream SSE: panggil `on_data` untuk tiap blok `data: ...` (tanpa prefix),
/// blok dipisah baris kosong. Komentar `: ping` server diabaikan.
/// ponytail: parser blok sederhana; payload JSON berisi `\n\n` di string tidak didukung (format server saat ini aman).
pub async fn stream_sse<F: FnMut(&str)>(path: &str, mut on_data: F) -> Result<(), ApiError> {
    use wasm_bindgen::JsCast;
    use wasm_bindgen_futures::JsFuture;

    let resp = Request::get(path)
        .send()
        .await
        .map_err(|e| ApiError::Network(e.to_string()))?;
    if !(200..300).contains(&resp.status()) {
        return Err(ApiError::Status(resp.status(), resp.text().await.unwrap_or_default()));
    }
    let body = resp
        .body()
        .ok_or_else(|| ApiError::Network("empty body".into()))?;
    let reader_obj = body.get_reader();
    let reader = reader_obj
        .dyn_into::<web_sys::ReadableStreamDefaultReader>()
        .map_err(|e| ApiError::Network(format!("{e:?}")))?;
    let decoder = web_sys::TextDecoder::new().map_err(|e| ApiError::Network(format!("{e:?}")))?;
    let mut buffer = String::new();
    loop {
        let chunk = JsFuture::from(reader.read()).await.map_err(|e| ApiError::Network(format!("{e:?}")))?;
        let result = chunk
            .dyn_into::<web_sys::ReadableStreamReadResult>()
            .map_err(|e| ApiError::Decode(format!("{e:?}")))?;
        if result.get_done().unwrap_or(false) {
            break;
        }
        let bytes = result
            .get_value()
            .dyn_into::<js_sys::Uint8Array>()
            .map_err(|e| ApiError::Decode("not bytes".into()))?
            .to_vec();
        let text = decoder
            .decode_with_u8_array(&bytes)
            .map_err(|e| ApiError::Decode(format!("{e:?}")))?;
        buffer.push_str(&text);
        while let Some(idx) = buffer.find("\n\n") {
            let block: String = buffer.drain(..idx + 2).collect();
            for line in block.trim_end().lines() {
                let line = line.strip_suffix('\r').unwrap_or(line);
                if let Some(data) = line.strip_prefix("data:") {
                    on_data(data.trim_start_matches(' '));
                }
            }
        }
    }
    Ok(())
}
