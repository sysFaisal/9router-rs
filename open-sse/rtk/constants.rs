//! port dari 9router `open-sse/rtk/constants.js` — konstanta RTK (mirror Rust defaults).
//! Wiring (koordinator, di `src/main.rs`):
//! `#[path = "../open-sse/rtk/index.rs"] pub mod open_sse_rtk;`
//! Path konstanta: `crate::open_sse_rtk::constants::...`.

#![allow(dead_code)]

pub const RAW_CAP: usize = 10 * 1024 * 1024; // 10 MiB
pub const MIN_COMPRESS_SIZE: usize = 500; // bytes; skip tiny blobs
pub const NORMALIZE_MIN_CHARS: usize = 400; // upstream RTK_PROXY_NORM default floor
pub const HEADROOM_TOOL_OUTPUT_MAX_DEPTH: usize = 8; // bound native tool-output traversal
pub const DETECT_WINDOW: usize = 1024; // autodetect peeks first N chars
pub const GIT_DIFF_HUNK_MAX_LINES: usize = 100; // per-hunk line cap
pub const GIT_DIFF_CONTEXT_KEEP: usize = 3; // context lines around changes
pub const GIT_LOG_MAX_LINES: usize = 200; // gitLog line cap
// dedupLog has no line cap: upstream collapses adjacent duplicates without
// dropping the tail (proxy/src/pipeline/normalize.rs collapse_duplicate_lines).

// Rust pipe_cmd.rs parity caps
pub const GREP_PER_FILE_MAX: usize = 10; // match rust: matches.iter().take(10)
pub const FIND_PER_DIR_MAX: usize = 10; // match rust: files.iter().take(10)
pub const FIND_TOTAL_DIR_MAX: usize = 20; // match rust: dirs.iter().take(20)

// git status is never capped: upstream's pipe formatter keeps every file line
// (src/cmds/git/git_cmd.rs format_status_output).

// ls compact_ls (rtk/src/cmds/system/ls.rs)
pub const LS_EXT_SUMMARY_TOP: usize = 5; // top-N extensions in summary
pub const LS_NOISE_DIRS: &[&str] = &[
    "node_modules", ".git", "target", "__pycache__",
    ".next", "dist", "build", ".cache", ".turbo",
    ".vercel", ".pytest_cache", ".mypy_cache", ".tox",
    ".venv", "venv",
    "env", // Python legacy virtualenv; .env (dotenv) intentionally excluded
    "coverage", ".nyc_output", ".DS_Store", "Thumbs.db",
    ".idea", ".vscode", ".vs", "*.egg-info", ".eggs",
];

// tree filter matches upstream filter_tree_output: no line cap, only the
// trailing "N directories, M files" summary is removed.

// Cursor Glob "Result of search in '...' (total N files):" list
pub const SEARCH_LIST_PER_DIR_MAX: usize = 10;
pub const SEARCH_LIST_TOTAL_DIR_MAX: usize = 20;

// Smart truncate (port of filter.rs smart_truncate fallback)
pub const SMART_TRUNCATE_HEAD: usize = 120; // lines kept from top
pub const SMART_TRUNCATE_TAIL: usize = 60; // lines kept from bottom
pub const SMART_TRUNCATE_MIN_LINES: usize = 250; // only kick in above this

// readNumbered (files with "  N|content" lines, e.g. Cursor read_file)
pub const READ_NUMBERED_MIN_HIT_RATIO: f64 = 0.7;

/// Filter name strings (Rust parity + JS extras) — `FILTERS` asal.
pub mod FILTERS {
    pub const GIT_DIFF: &str = "git-diff";
    pub const GIT_STATUS: &str = "git-status";
    pub const GIT_LOG: &str = "git-log";
    pub const GREP: &str = "grep";
    pub const FIND: &str = "find";
    pub const LS: &str = "ls";
    pub const TREE: &str = "tree";
    pub const DEDUP_LOG: &str = "dedup-log";
    pub const SMART_TRUNCATE: &str = "smart-truncate";
    pub const READ_NUMBERED: &str = "read-numbered";
    pub const SEARCH_LIST: &str = "search-list";
    pub const BUILD_OUTPUT: &str = "build-output";
    pub const PYTEST: &str = "pytest";
    pub const GO_TEST: &str = "go-test";
}

// Lossy filters that can silently drop content the model needs: the middle of
// read files, diff context, or error lines when a timestamped log / stack trace
// is misdetected as grep output. When autodetect matches one of these, the text
// is left untouched (no fall-through to another filter).
/// `DISABLED_FILTERS` asal (Set): git-log, git-diff, grep, read-numbered, smart-truncate.
pub const DISABLED_FILTERS: &[&str] = &[
    FILTERS::GIT_LOG,
    FILTERS::GIT_DIFF,
    FILTERS::GREP,
    FILTERS::READ_NUMBERED,
    FILTERS::SMART_TRUNCATE,
];

/// Padanan `DISABLED_FILTERS.has(name)`.
pub fn isDisabledFilter(name: &str) -> bool {
    DISABLED_FILTERS.contains(&name)
}
