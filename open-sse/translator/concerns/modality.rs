//! Port dari 9router `open-sse/translator/concerns/modality.js`.
//! Strip multimodal content blocks a model cannot read, BEFORE translation.
//! Driven by getCapabilitiesForModel: vision/audioInput/pdf. Replaces removed
//! media with a short text placeholder so messages never become empty.
//! Mapping nama JS->Rust: `capForMime` -> `cap_for_mime`,
//! `capForOpenAIBlock` -> `cap_for_openai_block`,
//! `capForClaudeBlock` -> `cap_for_claude_block`,
//! `filterBlocks` -> `filter_blocks`, `stripOpenAI` -> `strip_openai`,
//! `stripClaude` -> `strip_claude`, `stripResponses` -> `strip_responses`,
//! `stripGeminiParts` -> `strip_gemini_parts`,
//! `stripUnsupportedModalities` -> `strip_unsupported_modalities`,
//! `ph` -> `ph`.
//!
//! Perbedaan yang dipaksa bahasa:
//! - `caps` JS adalah object caps dari getCapabilitiesForModel dengan key
//!   `vision`/`audioInput`/`pdf` yang bisa undefined; cek asal
//!   `caps[cap] === false` (strict false, bukan falsy) dipertahankan lewat
//!   [`ModalityCaps`] (`Option<bool>`: `Some(false)` hanya untuk `false`
//!   persis). Pemanggil menerjemahkan object caps ke struct ini (lihat
//!   `capabilities.rs` 9router-rs yang sudah terport).
//! - Mutasi in-place JS (`body.messages[...]`) dipertahankan sebagai
//!   `&mut Value`; body non-object diperlakukan no-op seperti guard
//!   `Array.isArray(...)` asal.
//! - `removed` JS adalah `Set` (urutan insert); di Rust `Vec<&'static str>`
//!   dengan dedup manual (urutan pertama-ditemukan sama).
//! - `caps` null/undefined JS -> return false; di Rust itu
//!   `caps: Option<&ModalityCaps>` None.
//!
//! Dependensi asal hanya `FORMATS` (`../formats.js`) — sudah terport dan
//! dipakai apa adanya.

use std::collections::HashSet;

use serde_json::{json, Value};

use crate::open_sse_translator::formats::FORMATS;

/// `caps` dari getCapabilitiesForModel asal: hanya tiga flag yang dibaca
/// modality.js. `None` mewakili key undefined JS (bukan `false`, jadi
/// tidak pernah memicu strip), `Some(false)` hanya untuk `false` persis.
#[derive(Debug, Clone, Copy, Default)]
pub struct ModalityCaps {
    /// `caps.vision`
    pub vision: Option<bool>,
    /// `caps.audioInput`
    pub audio_input: Option<bool>,
    /// `caps.pdf`
    pub pdf: Option<bool>,
}

impl ModalityCaps {
    /// `caps[cap] === false` persis asal (strict).
    fn is_false(&self, cap: &str) -> bool {
        match cap {
            "vision" => self.vision == Some(false),
            "audioInput" => self.audio_input == Some(false),
            "pdf" => self.pdf == Some(false),
            _ => false,
        }
    }
}

/// Placeholder text inserted where a media block was removed (asal).
/// Current turn: explain the active model can't read what the user sent
/// (`PLACEHOLDER_CURRENT`); earlier turns: neutral (`PLACEHOLDER_PREV`).
const PLACEHOLDER_CURRENT_VISION: &str = "[image omitted: model has no vision support]";
const PLACEHOLDER_CURRENT_AUDIO_INPUT: &str = "[audio omitted: model has no audio support]";
const PLACEHOLDER_CURRENT_PDF: &str = "[file omitted: model has no document support]";
const PLACEHOLDER_PREV_VISION: &str = "[Previous image omitted from context.]";
const PLACEHOLDER_PREV_AUDIO_INPUT: &str = "[Previous audio omitted from context.]";
const PLACEHOLDER_PREV_PDF: &str = "[Previous file omitted from context.]";

/// `(isLast ? PLACEHOLDER_CURRENT : PLACEHOLDER_PREV)[cap]` asal.
fn ph(cap: &str, is_last: bool) -> &'static str {
    match (cap, is_last) {
        ("vision", true) => PLACEHOLDER_CURRENT_VISION,
        ("vision", false) => PLACEHOLDER_PREV_VISION,
        ("audioInput", true) => PLACEHOLDER_CURRENT_AUDIO_INPUT,
        ("audioInput", false) => PLACEHOLDER_PREV_AUDIO_INPUT,
        ("pdf", true) => PLACEHOLDER_CURRENT_PDF,
        ("pdf", false) => PLACEHOLDER_PREV_PDF,
        _ => "",
    }
}

/// Map gemini inlineData/fileData mime prefix -> capability it requires
/// (`capForMime` asal). Non-string -> None.
fn cap_for_mime(mime: Option<&str>) -> Option<&'static str> {
    let mime = mime?;
    if mime.starts_with("image/") {
        Some("vision")
    } else if mime.starts_with("audio/") {
        Some("audioInput")
    } else if mime == "application/pdf" {
        Some("pdf")
    } else {
        None
    }
}

/// OpenAI chat content block -> required capability (null = plain text/other,
/// keep) — `capForOpenAIBlock` asal.
fn cap_for_openai_block(block: &Value) -> Option<&'static str> {
    match block.get("type").and_then(|t| t.as_str()) {
        Some("image_url") | Some("image") => Some("vision"),
        Some("input_audio") | Some("audio_url") => Some("audioInput"),
        Some("file") => Some("pdf"),
        _ => None,
    }
}

/// Claude content block -> required capability (`capForClaudeBlock` asal).
fn cap_for_claude_block(block: &Value) -> Option<&'static str> {
    match block.get("type").and_then(|t| t.as_str()) {
        Some("image") => Some("vision"),
        Some("document") => Some("pdf"),
        _ => None,
    }
}

/// Filter an array of content blocks; drop unsupported, inject one placeholder
/// per kind (`filterBlocks` asal). `isLast` = block belongs to the current
/// user turn (picks the explanatory placeholder).
fn filter_blocks(
    blocks: &[Value],
    cap_of: fn(&Value) -> Option<&'static str>,
    caps: &ModalityCaps,
    removed: &mut Vec<&'static str>,
    is_last: bool,
) -> Vec<Value> {
    let mut out: Vec<Value> = Vec::new();
    for block in blocks {
        let cap = cap_of(block);
        if let Some(cap) = cap {
            if caps.is_false(cap) {
                if !removed.contains(&cap) {
                    removed.push(cap);
                }
                continue;
            }
        }
        out.push(block.clone());
    }
    for cap in removed.iter() {
        out.push(json!({"type": "text", "text": ph(cap, is_last)}));
    }
    out
}

/// `a?.contentType?.startsWith("image/")` asal: string contentType berawalan
/// "image/".
fn attachment_is_image(attachment: &Value) -> bool {
    if attachment
        .get("contentType")
        .and_then(|c| c.as_str())
        .is_some_and(|c| c.starts_with("image/"))
    {
        return true;
    }
    // `typeof a?.url === "string" && a.url.startsWith("data:image/")`
    attachment
        .get("url")
        .and_then(|u| u.as_str())
        .is_some_and(|u| u.starts_with("data:image/"))
}

/// OpenAI / OpenAI-compatible chat messages[].content[] (`stripOpenAI` asal).
fn strip_openai(body: &mut Value, caps: &ModalityCaps) {
    let Some(messages) = body.get_mut("messages").and_then(|m| m.as_array_mut()) else {
        return;
    };
    let last = messages.len().saturating_sub(1);
    for (i, msg) in messages.iter_mut().enumerate() {
        if caps.vision == Some(false) {
            if msg.get("images").is_some_and(|v| v.is_array()) {
                if let Value::Object(obj) = msg {
                    obj.remove("images");
                }
            }
            for key in ["experimental_attachments", "attachments"] {
                if msg.get(key).is_some_and(|v| v.is_array()) {
                    let kept: Vec<Value> = msg
                        .get(key)
                        .and_then(|v| v.as_array())
                        .map(|arr| {
                            arr.iter()
                                .filter(|a| !attachment_is_image(a))
                                .cloned()
                                .collect()
                        })
                        .unwrap_or_default();
                    if let Value::Object(obj) = msg {
                        obj.insert(key.to_string(), Value::Array(kept));
                    }
                }
            }
        }
        let Some(content) = msg.get("content").filter(|c| c.is_array()).cloned() else {
            continue;
        };
        let mut removed: Vec<&'static str> = Vec::new();
        let filtered = filter_blocks(
            content.as_array().unwrap(),
            cap_for_openai_block,
            caps,
            &mut removed,
            i == last,
        );
        if let Value::Object(obj) = msg {
            obj.insert("content".to_string(), Value::Array(filtered));
        }
    }
}

/// Claude messages[].content[] (`stripClaude` asal).
fn strip_claude(body: &mut Value, caps: &ModalityCaps) {
    let Some(messages) = body.get_mut("messages").and_then(|m| m.as_array_mut()) else {
        return;
    };
    let last = messages.len().saturating_sub(1);
    for (i, msg) in messages.iter_mut().enumerate() {
        let Some(content) = msg.get("content").filter(|c| c.is_array()).cloned() else {
            continue;
        };
        let mut removed: Vec<&'static str> = Vec::new();
        let filtered = filter_blocks(
            content.as_array().unwrap(),
            cap_for_claude_block,
            caps,
            &mut removed,
            i == last,
        );
        if let Value::Object(obj) = msg {
            obj.insert("content".to_string(), Value::Array(filtered));
        }
    }
}

/// OpenAI Responses input[].content[] (input_image / input_file)
/// (`stripResponses` asal).
fn strip_responses(body: &mut Value, caps: &ModalityCaps) {
    let Some(input) = body.get_mut("input").and_then(|v| v.as_array_mut()) else {
        return;
    };
    let last = input.len().saturating_sub(1);
    for (i, item) in input.iter_mut().enumerate() {
        let Some(content) = item.get("content").filter(|c| c.is_array()).cloned() else {
            continue;
        };
        let mut removed: Vec<&'static str> = Vec::new();
        let mut seen: HashSet<&'static str> = HashSet::new();
        let filtered: Vec<Value> = content
            .as_array()
            .unwrap()
            .iter()
            .filter(|b| {
                let cap = match b.get("type").and_then(|t| t.as_str()) {
                    Some("input_image") => Some("vision"),
                    Some("input_file") => Some("pdf"),
                    _ => None,
                };
                if let Some(cap) = cap {
                    if caps.is_false(cap) {
                        if seen.insert(cap) {
                            removed.push(cap);
                        }
                        return false;
                    }
                }
                true
            })
            .cloned()
            .collect();
        let mut out = filtered;
        for cap in &removed {
            out.push(json!({"type": "input_text", "text": ph(cap, i == last)}));
        }
        if let Value::Object(obj) = item {
            obj.insert("content".to_string(), Value::Array(out));
        }
    }
}

/// Gemini / gemini-cli contents[].parts[] (inlineData / fileData by mime)
/// (`stripGeminiParts` asal). `contents` adalah target mutasi (array
/// contents); pemanggil antigravity meneruskan `body.request.contents`.
fn strip_gemini_parts(contents: Option<&mut Value>, caps: &ModalityCaps) {
    let Some(contents) = contents.and_then(|c| c.as_array_mut()) else {
        return;
    };
    let last = contents.len().saturating_sub(1);
    for (i, c) in contents.iter_mut().enumerate() {
        let Some(parts) = c.get("parts").filter(|p| p.is_array()).cloned() else {
            continue;
        };
        let mut removed: Vec<&'static str> = Vec::new();
        let mut seen: HashSet<&'static str> = HashSet::new();
        let filtered: Vec<Value> = parts
            .as_array()
            .unwrap()
            .iter()
            .filter(|p| {
                let mime = p
                    .get("inlineData")
                    .and_then(|d| d.get("mimeType"))
                    .filter(|v| !v.is_null())
                    .and_then(|v| v.as_str())
                    .or_else(|| {
                        p.get("fileData")
                            .and_then(|d| d.get("mimeType"))
                            .filter(|v| !v.is_null())
                            .and_then(|v| v.as_str())
                    });
                if let Some(cap) = cap_for_mime(mime) {
                    if caps.is_false(cap) {
                        if seen.insert(cap) {
                            removed.push(cap);
                        }
                        return false;
                    }
                }
                true
            })
            .cloned()
            .collect();
        let mut out = filtered;
        for cap in &removed {
            out.push(json!({"text": ph(cap, i == last)}));
        }
        if let Value::Object(obj) = c {
            obj.insert("parts".to_string(), Value::Array(out));
        }
    }
}

/// Remove media blocks the model can't read, in-place on the source-format
/// body (`stripUnsupportedModalities` asal).
/// Returns true if anything was stripped-eligible (cap false for some
/// modality).
///
/// Perbedaan yang dipaksa bahasa: `body` non-object JS di-guard
/// `!body` saja lalu `stripOpenAI` default mengembalikan diam-diam
/// (`Array.isArray(body.messages)` pada non-object -> undefined);
/// di Rust body non-object juga no-op (semua jalur memakai
/// `get_mut(...).and_then(as_array_mut)`). `caps` None mewakili
/// `!caps` JS -> false.
pub fn strip_unsupported_modalities(
    body: &mut Value,
    source_format: &str,
    caps: Option<&ModalityCaps>,
) -> bool {
    let Some(caps) = caps else {
        return false;
    };
    // Fast exit: model supports everything we'd strip.
    if caps.vision != Some(false)
        && caps.audio_input != Some(false)
        && caps.pdf != Some(false)
    {
        return false;
    }

    match source_format {
        FORMATS::OPENAI
        | FORMATS::OLLAMA
        | FORMATS::KIRO
        | FORMATS::CURSOR
        | FORMATS::COMMANDCODE => {
            strip_openai(body, caps);
        }
        FORMATS::CLAUDE => {
            strip_claude(body, caps);
        }
        FORMATS::OPENAI_RESPONSES | FORMATS::OPENAI_RESPONSE | FORMATS::CODEX => {
            strip_responses(body, caps);
        }
        FORMATS::GEMINI | FORMATS::GEMINI_CLI | FORMATS::VERTEX => {
            let contents = body.get_mut("contents");
            strip_gemini_parts(contents, caps);
        }
        FORMATS::ANTIGRAVITY => {
            let contents = body
                .get_mut("request")
                .and_then(|r| r.get_mut("contents"));
            strip_gemini_parts(contents, caps);
        }
        _ => {
            strip_openai(body, caps);
        }
    }
    true
}
