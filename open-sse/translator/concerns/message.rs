//! Port dari 9router `open-sse/translator/concerns/message.js`.
//! Mapping nama JS->Rust: `stripAnthropicBillingHeader` ->
//! `strip_anthropic_billing_header`, `collapseTextParts` -> `collapse_text_parts`.
//!
//! Perbedaan yang dipaksa bahasa:
//! - `stripAnthropicBillingHeader(text)` JS menerima tipe apa pun (non-string
//!   -> `""`); di Rust itu `Option<&str>` dengan `None` -> `""`. Regex asal
//!   `/^x-anthropic-billing-header:[^\n]*(?:\r?\n)?/i` diimplementasikan
//!   manual (prefix case-insensitive di awal string, lalu buang sampai
//!   `\n` pertama termasuk) — ekuivalen untuk semua input.
//! - `collapseTextParts(parts, opts = {})`: `opts.preserveCacheControl`
//!   menjadi parameter `bool` `preserve_cache_control`. Truthiness JS
//!   dipertahankan (`cache_control` object/array truthy walau kosong).

use serde_json::Value;

use crate::open_sse_translator::schema::OPENAI_BLOCK;

/// JS truthiness untuk `Value`: object/array truthy walau kosong; string
/// kosong, angka 0, false, null falsy.
fn js_truthy(v: &Value) -> bool {
    match v {
        Value::Null => false,
        Value::Bool(b) => *b,
        Value::Number(n) => n.as_f64().is_some_and(|f| f != 0.0),
        Value::String(s) => !s.is_empty(),
        Value::Array(_) | Value::Object(_) => true,
    }
}

/// `stripAnthropicBillingHeader(text)` — Client billing metadata must not
/// become cached system instructions.
pub fn strip_anthropic_billing_header(text: Option<&str>) -> String {
    let text = text.unwrap_or("");
    const PREFIX: &str = "x-anthropic-billing-header:";
    let head = match text.get(..PREFIX.len()) {
        Some(h) => h,
        None => return text.to_string(),
    };
    if !head.eq_ignore_ascii_case(PREFIX) {
        return text.to_string();
    }
    match text[PREFIX.len()..].find('\n') {
        Some(idx) => text[PREFIX.len() + idx + 1..].to_string(),
        None => String::new(),
    }
}

/// `collapseTextParts(parts, opts = {})` — Collapse an OpenAI content-part
/// array: a lone text part becomes a plain string, otherwise the array is
/// returned as-is. Cache-aware targets retain marked blocks.
/// (JS `parts[0].text` yang hilang menghasilkan `undefined`; di Rust itu
/// `Value::Null` — text part selalu membawa `text` pada pemakaian nyata.)
pub fn collapse_text_parts(parts: &[Value], preserve_cache_control: bool) -> Value {
    if parts.len() == 1
        && parts[0].get("type").and_then(|t| t.as_str()) == Some(OPENAI_BLOCK::TEXT)
        && !(preserve_cache_control
            && parts[0].get("cache_control").is_some_and(js_truthy))
    {
        return parts[0].get("text").cloned().unwrap_or(Value::Null);
    }
    Value::Array(parts.to_vec())
}
