//! port dari 9router `open-sse/config/constants.js` — 1:1.

// Barrel re-export — consumers can migrate to specific files over time
pub use crate::config::providers::providers as providers;
pub use crate::config::appConstants::appConstants as appConstants;
pub use crate::config::runtimeConfig::runtimeConfig as runtimeConfig;

pub fn module_name() -> &'static str {
    "open-sse/config/constants.js"
}
