//! Subtree response translator — modul yang sudah diport di slice ini:
//! `claude-to-openai` dan `openai-to-claude` (concerns chunk/usage/reasoning/
//! finishReason sudah terport). Pair lain tetap stub Fase 0 dan tidak
//! dideklarasikan di sini sampai file pair-nya diport.

#[path = "claude-to-openai.rs"]
pub mod claude_to_openai;
#[path = "openai-to-claude.rs"]
pub mod openai_to_claude;
#[path = "openai-responses.rs"]
pub mod openai_responses;
#[path = "gemini-to-openai.rs"]
pub mod gemini_to_openai;
#[path = "openai-to-antigravity.rs"]
pub mod openai_to_antigravity;
#[path = "commandcode-to-openai.rs"]
pub mod commandcode_to_openai;
#[path = "ollama-to-openai.rs"]
pub mod ollama_to_openai;
#[path = "cursor-to-openai.rs"]
pub mod cursor_to_openai;
#[path = "kiro-to-openai.rs"]
pub mod kiro_to_openai;
#[path = "kiro-to-claude.rs"]
pub mod kiro_to_claude;
