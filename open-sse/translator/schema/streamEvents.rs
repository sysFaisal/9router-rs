//! Port dari 9router `open-sse/translator/schema/streamEvents.js`.
//! Streaming event "type" discriminators — fixed per client format. Pure data (no logic).

/// `CLAUDE_EVENT` (streamEvents.js asal): Anthropic Messages SSE events
/// (client format of `/v1/messages`).
pub mod CLAUDE_EVENT {
    pub const CONTENT_BLOCK_START: &str = "content_block_start";
    pub const CONTENT_BLOCK_DELTA: &str = "content_block_delta";
    pub const MESSAGE_DELTA: &str = "message_delta";
}

/// `CLAUDE_DELTA` (streamEvents.js asal): Anthropic content_block_delta delta types.
pub mod CLAUDE_DELTA {
    pub const TEXT: &str = "text_delta";
    pub const INPUT_JSON: &str = "input_json_delta";
}

/// `RESPONSES_EVENT_PREFIX` (streamEvents.js asal). Every `RESPONSES_EVENT` starts with it.
pub const RESPONSES_EVENT_PREFIX: &str = "response.";

/// `RESPONSES_EVENT` (streamEvents.js asal): OpenAI Responses API SSE events
/// (client format of `/v1/responses`).
pub mod RESPONSES_EVENT {
    pub const OUTPUT_ITEM_ADDED: &str = "response.output_item.added";
    pub const OUTPUT_ITEM_DONE: &str = "response.output_item.done";
    pub const OUTPUT_TEXT_DELTA: &str = "response.output_text.delta";
    pub const OUTPUT_TEXT_DONE: &str = "response.output_text.done";
    pub const FUNCTION_CALL_ARGUMENTS_DELTA: &str = "response.function_call_arguments.delta";
    pub const CUSTOM_TOOL_CALL_INPUT_DELTA: &str = "response.custom_tool_call_input.delta";
    pub const COMPLETED: &str = "response.completed";
    pub const INCOMPLETE: &str = "response.incomplete";
    pub const FAILED: &str = "response.failed";
}
