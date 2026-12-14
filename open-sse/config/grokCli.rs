//! Port dari 9router `open-sse/config/grokCli.js` (slice grok-cli executor).
//!
//! ponytail (koordinator): file ini dideklarasikan lokal SATU tempat di
//! tree-root executors (`open-sse/executors/index.rs`, modul
//! `grok_cli_config`) karena belum terdaftar di `src/main.rs`; hoist ke
//! deklarasi crate root (`open_sse_config_grok_cli`) saat koordinator
//! menata, lalu ganti path import di `executors/grok-cli.rs`.

#![allow(dead_code)]

// cli-chat-proxy rejects older identities with HTTP 426. Keep this on a
// current @xai-official/grok release (1.0.44 as of 2026-10-01; minimum 1.0.13).
/// `GROK_CLI_VERSION` (grokCli.js).
pub const GROK_CLI_VERSION: &str = "1.0.44";
/// `GROK_CLI_MODEL` (grokCli.js).
pub const GROK_CLI_MODEL: &str = "grok-build";
/// `GROK_CLI_BASE_URL` (grokCli.js).
pub const GROK_CLI_BASE_URL: &str = "https://cli-chat-proxy.grok.com/v1";
/// `GROK_CLI_CLIENT_IDENTIFIER` (grokCli.js).
pub const GROK_CLI_CLIENT_IDENTIFIER: &str = "grok-shell";
/// `GROK_CLI_USER_AGENT` (grokCli.js).
pub fn grok_cli_user_agent() -> String {
    format!("grok-shell/{GROK_CLI_VERSION} (linux; x86_64)")
}
/// `GROK_CLI_PAGER_USER_AGENT` (grokCli.js).
pub fn grok_cli_pager_user_agent() -> String {
    format!("grok-pager/{GROK_CLI_VERSION} grok-shell/{GROK_CLI_VERSION} (linux; x86_64)")
}

/// `supportsGrokCliReasoningEffort(model)` — pola `/^grok-4\.5(?:$|-)/`
/// atas `String(model || "")`, diterjemahkan manual tanpa crate regex.
pub fn supports_grok_cli_reasoning_effort(model: Option<&str>) -> bool {
    let model = model.unwrap_or("");
    match model.strip_prefix("grok-4.5") {
        Some(rest) => rest.is_empty() || rest.starts_with('-'),
        None => false,
    }
}

pub fn module_name() -> &'static str {
    "open-sse/config/grokCli.js"
}
