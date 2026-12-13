//! port dari 9router src/lib/oauth/providers/minimax-code-global.js
//!
//! MiniMax Code, international site (account.minimax.io). Factory di
//! minimax-code-shared.rs.

#![allow(non_snake_case)]

use ::anyhow::Result;

use crate::oauth::providers::minimax_code_shared::{create_minimax_code_provider, MinimaxCodeProvider, MINIMAX_CODE_SITES_GLOBAL_ACCOUNT};

/// flowType provider asal.
pub const FLOW_TYPE: &str = "device_code";

/// Provider global default (export default asal).
pub fn provider() -> MinimaxCodeProvider {
    create_minimax_code_provider(MINIMAX_CODE_SITES_GLOBAL_ACCOUNT)
}

/// requestDeviceCode(config, codeChallenge)
pub async fn request_device_code(code_challenge: &str) -> Result<serde_json::Value> {
    provider().request_device_code(code_challenge).await
}

/// pollToken(config, deviceCode, codeVerifier, extraData)
pub async fn poll_token(device_code: &str, code_verifier: &str, extra: &serde_json::Value) -> Result<serde_json::Value> {
    provider().poll_token(device_code, code_verifier, extra).await
}

/// mapTokens(data)
pub fn map_tokens(data: &serde_json::Value) -> serde_json::Value {
    provider().map_tokens(data)
}
