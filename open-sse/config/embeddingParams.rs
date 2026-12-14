//! port dari 9router `open-sse/config/embeddingParams.js` — 1:1.

pub const input_type_param: &str = "input_type";

pub const input_type_values: &[&str] = &["query", "passage"];

pub const default_input_type: &str = "query";

/// `resolveInputType` — `None` padanan `null` JS bila model tidak
/// mendeklarasikan [`input_type_param`]; selain itu nilai lowercase yang
/// diterima, atau [`default_input_type`].
pub fn resolve_input_type(declared_params: &[&str], client_value: &str) -> Option<String> {
    if !declared_params.contains(&input_type_param) {
        return None;
    }
    let raw = client_value.trim().to_lowercase();
    if input_type_values.iter().any(|&v| v == raw) {
        return Some(raw);
    }
    Some(default_input_type.to_string())
}

pub fn module_name() -> &'static str {
    "open-sse/config/embeddingParams.js"
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_resolve_input_type() {
        assert_eq!(resolve_input_type(&["input_type"], "query").as_deref(), Some("query"));
        assert_eq!(resolve_input_type(&["input_type"], "PASSAGE ").as_deref(), Some("passage"));
        assert_eq!(resolve_input_type(&["input_type"], "unknown").as_deref(), Some("query"));
        assert_eq!(resolve_input_type(&[], "query"), None);
        assert_eq!(resolve_input_type(&["other_param"], "query"), None);
    }
}
