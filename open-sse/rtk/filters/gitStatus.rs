//! port dari 9router `open-sse/rtk/filters/gitStatus.js`.
//! Port of git::format_status_output (rtk/src/cmds/git/git.rs:619-730)
//! Output format:
//!   * <branch>
//!   + Staged: N files
//!      path1
//!      ... +K more
//!   ~ Modified: N files
//!   ? Untracked: N files
//!   conflicts: N files
//!   clean — nothing to commit

#![allow(dead_code)]

/// `gitStatus.filterName` asal.
pub const FILTER_NAME: &str = "git-status";

fn isPorcelainCol(c: char) -> bool {
    matches!(c, ' ' | 'M' | 'A' | 'D' | 'R' | 'C' | 'U' | '?' | '!')
}

fn contains_ci(haystack: &str, needle: &str) -> bool {
    haystack.to_lowercase().contains(needle)
}

pub fn gitStatus(input: &str) -> String {
    let lines: Vec<&str> = input.split('\n').collect();
    if lines.is_empty() || (lines.len() == 1 && lines[0].trim().is_empty()) {
        return "Clean working tree".to_string();
    }

    let mut branch = String::new();
    let mut staged_files: Vec<String> = Vec::new();
    let mut modified_files: Vec<String> = Vec::new();
    let mut untracked_files: Vec<String> = Vec::new();
    let mut conflict_files: Vec<String> = Vec::new();
    let mut staged: usize = 0;
    let mut modified: usize = 0;
    let mut untracked: usize = 0;
    let mut conflicts: usize = 0;
    let mut in_untracked_section = false;

    for raw in &lines {
        if raw.trim().is_empty() {
            in_untracked_section = false;
            continue;
        }

        // Long-form branch detection (LLM usually sends this, not porcelain)
        if let Some(rest) = raw.strip_prefix("On branch ") {
            branch = rest.split_whitespace().next().unwrap_or(rest).to_string();
            continue;
        }

        // Porcelain branch header: "## main...origin/main"
        if raw.starts_with("##") {
            branch = raw.trim_start_matches("##").trim_start().to_string();
            continue;
        }

        // Long form groups untracked paths under this header, one bare path per line
        if raw.starts_with("Untracked files:") {
            in_untracked_section = true;
            continue;
        }
        if in_untracked_section {
            let path = raw.trim();
            if !path.starts_with('(') {
                untracked += 1;
                untracked_files.push(path.to_string());
            }
            continue;
        }

        // Porcelain status (2 chars + space + path)
        let raw_chars: Vec<char> = raw.chars().collect();
        if raw_chars.len() >= 3
            && isPorcelainCol(raw_chars[0])
            && isPorcelainCol(raw_chars[1])
            && raw_chars[2] == ' '
        {
            let x = raw_chars[0];
            let y = raw_chars[1];
            let file: String = raw_chars[3..].iter().collect();

            if &raw[..2] == "??" {
                untracked += 1;
                untracked_files.push(file);
                continue;
            }

            if matches!(x, 'M' | 'A' | 'D' | 'R' | 'C') {
                staged += 1;
                staged_files.push(file.clone());
            } else if x == 'U' {
                conflicts += 1;
                conflict_files.push(file.clone());
            }

            if y == 'M' || y == 'D' {
                modified += 1;
                modified_files.push(file);
            }
            continue;
        }

        // Long form fallback ("modified:   path", "new file:   path", ...)
        let trimmed_lead = raw.trim_start();
        let matched_kind: Option<(&str, &str)> = ["both modified", "modified", "new file", "deleted", "renamed"]
            .iter()
            .find_map(|kind| {
                // Regex: /^\s*(kind):\s+(.+)$/ — ':' tepat sesudah kind, lalu \s+.
                let after = trimmed_lead.strip_prefix(kind)?.strip_prefix(':')?;
                if !after.starts_with(char::is_whitespace) {
                    return None;
                }
                Some((*kind, after.trim()))
            });
        if let Some((kind, path)) = matched_kind {
            let path = path.trim().to_string();
            match kind {
                "both modified" => {
                    conflicts += 1;
                    conflict_files.push(path);
                }
                "modified" | "deleted" => {
                    modified += 1;
                    modified_files.push(path);
                }
                "new file" | "renamed" => {
                    staged += 1;
                    staged_files.push(path);
                }
                _ => {}
            }
            continue;
        }

        // "Untracked files:" section — gather bare paths after this marker
        // Handled implicitly: plain paths without markers are skipped (safer).
    }

    // Nothing parsed as a status line, no branch, and no explicit "clean"
    // marker → this was not git-status output. Return the input untouched
    // instead of fabricating "clean — nothing to commit". (#5957)
    let has_clean_marker = contains_ci(input, "nothing to commit");
    if staged == 0 && modified == 0 && untracked == 0 && conflicts == 0 && branch.is_empty() && !has_clean_marker {
        return input.to_string();
    }

    let mut out = String::new();
    if !branch.is_empty() {
        out += &format!("* {}\n", branch);
    }

    if staged > 0 {
        out += &format!("+ Staged: {} files\n", staged);
        for f in &staged_files {
            out += &format!("   {}\n", f);
        }
    }

    if modified > 0 {
        out += &format!("~ Modified: {} files\n", modified);
        for f in &modified_files {
            out += &format!("   {}\n", f);
        }
    }

    if untracked > 0 {
        out += &format!("? Untracked: {} files\n", untracked);
        for f in &untracked_files {
            out += &format!("   {}\n", f);
        }
    }

    if conflicts > 0 {
        out += &format!("conflicts: {} files\n", conflicts);
        for f in &conflict_files {
            out += &format!("   {}\n", f);
        }
    }

    if staged == 0 && modified == 0 && untracked == 0 && conflicts == 0 {
        out += "clean — nothing to commit\n";
    }

    out.trim_end_matches('\n').to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn long_form_branch_and_modified() {
        let input = "On branch main\nChanges not staged for commit:\n\tmodified:   src/a.rs\n";
        let out = gitStatus(input);
        assert!(out.contains("* main"), "{}", out);
        assert!(out.contains("~ Modified: 1 files"), "{}", out);
        assert!(out.contains("   src/a.rs"), "{}", out);
    }

    #[test]
    fn porcelain_untracked_and_staged() {
        let input = "## main\nM  staged.rs\n?? new.rs\n M unstaged.rs";
        let out = gitStatus(input);
        assert!(out.contains("* main"), "{}", out);
        assert!(out.contains("+ Staged: 1 files"), "{}", out);
        assert!(out.contains("? Untracked: 1 files"), "{}", out);
        assert!(out.contains("~ Modified: 1 files"), "{}", out);
    }

    #[test]
    fn untracked_section_paths() {
        let input = "On branch dev\nUntracked files:\n\tfoo.txt\n\t(use \"git add\")\n";
        let out = gitStatus(input);
        assert!(out.contains("? Untracked: 1 files"), "{}", out);
        assert!(out.contains("   foo.txt"), "{}", out);
    }

    #[test]
    fn non_status_input_passthrough() {
        assert_eq!(gitStatus("just some text\nmore text"), "just some text\nmore text");
    }

    #[test]
    fn clean_marker_output() {
        let input = "On branch main\nnothing to commit, working tree clean";
        assert_eq!(gitStatus(input), "* main\nclean — nothing to commit");
    }

    #[test]
    fn empty_input_clean_tree() {
        assert_eq!(gitStatus(""), "Clean working tree");
    }
}
