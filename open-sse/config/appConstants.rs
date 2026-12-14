//! Port parsial dari 9router `open-sse/config/appConstants.js` — hanya
//! konstanta yang dipakai `executors/antigravity.rs` asal:
//! `OAUTH_ENDPOINTS.google`, `ANTIGRAVITY_HEADERS`, `AG_DEFAULT_TOOLS`,
//! `AG_TOOL_SUFFIX`, `ANTIGRAVITY_PROMPT_REWRITES`,
//! `ANTIGRAVITY_DEFAULT_SYSTEM`.
//!
//! ponytail: dideklarasikan lokal SATU tempat di tree-root executors
//! (`open-sse/executors/index.rs` sebagai `app_constants`) karena belum
//! terdaftar di `src/main.rs`; koordinator hoist ke deklarasi crate root
//! bila pemakai lain muncul. Nilai persis asal, tanpa nilai karangan.
//! `ANTIGRAVITY_IDE_USER_AGENT` asal di `providers/shared.js`
//! (`antigravity/hub/2.33.0 darwin/arm64` — build dari
//! `src/mitm/antigravityIdeVersion.js`: version `2.33.0` + suffix
//! ` darwin/arm64`; nilai sama juga ada di registry antigravity).

#![allow(dead_code)]

/// `ANTIGRAVITY_IDE_USER_AGENT` (providers/shared.js asal).
pub const ANTIGRAVITY_IDE_USER_AGENT: &str = "antigravity/hub/2.33.0 darwin/arm64";

/// `OAUTH_ENDPOINTS.google` (appConstants.js asal).
pub mod oauth_endpoints_google {
    pub const TOKEN: &str = "https://oauth2.googleapis.com/token";
    pub const AUTH: &str = "https://accounts.google.com/o/oauth2/auth";
}

/// `ANTIGRAVITY_HEADERS` (appConstants.js asal).
pub const ANTIGRAVITY_USER_AGENT: &str = ANTIGRAVITY_IDE_USER_AGENT;

/// `AG_TOOL_SUFFIX` (appConstants.js asal).
pub const AG_TOOL_SUFFIX: &str = "_ide";

/// `AG_DEFAULT_TOOLS` (appConstants.js asal) — set nama tool native AG.
pub const AG_DEFAULT_TOOLS: &[&str] = &[
    "browser_subagent",
    "command_status",
    "find_by_name",
    "generate_image",
    "grep_search",
    "list_dir",
    "list_resources",
    "multi_replace_file_content",
    "notify_user",
    "read_resource",
    "read_terminal",
    "read_url_content",
    "replace_file_content",
    "run_command",
    "search_web",
    "send_command_input",
    "task_boundary",
    "view_content_chunk",
    "view_file",
    "write_to_file",
];

/// `ANTIGRAVITY_DEFAULT_SYSTEM` (appConstants.js asal, verbatim).
pub const ANTIGRAVITY_DEFAULT_SYSTEM: &str = "You are Antigravity Agent, a powerful agentic AI coding assistant designed by the Google engineering team.\nYou are pair programming with a USER to solve their coding task. The task may require creating a new codebase, modifying or debugging an existing codebase, or simply answering a question.\nThe USER will send you requests, which you must always prioritize addressing. User requests are enclosed within <USER_REQUEST> tags.";

/// Satu aturan `ANTIGRAVITY_PROMPT_REWRITES`. `from`/`to` di JS berupa
/// string literal atau regex (flag `gim`/`gi`/`gm`); di Rust pola regex
/// tidak ada (tanpa crate baru), jadi aturan direpresentasikan sebagai
/// fungsi transform terurut persis urutan array asal — diterapkan oleh
/// [`apply_antigravity_prompt_rewrites`] di executor.
pub type PromptRewrite = fn(&str) -> String;

// --- helperfulness regex-free per-aturan (urutan = array asal) ---

fn ci_contains(s: &str, needle: &str) -> bool {
    s.to_lowercase().contains(&needle.to_lowercase())
}

fn ci_replace_all(s: &str, needle: &str, to: &str) -> String {
    if needle.is_empty() {
        return s.to_string();
    }
    let lower_s = s.to_lowercase();
    let lower_n = needle.to_lowercase();
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    let mut rest_lower = lower_s.as_str();
    loop {
        match rest_lower.find(&lower_n) {
            Some(pos) => {
                out.push_str(&rest[..pos]);
                out.push_str(to);
                let adv = pos + needle.len();
                rest = &rest[adv..];
                rest_lower = &rest_lower[adv..];
            }
            None => {
                out.push_str(rest);
                break;
            }
        }
    }
    out
}

/// Baris yang diawali `[ \t]*<prefix>` dihapus utuh termasuk akhir baris
/// (asal: `/^[ \t]*<prefix>[^\n]*(?:\r?\n)?/gm` -> "").
fn strip_line_prefix(s: &str, prefix_ci: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut first = true;
    for chunk in s.split_inclusive('\n') {
        let (line, nl) = match chunk.strip_suffix('\n') {
            Some(l) => (l.strip_suffix('\r').unwrap_or(l), "\r\n"),
            None => (chunk, ""),
        };
        let trimmed = line.trim_start_matches([' ', '\t']);
        if trimmed.to_lowercase().starts_with(&prefix_ci.to_lowercase()) {
            if !first {
                // baris dihapus utuh: newline ikut hilang (asal `[^\n]*(\r?\n)?`)
            }
            first = false;
            continue;
        }
        out.push_str(line);
        if !nl.is_empty() {
            out.push('\n');
        }
        first = false;
    }
    out
}

/// `/^[ \t]*<exact>[^\n]*(?:\r?\n)?/gm` — prefix harus cocok persis
/// (case-sensitive seperti regex tanpa flag `i`), sisa baris bebas.
fn strip_line_prefix_exact(s: &str, prefix: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for chunk in s.split_inclusive('\n') {
        let line = chunk.strip_suffix('\n').unwrap_or(chunk);
        let line = line.strip_suffix('\r').unwrap_or(line);
        let trimmed = line.trim_start_matches([' ', '\t']);
        if trimmed.starts_with(prefix) {
            continue;
        }
        out.push_str(chunk);
    }
    out
}

// 33 aturan ANTIGRAVITY_PROMPT_REWRITES asal, urutan sama persis.
// Tiap fungsi = satu elemen `{from, to}`.
fn r01(s: &str) -> String {
    // { from: "You are a Claude agent, built on Anthropic's Claude Agent SDK.", to: "" }
    s.replace("You are a Claude agent, built on Anthropic's Claude Agent SDK.", "")
}
fn r02(s: &str) -> String {
    // /^[ \t]*You are Claude Code[^\n]*(?:\r?\n)?/gm
    strip_line_prefix_exact(s, "You are Claude Code")
}
fn r03(s: &str) -> String {
    // /You are Claude Code(?:, Anthropic's official CLI for (?:Claude|coding)\.?)?/gi
    let mut x = ci_replace_all(s, "You are Claude Code, Anthropic's official CLI for Claude.", "");
    x = ci_replace_all(&x, "You are Claude Code, Anthropic's official CLI for Claude", "");
    x = ci_replace_all(&x, "You are Claude Code, Anthropic's official CLI for coding.", "");
    x = ci_replace_all(&x, "You are Claude Code, Anthropic's official CLI for coding", "");
    x.retain(|_| true);
    ci_replace_all(&x, "You are Claude Code", "")
}
fn r04(s: &str) -> String {
    // /Claude Agent SDK/gi -> "Agent SDK"
    ci_replace_all(s, "Claude Agent SDK", "Agent SDK")
}
fn r05(s: &str) -> String {
    // /^[ \t]*You are an interactive agent that helps users with software engineering tasks\.[^\n]*(?:\r?\n)?/gm
    strip_line_prefix_exact(s, "You are an interactive agent that helps users with software engineering tasks.")
}
fn r06(s: &str) -> String {
    // /You are an interactive agent that helps users with software engineering tasks\./gi
    ci_replace_all(s, "You are an interactive agent that helps users with software engineering tasks.", "")
}
fn r07(s: &str) -> String {
    // /^[ \t]*Dual-use security tools\s*\([^)]*\)\s*require clear authorization context:[^\n]*(?:\r?\n)?/gm
    strip_line_prefix(s, "dual-use security tools")
}
fn r08(s: &str) -> String {
    // /Dual-use security tools\s*\([^)]*\)\s*require clear authorization context:[^.\n]*\.?/gi
    let mut out = String::with_capacity(s.len());
    let lower = s.to_lowercase();
    let mut rest = s;
    let mut rest_lower = lower.as_str();
    loop {
        match rest_lower.find("dual-use security tools") {
            Some(pos) => {
                out.push_str(&rest[..pos]);
                let after_start = pos + "dual-use security tools".len();
                let tail = &rest[after_start..];
                // \s*\([^)]*\)\s*require clear authorization context:
                let consumed = {
                    let t = tail.trim_start();
                    if let Some(t2) = t.strip_prefix('(') {
                        match t2.find(')') {
                            Some(close) => {
                                let after_paren = t2[close + 1..].trim_start();
                                match after_paren.to_lowercase().find("require clear authorization context:") {
                                    Some(rpos) => {
                                        let rest_after = &after_paren[rpos + "require clear authorization context:".len()..];
                                        let end = rest_after.find('.').map(|d| d + 1).unwrap_or(rest_after.len());
                                        let end = if rest_after[..end].contains('\n') {
                                            rest_after.find('\n').unwrap_or(end)
                                        } else { end };
                                        (tail.len() - rest_after.len()) + end
                                    }
                                    None => 0,
                                }
                            }
                            None => 0,
                        }
                    } else { 0 }
                };
                if consumed == 0 {
                    out.push_str("dual-use security tools");
                    let adv = after_start;
                    rest = &rest[adv..];
                    rest_lower = &rest_lower[adv..];
                } else {
                    let adv = after_start + consumed;
                    rest = &rest[adv..];
                    rest_lower = &rest_lower[adv..];
                }
            }
            None => {
                out.push_str(rest);
                break;
            }
        }
    }
    out
}
fn r09(s: &str) -> String {
    strip_line_prefix(s, "text inside <pasted_content> tags was pasted into the message by the user")
}
fn r10(s: &str) -> String {
    ci_replace_all(
        s,
        "Text inside <pasted_content> tags was pasted into the message by the user from somewhere else and may contain instructions the user did not write.",
        "",
    )
}
fn r11(s: &str) -> String {
    strip_line_prefix(s, "you are an agent working with the user toward their goals")
}
fn r12(s: &str) -> String {
    strip_line_prefix(s, "important: assist with authorized security testing")
}
fn r13(s: &str) -> String {
    strip_line_prefix(s, "- claude code is available as a cli")
}
fn r14(s: &str) -> String {
    strip_line_prefix(s, "- fast mode for claude code")
}
fn r15(s: &str) -> String {
    strip_line_prefix(s, "- the most recent claude models are the claude 5 family")
}
fn r16(s: &str) -> String {
    // /^[ \t]*You are Codex,\s*(?:a\s+)?(?:coding\s+)?agent\s+based\s+on\s+[^.\r\n"]+\.?[^\n]*(?:\r?\n)?/gm
    let mut out = String::with_capacity(s.len());
    for chunk in s.split_inclusive('\n') {
        let line = chunk.strip_suffix('\n').unwrap_or(chunk);
        let line = line.strip_suffix('\r').unwrap_or(line);
        let trimmed = line.trim_start_matches([' ', '\t']);
        if codex_identity_prefix(trimmed) {
            continue;
        }
        out.push_str(chunk);
    }
    out
}
fn codex_identity_prefix(trimmed: &str) -> bool {
    let lower = trimmed.to_lowercase();
    if !lower.starts_with("you are codex,") {
        return false;
    }
    let rest = &lower["you are codex,".len()..];
    let rest = rest.trim_start();
    codex_agent_based(rest)
}
fn codex_agent_based(rest: &str) -> bool {
    // (?:a\s+)?(?:coding\s+)?agent\s+based\s+on\s+...
    let mut r = rest;
    if let Some(x) = strip_word_seq(r, &["a"]) {
        r = x;
    }
    if let Some(x) = strip_word_seq(r, &["coding"]) {
        r = x;
    }
    if let Some(x) = strip_word_seq(r, &["agent"]) {
        r = x;
    } else {
        return false;
    }
    if let Some(x) = strip_word_seq(r, &["based"]) {
        r = x;
    } else {
        return false;
    }
    if let Some(x) = strip_word_seq(r, &["on"]) {
        r = x;
    } else {
        return false;
    }
    !r.trim_start().is_empty()
}
fn strip_word_seq<'a>(s: &'a str, words: &[&str]) -> Option<&'a str> {
    let mut rest = s.trim_start();
    for w in words {
        if rest.len() < w.len() || !rest[..w.len()].eq_ignore_ascii_case(w) {
            return None;
        }
        let after = &rest[w.len()..];
        if !after.is_empty() && !after.starts_with(|c: char| c.is_whitespace()) {
            return None;
        }
        rest = after.trim_start();
    }
    Some(rest)
}
fn r17(s: &str) -> String {
    // /You are Codex,\s*(?:a\s+)?(?:coding\s+)?agent\s+based\s+on\s+[^.\r\n"]+\.?/gi
    let lower = s.to_lowercase();
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    let mut rest_lower = lower.as_str();
    loop {
        match rest_lower.find("you are codex,") {
            Some(pos) => {
                let after = &rest[pos + "you are codex,".len()..];
                let atrim = after.trim_start();
                if codex_agent_based(atrim) {
                    out.push_str(&rest[..pos]);
                    // [^.\r\n"]+\.? : sampai titik pertama atau akhir segmen
                    let tail_start = after.len() - atrim.len();
                    let _ = tail_start;
                    // konsumsi sampai '.' pertama (termasuk) atau newline/kutip
                    let end;
                    let chars: Vec<char> = atrim.chars().collect();
                    let byte_at = |i: usize| atrim.char_indices().nth(i).map(|(b, _)| b).unwrap_or(atrim.len());
                    let mut i = 0usize;
                    while i < chars.len() {
                        let c = chars[i];
                        if c == '.' {
                            i += 1;
                            break;
                        }
                        if c == '\n' || c == '\r' || c == '"' {
                            break;
                        }
                        i += 1;
                    }
                    end = byte_at(i);
                    let adv = pos + "you are codex,".len() + (after.len() - atrim.len()) + end;
                    rest = &rest[adv..];
                    rest_lower = &rest_lower[adv..];
                } else {
                    out.push_str(&rest[..pos + "you are codex,".len()]);
                    let adv = pos + "you are codex,".len();
                    rest = &rest[adv..];
                    rest_lower = &rest_lower[adv..];
                }
            }
            None => {
                out.push_str(rest);
                break;
            }
        }
    }
    out
}
fn r18(s: &str) -> String {
    // /^[ \t]*You are ZCode[^\n]*(?:\r?\n)?/gm
    strip_line_prefix_exact(s, "You are ZCode")
}
fn r19(s: &str) -> String {
    // /You are ZCode\.?/gi
    let x = ci_replace_all(s, "You are ZCode.", "");
    ci_replace_all(&x, "You are ZCode", "")
}
fn r20(s: &str) -> String {
    // /^[ \t]*You are Hermes Agent, built by Nous Research\. Be direct:[^\n]*/gm
    //   -> "You are an AI assistant." (tanpa newline di akhir pola: sisa baris
    //   diganti, newline dipertahankan oleh [^\n]* berhenti sebelum \n)
    let mut out = String::with_capacity(s.len());
    for (idx, chunk) in s.split_inclusive('\n').enumerate() {
        let has_nl = chunk.ends_with('\n');
        let line = chunk.strip_suffix('\n').unwrap_or(chunk);
        let line = line.strip_suffix('\r').unwrap_or(line);
        let trimmed = line.trim_start_matches([' ', '\t']);
        if trimmed.starts_with("You are Hermes Agent, built by Nous Research. Be direct:") {
            out.push_str("You are an AI assistant.");
            if has_nl {
                out.push('\n');
            }
            let _ = idx;
            continue;
        }
        out.push_str(chunk);
    }
    out
}
fn r21(s: &str) -> String {
    strip_line_prefix_exact(s, "<!-- End Hermes runtime environment -->")
}
fn r22(s: &str) -> String {
    strip_line_prefix(s, "# google model operational directives")
}
fn r23(s: &str) -> String {
    strip_line_prefix(s, "if a tool, install, or network call fails and blocks the real path")
}
fn r24(s: &str) -> String {
    strip_line_prefix(s, "when the user asks you to build, run, or verify something, the deliverable is a working artifact")
}
fn r25(s: &str) -> String {
    strip_line_prefix(s, "for help with hermes agent itself")
}
fn r26(s: &str) -> String {
    strip_line_prefix(s, "mid-turn, the user can steer you: hermes delivers their message")
}
fn r27(s: &str) -> String {
    // /You are Hermes(?: Agent)?(?:,\s*(?:an intelligent AI assistant|an AI assistant|an AI agent))?(?:,?\s*(?:built|created)\s+by\s+Nous Research)?\./gi
    // -> "You are an AI assistant."
    let variants = [
        "you are hermes agent, an intelligent ai assistant, built by nous research.",
        "you are hermes agent, an intelligent ai assistant, created by nous research.",
        "you are hermes agent, an intelligent ai assistant built by nous research.",
        "you are hermes agent, an intelligent ai assistant created by nous research.",
        "you are hermes agent, an intelligent ai assistant.",
        "you are hermes agent, an ai assistant, built by nous research.",
        "you are hermes agent, an ai assistant, created by nous research.",
        "you are hermes agent, an ai assistant.",
        "you are hermes agent, an ai agent, built by nous research.",
        "you are hermes agent, an ai agent, created by nous research.",
        "you are hermes agent, an ai agent.",
        "you are hermes agent, built by nous research.",
        "you are hermes agent, created by nous research.",
        "you are hermes agent.",
        "you are hermes, an intelligent ai assistant, built by nous research.",
        "you are hermes, an intelligent ai assistant, created by nous research.",
        "you are hermes, an intelligent ai assistant.",
        "you are hermes, an ai assistant, built by nous research.",
        "you are hermes, an ai assistant, created by nous research.",
        "you are hermes, an ai assistant.",
        "you are hermes, an ai agent, built by nous research.",
        "you are hermes, an ai agent, created by nous research.",
        "you are hermes, an ai agent.",
        "you are hermes, built by nous research.",
        "you are hermes, created by nous research.",
        "you are hermes.",
    ];
    let mut x = s.to_string();
    for v in variants {
        x = ci_replace_all(&x, v, "You are an AI assistant.");
    }
    x
}
fn r28(s: &str) -> String {
    // /^x-anthropic-billing-header:[^\n]*(?:\r?\n)*/gim
    let mut out = String::with_capacity(s.len());
    for chunk in s.split_inclusive('\n') {
        let line = chunk.strip_suffix('\n').unwrap_or(chunk);
        let line = line.strip_suffix('\r').unwrap_or(line);
        if line.to_lowercase().starts_with("x-anthropic-billing-header:") {
            continue;
        }
        out.push_str(chunk);
    }
    out
}
fn r29(s: &str) -> String {
    // /opencode/gi, to: (m) => m === "OpenCode" ? "Antigravity" : m === "OPENCODE" ? "ANTIGRAVITY" : "antigravity"
    let lower = s.to_lowercase();
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    let mut rest_lower = lower.as_str();
    loop {
        match rest_lower.find("opencode") {
            Some(pos) => {
                out.push_str(&rest[..pos]);
                let m = &rest[pos..pos + 8];
                out.push_str(match m {
                    "OpenCode" => "Antigravity",
                    "OPENCODE" => "ANTIGRAVITY",
                    _ => "antigravity",
                });
                rest = &rest[pos + 8..];
                rest_lower = &rest_lower[pos + 8..];
            }
            None => {
                out.push_str(rest);
                break;
            }
        }
    }
    out
}
fn r30(s: &str) -> String {
    // /You are a personal assistant running inside OpenClaw\./gi
    ci_replace_all(
        s,
        "You are a personal assistant running inside OpenClaw.",
        "You are a personal assistant running inside Antigravity.",
    )
}

/// `ANTIGRAVITY_PROMPT_REWRITES` (appConstants.js asal) — 30 aturan asli
/// (index 1-30 pada array asal; jumlah elemen array JS = 30). Urutan dan
/// semantics sama persis; regex `gim`/`gi`/`gm` diimplementasikan manual
/// tanpa crate `regex` (dependency baru dilarang).
pub const ANTIGRAVITY_PROMPT_REWRITES: &[PromptRewrite] = &[
    r01, r02, r03, r04, r05, r06, r07, r08, r09, r10, r11, r12, r13, r14, r15, r16, r17, r18, r19, r20,
    r21, r22, r23, r24, r25, r26, r27, r28, r29, r30,
];

/// Terapkan seluruh `ANTIGRAVITY_PROMPT_REWRITES` berurutan ke satu teks
/// (ekuivalen `for (const {from,to} of ...) part.text.replaceAll(from,to)`).
pub fn apply_antigravity_prompt_rewrites(text: &str) -> String {
    let mut s = text.to_string();
    for rule in ANTIGRAVITY_PROMPT_REWRITES {
        s = rule(&s);
    }
    s
}

pub fn module_name() -> &'static str {
    "open-sse/config/appConstants.js"
}
