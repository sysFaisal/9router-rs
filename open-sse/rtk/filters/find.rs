//! port dari 9router `open-sse/rtk/filters/find.js`.
//! Port of find_wrapper (rtk/src/cmds/system/pipe_cmd.rs:89-128)
//! Group by parent dir, show basenames, cap 10/dir and 20 dirs total

#![allow(dead_code)]

use std::collections::BTreeMap;

use super::super::constants::{FIND_PER_DIR_MAX, FIND_TOTAL_DIR_MAX};

/// `find.filterName` asal.
pub const FILTER_NAME: &str = "find";

pub fn find(input: &str) -> String {
    let lines: Vec<&str> = input.split('\n').filter(|l| !l.trim().is_empty()).collect();
    if lines.is_empty() {
        return input.to_string();
    }

    let mut by_dir: BTreeMap<String, Vec<String>> = BTreeMap::new();

    for path in &lines {
        // Accept both Unix ("/a/b") and Windows ("C:\\a\\b") separators
        let last_sep = path.rfind(['/', '\\']);
        let (dir, basename) = match last_sep {
            None => (".".to_string(), path.to_string()),
            Some(i) => {
                let d = &path[..i];
                let dir = if d.is_empty() { "/".to_string() } else { d.to_string() };
                (dir, path[i + 1..].to_string())
            }
        };
        by_dir.entry(dir).or_default().push(basename);
    }

    // Rust: dirs.sort_by_key(|(d, _)| d.clone()) — BTreeMap already ascends (JS .sort()).
    let dirs: Vec<&String> = by_dir.keys().collect();
    let mut out = format!("{} files in {} dirs:\n\n", lines.len(), dirs.len());

    let show_dirs = dirs.iter().take(FIND_TOTAL_DIR_MAX);
    for dir in show_dirs {
        let files = &by_dir[*dir];
        let dir_label = dir.replace('\\', "/");
        out += &format!("{}/  ({})\n", dir_label, files.len());
        for f in files.iter().take(FIND_PER_DIR_MAX) {
            out += &format!("  {}\n", f);
        }
        if files.len() > FIND_PER_DIR_MAX {
            out += &format!("  +{}\n", files.len() - FIND_PER_DIR_MAX);
        }
    }
    if dirs.len() > FIND_TOTAL_DIR_MAX {
        out += &format!("\n+{} more dirs\n", dirs.len() - FIND_TOTAL_DIR_MAX);
    }

    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn groups_by_dir_sorted() {
        let input = "/b/x.txt\n/a/y.txt\n/a/z.txt";
        assert_eq!(
            find(input),
            "3 files in 2 dirs:\n\n/a/  (2)\n  y.txt\n  z.txt\n/b/  (1)\n  x.txt\n"
        );
    }

    #[test]
    fn bare_name_uses_dot_dir() {
        assert_eq!(find("file.txt"), "1 files in 1 dirs:\n\n./  (1)\n  file.txt\n");
    }

    #[test]
    fn windows_separators() {
        let input = "C:\\a\\b.txt\nC:\\a\\c.txt";
        assert_eq!(find(input), "2 files in 1 dirs:\n\nC:/a/  (2)\n  b.txt\n  c.txt\n");
    }

    #[test]
    fn empty_input_passthrough() {
        assert_eq!(find(""), "");
        assert_eq!(find("  \n\n"), "  \n\n");
    }
}
