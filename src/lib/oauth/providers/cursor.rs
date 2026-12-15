//! port dari 9router src/lib/oauth/providers/cursor.js
//!
//! flowType import_token: token diekstrak dari SQLite lokal Cursor, tanpa
//! OAuth flow. Validasi format/import memakai `CursorService` (services).
//! mapTokens menyertakan dpopJwk bila `isDpopPrivateJwk`
//! (`crate::open_sse_utils_dpop::is_dpop_private_jwk`) lolos — persis asal.

#![allow(non_snake_case)]

use ::anyhow::Result;

use crate::oauth::constants::oauth::{cursor_config, OAuthConfig};
use crate::oauth::services::cursor::{CursorImportResult, CursorService};

/// flowType provider asal.
pub const FLOW_TYPE: &str = "import_token";

/// config provider (CURSOR_CONFIG).
pub fn config() -> OAuthConfig { cursor_config() }

/// validateImportToken(accessToken, machineId) — validasi format saja.
pub async fn validate_import_token(access_token: &str, machine_id: &str) -> Result<CursorImportResult> {
    CursorService::new().validate_import_token(access_token, machine_id).await
}

/// mapTokens(tokens) — asal menerima {accessToken, refreshToken, expiresIn,
/// machineId, dpopJwk}; dpopJwk dipertahankan hanya bila
/// `is_dpop_private_jwk` (open-sse/utils/dpop) lolos — persis asal.
pub fn map_tokens(tokens: &serde_json::Value) -> serde_json::Value {
    let mut psd = serde_json::json!({
        "machineId": tokens.get("machineId").cloned().unwrap_or(serde_json::Value::Null),
        "authMethod": "imported",
    });
    if crate::open_sse_utils_dpop::is_dpop_private_jwk(tokens.get("dpopJwk")) {
        if let Some(o) = psd.as_object_mut() {
            o.insert("dpopJwk".to_string(), tokens["dpopJwk"].clone());
        }
    }
    serde_json::json!({
        "accessToken": tokens.get("accessToken").cloned().unwrap_or(serde_json::Value::Null),
        "refreshToken": tokens.get("refreshToken").cloned().unwrap_or(serde_json::Value::Null),
        "expiresIn": tokens.get("expiresIn").and_then(|v| if v.is_null() { None } else { Some(v.clone()) }).unwrap_or(serde_json::json!(86400)),
        "providerSpecificData": psd,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn map_tokens_defaults_expiry() {
        let m = map_tokens(&serde_json::json!({ "accessToken": "t", "machineId": "m1" }));
        assert_eq!(m["accessToken"], "t");
        assert_eq!(m["expiresIn"], 86400);
        assert_eq!(m["providerSpecificData"]["machineId"], "m1");
        assert!(m["providerSpecificData"].get("dpopJwk").is_none());
    }

    #[test]
    fn map_tokens_preserves_valid_dpop_jwk_only() {
        let good = serde_json::json!({ "accessToken": "t", "machineId": "m1",
            "dpopJwk": { "kty": "EC", "crv": "P-256", "x": "ax", "y": "ay", "d": "ad" } });
        let m = map_tokens(&good);
        assert_eq!(m["providerSpecificData"]["dpopJwk"]["d"], "ad");
        let bad = serde_json::json!({ "accessToken": "t", "machineId": "m1",
            "dpopJwk": { "kty": "RSA", "n": "n", "e": "AQAB" } });
        let m2 = map_tokens(&bad);
        assert!(m2["providerSpecificData"].get("dpopJwk").is_none());
    }
}
