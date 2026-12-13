//! Port dari 9router `open-sse/translator/errors.js`.
//!
//! JS asal (1 baris): `export class AntigravityInlineDataError extends Error {}`.
//! Di Rust: struct error kosong yang diimpl `std::fmt::Display` + `std::error::Error`
//! (tanpa dependensi baru), supaya pemanggil bisa membedakannya seperti `instanceof`.
//! `#[path]` tree: dideklarasikan dari `index.rs` sebagai `crate::open_sse_translator::errors`.

use std::fmt;

/// `AntigravityInlineDataError` (errors.js asal).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AntigravityInlineDataError;

impl fmt::Display for AntigravityInlineDataError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "AntigravityInlineDataError")
    }
}

impl std::error::Error for AntigravityInlineDataError {}
