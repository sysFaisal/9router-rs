//! port dari 9router `open-sse/rtk/filters/tree.js`.
//! Port of filter_tree_output (rtk/src/cmds/system/tree.rs:65-94)
//! Removes summary line (e.g. "5 directories, 23 files") and trailing blanks.

#![allow(dead_code)]

/// `tree.filterName` asal.
pub const FILTER_NAME: &str = "tree";

pub fn tree(input: &str) -> String {
    let lines: Vec<&str> = input.split('\n').collect();
    if lines.is_empty() {
        return input.to_string();
    }

    let mut filtered: Vec<&str> = Vec::new();
    for line in lines {
        // Drop "X directories, Y files" summary
        if line.contains("director") && line.contains("file") {
            continue;
        }
        // Drop leading blanks
        if line.trim().is_empty() && filtered.is_empty() {
            continue;
        }
        filtered.push(line);
    }

    // Drop trailing blanks
    while filtered.last().is_some_and(|l| l.trim().is_empty()) {
        filtered.pop();
    }

    filtered.join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn drops_summary_and_trailing_blanks() {
        let input = "\nroot/\n└── a.txt\n\n5 directories, 23 files\n\n";
        assert_eq!(tree(input), "root/\n└── a.txt");
    }

    #[test]
    fn keeps_interior_blanks() {
        assert_eq!(tree("a\n\nb"), "a\n\nb");
    }
}
