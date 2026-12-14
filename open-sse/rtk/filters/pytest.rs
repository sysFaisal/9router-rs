//! port dari 9router `open-sse/rtk/filters/pytest.js`.
//! pytest output: keep FAILURES/ERRORS and everything after them verbatim.
//! Upstream drops the progress header; unlike upstream, no failure line is
//! truncated or capped.

#![allow(dead_code)]

/// `pytest.filterName` asal.
pub const FILTER_NAME: &str = "pytest";

/// Padanan `RE_ANSI_CSI = /\x1b\[[0-?]*[ -/]*[@-~]/g` asal.
fn strip_ansi_csi(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out = String::with_capacity(text.len());
    let mut i = 0usize;
    while i < bytes.len() {
        if bytes[i] == 0x1b && i + 1 < bytes.len() && bytes[i + 1] == b'[' {
            let mut j = i + 2;
            while j < bytes.len() && (0x30..=0x3f).contains(&bytes[j]) {
                j += 1;
            }
            while j < bytes.len() && (0x20..=0x2f).contains(&bytes[j]) {
                j += 1;
            }
            if j < bytes.len() && (0x40..=0x7e).contains(&bytes[j]) {
                i = j + 1;
                continue;
            }
        }
        // Copy one UTF-8 char verbatim (bytes here are ASCII for ESC; slicing via
        // char boundary keeps multibyte text intact).
        let ch_len = text[i..].chars().next().map(|c| c.len_utf8()).unwrap_or(1);
        out.push_str(&text[i..i + ch_len]);
        i += ch_len;
    }
    out
}

/// Padanan `RE_FAILURE_HEADER = /^=+ (FAILURES|ERRORS) =+$/` pada garis ter-trim asal.
fn isFailureHeader(trimmed: &str) -> bool {
    // `=+` (greedy run of '=') then a single space.
    let eq_len = trimmed.bytes().take_while(|&b| b == b'=').count();
    if eq_len == 0 || !trimmed[eq_len..].starts_with(' ') {
        return false;
    }
    let body = &trimmed[eq_len + 1..];
    let (word, tail) = if let Some(t) = body.strip_prefix("FAILURES") {
        ("FAILURES", t)
    } else if let Some(t) = body.strip_prefix("ERRORS") {
        ("ERRORS", t)
    } else {
        return false;
    };
    let _ = word;
    // ` =+$` — one space then one-or-more '=' to end.
    let Some(eq) = tail.strip_prefix(' ') else { return false };
    !eq.is_empty() && eq.bytes().all(|b| b == b'=')
}

pub fn pytest(input: &str) -> String {
    let text: String = if input.contains('\x1b') { strip_ansi_csi(input) } else { input.to_string() };
    let lines: Vec<&str> = text.split('\n').collect();

    let start = lines.iter().position(|line| isFailureHeader(line.trim()));
    let Some(start) = start else { return text };

    lines[start..].join("\n").trim_end_matches('\n').to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_from_failures_header() {
        let input = "test session starts\n1 passed\n==== FAILURES ====\nFAILED test_x\n\n";
        assert_eq!(pytest(input), "==== FAILURES ====\nFAILED test_x");
    }

    #[test]
    fn errors_header_too() {
        let input = "progress\n=== ERRORS ===\nboom";
        assert_eq!(pytest(input), "=== ERRORS ===\nboom");
    }

    #[test]
    fn no_header_returns_text_ansi_stripped() {
        assert_eq!(pytest("\x1b[31mred\x1b[0m plain"), "red plain");
        assert_eq!(pytest("all good"), "all good");
    }
}
