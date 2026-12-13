//! port dari 9router src/lib/oauth/providers/qoder-cn.js
//!
//! Qoder CN — factory qoder yang sama dengan config CN.

#![allow(non_snake_case)]

use ::anyhow::Result;

use crate::oauth::constants::oauth::{qoder_cn_config, OAuthConfig};
use crate::oauth::providers::qoder::QoderProvider;

/// config provider (QODER_CN_CONFIG).
pub fn config() -> OAuthConfig { qoder_cn_config() }

/// createQoderProvider(QODER_CN_CONFIG) — export default asal.
pub fn provider() -> QoderProvider {
    QoderProvider::new(qoder_cn_config())
}

/// requestDeviceCode — delegasi ke factory qoder.
pub async fn request_device_code() -> Result<serde_json::Value> {
    provider().request_device_code().await
}
