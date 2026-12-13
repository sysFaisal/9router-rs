//! Port dari 9router `open-sse/translator/schema/blocks.js`.
//! Content-block "type" discriminators — fixed per format. Pure data (no logic).

/// `OPENAI_BLOCK` (blocks.js asal): OpenAI chat content blocks + tool_call wrapper.
pub mod OPENAI_BLOCK {
    pub const TEXT: &str = "text";
    pub const IMAGE_URL: &str = "image_url";
    pub const IMAGE: &str = "image";
    pub const INPUT_AUDIO: &str = "input_audio";
    pub const AUDIO_URL: &str = "audio_url";
    pub const FILE: &str = "file";
    pub const FUNCTION: &str = "function";
}

/// `COMMANDCODE_BLOCK` (blocks.js asal): CommandCode native content blocks.
pub mod COMMANDCODE_BLOCK {
    pub const TOOL_CALL: &str = "tool-call";
    pub const TOOL_RESULT: &str = "tool-result";
}

/// `CLAUDE_BLOCK` (blocks.js asal): Claude content blocks.
pub mod CLAUDE_BLOCK {
    pub const TEXT: &str = "text";
    pub const IMAGE: &str = "image";
    pub const DOCUMENT: &str = "document";
    pub const TOOL_USE: &str = "tool_use";
    pub const TOOL_RESULT: &str = "tool_result";
    pub const TOOL_REFERENCE: &str = "tool_reference";
    pub const CONTAINER_UPLOAD: &str = "container_upload";
    pub const THINKING: &str = "thinking";
    pub const REDACTED_THINKING: &str = "redacted_thinking";
    pub const SERVER_TOOL_USE: &str = "server_tool_use";
    pub const WEB_SEARCH_TOOL_RESULT: &str = "web_search_tool_result";
}

/// `RESPONSES_ITEM` (blocks.js asal): OpenAI Responses API item types.
pub mod RESPONSES_ITEM {
    pub const MESSAGE: &str = "message";
    pub const FUNCTION_CALL: &str = "function_call";
    pub const FUNCTION_CALL_OUTPUT: &str = "function_call_output";
    pub const CUSTOM_TOOL_CALL: &str = "custom_tool_call";
    pub const CUSTOM_TOOL_CALL_OUTPUT: &str = "custom_tool_call_output";
    pub const ADDITIONAL_TOOLS: &str = "additional_tools";
    pub const REASONING: &str = "reasoning";
    pub const OUTPUT_TEXT: &str = "output_text";
    pub const INPUT_TEXT: &str = "input_text";
    pub const INPUT_IMAGE: &str = "input_image";
    pub const SUMMARY_TEXT: &str = "summary_text";
}

/// `VALID_OPENAI_CONTENT_TYPES` (blocks.js asal) — dipakai `filter_to_openai_format`.
pub const VALID_OPENAI_CONTENT_TYPES: &[&str] = &[
    OPENAI_BLOCK::TEXT,
    OPENAI_BLOCK::IMAGE_URL,
    OPENAI_BLOCK::IMAGE,
    OPENAI_BLOCK::INPUT_AUDIO,
    OPENAI_BLOCK::AUDIO_URL,
    OPENAI_BLOCK::FILE,
];

/// `VALID_OPENAI_MESSAGE_TYPES` (blocks.js asal).
pub const VALID_OPENAI_MESSAGE_TYPES: &[&str] = &[
    OPENAI_BLOCK::TEXT,
    OPENAI_BLOCK::IMAGE_URL,
    OPENAI_BLOCK::IMAGE,
    "tool_calls",
    CLAUDE_BLOCK::TOOL_RESULT,
];
