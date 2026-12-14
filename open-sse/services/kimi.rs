//! Port dari 9router `open-sse/services/kimi.js`.
//!
//! Konstanta platform Kimi + helper deteksi/probe API key. `FORMATS` asal
//! (`../translator/formats.js`) dibaca dari konstanta `crate::open_sse_translator`
//! bila terdaftar di crate root; di tree ini crate translator terdaftar
//! (`src/main.rs`), jadi path absolut dipakai. `ROLE.USER` dari
//! `translator/schema/roles.js` juga lewat crate path yang sama.

#![allow(dead_code)]

use serde_json::{json, Value as JsonValue};

fn kimi_code_api_key_prefix() -> &'static str {
    KIMI_CODE_API_KEY_PREFIX
}

/// `KIMI_CODE_API_KEY_PREFIX`.
pub const KIMI_CODE_API_KEY_PREFIX: &str = "sk-kimi-";

/// `KIMI_PLATFORM_BASE_URL`.
pub const KIMI_PLATFORM_BASE_URL: &str = "https://api.moonshot.ai";

/// `KIMI_PLATFORM_ENDPOINTS` — kunci format (`FORMATS` asal) -> endpoint platform.
/// Nilai persis asal: `${KIMI_PLATFORM_BASE_URL}/v1/chat/completions` untuk
/// `openai`, `/anthropic/v1/messages` untuk `claude`, `/v1/responses` untuk
/// `openai-responses`.
pub fn kimi_platform_endpoint(format: &str) -> Option<&'static str> {
    match format {
        crate::open_sse_translator::FORMATS::OPENAI => {
            Some("https://api.moonshot.ai/v1/chat/completions")
        }
        crate::open_sse_translator::FORMATS::CLAUDE => {
            Some("https://api.moonshot.ai/anthropic/v1/messages")
        }
        crate::open_sse_translator::FORMATS::OPENAI_RESPONSES => {
            Some("https://api.moonshot.ai/v1/responses")
        }
        _ => None,
    }
}

/// Registry platform per format untuk pemanggil yang butuh seluruh map
/// (`KIMI_PLATFORM_ENDPOINTS` asal). Di Rust berupa accessor per format di
/// atas agar tidak ada alokasi; urutan key mengikuti object asal.
pub fn kimi_platform_endpoints() -> [(&'static str, &'static str); 3] {
    [
        (
            crate::open_sse_translator::FORMATS::OPENAI,
            "https://api.moonshot.ai/v1/chat/completions",
        ),
        (
            crate::open_sse_translator::FORMATS::CLAUDE,
            "https://api.moonshot.ai/anthropic/v1/messages",
        ),
        (
            crate::open_sse_translator::FORMATS::OPENAI_RESPONSES,
            "https://api.moonshot.ai/v1/responses",
        ),
    ]
}

/// `KIMI_PLATFORM_MODELS_URL` = `${KIMI_PLATFORM_BASE_URL}/v1/models`.
pub const KIMI_PLATFORM_MODELS_URL: &str = "https://api.moonshot.ai/v1/models";

/// `KIMI_VALIDATION_MODEL`.
pub const KIMI_VALIDATION_MODEL: &str = "kimi-latest";

/// `isKimiPlatformApiKey(apiKey)`: string non-kosong dan bukan prefix code key.
pub fn is_kimi_platform_api_key(api_key: &str) -> bool {
    !api_key.is_empty() && !api_key.starts_with(kimi_code_api_key_prefix())
}

/// `isKimiApiKeyAccepted(status)`: `status !== 401 && status !== 403`.
pub fn is_kimi_api_key_accepted(status: u16) -> bool {
    status != 401 && status != 403
}

/// `createKimiApiKeyProbe(apiKey)` — keterangan probe validasi key:
/// `{ url, options }` persis asal. Key platform -> GET models dengan Bearer;
/// selain itu -> POST ke `PROVIDERS.kimi.baseUrl` registry dengan x-api-key
/// dan body validasi `kimi-latest` (role dari `ROLE.USER` schema asal).
pub fn create_kimi_api_key_probe(api_key: &str) -> JsonValue {
    if is_kimi_platform_api_key(api_key) {
        return json!({
            "url": KIMI_PLATFORM_MODELS_URL,
            "options": {
                "method": "GET",
                "headers": { "Authorization": format!("Bearer {api_key}") },
            },
        });
    }
    let base_url = crate::registry::by_id("kimi")
        .and_then(|def| def.transport_base_url())
        .unwrap_or("");
    let body = json!({
        "model": KIMI_VALIDATION_MODEL,
        "max_tokens": 1,
        "messages": [{ "role": crate::open_sse_translator::schema::ROLE::USER, "content": "test" }],
    });
    json!({
        "url": base_url,
        "options": {
            "method": "POST",
            "headers": {
                "x-api-key": api_key,
                "anthropic-version": "2023-06-01",
                "content-type": "application/json",
            },
            "body": serde_json::to_string(&body).unwrap_or_default(),
        },
    })
}

pub fn module_name() -> &'static str {
    "open-sse/services/kimi.js"
}
