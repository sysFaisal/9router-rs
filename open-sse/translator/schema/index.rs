//! Port dari 9router `open-sse/translator/schema/index.js`.
//! Translator schema barrel — pure data enums (roles, blocks). No logic here.

#[path = "roles.rs"]
pub mod roles;
#[path = "blocks.rs"]
pub mod blocks;
#[path = "defaults.rs"]
pub mod defaults;
#[path = "finishReasons.rs"]
pub mod finish_reasons;
#[path = "streamEvents.rs"]
pub mod stream_events;

pub use blocks::{
    CLAUDE_BLOCK, COMMANDCODE_BLOCK, OPENAI_BLOCK, RESPONSES_ITEM, VALID_OPENAI_CONTENT_TYPES,
    VALID_OPENAI_MESSAGE_TYPES,
};
pub use defaults::{DEFAULT_IMAGE_MIME, MODEL_FALLBACK};
pub use finish_reasons::{
    CLAUDE_STOP, GEMINI_FINISH, NO_RETRY_EMPTY_FINISH, OPENAI_FINISH, RESPONSES_INCOMPLETE_REASON,
    RESPONSES_STATUS,
};
pub use roles::{GEMINI_ROLE, ROLE};
pub use stream_events::{CLAUDE_DELTA, CLAUDE_EVENT, RESPONSES_EVENT, RESPONSES_EVENT_PREFIX};
