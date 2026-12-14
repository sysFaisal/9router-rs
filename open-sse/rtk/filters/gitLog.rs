//! port dari 9router `open-sse/rtk/filters/gitLog.js`.
//! JS-native git-log filter
//! Compresses `git log` output: keeps commit headers, subjects, Author/Date;
//! drops body padding, decoration, embedded diff lines.

#![allow(dead_code)]

use super::super::constants::GIT_LOG_MAX_LINES;

/// `gitLog.filterName` asal.
pub const FILTER_NAME: &str = "git-log";

fn isGraphChar(c: char) -> bool {
    matches!(c, '*' | '|' | '/' | '\\' | ' ')
}

fn isHexSha(s: &str, min: usize, max: usize) -> bool {
    (min..=max).contains(&s.len()) && s.bytes().all(|b| b.is_ascii_hexdigit())
}

/// `/^commit [0-9a-f]{7,40}$/i` pada trimmed, atau `/^[*|/\\ ]+commit [0-9a-f]{7,40}/i`.
fn isCommitHeader(trimmed: &str) -> bool {
    let lower = trimmed.to_lowercase();
    if let Some(rest) = lower.strip_prefix("commit ") {
        let sha = rest.trim_end();
        if isHexSha(sha, 7, 40) && !sha.chars().any(|c| !c.is_ascii_hexdigit()) {
            return true;
        }
    }
    // /^[*|/\\ ]+commit <sha>/i — graph prefix optional, sha without $ anchor.
    let mut idx = 0usize;
    for c in trimmed.chars() {
        if isGraphChar(c) {
            idx += c.len_utf8();
        } else {
            break;
        }
    }
    if idx == 0 {
        return false;
    }
    let rest = &trimmed[idx..];
    if let Some(sha_part) = rest.to_lowercase().strip_prefix("commit ") {
        let sha_len = sha_part.bytes().take_while(|b| b.is_ascii_hexdigit()).count();
        return (7..=40).contains(&sha_len);
    }
    false
}

/// `/^[*|/\\ ]*(Author|Date):/i` pada trimmed.
fn isAuthorDate(trimmed: &str) -> bool {
    let t = trimmed.trim_start_matches(|c| isGraphChar(c));
    let lower = t.to_lowercase();
    lower.starts_with("author:") || lower.starts_with("date:")
}

/// `/^\d+ file\w* changed/` pada trimmed.
fn isStatSummary(trimmed: &str) -> bool {
    let digits: usize = trimmed.bytes().take_while(|b| b.is_ascii_digit()).count();
    if digits == 0 {
        return false;
    }
    let rest = &trimmed[digits..];
    let Some(rest) = rest.strip_prefix(" file") else { return false };
    // \w* lalu " changed"
    let word_len = rest.bytes().take_while(|&b| b.is_ascii_alphanumeric() || b == b'_').count();
    rest[word_len..].starts_with(" changed")
}

/// `/^[*|/\\ ]+([0-9a-f]{7,40}\s+.+)/i` — mengembalikan grup 1 bila cocok.
fn graphOnelineCapture(trimmed: &str) -> Option<&str> {
    let mut idx = 0usize;
    let mut saw_graph = false;
    for c in trimmed.chars() {
        if isGraphChar(c) {
            saw_graph = true;
            idx += c.len_utf8();
        } else {
            break;
        }
    }
    if !saw_graph || idx == 0 {
        return None;
    }
    let rest = &trimmed[idx..];
    let sha_len = rest.bytes().take_while(|b| b.is_ascii_hexdigit()).count();
    if !(7..=40).contains(&sha_len) {
        return None;
    }
    let after = &rest[sha_len..];
    if !after.starts_with(char::is_whitespace) {
        return None;
    }
    let subj = after.trim_start();
    if subj.is_empty() {
        return None;
    }
    Some(rest)
}

/// `/^[0-9a-f]{7,40}\s+/i` pada trimmed.
fn isPlainOneline(trimmed: &str) -> bool {
    let sha_len = trimmed.bytes().take_while(|b| b.is_ascii_hexdigit()).count();
    // Regex greedily mengambil 7..=40 hex lalu butuh \s+; bila run hex > 40,
    // karung mundur regex tetap gagal karena char ke-41 bukan whitespace bila hex.
    if !(7..=40).contains(&sha_len) {
        return false;
    }
    trimmed[sha_len..].starts_with(char::is_whitespace)
}

pub fn gitLog(text: &str) -> String {
    gitLogWithMax(text, GIT_LOG_MAX_LINES)
}

pub fn gitLogWithMax(text: &str, maxLines: usize) -> String {
    if text.is_empty() {
        return String::new();
    }

    let input = text;
    let lines: Vec<&str> = input.split('\n').collect();
    let mut out: Vec<String> = Vec::new();
    let mut skipped: usize = 0;
    let mut in_commit = false;
    let mut subject_seen = false;

    macro_rules! push_line {
        ($l:expr) => {{
            if out.len() < maxLines {
                out.push($l);
                true
            } else {
                skipped += 1;
                false
            }
        }};
    }

    for raw in &lines {
        let line = raw.trim_end();
        let trimmed = line.trim();

        // commit <sha> header — starts new commit entry
        if isCommitHeader(trimmed) {
            in_commit = true;
            subject_seen = false;
            push_line!(line.to_string());
            continue;
        }

        if in_commit {
            // Author / Date — keep as-is
            if isAuthorDate(trimmed) {
                push_line!(trimmed.to_string());
                continue;
            }
            // blank — skip
            if trimmed.is_empty() {
                continue;
            }
            // indented subject (4 spaces, optionally preceded by graph decoration)
            // `/^[*|/\\ ]*    \S/` pada line (bukan trimmed).
            if !subject_seen {
                let mut idx = 0usize;
                for c in line.chars() {
                    if isGraphChar(c) {
                        idx += c.len_utf8();
                    } else {
                        break;
                    }
                }
                // Regex /^[*|/\\ ]*    \\S/ dengan backtracking: coba tiap
                // batas awalan graph-char; sisanya harus 4 spasi + non-spasi.
                let mut subject_hit = false;
                {
                    let mut scan = 0usize;
                    loop {
                        let rest = &line[scan..];
                        if rest.starts_with("    ")
                            && rest[4..].chars().next().is_some_and(|c| !c.is_whitespace())
                        {
                            subject_hit = true;
                            break;
                        }
                        if scan >= idx {
                            break;
                        }
                        scan += line[scan..].chars().next().map(|c| c.len_utf8()).unwrap_or(1);
                    }
                }
                if subject_hit {
                    push_line!(format!("  Subject: {}", trimmed));
                    subject_seen = true;
                    continue;
                }
            }
            // stat summary
            if isStatSummary(trimmed) {
                push_line!(format!("  {}", trimmed));
                continue;
            }
            // embedded diff header — one-line marker
            if trimmed.starts_with("diff --git ") {
                push_line!("  ... diff body omitted".to_string());
                continue;
            }
            // everything else in commit body — drop
            continue;
        }

        // Not in a commit block (--oneline / --graph modes):
        if let Some(captured) = graphOnelineCapture(trimmed) {
            push_line!(captured.to_string());
            continue;
        }
        if isPlainOneline(trimmed) {
            push_line!(trimmed.to_string());
            continue;
        }
        // Pure graph decoration (no sha) — drop: /^[*|/\\ ]+$/ && /[*|/\\]/
        if !trimmed.is_empty()
            && trimmed.chars().all(|c| isGraphChar(c))
            && trimmed.chars().any(|c| matches!(c, '*' | '|' | '/' | '\\'))
        {
            continue;
        }

        push_line!(trimmed.to_string());
    }

    if skipped > 0 {
        out.push(format!("... ({} more lines)", skipped));
    }

    let result = out.join("\n");
    if result.is_empty() && !input.is_empty() {
        return input.to_string();
    }
    if result.len() > input.len() {
        return input.to_string();
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn full_log_keeps_subject_author_date() {
        let input = "commit abc1234def5678\nAuthor: A <a@x>\nDate: today\n\n    my subject line\n\n    body text here\n";
        let out = gitLog(input);
        assert!(out.contains("commit abc1234def5678"), "{}", out);
        assert!(out.contains("Author: A <a@x>"), "{}", out);
        assert!(out.contains("  Subject: my subject line"), "{}", out);
        assert!(!out.contains("body text here"), "{}", out);
    }

    #[test]
    fn oneline_kept() {
        let input = "abc1234 fix thing\ndef5678 another fix";
        assert_eq!(gitLog(input), input);
    }

    #[test]
    fn empty_returns_empty() {
        assert_eq!(gitLog(""), "");
    }
}
