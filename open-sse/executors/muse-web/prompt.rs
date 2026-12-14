//! Port dari 9router `open-sse/executors/muse-web/prompt.js`.
//!
//! `flattenMessages` menyerialkan daftar pesan gaya OpenAI menjadi satu
//! prompt teks untuk kotak chat muse.ai; image parts diekstrak terpisah
//! supaya executor bisa melampirkannya sebagai file.
//!
//! Nama fungsi mengikuti mapping JS: `contentToText -> content_to_text`,
//! `messageTurns -> message_turns`, `flattenMessages -> flatten_messages`.
//! `ROLE_LABELS` tetap nama asal.

#![allow(dead_code)]

use serde_json::Value as JsonValue;

/// `ROLE_LABELS` asal: system & developer sama-sama "System".
pub const ROLE_LABELS: &[(&str, &str)] = &[
    ("system", "System"),
    ("developer", "System"),
    ("user", "User"),
    ("assistant", "Assistant"),
    ("tool", "Tool"),
];

fn role_label(role: &str) -> &str {
    ROLE_LABELS
        .iter()
        .find(|(k, _)| *k == role)
        .map(|(_, v)| *v)
        .unwrap_or(role)
}

/// Hasil `flattenMessages` asal: `{ text, images }`.
#[derive(Debug, Clone, PartialEq)]
pub struct FlattenedPrompt {
    pub text: String,
    pub images: Vec<String>,
}

/// `contentToText(content, images)` asal — flatten konten pesan ke teks;
/// image parts (data URL / http(s) URL) dikumpulkan ke `images` berurutan.
///
/// String JS yang "truthy" di-push: `part.text` dicek `if (part.text)`, jadi
/// string kosong tidak masuk; hasil akhir `parts.filter(Boolean).join("\n")`.
fn content_to_text(content: Option<&JsonValue>, images: &mut Vec<String>) -> String {
    let Some(content) = content else {
        return String::new();
    };
    if let Some(s) = content.as_str() {
        return s.to_string();
    }
    let Some(parts) = content.as_array() else {
        return String::new();
    };
    let mut out: Vec<String> = Vec::new();
    for part in parts {
        let Some(part) = part.as_object() else {
            continue;
        };
        match part.get("type").and_then(JsonValue::as_str) {
            Some("text") | Some("input_text") | Some("output_text") => {
                if let Some(t) = part.get("text").and_then(JsonValue::as_str) {
                    if !t.is_empty() {
                        out.push(t.to_string());
                    }
                }
            }
            Some("image_url") | Some("input_image") => {
                let ref_value = part.get("image_url");
                let url = match ref_value {
                    Some(v) if v.is_object() => v.get("url").cloned(),
                    other => other.cloned(),
                };
                // JS: `if (ref) images.push(ref)` — ref non-string truthy
                // (object/array/number) ikut masuk apa adanya; di Rust bentuk
                // itu tidak bisa jadi String, jadi diambil representasi JSON-nya
                // hanya bila bukan string murni (tidak pernah terjadi untuk
                // shape OpenAI valid). Null/absen tidak masuk.
                if let Some(u) = url {
                    if let Some(s) = u.as_str() {
                        if !s.is_empty() {
                            images.push(s.to_string());
                        }
                    } else if !u.is_null() {
                        images.push(u.to_string());
                    }
                }
            }
            _ => {}
        }
    }
    out.join("\n")
}

/// `messageTurns(messages)` asal: pasangan role/text dengan ekstraksi teks
/// yang sama seperti `flattenMessages` (images dibuang).
///
/// JS: `message?.role || "user"` — role falsy (null/absen/""/false) -> "user".
pub fn message_turns(messages: Option<&JsonValue>) -> Vec<(String, String)> {
    let mut turns = Vec::new();
    if let Some(arr) = messages.and_then(JsonValue::as_array) {
        for message in arr {
            let text = content_to_text(message.get("content"), &mut Vec::new())
                .trim()
                .to_string();
            if !text.is_empty() {
                let role = message
                    .get("role")
                    .and_then(JsonValue::as_str)
                    .filter(|r| !r.is_empty())
                    .unwrap_or("user")
                    .to_string();
                turns.push((role, text));
            }
        }
    }
    turns
}

/// `flattenMessages(messages)` asal — ratakan seluruh riwayat menjadi prompt
/// tunggal yang diketik ke kotak muse.ai.
///
/// Satu turn user tunggal dikirim verbatim; bentuk lebih kaya mendapat header
/// role plus suffix `[Instruction]` menyuruh agent membalas sebagai Assistant.
///
/// JS `String.trim()` memangkas whitespace Unicode (termasuk NBSP dst.);
/// `trim()` Rust memangkas `char::is_whitespace` (White_Space Unicode) —
/// setara untuk whitespace umum.
pub fn flatten_messages(messages: Option<&JsonValue>) -> FlattenedPrompt {
    let mut images: Vec<String> = Vec::new();
    let mut turns: Vec<(String, String)> = Vec::new();
    if let Some(arr) = messages.and_then(JsonValue::as_array) {
        for message in arr {
            let role = message
                .get("role")
                .and_then(JsonValue::as_str)
                .filter(|r| !r.is_empty())
                .unwrap_or("user")
                .to_string();
            let text = content_to_text(message.get("content"), &mut images)
                .trim()
                .to_string();
            if !text.is_empty() {
                turns.push((role, text));
            }
        }
    }

    if turns.is_empty() {
        return FlattenedPrompt {
            text: String::new(),
            images,
        };
    }

    if turns.len() == 1 && turns[0].0 == "user" {
        return FlattenedPrompt {
            text: turns[0].1.clone(),
            images,
        };
    }

    let mut blocks: Vec<String> = turns
        .iter()
        .map(|(role, text)| format!("[{}]\n{}", role_label(role), text))
        .collect();
    blocks.push(
        "[Instruction]\nContinue the conversation above and reply as the Assistant to the last \
         User message. Output only the reply."
            .to_string(),
    );
    FlattenedPrompt {
        text: blocks.join("\n\n"),
        images,
    }
}

pub fn module_name() -> &'static str {
    "open-sse/executors/muse-web/prompt.js"
}
