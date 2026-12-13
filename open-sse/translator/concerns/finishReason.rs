//! Port dari 9router `open-sse/translator/concerns/finishReason.js`.
//! Concern #6: finish_reason / stop_reason mapping. One entry per direction;
//! switch by special format, default handles common providers.
//! Mapping nama JS->Rust: `toOpenAIFinish` -> `to_open_ai_finish`,
//! `fromOpenAIFinish` -> `from_open_ai_finish`.
//!
//! Perbedaan yang dipaksa bahasa:
//! - `reason` JS bisa null/undefined/string kosong (semua falsy untuk cabang
//!   `reason || ...`); di Rust itu `Option<&str>`, dengan `None`/`Some("")`
//!   diperlakukan falsy sesuai asal. Reason non-string di JS (angka) jatuh ke
//!   default yang sama di semua cabang kecuali default/commandcode yang
//!   mengembalikannya apa adanya — input semacam itu tidak terjadi pada
//!   finish reason nyata dan tereduksi ke `STOP` di Rust.
//! - String format dibandingkan ke `formats::FORMATS`; nilai finish/stop
//!   dari konstanta `schema` (`OPENAI_FINISH`/`CLAUDE_STOP`/`GEMINI_FINISH`),
//!   tidak ada hardcode. Literal reason cabang commandcode/kiro/ollama
//!   dipertahankan persis asal (tidak ada enum schema untuknya).

use crate::open_sse_translator::formats::FORMATS;
use crate::open_sse_translator::schema::{CLAUDE_STOP, GEMINI_FINISH, OPENAI_FINISH};

/// `reason || OPENAI_FINISH.STOP` (truthiness JS: `None`/`""` falsy).
fn or_stop(reason: Option<&str>) -> String {
    match reason {
        Some(r) if !r.is_empty() => r.to_string(),
        _ => OPENAI_FINISH::STOP.to_string(),
    }
}

/// `toOpenAIFinish(reason, format)` — upstream finish/stop reason ->
/// OpenAI finish_reason.
pub fn to_open_ai_finish(reason: Option<&str>, format: &str) -> String {
    match format {
        FORMATS::CLAUDE => match reason {
            Some(CLAUDE_STOP::END_TURN) => OPENAI_FINISH::STOP.to_string(),
            Some(CLAUDE_STOP::MAX_TOKENS) => OPENAI_FINISH::LENGTH.to_string(),
            Some(CLAUDE_STOP::TOOL_USE) => OPENAI_FINISH::TOOL_CALLS.to_string(),
            Some(CLAUDE_STOP::STOP_SEQUENCE) => OPENAI_FINISH::STOP.to_string(),
            // A refusal is a blocked turn, not a clean stop: with the default mapping an
            // OpenAI client saw finish_reason "stop" and an empty message (9Router logged
            // "succeeded", OUT 0) and could not tell it from a real answer.
            Some(CLAUDE_STOP::REFUSAL) => OPENAI_FINISH::CONTENT_FILTER.to_string(),
            _ => OPENAI_FINISH::STOP.to_string(),
        },
        FORMATS::COMMANDCODE => match reason {
            Some("stop") => OPENAI_FINISH::STOP.to_string(),
            Some("length") => OPENAI_FINISH::LENGTH.to_string(),
            Some("tool-calls") | Some("tool_use") => OPENAI_FINISH::TOOL_CALLS.to_string(),
            Some("content-filter") => OPENAI_FINISH::CONTENT_FILTER.to_string(),
            Some("error") => OPENAI_FINISH::STOP.to_string(),
            _ => or_stop(reason),
        },
        FORMATS::GEMINI => {
            // `String(reason).toUpperCase()` — None/"" naik ke default STOP.
            match reason.map(|r| r.to_uppercase()).as_deref() {
                Some(GEMINI_FINISH::STOP) => OPENAI_FINISH::STOP.to_string(),
                Some(GEMINI_FINISH::MAX_TOKENS) => OPENAI_FINISH::LENGTH.to_string(),
                Some(GEMINI_FINISH::SAFETY)
                | Some(GEMINI_FINISH::RECITATION)
                | Some(GEMINI_FINISH::BLOCKLIST)
                | Some(GEMINI_FINISH::PROHIBITED_CONTENT) => {
                    OPENAI_FINISH::CONTENT_FILTER.to_string()
                }
                _ => OPENAI_FINISH::STOP.to_string(),
            }
        }
        FORMATS::KIRO | FORMATS::OLLAMA => match reason {
            Some("tool_calls") | Some("tool_use") => OPENAI_FINISH::TOOL_CALLS.to_string(),
            Some("length") | Some("max_tokens") => OPENAI_FINISH::LENGTH.to_string(),
            _ => OPENAI_FINISH::STOP.to_string(),
        },
        _ => or_stop(reason),
    }
}

/// `fromOpenAIFinish(reason, format)` — OpenAI finish_reason -> upstream
/// stop reason. Cabang default JS mengembalikan `reason` apa adanya;
/// `None` menjadi string kosong di Rust (jalur claude mencapai
/// `CLAUDE_STOP::END_TURN` untuk input kosong, sesuai asal).
pub fn from_open_ai_finish(reason: Option<&str>, format: &str) -> String {
    match format {
        FORMATS::CLAUDE => match reason {
            Some(OPENAI_FINISH::STOP) => CLAUDE_STOP::END_TURN.to_string(),
            Some(OPENAI_FINISH::LENGTH) => CLAUDE_STOP::MAX_TOKENS.to_string(),
            Some(OPENAI_FINISH::TOOL_CALLS) => CLAUDE_STOP::TOOL_USE.to_string(),
            Some(OPENAI_FINISH::CONTENT_FILTER) => CLAUDE_STOP::REFUSAL.to_string(),
            _ => CLAUDE_STOP::END_TURN.to_string(),
        },
        _ => reason.unwrap_or("").to_string(),
    }
}
