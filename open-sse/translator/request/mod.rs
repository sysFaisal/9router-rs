//! Subtree request translator — hanya modul yang diport di slice ini.
//! Modul lain tetap stub Fase 0 dan tidak dideklarasikan di sini sampai
//! concerns penghalangnya diport (lihat laporan slice).

#[path = "openai-responses.rs"]
pub mod openai_responses;
#[path = "gemini-to-openai.rs"]
pub mod gemini_to_openai;
