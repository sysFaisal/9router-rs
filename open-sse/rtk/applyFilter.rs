//! port dari 9router `open-sse/rtk/applyFilter.js`.
//! Port of apply_filter (rtk/src/cmds/system/pipe_cmd.rs) — catch_unwind equivalent
//! On panic/error: passthrough raw output + warn to stderr.
//!
//! JS memakai closure + `filterName`; di Rust filter direpresentasikan
//! [`FilterFn`] (fn pointer `fn(&str) -> String`) plus nama untuk pesan
//! peringatan. Panic ditangkap dengan `catch_unwind` (setara `try/catch` asal)
//! dan mengembalikan teks asli — fail-open, tidak pernah propagate.

#![allow(dead_code)]

use std::panic::{catch_unwind, AssertUnwindSafe};

/// Signature filter asal `fn(text) -> string`.
pub type FilterFn = fn(&str) -> String;

/// Padanan `safeApply(fn, text)` asal.
/// `filter_name` = `fn.filterName || fn.name` asal (untuk pesan warn).
/// Mengembalikan `text` asli bila fn None / panic / hasil bukan string.
pub fn safeApply<F>(filter: Option<(F, &str)>, text: &str) -> String
where
    F: FnOnce(&str) -> String,
{
    let Some((filter, name)) = filter else {
        return text.to_string();
    };
    let name = if name.is_empty() { "anonymous" } else { name };
    let input = text.to_string();
    let result = catch_unwind(AssertUnwindSafe(move || {
        let out = filter(&input);
        out
    }));
    match result {
        Ok(out) => out,
        Err(err) => {
            let msg = match err.downcast_ref::<&str>() {
                Some(s) => s.to_string(),
                None => match err.downcast_ref::<String>() {
                    Some(s) => s.clone(),
                    None => "unknown panic".to_string(),
                },
            };
            eprintln!("[rtk] warning: filter '{}' panicked — passing through raw output: {}", name, msg);
            text.to_string()
        }
    }
}

/// Padanan `safeApply` untuk fn pointer bebas ([`FilterFn`]).
pub fn safeApplyFn(filter: Option<FilterFn>, filter_name: &str, text: &str) -> String {
    match filter {
        None => text.to_string(),
        Some(f) => safeApply(Some((f, filter_name)), text),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn none_filter_passthrough() {
        assert_eq!(safeApplyFn(None, "x", "keep me"), "keep me");
    }

    #[test]
    fn applies_filter() {
        fn upper(input: &str) -> String {
            input.to_uppercase()
        }
        assert_eq!(safeApplyFn(Some(upper), "upper", "abc"), "ABC");
    }

    #[test]
    fn panicking_filter_passthrough() {
        fn boom(_input: &str) -> String {
            panic!("kaboom");
        }
        assert_eq!(safeApplyFn(Some(boom), "boom", "raw"), "raw");
    }
}
