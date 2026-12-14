//! port dari 9router `open-sse/config/ollamaModels.js` — 1:1.

pub const ollama_models: OllamaModels = OllamaModels {
    models: &[
        OllamaModel {
            name: "llama3.2",
            modified_at: "2025-12-26T00:00:00Z",
            size: 2000000000,
            digest: "abc123def456",
            details: Some(OllamaDetails {
                format: "gguf",
                family: "llama",
                parameter_size: "3B",
                quantization_level: "Q4_K_M",
            }),
        },
        OllamaModel {
            name: "qwen2.5",
            modified_at: "2025-12-26T00:00:00Z",
            size: 4000000000,
            digest: "def456abc123",
            details: Some(OllamaDetails {
                format: "gguf",
                family: "qwen",
                parameter_size: "7B",
                quantization_level: "Q4_K_M",
            }),
        },
    ],
};

#[derive(Clone)]
pub struct OllamaModels {
    pub models: &'static [OllamaModel],
}

#[derive(Clone)]
pub struct OllamaModel {
    pub name: &'static str,
    pub modified_at: &'static str,
    pub size: usize,
    pub digest: &'static str,
    pub details: Option<OllamaDetails>,
}

#[derive(Clone)]
pub struct OllamaDetails {
    pub format: &'static str,
    pub family: &'static str,
    pub parameter_size: &'static str,
    pub quantization_level: &'static str,
}

pub fn module_name() -> &'static str {
    "open-sse/config/ollamaModels.js"
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_ollama_models_not_empty() {
        assert!(!ollama_models.models.is_empty());
        assert_eq!(ollama_models.models[0].name, "llama3.2");
        assert_eq!(ollama_models.models[1].name, "qwen2.5");
    }

    #[test]
    fn test_ollama_model_details() {
        let llama = &ollama_models.models[0];
        assert!(llama.details.is_some());
        let details = llama.details.as_ref().unwrap();
        assert_eq!(details.format, "gguf");
        assert_eq!(details.parameter_size, "3B");
    }
}
