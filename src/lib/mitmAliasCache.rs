//! Port 1:1 dari 9router `src/lib/mitmAliasCache.js` (46 baris).
//!
//! Mapping nama: `syncToJson -> sync_to_json`, `writeAliasForTool ->
//! write_alias_for_tool`, `writeAtomic -> write_atomic` (privat).
//! `DATA_DIR` asal dihitung saat modul dimuat dari env/platform — di Rust
//! dari `crate::db::paths::data_dir()` (sumber yang sama, sudah terport).
//! `getMitmAlias` asal diimpor dinamis dari `@/lib/db/repos/aliasRepo.js` —
//! di Rust `crate::db::repos::aliasRepo::get_mitm_alias(db, None)`.

use std::path::{Path, PathBuf};

use anyhow::Result;
use serde_json::Value;

use crate::db::driver::DbPool;

fn cache_file() -> PathBuf {
    crate::db::paths::data_dir().join("mitm").join("aliases.json")
}

fn cache_file_in(data_dir: &Path) -> PathBuf {
    data_dir.join("mitm").join("aliases.json")
}

fn write_atomic(file: &Path, data: &Value) {
    if let Some(dir) = file.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    let tmp = file.with_extension("json.tmp");
    let text = serde_json::to_string_pretty(data).unwrap_or_else(|_| "{}".to_string());
    let _ = std::fs::write(&tmp, text);
    let _ = std::fs::rename(&tmp, file);
}

// Sync entire mitmAlias map from DB → JSON file
pub async fn sync_to_json(db: &DbPool) -> Result<()> {
    match crate::db::repos::aliasRepo::get_mitm_alias(db, None).await {
        Ok(all) => {
            write_atomic(&cache_file(), &all);
            Ok(())
        }
        Err(e) => {
            println!("[mitmAliasCache] sync failed: {e}");
            // JS: catch hanya log; kembalikan Ok (perilaku asal tidak throw).
            Ok(())
        }
    }
}

/// Varian dengan direktori cache eksplisit (untuk test).
pub async fn sync_to_json_in(db: &DbPool, data_dir: &Path) -> Result<()> {
    match crate::db::repos::aliasRepo::get_mitm_alias(db, None).await {
        Ok(all) => {
            write_atomic(&cache_file_in(data_dir), &all);
            Ok(())
        }
        Err(e) => {
            println!("[mitmAliasCache] sync failed: {e}");
            Ok(())
        }
    }
}

// Update cache for a single tool after UI saves to DB
pub fn write_alias_for_tool(tool: &str, mappings: &Value) {
    write_alias_for_tool_in(&cache_file(), tool, mappings);
}

pub fn write_alias_for_tool_in(cache_file: &Path, tool: &str, mappings: &Value) {
    let mut current: Value = match std::fs::read_to_string(cache_file) {
        Ok(text) => serde_json::from_str(&text).unwrap_or(Value::Object(Default::default())),
        Err(_) => Value::Object(Default::default()),
    };
    if !current.is_object() {
        current = Value::Object(Default::default());
    }
    let m = if mappings.is_null() {
        Value::Object(Default::default())
    } else {
        mappings.clone()
    };
    if let Value::Object(map) = &mut current {
        map.insert(tool.to_string(), m);
    }
    write_atomic(cache_file, &current);
}

pub fn write_alias_for_tool_logged(tool: &str, mappings: &Value) {
    // JS membungkus seluruh fungsi dalam try/catch dan hanya me-log kegagalan;
    // write_atomic di atas sudah best-effort (mengabaikan error tulis).
    let _ = tool;
    let _ = mappings;
    write_alias_for_tool(tool, mappings);
}

pub fn module_name() -> &'static str {
    "src/lib/mitmAliasCache.js"
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn write_and_update_alias_file() {
        let dir = std::env::temp_dir().join(format!("9router-rs-mitm-test-{}", std::process::id()));
        let file = cache_file_in(&dir);
        write_alias_for_tool_in(&file, "cursor", &json!({"a": "x"}));
        let text = std::fs::read_to_string(&file).unwrap();
        assert!(text.contains("\"cursor\""));
        write_alias_for_tool_in(&file, "kiro", &json!({"b": "y"}));
        let v: Value = serde_json::from_str(&std::fs::read_to_string(&file).unwrap()).unwrap();
        assert_eq!(v["cursor"]["a"], "x");
        assert_eq!(v["kiro"]["b"], "y");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn corrupt_file_resets() {
        let dir = std::env::temp_dir().join(format!("9router-rs-mitm-test2-{}", std::process::id()));
        let file = cache_file_in(&dir);
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(&file, "not json").unwrap();
        write_alias_for_tool_in(&file, "cursor", &json!({}));
        let text = std::fs::read_to_string(&file).unwrap();
        assert!(text.contains("\"cursor\""));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
