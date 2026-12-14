//! port dari 9router `open-sse/rtk/caveman.js`.
//! Caveman injector: appends a caveman-style instruction into the system message
//! of the final request body, just before it is dispatched to the provider executor.

#![allow(dead_code)]

use serde_json::Value;

use super::cavemanPrompts::promptFor;
use super::systemInject::injectSystemPrompt;

/// Padanan `injectCaveman(body, format, level)` asal.
/// Level tak dikenal: prompt None → injector no-op (fail-open, `!body || !prompt`).
pub fn injectCaveman(body: &mut Value, format: &str, level: &str) {
    if let Some(prompt) = promptFor(level) {
        injectSystemPrompt(body, format, &prompt);
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;
    use super::*;

    #[test]
    fn injects_known_level_and_ignores_unknown() {
        let mut body = json!({"messages": [{"role": "user", "content": "hi"}]});
        injectCaveman(&mut body, "openai", "lite");
        let first = &body["messages"][0];
        assert_eq!(first["role"], "system");
        assert!(first["content"].as_str().unwrap().contains("Respond tersely"));

        let mut body2 = json!({"messages": [{"role": "user", "content": "hi"}]});
        injectCaveman(&mut body2, "openai", "bogus-level");
        assert_eq!(body2["messages"].as_array().unwrap().len(), 1);
    }
}
