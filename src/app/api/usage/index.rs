//! Tree root `/api/usage` (port dari 9router `src/app/api/usage/`).
//! Koordinator mendaftarkan di `src/proxy.rs` (path persis):
//! - `GET /api/usage/chart?period`              → `usage_api::chart::route::get`
//! - `GET /api/usage/history`                  → `usage_api::history::route::get`
//! - `GET /api/usage/logs`                     → `usage_api::logs::route::get`
//! - `GET /api/usage/providers`                → `usage_api::providers::route::get`
//! - `GET /api/usage/request-details`          → `usage_api::request_details::route::get`
//! - `GET /api/usage/request-logs`             → `usage_api::request_logs::route::get`
//! - `GET /api/usage/stats?period`             → `usage_api::stats::route::get`
//! - `GET /api/usage/stream` (SSE)             → `usage_api::stream::route::get`
//! - `GET /api/usage/{connectionId}?force=1`   → `usage_api::connection_id::route::get`
//! - `POST /api/usage/{connectionId}/claude-reset`        → `usage_api::connection_id::claude_reset::route::post`
//! - `GET  /api/usage/{connectionId}/codex-reset-credits` → `usage_api::connection_id::codex_reset_credits::route::get`
//! - `POST /api/usage/{connectionId}/codex-reset-credits` → `usage_api::connection_id::codex_reset_credits::route::post`

#[path = "chart"]
pub mod chart {
    #[path = "route.rs"]
    pub mod route;
}

#[path = "history"]
pub mod history {
    #[path = "route.rs"]
    pub mod route;
}

#[path = "logs"]
pub mod logs {
    #[path = "route.rs"]
    pub mod route;
}

#[path = "providers"]
pub mod providers {
    #[path = "route.rs"]
    pub mod route;
}

#[path = "request-details"]
pub mod request_details {
    #[path = "route.rs"]
    pub mod route;
}

#[path = "request-logs"]
pub mod request_logs {
    #[path = "route.rs"]
    pub mod route;
}

#[path = "stats"]
pub mod stats {
    #[path = "route.rs"]
    pub mod route;
}

#[path = "stream"]
pub mod stream {
    #[path = "route.rs"]
    pub mod route;
}

#[path = "[connectionId]"]
pub mod connection_id {
    #[path = "route.rs"]
    pub mod route;

    #[path = "claude-reset"]
    pub mod claude_reset {
        #[path = "route.rs"]
        pub mod route;
    }

    #[path = "codex-reset-credits"]
    pub mod codex_reset_credits {
        #[path = "route.rs"]
        pub mod route;
    }
}
