//! port dari 9router `open-sse/config/models.js` — 1:1.

const default_model_info: ModelInfo = ModelInfo {
    type_: &["chat"],
    context_window: 200000,
};

pub const model_info: &[ModelInfo] = &[];

pub fn get_model_info(model_id: &str) -> ModelInfo {
    let base = default_model_info;
    // Merge model-specific info (currently none beyond default)
    base
}

#[derive(Clone)]
pub struct ModelInfo {
    pub type_: &'static [&'static str],
    pub context_window: usize,
}

pub fn module_name() -> &'static str {
    "open-sse/config/models.js"
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_default_model_info() {
        let info = get_model_info("some-model");
        assert_eq!(info.type_, &["chat"]);
        assert_eq!(info.context_window, 200000);
    }
}
