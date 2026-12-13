//! Port dari 9router `open-sse/translator/schema/finishReasons.js`.
//! Finish/stop reason enums. Pure data — mapping LOGIC lives in `concerns/finishReason.js`.

/// `OPENAI_FINISH` (finishReasons.js asal): OpenAI finish_reason values
/// (the hub format; shared across all response translators).
pub mod OPENAI_FINISH {
    pub const STOP: &str = "stop";
    pub const LENGTH: &str = "length";
    pub const TOOL_CALLS: &str = "tool_calls";
    pub const CONTENT_FILTER: &str = "content_filter";
}

/// `CLAUDE_STOP` (finishReasons.js asal): Claude stop_reason values.
pub mod CLAUDE_STOP {
    pub const END_TURN: &str = "end_turn";
    pub const MAX_TOKENS: &str = "max_tokens";
    pub const TOOL_USE: &str = "tool_use";
    pub const STOP_SEQUENCE: &str = "stop_sequence";
    /// Anthropic's API-level refusal (streaming classifier / ToS). Arrives in
    /// message_delta with zero output tokens; stop_details carries the reason.
    pub const REFUSAL: &str = "refusal";
}

/// `RESPONSES_STATUS` (finishReasons.js asal): OpenAI Responses API terminal statuses
/// and `response.incomplete_details.reason` values (bagian status).
pub mod RESPONSES_STATUS {
    pub const COMPLETED: &str = "completed";
    pub const INCOMPLETE: &str = "incomplete";
    pub const FAILED: &str = "failed";
}

/// `RESPONSES_INCOMPLETE_REASON` (finishReasons.js asal).
pub mod RESPONSES_INCOMPLETE_REASON {
    pub const MAX_OUTPUT_TOKENS: &str = "max_output_tokens";
    pub const CONTENT_FILTER: &str = "content_filter";
}

/// `GEMINI_FINISH` (finishReasons.js asal): Gemini finishReason values.
pub mod GEMINI_FINISH {
    pub const STOP: &str = "STOP";
    pub const MAX_TOKENS: &str = "MAX_TOKENS";
    pub const SAFETY: &str = "SAFETY";
    pub const RECITATION: &str = "RECITATION";
    pub const BLOCKLIST: &str = "BLOCKLIST";
    pub const PROHIBITED_CONTENT: &str = "PROHIBITED_CONTENT";
    // Abort reasons that Google returns with HTTP 200 and empty/partial content. These are
    // NOT mapped to a distinct client finish_reason (that would break OpenAI-format clients);
    // the empty-content failover keys on absence of content, not on these names. Listed so the
    // set below can classify them and so logs can name them.
    pub const MALFORMED_FUNCTION_CALL: &str = "MALFORMED_FUNCTION_CALL";
    pub const UNEXPECTED_TOOL_CALL: &str = "UNEXPECTED_TOOL_CALL";
    pub const OTHER: &str = "OTHER";
}

/// `NO_RETRY_EMPTY_FINISH` (finishReasons.js asal) — client-format (post-translation)
/// finish_reasons whose empty output is LEGITIMATE and would recur on every candidate —
/// so an empty stream ending in one of these must NOT be retried.
/// JS asal adalah `Set([OPENAI_FINISH.CONTENT_FILTER])`; di Rust berupa slice konstanta
/// + helper `contains` mengikuti pemakaian `Set.has`.
pub const NO_RETRY_EMPTY_FINISH: &[&str] = &[OPENAI_FINISH::CONTENT_FILTER];
