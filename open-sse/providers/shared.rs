//! Port dari 9router `open-sse/providers/shared.js` (132 baris) — parsial untuk scope github.
//!
//! `executors/github.js` asal hanya memakai `ANTHROPIC_API_VERSION` dari
//! module ini, jadi hanya konstanta itu yang diport di sini. Sisa asal
//! (`mapStainlessOs`/`mapStainlessArch`, `CLAUDE_CLI_VERSION`,
//! `CLAUDE_CODE_ENTRYPOINT`, `CLAUDE_API_HEADERS`, `CLAUDE_CLI_SPOOF_HEADERS`,
//! `wantsThinkingSummaries`, `selectAnthropicBeta`, `mergeAnthropicBeta`,
//! `KIMI_CODING_BASE_URL`, `OPENAI_COMPAT_BASE`, `ANTHROPIC_COMPAT_BASE`,
//! konstanta Antigravity, `ANTIGRAVITY_OAUTH_CLIENT`, `GOOGLE_OAUTH_CLIENT`,
//! `OPENCODE_CONSOLE_OAUTH`) belum diport.
//! ponytail: port sisanya saat executor/provider lain yang memakainya masuk.
//!
//! Catatan: `executors/base.rs` sudah mendefinisikan konstanta yang sama
//! (`ANTHROPIC_API_VERSION`, `OPENAI_COMPAT_BASE`, `ANTHROPIC_COMPAT_BASE`)
//! untuk jalur anthropic-compatible-nya; nilai identik, jadi tidak konflik.

#![allow(dead_code)]

/// `ANTHROPIC_API_VERSION` (providers/shared.js asal).
pub const ANTHROPIC_API_VERSION: &str = "2023-06-01";

pub fn module_name() -> &'static str {
    "open-sse/providers/shared.js"
}
