//! port dari 9router `open-sse/rtk/filters/searchList.js`.
//! Compact "Result of search in '...' (total N files):\n- path\n- path" output
//! (Cursor Glob tool). Groups by parent dir like find, shows basenames.

#![allow(dead_code)]

use std::collections::BTreeMap;

use super::super::constants::{SEARCH_LIST_PER_DIR_MAX, SEARCH_LIST_TOTAL_DIR_MAX};

/// `searchList.filterName` asal.
pub const FILTER_NAME: &str = "search-list";

/// Padanan `SEARCH_LIST_HEADER_RE = /^Result of search in '[^']*' \(total (\d+) files?\):/` asal.
pub fn isSearchListHeader(line: &str) -> bool {
    let Some(rest) = line.strip_prefix("Result of search in '") else { return false };
    let Some(end_quote) = rest.find('\'') else { return false };
    let tail = &rest[end_quote + 1..];
    let Some(tail) = tail.strip_prefix(" (total ") else { return false };
    let digits: usize = tail.bytes().take_while(|b| b.is_ascii_digit()).count();
    if digits == 0 {
        return false;
    }
    let tail = &tail[digits..];
    tail.starts_with(" file):") || tail.starts_with(" files):")
}

pub fn searchList(input: &str) -> String {
    let lines: Vec<&str> = input.split('\n').collect();
    if lines.is_empty() {
        return input.to_string();
    }

    // First line must be the header (validated by autodetect too)
    let header = lines.first().copied().unwrap_or("");
    let rest = &lines[1.min(lines.len())..];

    let mut paths: Vec<String> = Vec::new();
    for raw in rest {
        let t = raw.trim();
        if !t.starts_with("- ") {
            continue;
        }
        paths.push(t[2..].to_string());
    }
    if paths.is_empty() {
        return input.to_string();
    }

    let mut by_dir: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for p in &paths {
        let (dir, name) = match p.rfind('/') {
            None => (".".to_string(), p.clone()),
            Some(i) => {
                let d = &p[..i];
                let dir = if d.is_empty() { "/".to_string() } else { d.to_string() };
                (dir, p[i + 1..].to_string())
            }
        };
        by_dir.entry(dir).or_default().push(name);
    }

    let dirs: Vec<&String> = by_dir.keys().collect();
    let mut out = format!("{}\n{} files in {} dirs:\n\n", header, paths.len(), dirs.len());

    for dir in dirs.iter().take(SEARCH_LIST_TOTAL_DIR_MAX) {
        let names = &by_dir[*dir];
        out += &format!("{}/ ({}):\n", dir, names.len());
        for n in names.iter().take(SEARCH_LIST_PER_DIR_MAX) {
            out += &format!("  {}\n", n);
        }
        if names.len() > SEARCH_LIST_PER_DIR_MAX {
            out += &format!("  +{}\n", names.len() - SEARCH_LIST_PER_DIR_MAX);
        }
        out.push('\n');
    }
    if dirs.len() > SEARCH_LIST_TOTAL_DIR_MAX {
        out += &format!("+{} more dirs\n", dirs.len() - SEARCH_LIST_TOTAL_DIR_MAX);
    }

    out.trim_end_matches('\n').to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn header_match() {
        assert!(isSearchListHeader("Result of search in '/src' (total 2 files):"));
        assert!(isSearchListHeader("Result of search in 'x' (total 1 file):"));
        assert!(!isSearchListHeader("Result of search in '' (total x files):"));
        assert!(!isSearchListHeader("other header"));
    }

    #[test]
    fn groups_by_dir() {
        let input = "Result of search in '/s' (total 3 files):\n- /a/one.txt\n- /a/two.txt\n- /b/three.txt";
        assert_eq!(
            searchList(input),
            "Result of search in '/s' (total 3 files):\n3 files in 2 dirs:\n\n/a/ (2):\n  one.txt\n  two.txt\n\n/b/ (1):\n  three.txt"
        );
    }

    #[test]
    fn no_paths_passthrough() {
        let input = "Result of search in '/s' (total 0 files):";
        assert_eq!(searchList(input), input);
    }
}
