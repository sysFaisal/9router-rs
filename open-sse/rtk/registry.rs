//! port dari 9router `open-sse/rtk/registry.js`.
//! Registry filter by name + alias Rust parity (grep|rg, find|fd).

#![allow(dead_code)]

use super::applyFilter::FilterFn;
use super::constants::FILTERS;
use super::filters::dedupLog::dedupLog;
use super::filters::find::find;
use super::filters::gitDiff::gitDiff;
use super::filters::gitLog::gitLog;
use super::filters::gitStatus::gitStatus;
use super::filters::goTest::goTest;
use super::filters::grep::grep;
use super::filters::ls::ls;
use super::filters::pytest::pytest;
use super::filters::readNumbered::readNumbered;
use super::filters::searchList::searchList;
use super::filters::smartTruncate::smartTruncate;
use super::filters::tree::tree;

/// Daftar filter terdaftar dengan nama kanonisnya (`REGISTRY` asal):
/// (nama, fn). Alias `rg`/`fd` tidak termasuk (padanan `ALIASES` asal).
pub const REGISTRY_ENTRIES: &[(&str, FilterFn)] = &[
    (FILTERS::GIT_DIFF, gitDiff),
    (FILTERS::GIT_STATUS, gitStatus),
    (FILTERS::GIT_LOG, gitLog),
    (FILTERS::GREP, grep),
    (FILTERS::FIND, find),
    (FILTERS::DEDUP_LOG, dedupLog),
    (FILTERS::LS, ls),
    (FILTERS::TREE, tree),
    (FILTERS::SMART_TRUNCATE, smartTruncate),
    (FILTERS::READ_NUMBERED, readNumbered),
    (FILTERS::SEARCH_LIST, searchList),
    (FILTERS::PYTEST, pytest),
    (FILTERS::GO_TEST, goTest),
];

/// Padanan `resolveFilter(name)` asal: `REGISTRY[name] || ALIASES[name] || null`.
pub fn resolveFilter(name: &str) -> Option<FilterFn> {
    // Rust resolve_filter aliases (pipe_cmd.rs): grep|rg, find|fd
    match name {
        "rg" => return Some(grep),
        "fd" => return Some(find),
        _ => {}
    }
    REGISTRY_ENTRIES.iter().find(|(n, _)| *n == name).map(|(_, f)| *f)
}

/// Padanan `allFilters()` asal: `REGISTRY`.
pub fn allFilters() -> &'static [(&'static str, FilterFn)] {
    REGISTRY_ENTRIES
}

/// Nama kanonis filter untuk fn pointer (padanan `fn.filterName` asal).
pub fn filterNameOf(f: FilterFn) -> Option<&'static str> {
    REGISTRY_ENTRIES
        .iter()
        .find(|(_, g)| *g == f)
        .map(|(n, _)| *n)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolves_canonical_and_aliases() {
        assert!(resolveFilter("git-diff").is_some());
        assert!(resolveFilter("grep").is_some());
        assert!(resolveFilter("rg").is_some());
        assert!(resolveFilter("fd").is_some());
        assert!(resolveFilter("build-output").is_none()); // JS: tidak ada di REGISTRY/ALIASES asal
        assert!(resolveFilter("nope").is_none());
        let f = resolveFilter("grep").unwrap();
        assert_eq!(filterNameOf(f), Some("grep"));
    }
}
