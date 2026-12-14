//! port dari 9router `open-sse/rtk/filters/dedupLog.js`.
//! Generic fallback: collapse consecutive duplicate lines + blank-line dedupe.
//! No line cap — upstream's collapse keeps the whole block.

#![allow(dead_code)]

/// `dedupLog.filterName` asal.
pub const FILTER_NAME: &str = "dedup-log";

fn flushRun(out: &mut Vec<String>, prev: Option<&str>, runCount: usize) {
    if prev.is_some() && runCount > 1 {
        out.push(format!("  ... ({} duplicate lines)", runCount - 1));
    }
}

pub fn dedupLog(input: &str) -> String {
    let lines: Vec<&str> = input.split('\n').collect();
    let mut out: Vec<String> = Vec::new();
    let mut prev: Option<&str> = None;
    let mut runCount: usize = 0;
    let mut blankStreak: usize = 0;

    for line in lines {
        if line.trim().is_empty() {
            if blankStreak < 1 {
                out.push(line.to_string());
            }
            blankStreak += 1;
            flushRun(&mut out, prev, runCount);
            prev = None;
            runCount = 0;
            continue;
        }
        blankStreak = 0;
        if Some(line) == prev {
            runCount += 1;
            continue;
        }
        flushRun(&mut out, prev, runCount);
        out.push(line.to_string());
        prev = Some(line);
        runCount = 1;
    }
    flushRun(&mut out, prev, runCount);
    out.join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn collapses_consecutive_duplicates() {
        assert_eq!(dedupLog("a\na\na\nb"), "a\n  ... (2 duplicate lines)\nb");
    }

    #[test]
    fn collapses_blank_runs_to_one() {
        assert_eq!(dedupLog("a\n\n\n\nb"), "a\n\nb");
    }

    #[test]
    fn non_consecutive_duplicates_kept() {
        assert_eq!(dedupLog("a\nb\na"), "a\nb\na");
    }
}
