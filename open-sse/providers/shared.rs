//! Port dari 9router `open-sse/providers/shared.js` (132 baris) — parsial untuk scope github.
//!
//! `executors/github.js` asal hanya memakai `ANTHROPIC_API_VERSION` dari
//! module ini. Kini juga terport: `mapStainlessOs`/`mapStainlessArch`,
//! `CLAUDE_CLI_VERSION`, `CLAUDE_CODE_ENTRYPOINT`, `CLAUDE_CLI_SPOOF_HEADERS`
//! (dipakai quota auto-ping). Sisa asal (`CLAUDE_API_HEADERS`,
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

/// `mapStainlessOs()` asal — platform OS untuk fingerprint Stainless.
pub fn map_stainless_os() -> String {
    match std::env::consts::OS {
        "macos" => "MacOS".to_string(),
        "windows" => "Windows".to_string(),
        "linux" => "Linux".to_string(),
        "freebsd" => "FreeBSD".to_string(),
        other => format!("Other::{other}"),
    }
}

/// `mapStainlessArch()` asal.
pub fn map_stainless_arch() -> String {
    match std::env::consts::ARCH {
        "x86_64" => "x64".to_string(),
        "aarch64" => "arm64".to_string(),
        "x86" => "x86".to_string(),
        other => format!("other::{other}"),
    }
}

/// `CLAUDE_CLI_VERSION` asal (floor; nilai live dari npm — lihat header asal).
pub const CLAUDE_CLI_VERSION: &str = "2.1.337";

/// `CLAUDE_CODE_ENTRYPOINT` asal.
pub const CLAUDE_CODE_ENTRYPOINT: &str = "cli";

/// `CLAUDE_CLI_SPOOF_HEADERS` asal sebagai pasangan (nama, nilai)
/// berurutan — dipakai quota auto-ping Claude persis asal.
pub fn claude_cli_spoof_headers() -> Vec<(&'static str, String)> {
    vec![
        ("Anthropic-Version", ANTHROPIC_API_VERSION.to_string()),
        (
            "Anthropic-Beta",
            "claude-code-20250219,oauth-2025-04-20,interleaved-thinking-2025-05-14,context-management-2025-06-27,prompt-caching-scope-2026-01-05,advanced-tool-use-2025-11-20,effort-2025-11-24,structured-outputs-2025-12-15,fast-mode-2026-02-01,redact-thinking-2026-02-12,token-efficient-tools-2026-03-28".to_string(),
        ),
        ("Anthropic-Dangerous-Direct-Browser-Access", "true".to_string()),
        ("User-Agent", format!("claude-cli/{CLAUDE_CLI_VERSION} (external, sdk-cli)")),
        ("X-App", "cli".to_string()),
        ("X-Stainless-Helper-Method", "stream".to_string()),
        ("X-Stainless-Retry-Count", "0".to_string()),
        ("X-Stainless-Runtime-Version", "v24.14.0".to_string()),
        ("X-Stainless-Package-Version", "0.80.0".to_string()),
        ("X-Stainless-Runtime", "node".to_string()),
        ("X-Stainless-Lang", "js".to_string()),
        ("X-Stainless-Arch", map_stainless_arch()),
        ("X-Stainless-Os", map_stainless_os()),
        ("X-Stainless-Timeout", "600".to_string()),
    ]
}

pub fn module_name() -> &'static str {
    "open-sse/providers/shared.js"
}
