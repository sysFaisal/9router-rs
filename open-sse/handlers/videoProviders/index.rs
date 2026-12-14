//! Port dari 9router `open-sse/handlers/videoProviders/index.js` — 1:1.
//! Video provider adapters registry.
//!
//! Default (no adapter) = xAI shape: raw body forwarded to {baseUrl}/{action},
//! polled at {baseUrl}/{id}, upstream JSON passed through verbatim.
//! A provider only needs an adapter when its wire format differs from that.
//!
//! ponytail (bentuk adapter): JS object adapter (`{ buildRequest,
//! transformResponse? }`) menjadi enum [`VideoAdapter`] di sini; pemanggil
//! (`videoCore`) match pada varian — tidak ada vtable/dispatch dinamis.

#![allow(dead_code)]

use serde_json::Value as JsonValue;

use crate::registry::Value as RegistryValue;

/// Adapter video konkret (padanan object JS).
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum VideoAdapter {
    Openrouter,
    Vertex,
}

/// `getVideoAdapter(provider)` asal.
pub fn get_video_adapter(provider: &str) -> Option<VideoAdapter> {
    match provider {
        "openrouter" => Some(VideoAdapter::Openrouter),
        "vertex" => Some(VideoAdapter::Vertex),
        _ => None,
    }
}

/// `adapter.buildRequest(...)` asal — dispatch per varian.
impl VideoAdapter {
    pub async fn build_request(
        &self,
        config: &RegistryValue,
        action: Option<&str>,
        request_id: Option<&str>,
        raw_body: Option<&[u8]>,
        content_type: Option<&str>,
        idempotency_key: Option<&str>,
        credentials: &JsonValue,
        token: Option<&str>,
    ) -> VideoRequestPlan {
        let _ = idempotency_key; // JS adapter tidak meneruskan Idempotency-Key.
        match self {
            VideoAdapter::Openrouter => {
                match crate::open_sse_handlers_video_providers_openrouter::build_request(
                    config,
                    action,
                    request_id,
                    raw_body.map(|b| b.to_vec()),
                    content_type,
                    token,
                ) {
                    crate::open_sse_handlers_video_providers_openrouter::VideoPlan::Request { method, url, headers, body } => {
                        VideoRequestPlan::Request { method, url, headers, body }
                    }
                    crate::open_sse_handlers_video_providers_openrouter::VideoPlan::Error(e) => VideoRequestPlan::Error(e),
                }
            }
            VideoAdapter::Vertex => {
                match crate::open_sse_handlers_video_providers_vertex::build_request(
                    config,
                    action,
                    request_id,
                    raw_body,
                    content_type,
                    credentials,
                )
                .await
                {
                    crate::open_sse_handlers_video_providers_vertex::VideoPlan::Request { method, url, headers, body } => {
                        VideoRequestPlan::Request { method, url, headers, body }
                    }
                    crate::open_sse_handlers_video_providers_vertex::VideoPlan::Error(e) => VideoRequestPlan::Error(e),
                }
            }
        }
    }

    /// `adapter.transformResponse` asal (hanya Vertex).
    pub fn transform_response(&self, body: &JsonValue) -> Option<JsonValue> {
        match self {
            VideoAdapter::Vertex => Some(crate::open_sse_handlers_video_providers_vertex::transform_response(body)),
            VideoAdapter::Openrouter => None,
        }
    }
}

/// Rencana request lintas-adapter.
#[derive(Debug, Clone)]
pub enum VideoRequestPlan {
    Request {
        method: String,
        url: String,
        headers: Vec<(String, String)>,
        body: Option<Vec<u8>>,
    },
    Error(String),
}

pub fn module_name() -> &'static str {
    "open-sse/handlers/videoProviders/index.js"
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn adapter_lookup() {
        assert_eq!(get_video_adapter("openrouter"), Some(VideoAdapter::Openrouter));
        assert_eq!(get_video_adapter("vertex"), Some(VideoAdapter::Vertex));
        assert_eq!(get_video_adapter("xai"), None);
    }
}
