//! port dari 9router src/lib/oauth/providers/_shared.js
//!
//! Helper bersama file provider (trae + windsurf memakai `extractJsonPath`).

#![allow(non_snake_case)]

/// extractJsonPath(root, paths) — untuk tiap path, telusuri objek; kembalikan
/// string pertama yang non-blank (trim), atau String dari number; None bila tak ada.
pub fn extract_json_path(root: &serde_json::Value, paths: &[&[&str]]) -> Option<String> {
    for path in paths {
        let mut cur: &serde_json::Value = root;
        let mut ok = true;
        for key in *path {
            if !cur.is_object() {
                ok = false;
                break;
            }
            match cur.get(*key) {
                Some(v) => cur = v,
                None => {
                    ok = false;
                    break;
                }
            }
        }
        if !ok {
            continue;
        }
        if let Some(s) = cur.as_str() {
            let trimmed = s.trim();
            if !trimmed.is_empty() {
                return Some(trimmed.to_string());
            }
        } else if let Some(n) = cur.as_f64() {
            return Some(n.to_string());
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extract_json_path_first_match_and_trim() {
        let root = serde_json::json!({
            "Result": { "LoginHost": "  example.com  " },
            "data": { "x": 42 },
        });
        assert_eq!(
            extract_json_path(&root, &[&["Result", "LoginHost"], &["missing"]]).as_deref(),
            Some("example.com")
        );
        assert_eq!(
            extract_json_path(&root, &[&["data", "x"]]).as_deref(),
            Some("42")
        );
        assert_eq!(extract_json_path(&root, &[&["nope"]]), None);
        let blank = serde_json::json!({ "a": { "b": "   " } });
        assert_eq!(extract_json_path(&blank, &[&["a", "b"]]), None);
    }
}
