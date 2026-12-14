//! port dari 9router `open-sse/config/embeddingParams.js` — 1:1.

pub const input_type_param: &str = "input_type";

pub const input_type_values: &[&str] = &["query", "passage"];

pub const default_input_type: &str = "query";

pub fn resolve_input_type(declared_params: &[&str], client_value: &str) -> &str {
    if !declared_params.contains(&input_type_param) {
        return default_input_type;
    }
    let raw = client_value.trim().to_lowercase();
    if input_type_values.iter().any(|&v| v == raw) {
        return &raw;
    }
    default_input_type
}

pub fn module_name() -> &'static str {
    "open-sse/config/embeddingParams.js"
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_resolve_input_type() {
        assert_eq!(resolve_input_type(&["input_type"], "query"), "query");
        assert_eq!(resolve_input_type(&["input_type"], "passage"), "passage");
        assert_eq!(resolve_input_type(&["input_type"], "unknown"), "query");
        assert_eq!(resolve_input_type(&[], "query"), "query");
        assert_eq!(resolve_input_type(&["other_param"], "query"), "query");
    }
}
