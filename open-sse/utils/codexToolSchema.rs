//! port dari 9router `open-sse/utils/codexToolSchema.js` — 1:1.
//!
//! ponytail: copy-on-write asal (`cleaned !== item` memakai referensi JS)
//! diterjemahkan sebagai perbandingan nilai `Value` (hasil clone di Rust
//! selalu referensi baru); perilaku teramati identik: schema tak berubah
//! menghasilkan nilai yang sama persis, schema berubah menghasilkan nilai
//! terstrip. `stats` berupa `&mut u64` (jumlah constraint terhapus).

#![allow(dead_code)]

use serde_json::{Map, Value};

/// `UNICODE_PROPERTY_ESCAPE = /(^|[^\\])(\\\\)*\\[pP]\{/` asal: `\p{`/`\P{`
/// dengan jumlah backslash sebelum `p`/`P` yang ganjil (backslash ter-escape
/// sendiri berarti literal).
pub fn has_unicode_property_escape(pattern: &Value) -> bool {
    let Some(pattern) = pattern.as_str() else {
        return false;
    };
    let bytes = pattern.as_bytes();
    let mut i = 0;
    while i + 1 < bytes.len() {
        if (bytes[i] == b'p' || bytes[i] == b'P') && bytes[i + 1] == b'{' {
            // Hitung backslash langsung di depan.
            let mut backslashes = 0usize;
            let mut j = i;
            while j > 0 && bytes[j - 1] == b'\\' {
                backslashes += 1;
                j -= 1;
            }
            if backslashes % 2 == 1 {
                return true;
            }
            i += 2;
            continue;
        }
        i += 1;
    }
    false
}

fn has_lookaround(pattern: &Value) -> bool {
    let Some(pattern) = pattern.as_str() else {
        return false;
    };
    let mut in_character_class = false;
    let chars: Vec<char> = pattern.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        if c == '\\' {
            i += 2;
            continue;
        } else if in_character_class {
            if c == ']' {
                in_character_class = false;
            }
        } else if c == '[' {
            in_character_class = true;
        } else if c == '(' {
            // /^\(\?<?[=!]/ pada slice 4 char dari i (asal).
            let window: String = chars[i..(i + 4).min(chars.len())].iter().collect();
            if window.starts_with("(?<") || window.starts_with("(?=") || window.starts_with("(?!") {
                return true;
            }
            if window.starts_with("(?<=") || window.starts_with("(?<!") {
                return true;
            }
        }
        i += 1;
    }
    false
}

fn strip_node(node: &Value, stats: &mut u64) -> Value {
    if let Some(arr) = node.as_array() {
        let next: Vec<Value> = arr.iter().map(|item| strip_node(item, stats)).collect();
        if next.iter().zip(arr.iter()).all(|(a, b)| a == b) {
            return node.clone();
        }
        return Value::Array(next);
    }
    let Some(obj) = node.as_object() else {
        return node.clone();
    };
    if obj.is_empty() {
        return node.clone();
    }

    let mut changed = false;
    let mut next = Map::new();
    for (key, value) in obj.iter() {
        if (key == "pattern" && (has_unicode_property_escape(value) || has_lookaround(value)))
            || key == "uniqueItems"
        {
            *stats += 1;
            changed = true;
            continue;
        }
        if (key == "properties" || key == "$defs" || key == "definitions")
            && value.is_object()
            && !value.is_array()
        {
            if let Some(map) = value.as_object() {
                let mut map_changed = false;
                let mut mapped = Map::new();
                for (entry_key, entry_schema) in map.iter() {
                    let cleaned = strip_node(entry_schema, stats);
                    if cleaned != *entry_schema {
                        map_changed = true;
                    }
                    mapped.insert(entry_key.clone(), cleaned);
                }
                if map_changed {
                    changed = true;
                }
                next.insert(
                    key.clone(),
                    if map_changed {
                        Value::Object(mapped)
                    } else {
                        value.clone()
                    },
                );
                continue;
            }
        }
        if key == "default" || key == "enum" {
            next.insert(key.clone(), value.clone());
            continue;
        }
        let cleaned = strip_node(value, stats);
        if cleaned != *value {
            changed = true;
        }
        next.insert(key.clone(), cleaned);
    }
    if changed {
        Value::Object(next)
    } else {
        node.clone()
    }
}

/// `stripCodexUnsupportedPatterns(schema, stats)` asal.
pub fn strip_codex_unsupported_patterns(schema: &Value, stats: &mut u64) -> Value {
    strip_node(schema, stats)
}

pub fn module_name() -> &'static str {
    "open-sse/utils/codexToolSchema.js"
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn strips_unicode_pattern_and_unique_items_keeps_default() {
        let schema = json!({
            "type": "object",
            "properties": {
                "name": { "type": "string", "pattern": "^\\p{L}+$", "uniqueItems": true },
                "keep": { "type": "string", "default": "\\p{L}" }
            }
        });
        let mut removed = 0u64;
        let out = strip_codex_unsupported_patterns(&schema, &mut removed);
        assert_eq!(removed, 2);
        assert_eq!(out["properties"]["name"], json!({ "type": "string" }));
        assert_eq!(out["properties"]["keep"]["default"], json!("\\p{L}"));
        assert!(has_unicode_property_escape(&json!("a\\p{L}")));
        assert!(!has_unicode_property_escape(&json!("a\\\\p{L}")));
    }
}
