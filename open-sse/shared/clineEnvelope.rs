//! Port 1:1 dari 9router `open-sse/shared/clineEnvelope.js` (19 baris).
//!
//! Mapping nama: `unwrapClineEnvelope -> unwrap_cline_envelope`.
//!
//! `PROVIDERS[provider]?.quirks?.clineEnvelope` asal dibaca lewat registry Rust
//! (`crate::registry::by_id(...).jget(&["transport", "quirks", "clineEnvelope"])`)
//! — lookup by id saja, sama seperti map JS asal (alias tidak di-resolve di sini).

#![allow(dead_code)]

use serde_json::Value as JsonValue;

/// Unwrap Cline's non-stream envelope: {"success":true,"data":{...choices...}}.
///
/// Scoped to providers opting in via `transport.quirks.clineEnvelope` so no other
/// provider's body is ever rewritten. The error envelope ({"success":false,...})
/// never matches and passes through untouched.
///
/// - `body`: Parsed upstream response body (asal: object)
/// - `provider`: Provider id or alias (asal: string; None/kosong = tidak opt-in)
///
/// Mengembalikan `data` dalam bila cocok, `body` apa adanya bila tidak.
pub fn unwrap_cline_envelope<'a>(body: &'a JsonValue, provider: Option<&str>) -> &'a JsonValue {
    let Some(provider) = provider.filter(|p| !p.is_empty()) else {
        return body;
    };
    let opted_in = crate::registry::by_id(provider)
        .and_then(|def| def.jget(&["transport", "quirks", "clineEnvelope"]))
        .and_then(|v| v.as_bool())
        .unwrap_or(false);
    if !opted_in {
        return body;
    }
    // `const { success, data } = body || {};`
    if body.get("success") != Some(&JsonValue::Bool(true)) {
        return body;
    }
    match body.get("data") {
        Some(data) if data.is_object() => data,
        _ => body,
    }
}

pub fn module_name() -> &'static str {
    "open-sse/shared/clineEnvelope.js"
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn unwraps_only_for_opted_in_provider() {
        let body = json!({"success": true, "data": {"choices": []}});
        let out = unwrap_cline_envelope(&body, Some("cline"));
        assert_eq!(*out, json!({"choices": []}));
        let out = unwrap_cline_envelope(&body, Some("clinepass"));
        assert_eq!(*out, json!({"choices": []}));
        // Provider tanpa quirk / tak dikenal / tak ada: body utuh.
        for p in [Some("openai"), Some("nope"), None, Some("")] {
            assert_eq!(*unwrap_cline_envelope(&body, p), body);
        }
    }

    #[test]
    fn error_or_non_object_data_passes_through() {
        for body in [
            json!({"success": false, "data": {"choices": []}}),
            json!({"success": true, "data": [1, 2]}),
            json!({"success": true, "data": null}),
            json!({"success": true}),
            json!(null),
        ] {
            assert_eq!(*unwrap_cline_envelope(&body, Some("cline")), body);
        }
    }
}
