//! Subtree request translator — hanya modul yang diport di slice ini.
//! Modul lain tetap stub Fase 0 dan tidak dideklarasikan di sini sampai
//! concerns penghalangnya diport (lihat laporan slice).

#[path = "openai-responses.rs"]
pub mod openai_responses;
#[path = "claude-to-openai.rs"]
pub mod claude_to_openai;
#[path = "openai-to-claude.rs"]
pub mod openai_to_claude;
#[path = "gemini-to-openai.rs"]
pub mod gemini_to_openai;
#[path = "openai-to-gemini.rs"]
pub mod openai_to_gemini;
#[path = "openai-to-vertex.rs"]
pub mod openai_to_vertex;
#[path = "openai-to-ollama.rs"]
pub mod openai_to_ollama;
#[path = "openai-to-cursor.rs"]
pub mod openai_to_cursor;
#[path = "antigravity-to-openai.rs"]
pub mod antigravity_to_openai;
#[path = "claude-to-kiro.rs"]
pub mod claude_to_kiro;
#[path = "openai-to-kiro.rs"]
pub mod openai_to_kiro;

#[path = "openai-to-commandcode.rs"]
pub mod openai_to_commandcode;
