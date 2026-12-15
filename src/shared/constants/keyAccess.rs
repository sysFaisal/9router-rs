//! Port 1:1 dari 9router `src/shared/constants/keyAccess.js` (24 baris).
//!
//! Per-API-key access control: shared constants. Used by the engine
//! (src/sse/services/keyAccess.js), the DB repo, the /api/keys routes and the
//! Endpoint page.

#![allow(dead_code)]

use serde_json::{json, Value};

/// Upper bounds for one key's allow list. The API rejects input beyond these
/// (400) rather than truncating it, so a declared list is never silently cut.
pub const KEY_ACCESS_MAX_ENTRIES: usize = 200;
pub const KEY_ACCESS_MAX_ENTRY_LENGTH: usize = 256;

/// Every key — new, migrated, or restored from a backup without the field — is
/// unrestricted unless explicitly switched to restricted.
/// `KEY_ACCESS_UNRESTRICTED = Object.freeze({ restricted: false, allow: [] })`
/// asal; di Rust nilai JSON beku dibuat per panggilan (bukan referensi bersama).
pub fn key_access_unrestricted() -> Value {
    json!({ "restricted": false, "allow": [] })
}

/// /v1/models entry kinds whose "model" is the provider itself (search/fetch).
pub const KEY_ACCESS_PROVIDER_AS_MODEL_KINDS: [&str; 2] = ["webSearch", "webFetch"];

/// /v1/models owner tag for combo entries.
pub const KEY_ACCESS_COMBO_OWNER: &str = "combo";

/// Client-facing 403 message. Names only what the client itself sent: never
/// the key name or the key's allow list.
pub fn key_access_denied_message(requested: &str) -> String {
    format!("This API key is not allowed to use model \"{requested}\"")
}

pub fn module_name() -> &'static str {
    "src/shared/constants/keyAccess.js"
}
