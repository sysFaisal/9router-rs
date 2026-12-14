//! Port dari 9router `open-sse/translator/response/cursor-to-openai.js`.
//! Cursor to OpenAI Response Translator — CursorExecutor already emits
//! OpenAI format, so this is a passthrough (komentar asal dipertahankan).
//! Mapping nama JS->Rust: `cursorToOpenAIResponse` ->
//! `cursor_to_open_ai_response`.
//!
//! Registrasi dilakukan eksplisit oleh [`super::super::init_translators`]
//! via [`register_cursor_openai_response`] (akhir file asal:
//! `register(FORMATS.CURSOR, FORMATS.OPENAI, null, cursorToOpenAIResponse)`).
//!
//! Perbedaan yang dipaksa bahasa: return type Rust `Option<Vec<Value>>`
//! (sama semua pair response di port ini, lihat `index.rs` `ResponseFn`);
//! JS mengembalikan chunk object, atau `null` hanya untuk falsy — di Rust
//! chunk palsu adalah `Value::Null` (satu-satunya nilai falsy JSON
//! non-scalar; string kosong/0/false di JS juga falsy tetapi di pipeline
//! chunk selalu object). Cabang `object`/`choices` asal tidak mengubah
//! hasil (ketiga cabang mengembalikan `chunk` apa adanya), jadi port ini
//! passthrough murni: `Some(vec![chunk.clone()])`, `None` untuk null.
//! `state` tidak dipakai asal (tidak ditulis/dibaca).

use serde_json::Value;

use crate::open_sse_translator::formats::FORMATS;
use crate::open_sse_translator::TranslatorState;

/// Convert Cursor response to OpenAI format (`cursorToOpenAIResponse` asal):
/// passthrough apa adanya (lihat header file).
pub fn cursor_to_open_ai_response(
    chunk: &Value,
    _state: &mut TranslatorState,
) -> Option<Vec<Value>> {
    // `if (!chunk) return null;`
    if matches!(chunk, Value::Null) {
        return None;
    }
    Some(vec![chunk.clone()])
}

/// Registrasi pair ini (akhir file asal):
/// `register(FORMATS.CURSOR, FORMATS.OPENAI, null, cursorToOpenAIResponse)`.
pub fn register_cursor_openai_response() {
    crate::open_sse_translator::register_response(
        FORMATS::CURSOR,
        FORMATS::OPENAI,
        cursor_to_open_ai_response,
    );
}
