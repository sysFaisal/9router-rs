//! Port dari 9router `open-sse/translator/schema/roles.js`.
//! Role enums — fixed per format. Pure data (no logic).
//! OpenAI chat / Claude share these; mapping between them stays in translators.

/// `ROLE` (roles.js asal).
pub mod ROLE {
    pub const USER: &str = "user";
    pub const ASSISTANT: &str = "assistant";
    pub const TOOL: &str = "tool";
    pub const SYSTEM: &str = "system";
    pub const DEVELOPER: &str = "developer";
}

/// `GEMINI_ROLE` (roles.js asal) — Gemini / Antigravity use "model" instead of "assistant".
pub mod GEMINI_ROLE {
    pub const USER: &str = "user";
    pub const MODEL: &str = "model";
}
