//! Port dari 9router `open-sse/utils/clientDetector.js` (66 baris).
//! Mapping nama JS->Rust: `detectClientTool` -> `detect_client_tool`,
//! `isNativePassthrough` -> `is_native_passthrough`.
//!
//! Format headers di Rust: `&Map<String,String>` (serde_json object dengan
//! nilai string, key lowercase). Alasan memilih ini ketimbang `&HeaderMap`
//! axum: pemanggil `handle_chat_core` saat ini tidak membawa raw headers
//! HTTP — hanya `credentials` Value (lihat `open-sse/handlers/chatCore.rs`
//! doc ponytail). Asal menaruh headers client di `credentials.rawHeaders`
//! (chatCore.js:186) sebelum deteksi; di Rust caller mengoper map yang sama
//! dari `credentials["rawHeaders"]` tanpa mengubah signature publik handler
//! di slice ini. `ponytail:` saat handler mendapat `&HeaderMap` nyata,
//! konversi ke map ini di titik panggilan (invalid UTF-8 header dibuang lorong,
//! sama seperti asal object string JS) dan signature fungsi tidak berubah.

use serde_json::Value;

/// `NATIVE_PAIRS` asal: CLI tool -> provider ID yang "native" untuknya.
fn native_pairs(client_tool: &str) -> Option<&'static [&'static str]> {
    match client_tool {
        "claude" => Some(&["claude", "anthropic"]),
        "gemini-cli" => Some(&["gemini-cli"]),
        "antigravity" => Some(&["antigravity"]),
        "codex" => Some(&["codex"]),
        _ => None,
    }
}

/// Baca header string lowercase dari map; key absen atau non-string -> "" persis
/// `headers[key] || ""` asal.
fn header(headers: &serde_json::Map<String, Value>, key: &str) -> String {
    headers.get(key).and_then(Value::as_str).unwrap_or("").to_ascii_lowercase()
}

/// `detectClientTool(headers, body)` — Detect which CLI tool is making the
/// request: "claude" | "gemini-cli" | "antigravity" | "codex" |
/// "github-copilot" | "deepseek-tui" | null. `headers` adalah map lowercase
/// asal (nilai JS `headers` adalah object Node dengan key lowercase);
/// lookup "x-initiator" juga mencoba key "X-Initiator" persis asal.
pub fn detect_client_tool(
    headers: &serde_json::Map<String, Value>,
    body: &Value,
) -> Option<&'static str> {
    let ua = header(headers, "user-agent");
    let x_app = header(headers, "x-app");
    let openai_intent = header(headers, "openai-intent");
    let mut initiator = header(headers, "x-initiator");
    if initiator.is_empty() {
        initiator = header(headers, "X-Initiator");
    }
    let originator = header(headers, "originator");

    // Antigravity: detected via body field (not header)
    if body.get("userAgent").and_then(Value::as_str) == Some("antigravity") {
        return Some("antigravity");
    }

    // GitHub Copilot / OAI compatible extension using Copilot chat headers
    if ua.contains("githubcopilotchat") || openai_intent == "conversation-panel" || initiator == "user" {
        return Some("github-copilot");
    }

    // Claude Code / Claude CLI
    if ua.contains("claude-cli") || ua.contains("claude-code") || x_app == "cli" {
        return Some("claude");
    }

    // Gemini CLI
    if ua.contains("gemini-cli") {
        return Some("gemini-cli");
    }

    // Codex CLI/Desktop — codex-tui is the current Rust CLI, codex-cli/codex_cli_rs legacy;
    // `codex_exec/<ver>` is the Codex 0.179+ exec UA; Desktop identifies via UA
    // "Codex Desktop" or originator "codex_work_desktop".
    if ua.contains("codex-tui")
        || ua.contains("codex-cli")
        || ua.contains("codex_cli_rs")
        || ua.contains("codex_exec")
        || ua.contains("codex desktop")
        || originator.starts_with("codex_")
    {
        return Some("codex");
    }

    // DeepSeek TUI
    if ua.contains("deepseek-tui") {
        return Some("deepseek-tui");
    }

    None
}

/// `isNativePassthrough(clientTool, provider)` — Check if this CLI tool +
/// provider pair should be passed through losslessly. Mendukung varian
/// `anthropic-compatible-*` persis asal (prefix dicek `anthropic-compatible`,
/// dinormalisasi ke "anthropic").
pub fn is_native_passthrough(client_tool: Option<&str>, provider: &str) -> bool {
    let Some(client_tool) = client_tool else {
        return false;
    };
    let Some(native_providers) = native_pairs(client_tool) else {
        return false;
    };
    let normalized_provider = if provider.starts_with("anthropic-compatible") {
        "anthropic"
    } else {
        provider
    };
    native_providers.iter().any(|p| *p == normalized_provider)
}

pub fn module_name() -> &'static str {
    "open-sse/utils/clientDetector.js"
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn headers(pairs: &[(&str, &str)]) -> serde_json::Map<String, Value> {
        let mut m = serde_json::Map::new();
        for (k, v) in pairs {
            m.insert(k.to_string(), json!(v));
        }
        m
    }

    #[test]
    fn detect_client_tool_branches() {
        let empty = Value::Object(headers(&[]));
        assert_eq!(
            detect_client_tool(&headers(&[("user-agent", "claude-cli/2.0")]), &empty),
            Some("claude")
        );
        assert_eq!(
            detect_client_tool(&headers(&[("x-app", "CLI")]), &empty),
            Some("claude")
        );
        assert_eq!(
            detect_client_tool(&headers(&[("user-agent", "Gemini-CLI/1")]), &empty),
            Some("gemini-cli")
        );
        assert_eq!(
            detect_client_tool(&headers(&[("user-agent", "codex-tui/1")]), &empty),
            Some("codex")
        );
        assert_eq!(
            detect_client_tool(&headers(&[("originator", "codex_work_desktop")]), &empty),
            Some("codex")
        );
        assert_eq!(
            detect_client_tool(&headers(&[("user-agent", "DeepSeek-TUI/1")]), &empty),
            Some("deepseek-tui")
        );
        assert_eq!(
            detect_client_tool(&headers(&[("openai-intent", "conversation-panel")]), &empty),
            Some("github-copilot")
        );
        // antigravity dari body menang atas semua header.
        assert_eq!(
            detect_client_tool(
                &headers(&[("user-agent", "claude-cli/2.0")]),
                &json!({"userAgent": "antigravity"}),
            ),
            Some("antigravity")
        );
    }

    #[test]
    fn is_native_passthrough_pairs() {
        assert!(is_native_passthrough(Some("claude"), "anthropic-compatible-foo"));
        assert!(is_native_passthrough(Some("claude"), "anthropic"));
        assert!(is_native_passthrough(Some("codex"), "codex"));
        assert!(!is_native_passthrough(Some("claude"), "openai"));
        assert!(!is_native_passthrough(None, "claude"));
        assert!(!is_native_passthrough(Some("deepseek-tui"), "deepseek"));
    }
}
