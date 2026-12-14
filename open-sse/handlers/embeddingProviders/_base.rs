//! Port dari 9router `open-sse/handlers/embeddingProviders/_base.js` — 1:1.
//!
//! `bearerAuth(creds)` -> [`bearer_auth`]. Kredensial berupa
//! `serde_json::Value` (objek kredensial JS); kunci header selalu
//! `"Authorization"` dan nilai `Bearer ${apiKey || accessToken}` persis asal
//! (kredensial kosong tetap menghasilkan `Bearer ` — semantik `||` JS).
//!
//! Pemakaian lintas file di folder ini lewat path crate root
//! `crate::open_sse_handlers_embedding_providers_base::bearer_auth`.

#![allow(dead_code)]

use serde_json::{json, Value as JsonValue};

/// `bearerAuth(creds)` asal.
pub fn bearer_auth(credentials: &JsonValue) -> JsonValue {
    let token = credentials
        .get("apiKey")
        .filter(|v| !v.is_null() && **v != JsonValue::Bool(false))
        .filter(|v| !(v.as_str() == Some("")))
        .or_else(|| credentials.get("accessToken"))
        .and_then(|v| v.as_str())
        .unwrap_or("");
    json!({ "Authorization": format!("Bearer {token}") })
}

pub fn module_name() -> &'static str {
    "open-sse/handlers/embeddingProviders/_base.js"
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn open_sse_handlers_embedding_providers_base_bearer_auth() {
        assert_eq!(
            bearer_auth(&json!({ "apiKey": "k1", "accessToken": "t1" })),
            json!({ "Authorization": "Bearer k1" })
        );
        assert_eq!(
            bearer_auth(&json!({ "accessToken": "t1" })),
            json!({ "Authorization": "Bearer t1" })
        );
        assert_eq!(bearer_auth(&json!({})), json!({ "Authorization": "Bearer " }));
    }
}
