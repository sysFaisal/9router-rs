//! port dari 9router `open-sse/utils/modelMarkers.js` — 1:1.

#![allow(dead_code)]

/// Hasil `stripModelContextMarker(modelStr)` asal:
/// `{ model, contextMarker }` dengan `contextMarker: null` bila tidak ada.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StripModelContextMarkerResult {
    pub model: Option<String>,
    pub context_marker: Option<String>,
}

/// `CONTEXT_MARKER = /\[1m\]$/i` asal — akhir string persis `[1m]`
/// (case-insensitive) setelah trim.
pub fn strip_model_context_marker(model_str: Option<&str>) -> StripModelContextMarkerResult {
    let Some(model_str) = model_str else {
        return StripModelContextMarkerResult {
            model: None,
            context_marker: None,
        };
    };
    let trimmed = model_str.trim();
    let lower = trimmed.to_lowercase();
    if !lower.ends_with("[1m]") {
        return StripModelContextMarkerResult {
            model: Some(model_str.to_string()),
            context_marker: None,
        };
    }
    let marker = &trimmed[trimmed.len() - 4..];
    StripModelContextMarkerResult {
        model: Some(trimmed[..trimmed.len() - 4].to_string()),
        context_marker: Some(marker[1..marker.len() - 1].to_lowercase()),
    }
}

pub fn module_name() -> &'static str {
    "open-sse/utils/modelMarkers.js"
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strips_1m_marker_case_insensitively() {
        let out = strip_model_context_marker(Some("claude-opus-5[1M]"));
        assert_eq!(out.model.as_deref(), Some("claude-opus-5"));
        assert_eq!(out.context_marker.as_deref(), Some("1m"));
        let plain = strip_model_context_marker(Some("claude-sonnet-5"));
        assert_eq!(plain.model.as_deref(), Some("claude-sonnet-5"));
        assert_eq!(plain.context_marker, None);
    }
}
