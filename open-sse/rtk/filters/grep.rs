//! port dari 9router `open-sse/rtk/filters/grep.js`.
//! Port of grep_wrapper (rtk/src/cmds/system/pipe_cmd.rs:50-86)
//! Input format: "file:lineno:content" — splitn(3, ':') in Rust

#![allow(dead_code)]

use std::collections::BTreeMap;

use super::super::constants::GREP_PER_FILE_MAX;

/// `grep.filterName` asal.
pub const FILTER_NAME: &str = "grep";

pub fn grep(input: &str) -> String {
    let mut by_file: BTreeMap<String, Vec<(String, String)>> = BTreeMap::new();
    let mut total: usize = 0;

    for line in input.split('\n') {
        // splitn(3, ':') — only split on first 2 colons
        let Some(first) = line.find(':') else { continue };
        let Some(second_rel) = line[first + 1..].find(':') else { continue };
        let second = first + 1 + second_rel;
        let file = &line[..first];
        let line_num_str = &line[first + 1..second];
        let content = &line[second + 1..];
        // Rust: parts[1].parse::<usize>().is_ok(); JS: /^\d+$/
        if line_num_str.is_empty() || !line_num_str.bytes().all(|b| b.is_ascii_digit()) {
            continue;
        }
        total += 1;
        by_file
            .entry(file.to_string())
            .or_default()
            .push((line_num_str.to_string(), content.to_string()));
    }

    if total == 0 {
        return input.to_string();
    }

    // Rust: files.sort_by_key(|(f, _)| *f) — BTreeMap already ascends (JS .sort()).
    let files: Vec<&String> = by_file.keys().collect();
    let mut out = format!("{} matches in {}F:\n\n", total, files.len());

    for file in files {
        let matches = &by_file[file];
        out += &format!("[file] {} ({}):\n", file, matches.len());
        for (line_num, content) in matches.iter().take(GREP_PER_FILE_MAX) {
            // Rust: format!("  {:>4}: {}", line_num, content.trim())
            out += &format!("  {:>4}: {}\n", line_num, content.trim());
        }
        if matches.len() > GREP_PER_FILE_MAX {
            out += &format!("  +{}\n", matches.len() - GREP_PER_FILE_MAX);
        }
        out.push('\n');
    }

    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn groups_and_pads_line_numbers() {
        let input = "src/a.rs:12:hello\nsrc/a.rs:3:world\nsrc/b.rs:7:x";
        assert_eq!(
            grep(input),
            "3 matches in 2F:\n\n[file] src/a.rs (2):\n    12: hello\n     3: world\n\n[file] src/b.rs (1):\n     7: x\n\n"
        );
    }

    #[test]
    fn no_matches_passthrough() {
        assert_eq!(grep("no colons here\nplain"), "no colons here\nplain");
        assert_eq!(grep("file:notanum:x"), "file:notanum:x");
    }

    #[test]
    fn caps_per_file_at_10() {
        let input = (1..=12).map(|i| format!("f.rs:{}:c{}", i, i)).collect::<Vec<_>>().join("\n");
        let out = grep(&input);
        assert!(out.contains("  +2\n"), "{}", out);
        assert!(out.contains("    1: c1\n"));
        assert!(!out.contains("c11"));
    }
}
