//! Tree root SSE handlers (Gateway Fase 3) — dideklarasikan koordinator di
//! `src/main.rs` sebagai `crate::sse_handlers`.
//! Handler selain chat masih stub Fase 0 dan belum masuk tree.

#[path = "chat.rs"]
pub mod chat;

#[path = "embeddings.rs"]
pub mod embeddings;

#[path = "tts.rs"]
pub mod tts;

#[path = "imageGeneration.rs"]
pub mod image_generation;

#[path = "videoGeneration.rs"]
pub mod video_generation;

#[path = "systemone.rs"]
pub mod systemone;

#[path = "fetch.rs"]
pub mod fetch;

#[path = "search.rs"]
pub mod search;

#[path = "stt.rs"]
pub mod stt;
