//! Port dari 9router `open-sse/executors/chatgpt-web/imageGen.js` (401 baris).
//!
//!ponytail (browser fail-closed): gambar picture_v2 in-page butuh halaman
//! Playwright — `generate_chat_gpt_web_image` menolak eksplisit. Konstanta
//! asal dipertahankan verbatim. Jalur HTTP yang setara ada di
//! `imageGenHttp.rs` (dipakai executor sebagai jalur utama).

#![allow(dead_code)]

use super::firstParty::{ensure_first_party_bridge, FIRST_PARTY_PAGE_UNAVAILABLE};

/// `MAX_SSE_BYTES` asal.
pub const MAX_SSE_BYTES: usize = 16 * 1024 * 1024;
/// `MAX_CONVERSATION_BYTES` asal.
pub const MAX_CONVERSATION_BYTES: usize = 32 * 1024 * 1024;
/// `POLL_INITIAL_WAIT_MS` asal.
pub const POLL_INITIAL_WAIT_MS: u64 = 8_000;
/// `POLL_INTERVAL_MS` asal.
pub const POLL_INTERVAL_MS: u64 = 5_000;
/// `POLL_TIMEOUT_MS` asal.
pub const POLL_TIMEOUT_MS: u64 = 240_000;

/// Pola content-policy asal (direplikasi sebagai cek substring manual di
/// `imageGenHttp.rs::content_policy_match`; dipertahankan di sini sebagai
/// dokumentasi konstanta).
pub const CONTENT_POLICY_NEEDLES: &[&str] = &[
    "content policy",
    "violate",
    "violated",
    "violation",
    "can't create",
    "cannot create",
    "i can't generate",
    "i cannot generate",
    "not able to create",
    "unable to create",
    "safety",
];

/// `ChatGptWebImageError` asal.
#[derive(Debug, Clone, PartialEq)]
pub struct ChatGptWebImageError {
    pub message: String,
    pub status: Option<u16>,
}

impl ChatGptWebImageError {
    pub fn new(message: impl Into<String>, status: u16) -> Self {
        ChatGptWebImageError {
            message: message.into(),
            status: Some(status),
        }
    }
}

impl std::fmt::Display for ChatGptWebImageError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.message)
    }
}

impl std::error::Error for ChatGptWebImageError {}

/// Argumen `generateChatGptWebImage(page, {prompt, sizeHint, signal, log})` asal.
#[derive(Debug, Clone)]
pub struct GenerateImageOptions {
    pub prompt: String,
    pub size_hint: Option<String>,
}

/// `generateChatGptWebImage(page, options)` asal — fail-closed tanpa page.
pub async fn generate_chat_gpt_web_image(
    options: &GenerateImageOptions,
) -> Result<(String, String), String> {
    let _ = ensure_first_party_bridge().await?;
    // ponytail: titik fail-closed sama dengan ensureFirstPartyBridge di asal;
    // pemanggil (executor) memakai jalur HTTP sebagai jalur utama.
    let _ = options;
    Err(FIRST_PARTY_PAGE_UNAVAILABLE.to_string())
}

pub fn module_name() -> &'static str {
    "open-sse/executors/chatgpt-web/imageGen.js"
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn image_gen_fails_closed() {
        let err = generate_chat_gpt_web_image(&GenerateImageOptions {
            prompt: "a cat".into(),
            size_hint: None,
        })
        .await
        .unwrap_err();
        assert!(err.contains("browser page"), "{err}");
    }
}
