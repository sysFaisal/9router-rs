//! port dari 9router src/lib/oauth/providers/cursor.js
//!
//! flowType import_token: token diekstrak dari SQLite lokal Cursor, tanpa
//! OAuth flow. Validasi format/import memakai `CursorService` (services).
//! Catatan asal: mapTokens menyertakan dpopJwk bila `isDpopPrivateJwk`
//! (open-sse/utils/dpop.js) lolos — util itu belum terport di tree Rust ini,
//! jadi cabang dpop dikecualikan secara eksplisit (lihat map_tokens).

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
/// machineId, dpopJwk}. Cabang dpopJwk (`isDpopPrivateJwk` dari open-sse)
/// TIDAK diport: util DPoP belum ada di tree oauth Rust; koordinator perlu
/// menyediakan padanannya sebelum cabang itu bisa diaktifkan.
pub fn map_tokens(tokens: &serde_json::Value) -> serde_json::Value {
    // ponytail: dpopJwk dikecualikan sampai open-sse/utils/dpop terport;
    // upgrade path: tambahkan is_dpop_private_jwk lalu spread di sini.
    serde_json::json!({
        "accessToken": tokens.get("accessToken").cloned().unwrap_or(serde_json::Value::Null),
        "refreshToken": tokens.get("refreshToken").cloned().unwrap_or(serde_json::Value::Null),
        "expiresIn": tokens.get("expiresIn").and_then(|v| if v.is_null() { None } else { Some(v.clone()) }).unwrap_or(serde_json::json!(86400)),
        "providerSpecificData": {
            "machineId": tokens.get("machineId").cloned().unwrap_or(serde_json::Value::Null),
            "authMethod": "imported",
        },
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
    }
}
