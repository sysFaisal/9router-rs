//! port dari 9router `open-sse/rtk/autodetect.js`.
//! Port of auto_detect_filter (rtk/src/cmds/system/pipe_cmd.rs:132-188) + JS extras
//! Detection order: git-log → git-diff → git-status → pytest → go-test → build-output → grep → find
//!                  → tree → ls → search-list → read-numbered → dedup-log → smart-truncate → null
//! Regex JS diterapkan manual per baris (multiline `^`/`$` asal), tanpa crate regex.

#![allow(dead_code)]

use super::constants::{isDisabledFilter, DETECT_WINDOW, READ_NUMBERED_MIN_HIT_RATIO, SMART_TRUNCATE_MIN_LINES};
use super::filters::buildOutput::buildOutput;
use super::filters::dedupLog::dedupLog;
use super::filters::find::find;
use super::filters::gitDiff::gitDiff;
use super::filters::gitLog::gitLog;
use super::filters::gitStatus::gitStatus;
use super::filters::goTest::{goTest, isGoTestJson};
use super::filters::grep::grep;
use super::filters::ls::ls;
use super::filters::pytest::pytest;
use super::filters::readNumbered::{isReadNumberedLine, readNumbered};
use super::filters::searchList::{isSearchListHeader, searchList};
use super::filters::smartTruncate::smartTruncate;
use super::filters::tree::tree;

/// Filter hasil deteksi — padanan fungsi JS dengan properti `filterName`.
#[derive(Debug, Clone, Copy)]
pub struct FilterDef {
    pub name: &'static str,
    pub apply: fn(&str) -> String,
}

fn applyGitDiff(text: &str) -> String {
    gitDiff(text)
}
fn applyGitLog(text: &str) -> String {
    gitLog(text)
}

pub const FILTER_GIT_LOG: FilterDef = FilterDef { name: "git-log", apply: applyGitLog };
pub const FILTER_GIT_DIFF: FilterDef = FilterDef { name: "git-diff", apply: applyGitDiff };
pub const FILTER_GIT_STATUS: FilterDef = FilterDef { name: "git-status", apply: gitStatus };
pub const FILTER_PYTEST: FilterDef = FilterDef { name: "pytest", apply: pytest };
pub const FILTER_GO_TEST: FilterDef = FilterDef { name: "go-test", apply: goTest };
pub const FILTER_BUILD_OUTPUT: FilterDef = FilterDef { name: "build-output", apply: buildOutput };
pub const FILTER_GREP: FilterDef = FilterDef { name: "grep", apply: grep };
pub const FILTER_FIND: FilterDef = FilterDef { name: "find", apply: find };
pub const FILTER_TREE: FilterDef = FilterDef { name: "tree", apply: tree };
pub const FILTER_LS: FilterDef = FilterDef { name: "ls", apply: ls };
pub const FILTER_SEARCH_LIST: FilterDef = FilterDef { name: "search-list", apply: searchList };
pub const FILTER_READ_NUMBERED: FilterDef = FilterDef { name: "read-numbered", apply: readNumbered };
pub const FILTER_DEDUP_LOG: FilterDef = FilterDef { name: "dedup-log", apply: dedupLog };
pub const FILTER_SMART_TRUNCATE: FilterDef = FilterDef { name: "smart-truncate", apply: smartTruncate };

// --- Regex manual (padanan konstanta RE_* asal) ---

fn isHexStr(s: &str) -> bool {
    s.bytes().all(|b| b.is_ascii_hexdigit())
}

/// `RE_GIT_LOG = /^[*|/\\ ]*commit [0-9a-f]{7,40}$/m`
fn isGitLogLine(line: &str) -> bool {
    let mut i = 0usize;
    for c in line.chars() {
        if matches!(c, '*' | '|' | '/' | '\\' | ' ') {
            i += c.len_utf8();
        } else {
            break;
        }
    }
    let Some(rest) = line[i..].strip_prefix("commit ") else { return false };
    (7..=40).contains(&rest.len()) && isHexStr(rest)
}

/// `RE_PORCELAIN = /^[ MADRCU?!][ MADRCU?!] \S/m` pada satu baris.
fn isPorcelainLine(line: &str) -> bool {
    let chars: Vec<char> = line.chars().collect();
    chars.len() >= 4
        && matches!(chars[0], ' ' | 'M' | 'A' | 'D' | 'R' | 'C' | 'U' | '?' | '!')
        && matches!(chars[1], ' ' | 'M' | 'A' | 'D' | 'R' | 'C' | 'U' | '?' | '!')
        && chars[2] == ' '
        && !chars[3].is_whitespace()
}

fn startsCi(line: &str, prefix_lower: &str) -> bool {
    let mut chars = line.chars();
    for want in prefix_lower.chars() {
        match chars.next() {
            Some(c) if c.to_lowercase().eq(std::iter::once(want)) => {}
            _ => return false,
        }
    }
    true
}

/// `RE_BUILD_OUTPUT=.../im` pada satu baris.
fn isBuildOutputLine(line: &str) -> bool {
    // Alternatif tanpa \s* depan: harus di awal baris persis.
    for kw in ["npm warn", "npm error", "npm err!", "yarn warn", "yarn error"] {
        if startsCi(line, kw) {
            return true;
        }
    }
    if line.starts_with("[ERROR]") {
        return true;
    }
    if startsCi(line, "build success") || startsCi(line, "build failed") {
        return true;
    }
    // `added \d+ package`
    if let Some(rest) = line.strip_prefix("added ") {
        let digits: usize = rest.bytes().take_while(|b| b.is_ascii_digit()).count();
        if digits > 0 && rest[digits..].starts_with(" package") {
            return true;
        }
    }
    if startsCi(line, "successfully installed") || startsCi(line, "successfully built") {
        return true;
    }
    if line.starts_with("ERROR:") {
        return true;
    }
    // Alternatif \s*: boleh diawali whitespace.
    let trimmed = line.trim_start();
    // `\s*Compiling\s+\S+` / `\s*Downloading\s+\S+`
    for kw in ["compiling", "downloading"] {
        if startsCi(trimmed, kw) {
            let rest = &trimmed[kw.len()..];
            if rest.starts_with(char::is_whitespace) && rest.trim_start().chars().next().is_some() {
                return true;
            }
        }
    }
    // `\s*Finished\s+`
    if startsCi(trimmed, "finished") {
        let rest = &trimmed["finished".len()..];
        if rest.starts_with(char::is_whitespace) {
            return true;
        }
    }
    false
}

/// `RE_TREE_GLYPH = /[├└]──|│  /`
fn hasTreeGlyph(head: &str) -> bool {
    head.contains("├\u{2500}\u{2500}")
        || head.contains("└\u{2500}\u{2500}")
        || head.contains("│  ")
}

/// `RE_LS_ROW = /^[-dlbcps][rwx-]{9}/m` pada satu baris.
fn isLsRow(line: &str) -> bool {
    let chars: Vec<char> = line.chars().collect();
    chars.len() >= 10
        && matches!(chars[0], '-' | 'd' | 'l' | 'b' | 'c' | 'p' | 's')
        && chars[1..10].iter().all(|c| matches!(c, 'r' | 'w' | 'x' | '-'))
}

/// `RE_LS_TOTAL = /^total \d+$/m` pada satu baris.
fn isLsTotal(line: &str) -> bool {
    let Some(rest) = line.strip_prefix("total ") else { return false };
    !rest.is_empty() && rest.bytes().all(|b| b.is_ascii_digit())
}

/// `RE_GIT_STATUS` pada satu baris.
fn isGitStatusLine(line: &str) -> bool {
    line.starts_with("On branch ")
        || line.starts_with("nothing to commit")
        || line.starts_with("Changes not ")
        || line.starts_with("Changes to be ")
        || line.starts_with("Untracked files:")
}

// Detected shapes whose filter is disabled stay uncompressed: falling through to
// a later detector could mangle them differently (e.g. diff context as porcelain).
/// Padanan `autoDetectFilter(text)` asal.
pub fn autoDetectFilter(text: &str) -> Option<FilterDef> {
    let detected = detectFilter(text);
    match detected {
        Some(f) if isDisabledFilter(f.name) => None,
        other => other,
    }
}

// Raw shape detection, ignoring DISABLED_FILTERS (kept for priority tests).
/// Padanan `detectFilter(text)` asal.
pub fn detectFilter(text: &str) -> Option<FilterDef> {
    // Rust: floor_char_boundary to avoid UTF-8 split — JS .slice() by char is safe
    let head: String = text.chars().take(DETECT_WINDOW).collect();
    let head_lines: Vec<&str> = head.split('\n').collect();

    if head_lines.iter().any(|l| isGitLogLine(l)) {
        return Some(FILTER_GIT_LOG);
    }
    if head_lines.iter().any(|l| l.starts_with("diff --git ") || l.starts_with("@@ ")) {
        return Some(FILTER_GIT_DIFF);
    }
    if head_lines.iter().any(|l| isGitStatusLine(l)) {
        return Some(FILTER_GIT_STATUS);
    }

    // Test runners come before build output/grep, as upstream orders them.
    if head.contains("=== test session starts") {
        return Some(FILTER_PYTEST);
    }
    if isGoTestJson(&head) {
        return Some(FILTER_GO_TEST);
    }

    // Build output BEFORE porcelain check: prevents cargo "Compiling" misdetection as git-status
    if head_lines.iter().any(|l| isBuildOutputLine(l)) {
        return Some(FILTER_BUILD_OUTPUT);
    }

    if isMostlyPorcelain(&head, &head_lines) {
        return Some(FILTER_GIT_STATUS);
    }

    let lines = &head_lines;
    let non_empty: Vec<&&str> = lines.iter().filter(|l| !l.trim().is_empty()).collect();

    // Rust grep rule: first 5 non-empty lines, ANY matches "file:number:content"
    if non_empty.iter().take(5).any(|l| isGrepLine(l)) {
        return Some(FILTER_GREP);
    }

    // Rust find rule: ALL non-empty lines path-like (no ':'), >=3 lines
    if non_empty.len() >= 3 && non_empty.iter().all(|l| isPathLike(l)) {
        return Some(FILTER_FIND);
    }

    // Tree: contains box-drawing glyphs typical of `tree` command
    if hasTreeGlyph(&head) {
        return Some(FILTER_TREE);
    }

    // ls -la: has "total N" header or >=3 rows starting with perms string
    if head_lines.iter().any(|l| isLsTotal(l)) || head_lines.iter().filter(|l| isLsRow(l)).count() >= 3 {
        return Some(FILTER_LS);
    }

    // Cursor Glob search list header
    if head_lines.first().is_some_and(|l| isSearchListHeader(l)) {
        return Some(FILTER_SEARCH_LIST);
    }

    // Line-numbered file dump ("  N|content") — fire only if many lines match
    if lines.len() >= SMART_TRUNCATE_MIN_LINES && isLineNumbered(lines) {
        return Some(FILTER_READ_NUMBERED);
    }

    // Fallback: dedupLog for generic multi-line noise with duplicates
    if non_empty.len() >= 5 {
        return Some(FILTER_DEDUP_LOG);
    }

    // Last resort: big blob with no structure — smart truncate
    if text.split('\n').count() >= SMART_TRUNCATE_MIN_LINES {
        return Some(FILTER_SMART_TRUNCATE);
    }

    None
}

fn isGrepLine(line: &str) -> bool {
    // Rust: splitn(3, ':') → parts.len()==3 && parts[1].parse::<usize>().is_ok()
    let Some(first) = line.find(':') else { return false };
    let Some(second_rel) = line[first + 1..].find(':') else { return false };
    let lineno = &line[first + 1..first + 1 + second_rel];
    !lineno.is_empty() && lineno.bytes().all(|b| b.is_ascii_digit())
}

fn isPathLike(line: &str) -> bool {
    let t = line.trim();
    if t.is_empty() {
        return false;
    }
    // A drive-letter prefix (e.g. "C:\Users\me" or "C:/Users/me") marks a
    // Windows absolute path, so treat the whole line as path-like.
    let bytes = t.as_bytes();
    if bytes.len() >= 3
        && bytes[0].is_ascii_alphabetic()
        && bytes[1] == b':'
        && (bytes[2] == b'\\' || bytes[2] == b'/')
    {
        return true;
    }
    if t.contains(':') {
        return false;
    }
    t.starts_with('.') || t.starts_with('/') || t.contains('/')
}

fn isMostlyPorcelain(_head: &str, head_lines: &[&str]) -> bool {
    let lines: Vec<&&str> = head_lines.iter().filter(|l| !l.trim().is_empty()).collect();
    if lines.len() < 3 {
        return false;
    }
    // Numbered lines ("N|content", e.g. a padded line-number gutter) are never
    // porcelain, even though a padded number can mimic the two status columns. (#5957)
    let num_hits = lines.iter().filter(|l| isReadNumberedLine(l)).count();
    if num_hits as f64 / lines.len() as f64 >= 0.6 {
        return false;
    }
    let hits = lines.iter().filter(|l| isPorcelainLine(l)).count();
    hits as f64 / lines.len() as f64 >= 0.6
}

fn isLineNumbered(lines: &[&str]) -> bool {
    let mut hits = 0usize;
    let mut non_empty = 0usize;
    for l in lines.iter().take(100) {
        if l.is_empty() {
            continue;
        }
        non_empty += 1;
        if isReadNumberedLine(l) {
            hits += 1;
        }
    }
    if non_empty < 5 {
        return false;
    }
    hits as f64 / non_empty as f64 >= READ_NUMBERED_MIN_HIT_RATIO
}

#[cfg(test)]
mod tests {
    use super::*;

    fn name(text: &str) -> Option<&'static str> {
        detectFilter(text).map(|f| f.name)
    }

    #[test]
    fn detects_git_log_first() {
        assert_eq!(name("commit abc1234def\nAuthor: x"), Some("git-log"));
    }

    #[test]
    fn detects_git_diff() {
        assert_eq!(name("diff --git a/f b/f\n@@ -1 +1 @@\n+x"), Some("git-diff"));
    }

    #[test]
    fn detects_pytest_before_build() {
        assert_eq!(name("=== test session starts ===\nCompiling x"), Some("pytest"));
    }

    #[test]
    fn detects_build_output() {
        assert_eq!(name("   Compiling serde v1.0\n   Compiling tokio v1"), Some("build-output"));
    }

    #[test]
    fn detects_grep_from_first_five() {
        let input = "src/a.rs:10:hit\nsrc/b.rs:2:hit2\nplain\nplain2\nplain3";
        assert_eq!(name(input), Some("grep"));
    }

    #[test]
    fn detects_find_all_paths() {
        assert_eq!(name("/a/b.txt\n/c/d.txt\n/e/f.txt"), Some("find"));
    }

    #[test]
    fn detects_tree_glyph() {
        assert_eq!(name("root\n├── a.txt\n└── b.txt"), Some("tree"));
    }

    #[test]
    fn detects_ls_total() {
        assert_eq!(name("total 12\n-rw-r--r-- 1 a a 5 Jan 1 2024 f"), Some("ls"));
    }

    #[test]
    fn detects_search_list_header() {
        assert_eq!(
            name("Result of search in '/s' (total 2 files):\n- /a/x.txt\n- /a/y.txt"),
            Some("search-list")
        );
    }

    #[test]
    fn fallback_dedup_for_noisy_multiline() {
        assert_eq!(name("l1\nl2\nl3\nl4\nl5"), Some("dedup-log"));
    }

    #[test]
    fn short_text_no_filter() {
        assert_eq!(name("hello\nworld"), None);
        assert_eq!(name(""), None);
    }

    #[test]
    fn disabled_filters_suppressed_by_auto_detect() {
        // git-log/git-diff/grep terdeteksi mentah, tetapi autoDetect menekan
        // (DISABLED_FILTERS). find tidak termasuk daftar terlarang.
        assert!(detectFilter("commit abc1234def\nx").is_some());
        assert!(autoDetectFilter("commit abc1234def\nx").is_none());
        assert!(autoDetectFilter("diff --git a/f b/f\n@@ -1 +1 @@\n+x").is_none());
        assert!(autoDetectFilter("src/a.rs:10:hit\nsrc/b.rs:2:x\na\nb\nc").is_none());
        assert_eq!(autoDetectFilter("/a/b.txt\n/c/d.txt\n/e/f.txt").map(|f| f.name), Some("find"));
    }
}
