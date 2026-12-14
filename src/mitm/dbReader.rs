//! Port dari 9router `src/mitm/dbReader.js` (JSON cache `$DATA_DIR/mitm/aliases.json`).

use serde_json::Value;
use std::path::PathBuf;

pub fn cache_file() -> PathBuf {
    crate::stub_mitm_paths::data_dir().join("mitm").join("aliases.json")
}

pub fn read_cache() -> Option<Value> {
    let f = cache_file();
    if !f.exists() {
        return None;
    }
    let txt = std::fs::read_to_string(&f).ok()?;
    serde_json::from_str(&txt).ok()
}

/// `getMitmAlias(toolName)` → nilai per-tool atau null.
pub fn get_mitm_alias(tool_name: &str) -> Option<Value> {
    let all = read_cache()?;
    all.get(tool_name).cloned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn missing_cache_is_null() {
        // DATA_DIR test may not have cache; function must not panic.
        let _ = get_mitm_alias("antigravity");
    }
}
