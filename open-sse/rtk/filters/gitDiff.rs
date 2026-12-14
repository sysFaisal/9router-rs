//! port dari 9router `open-sse/rtk/filters/gitDiff.js`.
//! Port of Rust git::compact_diff (src/cmds/git/git.rs L325-413)
//! Compacts unified diff: file headers, hunk-level truncation at 100 lines, +/-/context counting

#![allow(dead_code)]

use super::super::constants::GIT_DIFF_HUNK_MAX_LINES;

/// `gitDiff.filterName` asal.
pub const FILTER_NAME: &str = "git-diff";

pub fn gitDiff(diff: &str) -> String {
    gitDiffWithMax(diff, 500)
}

pub fn gitDiffWithMax(diff: &str, maxLines: usize) -> String {
    let mut result: Vec<String> = Vec::new();
    let mut current_file = String::new();
    let mut added: usize = 0;
    let mut removed: usize = 0;
    let mut in_hunk = false;
    let mut hunk_shown: usize = 0;
    let mut hunk_skipped: usize = 0;
    let mut was_truncated = false;
    let max_hunk_lines = GIT_DIFF_HUNK_MAX_LINES;

    'outer: for line in diff.split('\n') {
        if line.starts_with("diff --git") {
            if hunk_skipped > 0 {
                result.push(format!("  ... ({} lines truncated)", hunk_skipped));
                was_truncated = true;
                hunk_skipped = 0;
            }
            if !current_file.is_empty() && (added > 0 || removed > 0) {
                result.push(format!("  +{} -{}", added, removed));
            }
            // parts = line.split(" b/"); take parts[1..].join(" b/")
            current_file = match line.find(" b/") {
                Some(i) => line[i + 3..].to_string(),
                None => "unknown".to_string(),
            };
            result.push(format!("\n{}", current_file));
            added = 0;
            removed = 0;
            in_hunk = false;
            hunk_shown = 0;
        } else if line.starts_with("@@") {
            if hunk_skipped > 0 {
                result.push(format!("  ... ({} lines truncated)", hunk_skipped));
                was_truncated = true;
                hunk_skipped = 0;
            }
            in_hunk = true;
            hunk_shown = 0;
            result.push(format!("  {}", line));
        } else if in_hunk {
            if line.starts_with('+') && !line.starts_with("+++") {
                added += 1;
                if hunk_shown < max_hunk_lines {
                    result.push(format!("  {}", line));
                    hunk_shown += 1;
                } else {
                    hunk_skipped += 1;
                }
            } else if line.starts_with('-') && !line.starts_with("---") {
                removed += 1;
                if hunk_shown < max_hunk_lines {
                    result.push(format!("  {}", line));
                    hunk_shown += 1;
                } else {
                    hunk_skipped += 1;
                }
            } else if hunk_shown < max_hunk_lines && !line.starts_with('\\') {
                if hunk_shown > 0 {
                    result.push(format!("  {}", line));
                    hunk_shown += 1;
                }
            }
        }

        if result.len() >= maxLines {
            result.push("\n... (more changes truncated)".to_string());
            was_truncated = true;
            break 'outer;
        }
    }

    if hunk_skipped > 0 {
        result.push(format!("  ... ({} lines truncated)", hunk_skipped));
        was_truncated = true;
    }

    if !current_file.is_empty() && (added > 0 || removed > 0) {
        result.push(format!("  +{} -{}", added, removed));
    }

    if was_truncated {
        result.push("[full diff: rtk git diff --no-compact]".to_string());
    }

    result.join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compacts_simple_diff() {
        let input = "diff --git a/f.txt b/f.txt\n@@ -1 +1 @@\n-old\n+new\n ctx";
        // Baris konteks pertama di hunk (hunkShown==0 sesudah @@) dilewati asal:
        // cabang context hanya push bila hunkShown > 0.
        let out = gitDiff(input);
        assert!(out.contains("\nf.txt"), "{}", out);
        assert!(out.contains("  @@ -1 +1 @@"), "{}", out);
        assert!(out.contains("  -old"), "{}", out);
        assert!(out.contains("  +new"), "{}", out);
        assert!(out.contains("  +1 -1"), "{}", out);
    }

    #[test]
    fn truncates_hunk_beyond_100_lines() {
        let mut input = String::from("diff --git a/f b/f\n@@ -1,200 +1,200 @@ x\n");
        for i in 0..150 {
            input.push_str(&format!("+line{}\n", i));
        }
        let out = gitDiff(&input);
        assert!(out.contains("  ... (50 lines truncated)"), "{}", out);
        assert!(out.contains("[full diff: rtk git diff --no-compact]"), "{}", out);
    }
}
