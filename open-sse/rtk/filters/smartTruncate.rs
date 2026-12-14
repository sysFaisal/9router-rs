//! port dari 9router `open-sse/rtk/filters/smartTruncate.js`.
//! Port concept of filter::smart_truncate (rtk/src/core/filter.rs).
//! Keep HEAD + TAIL lines, replace middle with "... +N lines truncated".
//! Fail-open: input di bawah ambang dikembalikan apa adanya.

#![allow(dead_code)]

use super::super::constants::{SMART_TRUNCATE_HEAD, SMART_TRUNCATE_MIN_LINES, SMART_TRUNCATE_TAIL};

/// `smartTruncate.filterName` asal.
pub const FILTER_NAME: &str = "smart-truncate";

pub fn smartTruncate(input: &str) -> String {
    // JS: input.split("\n") — Rust split('\n') setara (termasuk elemen kosong terakhir).
    let lines: Vec<&str> = input.split('\n').collect();
    if lines.len() < SMART_TRUNCATE_MIN_LINES {
        return input.to_string();
    }

    let head = &lines[..SMART_TRUNCATE_HEAD.min(lines.len())];
    let tail_start = lines.len().saturating_sub(SMART_TRUNCATE_TAIL);
    let tail = &lines[tail_start..];
    let cut = lines.len() - head.len() - tail.len();
    let mut out: Vec<&str> = Vec::with_capacity(head.len() + 1 + tail.len());
    out.extend_from_slice(head);
    let marker = format!("... +{} lines truncated", cut);
    out.push(&marker);
    out.extend_from_slice(tail);
    out.join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn below_threshold_unchanged() {
        let input = "a\nb\nc";
        assert_eq!(smartTruncate(input), input);
    }

    #[test]
    fn truncates_middle_keeps_head_tail() {
        let input = (0..300).map(|i| i.to_string()).collect::<Vec<_>>().join("\n");
        let out = smartTruncate(&input);
        let lines: Vec<&str> = out.split('\n').collect();
        assert_eq!(lines.len(), 120 + 1 + 60);
        assert_eq!(lines[0], "0");
        assert_eq!(lines[120], "... +120 lines truncated");
        assert_eq!(*lines.last().unwrap(), "299");
    }
}
