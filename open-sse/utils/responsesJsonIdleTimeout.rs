//! port dari 9router `open-sse/utils/responsesJsonIdleTimeout.js` — 1:1.
//!
//! `RESPONSES_JSON_IDLE_TIMEOUT_MS` kini ter-hoist di
//! `config/runtimeConfig.rs` (sumber tunggal `envMs`); fungsi lokal di
//! bawah delegasi ke sana agar pemanggil lama tetap jalan.
//! `reader.read()`/deadline-race asal dipetakan ke future generik +
//! `tokio::time::timeout`; cancel saat timeout meniru `reader.cancel(error)`.

#![allow(dead_code)]

use std::fmt;
use std::future::Future;

/// `RESPONSES_JSON_IDLE_TIMEOUT_MS` (runtimeConfig.js asal):
/// `envMs("RESPONSES_JSON_IDLE_TIMEOUT_MS", 120 * 1000)`.
pub fn responses_json_idle_timeout_ms() -> u64 {
    crate::open_sse_config_runtime_config::responses_json_idle_timeout_ms()
}

/// Error `ResponsesJsonIdleTimeoutError` asal.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResponsesJsonIdleTimeoutError(pub String);

impl ResponsesJsonIdleTimeoutError {
    pub fn new() -> Self {
        ResponsesJsonIdleTimeoutError(
            "Upstream Responses stream stalled while preparing JSON".to_string(),
        )
    }
}

impl fmt::Display for ResponsesJsonIdleTimeoutError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.0)
    }
}

impl std::error::Error for ResponsesJsonIdleTimeoutError {}

/// `readResponsesJsonChunk(reader)` asal: race `read()` vs deadline;
/// saat deadline menang, error dilempar (reader.cancel di asal).
pub async fn read_responses_json_chunk<Fut, T>(read_future: Fut) -> Result<T, ResponsesJsonIdleTimeoutError>
where
    Fut: Future<Output = T>,
{
    match tokio::time::timeout(
        std::time::Duration::from_millis(responses_json_idle_timeout_ms()),
        read_future,
    )
    .await
    {
        Ok(value) => Ok(value),
        Err(_) => Err(ResponsesJsonIdleTimeoutError::new()),
    }
}

pub fn module_name() -> &'static str {
    "open-sse/utils/responsesJsonIdleTimeout.js"
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn ready_future_resolves_and_error_message_matches() {
        let out = read_responses_json_chunk(async { 42 }).await.unwrap();
        assert_eq!(out, 42);
        assert_eq!(
            ResponsesJsonIdleTimeoutError::new().0,
            "Upstream Responses stream stalled while preparing JSON"
        );
    }
}
