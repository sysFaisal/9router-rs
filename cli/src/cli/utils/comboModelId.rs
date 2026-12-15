//! Port dari 9router `cli/src/cli/utils/comboModelId.js` v0.5.123.
//!
//! JS menerima `string | { fullModel } | { provider, model } | null`.
//! Di Rust: `&str` langsung, atau [`ComboModelRef`] untuk bentuk objek.

pub fn module_name() -> &'static str {
    "cli/src/cli/utils/comboModelId.js"
}

/// Bentuk objek JS: `{ fullModel?, provider?, model? }`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ComboModelRef<'a> {
    pub full_model: Option<&'a str>,
    pub provider: Option<&'a str>,
    pub model: Option<&'a str>,
}

/// Port `comboModelId(model)` untuk model berbentuk objek.
pub fn combo_model_id_from_ref(model: &ComboModelRef<'_>) -> Option<String> {
    if let Some(full) = model.full_model {
        if !full.is_empty() {
            return Some(full.to_string());
        }
    }
    match (model.provider, model.model) {
        (Some(provider), Some(m)) => Some(format!("{provider}/{m}")),
        _ => None,
    }
}

/// Port `comboModelId(model)` untuk model berbentuk string ( Selalu `Some` ).
pub fn combo_model_id(model: &str) -> Option<String> {
    Some(model.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn string_passthrough() {
        assert_eq!(combo_model_id("cc/claude-opus").as_deref(), Some("cc/claude-opus"));
    }

    #[test]
    fn full_model_wins_over_provider() {
        let m = ComboModelRef { full_model: Some("ag/gemini"), provider: Some("ag"), model: Some("x") };
        assert_eq!(combo_model_id_from_ref(&m).as_deref(), Some("ag/gemini"));
    }

    #[test]
    fn provider_slash_model() {
        let m = ComboModelRef { full_model: None, provider: Some("cx"), model: Some("gpt-5") };
        assert_eq!(combo_model_id_from_ref(&m).as_deref(), Some("cx/gpt-5"));
    }

    #[test]
    fn empty_full_model_falls_back() {
        let m = ComboModelRef { full_model: Some(""), provider: None, model: None };
        assert_eq!(combo_model_id_from_ref(&m), None);
    }
}
