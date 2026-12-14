//! Port dari 9router `open-sse/providers/models/namePatterns.js` (33 baris).
//!
//! Derive display name dari model id bila entry tidak membawa `name`.
//! Pola regex asal diimplementasikan sebagai parser manual yang setara
//! (tanpa crate `regex`, konsisten pola `webTools.rs`): urutan pola
//! dipertahankan persis — match pertama menang — dan `titleCase` asal
//! dipertahankan (token yang diawali digit dibiarkan apa adanya).

#![allow(dead_code)]

/// `titleCase(s)` asal: kapitalisasi token terpisah `-`/`_`/spasi; token
/// yang diawali digit tidak diubah.
fn title_case(s: &str) -> String {
    s.split(['-', '_', ' '])
        .filter(|w| !w.is_empty())
        .map(|w| {
            if w.chars().next().is_some_and(|c| c.is_ascii_digit()) {
                w.to_string()
            } else {
                let mut chars = w.chars();
                match chars.next() {
                    Some(first) => {
                        first.to_uppercase().collect::<String>() + chars.as_str()
                    }
                    None => String::new(),
                }
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

/// Badan pola angka `(\d+(?:\.\d+)?)`: run digit, lalu opsional `.` + run
/// digit (tanpa digit setelah titik = bukan bagian pola).
fn take_number(s: &str) -> Option<(&str, usize)> {
    let bytes = s.as_bytes();
    let mut i = 0;
    while i < bytes.len() && bytes[i].is_ascii_digit() {
        i += 1;
    }
    if i == 0 {
        return None;
    }
    if i < bytes.len() && bytes[i] == b'.' {
        let mut j = i + 1;
        while j < bytes.len() && bytes[j].is_ascii_digit() {
            j += 1;
        }
        if j > i + 1 {
            i = j;
        }
    }
    Some((&s[..i], i))
}

fn strip_prefix_ci<'a>(s: &'a str, prefix: &str) -> Option<&'a str> {
    if s.len() >= prefix.len() && s[..prefix.len()].eq_ignore_ascii_case(prefix) {
        Some(&s[prefix.len()..])
    } else {
        None
    }
}

/// `deriveModelName(id)` asal: regex fallback → id apa adanya. Non-string
/// di JS kembali apa adanya; dalam Rust input selalu `&str`, jadi fallback
/// adalah id persis.
pub fn derive_model_name(id: &str) -> String {
    // /^kimi-k(\d+(?:\.\d+)?)(-thinking)?$/i
    if let Some(rest) = strip_prefix_ci(id, "kimi-k") {
        if let Some((num, used)) = take_number(rest) {
            let tail = &rest[used..];
            if tail.is_empty() {
                return format!("Kimi K{num}");
            }
            if tail.eq_ignore_ascii_case("-thinking") {
                return format!("Kimi K{num} Thinking");
            }
        }
    }
    // /^glm-(\d+(?:\.\d+)?)(v)?$/i
    if let Some(rest) = strip_prefix_ci(id, "glm-") {
        if let Some((num, used)) = take_number(rest) {
            let tail = &rest[used..];
            if tail.is_empty() {
                return format!("GLM {num}");
            }
            if tail.eq_ignore_ascii_case("v") {
                return format!("GLM {num}V (Vision)");
            }
        }
    }
    // /^minimax-m(\d+(?:\.\d+)?)$/i
    if let Some(rest) = strip_prefix_ci(id, "minimax-m") {
        if let Some((num, used)) = take_number(rest) {
            if used == rest.len() {
                return format!("MiniMax M{num}");
            }
        }
    }
    // /^gpt-(.+)$/i
    if let Some(rest) = strip_prefix_ci(id, "gpt-") {
        if !rest.is_empty() {
            return format!("GPT {}", title_case(rest));
        }
    }
    // /^gemini-(.+)$/i
    if let Some(rest) = strip_prefix_ci(id, "gemini-") {
        if !rest.is_empty() {
            return format!("Gemini {}", title_case(rest));
        }
    }
    // /^grok-(.+)$/i
    if let Some(rest) = strip_prefix_ci(id, "grok-") {
        if !rest.is_empty() {
            return format!("Grok {}", title_case(rest));
        }
    }
    // /^deepseek-(.+)$/i
    if let Some(rest) = strip_prefix_ci(id, "deepseek-") {
        if !rest.is_empty() {
            return format!("DeepSeek {}", title_case(rest));
        }
    }
    // /^qwen([\d.]+.*)$/i — grup pertama harus diawali digit/titik, sisa bebas.
    if let Some(rest) = strip_prefix_ci(id, "qwen") {
        if rest.chars().next().is_some_and(|c| c.is_ascii_digit() || c == '.') {
            return format!("Qwen {}", title_case(rest));
        }
    }
    id.to_string()
}

pub fn module_name() -> &'static str {
    "open-sse/providers/models/namePatterns.js"
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn patterns_match_js() {
        assert_eq!(derive_model_name("kimi-k2"), "Kimi K2");
        assert_eq!(derive_model_name("kimi-k2-thinking"), "Kimi K2 Thinking");
        assert_eq!(derive_model_name("KIMI-K2.5-THINKING"), "Kimi K2.5 Thinking");
        assert_eq!(derive_model_name("glm-4.6v"), "GLM 4.6V (Vision)");
        assert_eq!(derive_model_name("glm-4"), "GLM 4");
        assert_eq!(derive_model_name("minimax-m2.5"), "MiniMax M2.5");
        assert_eq!(derive_model_name("gpt-4o-mini"), "GPT 4o Mini");
        assert_eq!(derive_model_name("gemini-2.5-flash"), "Gemini 2.5 Flash");
        assert_eq!(derive_model_name("grok-4-fast"), "Grok 4 Fast");
        assert_eq!(derive_model_name("deepseek-r1"), "DeepSeek R1");
        assert_eq!(derive_model_name("qwen3-coder"), "Qwen 3 Coder");
        assert_eq!(derive_model_name("unknown-model-x"), "unknown-model-x");
        assert_eq!(derive_model_name("gpt-"), "gpt-");
    }
}
