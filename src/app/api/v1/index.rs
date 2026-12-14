//! Tree root `/v1` (port dari 9router `src/app/api/v1/`).
//! Koordinator mendaftarkan SATU tree ini di `src/proxy.rs`, mis.
//! `#[path = "app/api/v1/index.rs"] pub mod v1_api;` lalu route (path persis):
//! - `POST /v1/chat/completions`        → `v1_api::chat_completions::route::post` (+ `options`)
//! - `POST /v1/api/chat`                → `v1_api::api_chat::route::post` (+ `options`)
//! - `POST /v1/messages`                → `v1_api::messages::route::post` (+ `options`)
//! - `POST /v1/messages/count_tokens`   → `v1_api::messages_count_tokens::route::post` (+ `options`)
//! - `POST /v1/responses`               → `v1_api::responses::route::post` (+ `options`)
//! - `POST /v1/responses/compact`       → `v1_api::responses_compact::route::post` (+ `options`)
//! - `POST /v1/embeddings`              → `v1_api::embeddings::route::post` (+ `options`)
//! - `POST /v1/images/generations`      → `v1_api::images_generations::route::post` (+ `options`)
//! - `POST /v1/audio/speech`            → `v1_api::audio_speech::route::post` (+ `options`)
//! - `POST /v1/audio/transcriptions`    → `v1_api::audio_transcriptions::route::post` (+ `options`)
//! - `GET  /v1/audio/voices`            → `v1_api::audio_voices::route::get` (+ `options`)
//! - `POST /v1/search`                  → `v1_api::search::route::post` (+ `options`)
//! - `POST /v1/web/fetch`               → `v1_api::web_fetch::route::post` (+ `options`)
//! - `POST /v1/systemone`               → `v1_api::systemone::route::post` (+ `options`)
//! - `POST /v1/videos/generations`      → `v1_api::videos_generations::route::post` (+ `options`)
//! - `POST /v1/videos/edits`            → `v1_api::videos_edits::route::post` (+ `options`)
//! - `POST /v1/videos/extensions`       → `v1_api::videos_extensions::route::post` (+ `options`)
//! - `GET  /v1/videos/{id}`             → `v1_api::videos_id::route::get` (+ `options`)
//! - `GET  /v1`                         → `v1_api::root::get` (= v1/models, re-export)
//! - `/v1/models*` TIDAK di sini — sudah ter-wire di proxy.rs sebagai
//!   `v1_models` (slice lain, jangan duplikasi).
//!
//! Catatan koordinator: proxy.rs saat ini sudah punya handler live untuk
//! /v1/chat/completions, /v1/messages, /v1/responses lewat
//! `sse_handlers::chat`. File JS di folder ini diport apa adanya sebagai
//! handler file; JANGAN ubah proxy — koordinator yang memutuskan wiring
//! final (handler di sini memanggil fungsi db yang sama).

#[path = "route.rs"]
pub mod root;

#[path = "chat/completions"]
pub mod chat_completions {
    #[path = "route.rs"]
    pub mod route;
}

#[path = "api/chat"]
pub mod api_chat {
    #[path = "route.rs"]
    pub mod route;
}

#[path = "messages"]
pub mod messages {
    #[path = "route.rs"]
    pub mod route;
}

#[path = "messages/count_tokens"]
pub mod messages_count_tokens {
    #[path = "route.rs"]
    pub mod route;
}

#[path = "responses"]
pub mod responses {
    #[path = "route.rs"]
    pub mod route;
}

#[path = "responses/compact"]
pub mod responses_compact {
    #[path = "route.rs"]
    pub mod route;
}

#[path = "embeddings"]
pub mod embeddings {
    #[path = "route.rs"]
    pub mod route;
}

#[path = "images/generations"]
pub mod images_generations {
    #[path = "route.rs"]
    pub mod route;
}

#[path = "audio/speech"]
pub mod audio_speech {
    #[path = "route.rs"]
    pub mod route;
}

#[path = "audio/transcriptions"]
pub mod audio_transcriptions {
    #[path = "route.rs"]
    pub mod route;
}

#[path = "audio/voices"]
pub mod audio_voices {
    #[path = "route.rs"]
    pub mod route;
}

#[path = "search"]
pub mod search {
    #[path = "route.rs"]
    pub mod route;
}

#[path = "web/fetch"]
pub mod web_fetch {
    #[path = "route.rs"]
    pub mod route;
}

#[path = "systemone"]
pub mod systemone {
    #[path = "route.rs"]
    pub mod route;
}

#[path = "videos/generations"]
pub mod videos_generations {
    #[path = "route.rs"]
    pub mod route;
}

#[path = "videos/edits"]
pub mod videos_edits {
    #[path = "route.rs"]
    pub mod route;
}

#[path = "videos/extensions"]
pub mod videos_extensions {
    #[path = "route.rs"]
    pub mod route;
}

#[path = "videos/[id]"]
pub mod videos_id {
    #[path = "route.rs"]
    pub mod route;
}
