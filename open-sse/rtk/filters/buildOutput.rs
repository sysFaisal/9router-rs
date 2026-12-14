//! port dari 9router `open-sse/rtk/filters/buildOutput.js`.
//! Compress build tool output (npm, cargo, pip, maven, gradle, etc.)
//! Order-preserving and conservative: every line is kept verbatim EXCEPT
//!   - consecutive progress lines (Compiling / Downloading / pip resolve) → one count line
//!   - `npm warn deprecated` beyond the first DEPRECATION_KEEP → one count line
//!   - `npm warn` / `yarn warn` beyond the first NPM_WARN_KEEP → one count line
//!   - runs of blank lines → a single blank line
//! Unrecognized lines (test failures, stack traces, assertion diffs…) are never dropped.

#![allow(dead_code)]

const DEPRECATION_KEEP: usize = 3;
const NPM_WARN_KEEP: usize = 5;

/// Indeks kind progress — padanan identitas objek `PROGRESS_KINDS[i]` asal.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ProgressKind {
    Compiled,
    Downloaded,
    Resolved,
}

impl ProgressKind {
    fn summary(self, n: usize) -> String {
        match self {
            ProgressKind::Compiled => format!("Compiled {} packages", n),
            ProgressKind::Downloaded => format!("Downloaded {} packages", n),
            ProgressKind::Resolved => format!("Resolved {} pip requirement lines", n),
        }
    }
}

/// Padanan `progressKind` asal: regex per kind dicek berurutan pada garis ter-trim,
/// case-insensitive (flag `i` asal).
fn progressKind(trimmed: &str) -> Option<ProgressKind> {
    let lower_head: String = trimmed.chars().take(64).collect::<String>().to_lowercase();
    // /^Compiling\s+\S+/i
    if let Some(rest) = lower_head.strip_prefix("compiling") {
        if rest.starts_with(char::is_whitespace) && rest.trim_start().chars().next().is_some() {
            return Some(ProgressKind::Compiled);
        }
    }
    // /^(Downloading|Downloaded)\s+\S+|^Fetching\s+/i
    for kw in ["downloading", "downloaded"] {
        if let Some(rest) = lower_head.strip_prefix(kw) {
            if rest.starts_with(char::is_whitespace) && rest.trim_start().chars().next().is_some() {
                return Some(ProgressKind::Downloaded);
            }
        }
    }
    if let Some(rest) = lower_head.strip_prefix("fetching") {
        if rest.starts_with(char::is_whitespace) {
            return Some(ProgressKind::Downloaded);
        }
    }
    // /^(Collecting\s+\S+|Using cached\s+\S+|Requirement already satisfied:)/i
    for (kw, needs_arg) in [("collecting", true), ("using cached", true), ("requirement already satisfied:", false)] {
        if let Some(rest) = lower_head.strip_prefix(kw) {
            if !needs_arg {
                return Some(ProgressKind::Resolved);
            }
            if rest.starts_with(char::is_whitespace) && rest.trim_start().chars().next().is_some() {
                return Some(ProgressKind::Resolved);
            }
        }
    }
    None
}

fn starts_with_ci(s: &str, prefix_lower: &str) -> bool {
    let mut chars = s.chars();
    for want in prefix_lower.chars() {
        match chars.next() {
            Some(c) if c.to_lowercase().eq(std::iter::once(want)) => {}
            _ => return false,
        }
    }
    true
}

pub fn buildOutput(input: &str) -> String {
    let lines: Vec<&str> = input.split('\n').collect();
    // Slot overflow diisi placeholder kosong lalu ditimpa di akhir (JS: push(null)).
    let mut out: Vec<String> = Vec::new();

    let mut run_kind: Option<ProgressKind> = None;
    let mut run_lines: Vec<String> = Vec::new();

    // Overflow counters are rendered at the position of the first dropped line.
    let mut deprecations: usize = 0;
    let mut deprecation_slot: Option<usize> = None;
    let mut npm_warnings: usize = 0;
    let mut npm_warn_slot: Option<usize> = None;
    let mut prev_blank = false;

    macro_rules! flush_run {
        () => {
            if let Some(kind) = run_kind.take() {
                if run_lines.len() > 1 {
                    out.push(kind.summary(run_lines.len()));
                } else {
                    out.extend(run_lines.iter().cloned());
                }
                run_lines.clear();
            }
        };
    }

    for line in lines {
        let trimmed = line.trim();

        let kind = if trimmed.is_empty() { None } else { progressKind(trimmed) };
        if let Some(kind) = kind {
            if run_kind != Some(kind) {
                flush_run!();
            }
            run_kind = Some(kind);
            run_lines.push(line.to_string());
            prev_blank = false;
            continue;
        }
        flush_run!();

        if trimmed.is_empty() {
            if !prev_blank {
                out.push(line.to_string());
            }
            prev_blank = true;
            continue;
        }
        prev_blank = false;

        if starts_with_ci(trimmed, "npm warn deprecated") {
            deprecations += 1;
            if deprecations <= DEPRECATION_KEEP {
                out.push(line.to_string());
            } else if deprecation_slot.is_none() {
                deprecation_slot = Some(out.len());
                out.push(String::new());
            }
            continue;
        }

        if starts_with_ci(trimmed, "npm warn") || starts_with_ci(trimmed, "yarn warn") {
            npm_warnings += 1;
            if npm_warnings <= NPM_WARN_KEEP {
                out.push(line.to_string());
            } else if npm_warn_slot.is_none() {
                npm_warn_slot = Some(out.len());
                out.push(String::new());
            }
            continue;
        }

        out.push(line.to_string());
    }
    flush_run!();

    if let Some(slot) = deprecation_slot {
        out[slot] = format!("... +{} more deprecated packages", deprecations - DEPRECATION_KEEP);
    }
    if let Some(slot) = npm_warn_slot {
        out[slot] = format!("... +{} more warnings", npm_warnings - NPM_WARN_KEEP);
    }

    let joined = out.join("\n");
    let result = joined.trim_end_matches('\n');
    if result.is_empty() { input.to_string() } else { result.to_string() }
}

/// `buildOutput.filterName` asal.
pub const FILTER_NAME: &str = "build-output";

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn collapses_compiling_run() {
        let input = "   Compiling a v1\n   Compiling b v1\n   Compiling c v1\ndone";
        assert_eq!(buildOutput(input), "Compiled 3 packages\ndone");
    }

    #[test]
    fn single_progress_line_kept() {
        assert_eq!(buildOutput("Compiling a v1\ndone"), "Compiling a v1\ndone");
    }

    #[test]
    fn collapses_blank_runs_and_caps_warnings() {
        let input = "x\n\n\ny\nnpm warn a\nnpm warn b\nnpm warn c\nnpm warn d\nnpm warn e\nnpm warn f\nnpm warn g";
        let out = buildOutput(input);
        assert!(out.contains("... +2 more warnings"), "{}", out);
        assert!(!out.contains("\n\n\n"), "{}", out);
    }

    #[test]
    fn caps_deprecations() {
        let input = "npm warn deprecated a@1\nnpm warn deprecated b@1\nnpm warn deprecated c@1\nnpm warn deprecated d@1";
        let out = buildOutput(input);
        assert!(out.contains("... +1 more deprecated packages"), "{}", out);
    }
}
