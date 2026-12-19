//! Port 1:1 dari 9router `src/shared/constants/config.js` (109 baris).
//!
//! Deviasi yang dipaksa kontrak 9router-rs (disetujui): `UPDATER_CONFIG.appPort`
//! = 20228, bukan 20128 upstream — port runtime 9router-rs wajib 20228.
//! `pkg.version` JS tidak punya padanan file di Rust; versi dibaca dari
//! `CARGO_PKG_VERSION` crate root.

#![allow(dead_code)]

/// `APP_CONFIG` asal.
pub struct AppConfig {
    pub name: &'static str,
    pub description: &'static str,
    pub version: &'static str,
}

pub const APP_CONFIG: AppConfig = AppConfig {
    name: "9Router Proxy",
    description: "AI Infrastructure Management",
    version: env!("CARGO_PKG_VERSION"),
};

/// `GITHUB_CONFIG` asal.
pub struct GithubConfig {
    pub changelog_url: &'static str,
    pub donate_url: &'static str,
}

pub const GITHUB_CONFIG: GithubConfig = GithubConfig {
    changelog_url: "https://raw.githubusercontent.com/decolua/9router/refs/heads/master/CHANGELOG.md",
    donate_url: "https://9router.com/api/donate",
};

/// `UPDATER_CONFIG` asal — nilai persis kecuali `appPort: 20228` (port
/// runtime 9router-rs; lihat header). Konsumen lama (`appUpdater.rs`) membaca
/// konstanta ini.
pub struct UpdaterConfig {
    pub npm_package_name: &'static str,
    pub install_cmd: &'static str,
    pub install_cmd_latest: &'static str,
    pub shutdown_countdown_sec: u64,
    pub exit_delay_ms: u64,
    pub status_port: u16,
    pub status_poll_interval_ms: u64,
    pub status_log_tail_lines: usize,
    pub install_retries: u32,
    pub install_retry_delay_ms: u64,
    pub linger_after_done_ms: u64,
    pub wait_for_exit_min_ms: u64,
    pub wait_for_exit_max_ms: u64,
    pub wait_for_exit_check_ms: u64,
    pub app_port: u16,
}

pub const UPDATER_CONFIG: UpdaterConfig = UpdaterConfig {
    npm_package_name: "9router",
    install_cmd: "npm i -g 9router",
    install_cmd_latest: "npm i -g 9router@latest --prefer-online",
    shutdown_countdown_sec: 3,
    exit_delay_ms: 500,
    status_port: 20129,
    status_poll_interval_ms: 1000,
    status_log_tail_lines: 8,
    install_retries: 3,
    install_retry_delay_ms: 5000,
    linger_after_done_ms: 30000,
    wait_for_exit_min_ms: 5000,
    wait_for_exit_max_ms: 20000,
    wait_for_exit_check_ms: 500,
    app_port: 20228,
};

/// `THEME_CONFIG` asal.
pub struct ThemeConfig {
    pub storage_key: &'static str,
    pub default_theme: &'static str,
}

pub const THEME_CONFIG: ThemeConfig = ThemeConfig {
    storage_key: "theme",
    default_theme: "system",
};

/// `SUBSCRIPTION_CONFIG` asal.
pub struct SubscriptionConfig {
    pub price: f64,
    pub currency: &'static str,
    pub interval: &'static str,
    pub plan_name: &'static str,
}

pub const SUBSCRIPTION_CONFIG: SubscriptionConfig = SubscriptionConfig {
    price: 1.0,
    currency: "USD",
    interval: "month",
    plan_name: "Pro Plan",
};

/// `API_ENDPOINTS` asal.
pub struct ApiEndpoints {
    pub users: &'static str,
    pub providers: &'static str,
    pub payments: &'static str,
    pub auth: &'static str,
}

pub const API_ENDPOINTS: ApiEndpoints = ApiEndpoints {
    users: "/api/users",
    providers: "/api/providers",
    payments: "/api/payments",
    auth: "/api/auth",
};

/// `CONSOLE_LOG_CONFIG` asal.
pub struct ConsoleLogConfig {
    pub max_lines: usize,
    pub poll_interval_ms: u64,
}

pub const CONSOLE_LOG_CONFIG: ConsoleLogConfig = ConsoleLogConfig {
    max_lines: 200,
    poll_interval_ms: 1000,
};

/// `CLIENT_STORE_TTL_MS` asal: bagaimana data hasil fetch dianggap segar.
pub const CLIENT_STORE_TTL_MS: i64 = 60_000;

/// Provider auto-ping asal (`QUOTA_AUTOPING_CONFIG.providers.<id>`).
#[derive(Debug, Clone)]
pub struct QuotaAutopingProvider {
    pub settings_key: &'static str,
    pub quota_key: &'static str,
    /// true hanya Codex: ping saat `resetsAt` bergeser.
    pub ping_when_reset_at_slides: bool,
    pub reset_at_drift_ms: u64,
    pub min_ping_interval_ms: u64,
    pub skip_when_blocking_quota_exhausted: bool,
    pub ping_model: &'static str,
    pub ping_text: &'static str,
    pub ping_instructions: Option<&'static str>,
    pub ping_reasoning_effort: Option<&'static str>,
}

/// `QUOTA_AUTOPING_CONFIG` asal: keep 5h windows warm by sending a tiny
/// request right after reset.
pub struct QuotaAutopingConfig {
    pub tick_interval_ms: u64,
    pub ping_lead_ms: u64,
    pub refresh_ahead_ms: u64,
    pub failure_cooldown_ms: u64,
    pub claude: QuotaAutopingProvider,
    pub codex: QuotaAutopingProvider,
}

impl QuotaAutopingProvider {
    /// Salinan nilai (scheduler Rust meneruskan config per-provider).
    pub fn clone_provider(&self) -> QuotaAutopingProvider {
        self.clone()
    }
}

pub const QUOTA_AUTOPING_CONFIG: QuotaAutopingConfig = QuotaAutopingConfig {
    tick_interval_ms: 60_000,
    ping_lead_ms: 5_000,
    refresh_ahead_ms: 300_000,
    failure_cooldown_ms: 900_000,
    claude: QuotaAutopingProvider {
        settings_key: "claudeAutoPing",
        quota_key: "session (5h)",
        ping_when_reset_at_slides: false,
        reset_at_drift_ms: 0,
        min_ping_interval_ms: 0,
        skip_when_blocking_quota_exhausted: false,
        ping_model: "claude-haiku-4-5-20251001",
        ping_text: "hi",
        ping_instructions: None,
        ping_reasoning_effort: None,
    },
    codex: QuotaAutopingProvider {
        settings_key: "codexAutoPing",
        quota_key: "session",
        ping_when_reset_at_slides: true,
        reset_at_drift_ms: 30_000,
        min_ping_interval_ms: 600_000,
        skip_when_blocking_quota_exhausted: true,
        ping_model: "gpt-5.6-terra",
        ping_text: "hi",
        ping_instructions: Some("Reply with OK."),
        ping_reasoning_effort: Some("none"),
    },
};

pub fn module_name() -> &'static str {
    "src/shared/constants/config.js"
}
