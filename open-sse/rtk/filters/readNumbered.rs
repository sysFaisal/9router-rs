//! port dari 9router `open-sse/rtk/filters/readNumbered.js`.
//! Handles Cursor/Codex read_file output: "  1|content\n  2|content".
//! Strategy mirrors Rust filter::smart_truncate (filter.rs): keep head+tail, drop middle.

#![allow(dead_code)]

use super::super::constants::{SMART_TRUNCATE_HEAD, SMART_TRUNCATE_MIN_LINES, SMART_TRUNCATE_TAIL};

/// `readNumbered.filterName` asal.
pub const FILTER_NAME: &str = "read-numbered";

/// Padanan `READ_NUMBERED_LINE_RE = /^\s*\d+\|/` asal (dipakai autodetect).
pub fn isReadNumberedLine(line: &str) -> bool {
    let t = line.trim_start();
    let digits = t.bytes().take_while(|b| b.is_ascii_digit()).count();
    digits > 0 && t[digits..].starts_with('|')
}

pub fn readNumbered(input: &str) -> String {
    let lines: Vec<&str> = input.split('\n').collect();
    if lines.len() < SMART_TRUNCATE_MIN_LINES {
        return input.to_string();
    }

    // Count how many lines match "N|content" to verify shape (hit ratio check
    // already done by autodetect; here we just truncate).
    let head_len = SMART_TRUNCATE_HEAD.min(lines.len());
    let tail_start = lines.len().saturating_sub(SMART_TRUNCATE_TAIL);
    let head = &lines[..head_len];
    let tail = &lines[tail_start..];
    let cut = lines.len() - head.len() - tail.len();

    let mut out: Vec<String> = Vec::with_capacity(head.len() + 1 + tail.len());
    out.extend(head.iter().map(|s| s.to_string()));
    out.push(format!("... +{} lines truncated (file continues)", cut));
    out.extend(tail.iter().map(|s| s.to_string()));
    out.join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn matches_numbered_lines() {
        assert!(isReadNumberedLine("  1|hello"));
        assert!(isReadNumberedLine("42|x"));
        assert!(!isReadNumberedLine("hello|world"));
        assert!(!isReadNumberedLine("  |x"));
        assert!(!isReadNumberedLine(""));
    }

    #[test]
    fn below_threshold_unchanged() {
        let input = "  1|a\n  2|b";
        assert_eq!(readNumbered(input), input);
    }

    #[test]
    fn truncates_middle() {
        let input = (1..=300).map(|i| format!("{}|line{}", i, i)).collect::<Vec<_>>().join("\n");
        let out = readNumbered(&input);
        let lines: Vec<&str> = out.split('\n').collect();
        assert_eq!(lines.len(), 120 + 1 + 60);
        assert_eq!(lines[120], "... +120 lines truncated (file continues)");
    }
}
