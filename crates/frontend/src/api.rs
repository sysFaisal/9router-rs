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
