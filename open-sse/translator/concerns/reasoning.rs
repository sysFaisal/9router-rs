//! Port dari 9router `open-sse/translator/concerns/reasoning.js`.
//! Mapping nama JS->Rust: `reasoningDelta` -> `reasoning_delta`,
//! `liftReasoningAliases` -> `lift_reasoning_aliases`,
//! `extractReasoningText` -> `extract_reasoning_text`.
//!
//! Perbedaan yang dipaksa bahasa:
//! - `extractTextContent` dari `formats/gemini.js` sudah terport di
//!   `crate::open_sse_translator::formats::gemini::extract_text_content`
//!   (dipakai langsung, bukan tiruan lokal).
//! - `liftReasoningAliases` JS mengembalikan referensi delta yang sama bila
//!   tidak berubah; di Rust `Value` selalu clone (semantik nilai sama).
//!   Urutan key dipertahankan (spread JS mempertahankan posisi key lama;
//!   insert serde_json preserve_order menempel di akhir untuk key baru).
//! - `d?.text || d?.content || ""` mengabaikan string kosong palsu di
//!   reasoning_details — dipertahankan (String("") falsy di chain `||`).

use serde_json::{Map, Value};

use crate::open_sse_translator::formats::gemini::extract_text_content;
use crate::open_sse_translator::schema::ROLE;

// Mistral chat content part type carrying reasoning (OpenAI-side, not a Claude block).
const MISTRAL_THINKING_PART: &str = "thinking";

/// `reasoningDelta(text, withRole = false)` — Build OpenAI delta carrying
/// reasoning_content (optional leading assistant role).
pub fn reasoning_delta(text: &str, with_role: bool) -> Value {
    let mut delta = Map::new();
    if with_role {
        delta.insert("role".to_string(), Value::from(ROLE::ASSISTANT));
    }
    delta.insert("reasoning_content".to_string(), Value::from(text));
    Value::Object(delta)
}

/// `liftReasoningAliases(delta)` — Lazily add the canonical OpenAI reasoning
/// field when an upstream streams the vendor aliases instead: `reasoning`
/// (string) and `reasoning_details[]` (OpenRouter-style lanes). Only ever
/// ADDS the field — the aliases stay intact for clients that read them —
/// and never touches a delta that already carries reasoning_content.
/// Without this, OpenAI-shaped clients see no thinking at all:
/// reasoningDelta()/the SSE->JSON aggregator/usage tracking all read
/// reasoning_content.
pub fn lift_reasoning_aliases(delta: &Value) -> Value {
    if !delta.is_object() {
        return delta.clone();
    }
    if let Some(s) = delta.get("reasoning_content").and_then(|v| v.as_str()) {
        if !s.is_empty() {
            return delta.clone();
        }
    }
    let text = extract_reasoning_text(delta);
    if !text.is_empty() {
        let mut out = delta.as_object().cloned().unwrap_or_default();
        out.insert("reasoning_content".to_string(), Value::from(text));
        return Value::Object(out);
    }
    delta.clone()
}

/// `extractReasoningText(delta)` — Extract reasoning text from a streamed
/// OpenAI-compatible delta across vendor shapes:
///   - reasoning_content (GLM, Qwen, DeepSeek, Kimi, Step, Hunyuan)
///   - reasoning (some compat layers)
///   - reasoning_details[] (MiniMax reasoning_split=true): [{ text|content }]
/// Returns concatenated reasoning string, or "" when none.
pub fn extract_reasoning_text(delta: &Value) -> String {
    if !delta.is_object() {
        return String::new();
    }
    if let Some(s) = delta.get("reasoning_content").and_then(|v| v.as_str()) {
        if !s.is_empty() {
            return s.to_string();
        }
    }
    if let Some(s) = delta.get("reasoning").and_then(|v| v.as_str()) {
        if !s.is_empty() {
            return s.to_string();
        }
    }
    if let Some(details) = delta.get("reasoning_details").and_then(|v| v.as_array()) {
        return details
            .iter()
            .map(|d| {
                if let Some(s) = d.as_str() {
                    // JS `typeof d === "string" ? d` — bahkan string kosong
                    // dikembalikan apa adanya (join menelan ""), identik.
                    return s.to_string();
                }
                // `d?.text || d?.content || ""` — string kosong falsy.
                let text = d.get("text").and_then(|v| v.as_str()).unwrap_or("");
                if !text.is_empty() {
                    return text.to_string();
                }
                d.get("content")
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .to_string()
            })
            .collect::<Vec<_>>()
            .join("");
    }
    // Mistral streams thinking chunks inside content, separately from visible text.
    if let Some(content) = delta.get("content").and_then(|v| v.as_array()) {
        return content
            .iter()
            .filter(|part| {
                part.get("type").and_then(|t| t.as_str()) == Some(MISTRAL_THINKING_PART)
            })
            .map(|part| match part.get("thinking") {
                Some(t) => extract_text_content(t, None),
                None => String::new(),
            })
            .collect::<Vec<_>>()
            .join("");
    }
    String::new()
}
