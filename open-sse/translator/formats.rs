//! Port dari 9router `open-sse/translator/formats.js`.
//! Format identifiers + deteksi format dari endpoint.
//!
//! Perbedaan yang dipaksa bahasa: JS `FORMATS` adalah object; di Rust berupa
//! konstanta `&str` per key (nilai persis asal) di dalam modul `FORMATS`.

/// `FORMATS` (formats.js asal): format identifiers.
pub mod FORMATS {
    pub const OPENAI: &str = "openai";
    pub const OPENAI_RESPONSES: &str = "openai-responses";
    pub const OPENAI_RESPONSE: &str = "openai-response";
    pub const CLAUDE: &str = "claude";
    pub const GEMINI: &str = "gemini";
    pub const GEMINI_CLI: &str = "gemini-cli";
    pub const VERTEX: &str = "vertex";
    pub const CODEX: &str = "codex";
    pub const ANTIGRAVITY: &str = "antigravity";
    pub const KIRO: &str = "kiro";
    pub const CURSOR: &str = "cursor";
    pub const OLLAMA: &str = "ollama";
    pub const COMMANDCODE: &str = "commandcode";
}

#[path = "formats/claude.rs"]
pub mod claude;
#[path = "formats/gemini.rs"]
pub mod gemini;
#[path = "formats/maxTokens.rs"]
pub mod max_tokens;
#[path = "formats/openai.rs"]
pub mod openai;
#[path = "formats/responsesApi.rs"]
pub mod responses_api;

/// `detectFormatByEndpoint(pathname, body)` — Detect source format from request URL
/// pathname + body. Returns null to fall back to body-based detection.
pub fn detect_format_by_endpoint(pathname: &str, body: Option<&serde_json::Value>) -> Option<&'static str> {
    // /v1/responses is always openai-responses
    if pathname.contains("/v1/responses") {
        return Some(FORMATS::OPENAI_RESPONSES);
    }

    // /v1/messages is always Claude
    if pathname.contains("/v1/messages") {
        return Some(FORMATS::CLAUDE);
    }

    // /v1/chat/completions + input[] → treat as openai (Cursor CLI sends Responses body via chat endpoint)
    if pathname.contains("/v1/chat/completions")
        && body.and_then(|b| b.get("input")).is_some_and(|v| v.is_array())
    {
        return Some(FORMATS::OPENAI);
    }

    None
}
