//! Tree cli-tools. Coordinator: #[path="app/api/cli-tools/index.rs"] pub mod cli_tools_api;
#[path = "common.rs"]
pub mod common;
#[path = "resolveApiKey.rs"]
pub mod resolveApiKey;
#[path = "antigravity-mitm"]
pub mod antigravity_mitm {
    #[path = "route.rs"]
    pub mod route;
    #[path = "alias"]
    pub mod alias {
        #[path = "route.rs"]
        pub mod route;
    }
}
#[path = "hermes-settings"]
pub mod hermes_settings {
    #[path = "hermesProfiles.rs"]
    pub mod hermesProfiles;
    #[path = "hermesYaml.rs"]
    pub mod hermesYaml;
    #[path = "route.rs"]
    pub mod route;
}
#[path = "all-statuses"]
pub mod all_statuses {
    #[path = "route.rs"]
    pub mod route;
}
#[path = "claude-settings"]
pub mod claude_settings {
    #[path = "route.rs"]
    pub mod route;
}
#[path = "cline-settings"]
pub mod cline_settings {
    #[path = "route.rs"]
    pub mod route;
}
#[path = "codewhale-settings"]
pub mod codewhale_settings {
    #[path = "route.rs"]
    pub mod route;
}
#[path = "codex-profiles"]
pub mod codex_profiles {
    #[path = "route.rs"]
    pub mod route;
}
#[path = "codex-settings"]
pub mod codex_settings {
    #[path = "route.rs"]
    pub mod route;
}
#[path = "copilot-settings"]
pub mod copilot_settings {
    #[path = "route.rs"]
    pub mod route;
}
#[path = "cowork-mcp-registry"]
pub mod cowork_mcp_registry {
    #[path = "route.rs"]
    pub mod route;
}
#[path = "cowork-mcp-tools"]
pub mod cowork_mcp_tools {
    #[path = "route.rs"]
    pub mod route;
}
#[path = "cowork-settings"]
pub mod cowork_settings {
    #[path = "route.rs"]
    pub mod route;
}
#[path = "crush-settings"]
pub mod crush_settings {
    #[path = "route.rs"]
    pub mod route;
}
#[path = "deepseek-tui-settings"]
pub mod deepseek_tui_settings {
    #[path = "route.rs"]
    pub mod route;
}
#[path = "devin-settings"]
pub mod devin_settings {
    #[path = "route.rs"]
    pub mod route;
}
#[path = "droid-settings"]
pub mod droid_settings {
    #[path = "route.rs"]
    pub mod route;
}
#[path = "forge-settings"]
pub mod forge_settings {
    #[path = "route.rs"]
    pub mod route;
}
#[path = "grok-build-settings"]
pub mod grok_build_settings {
    #[path = "route.rs"]
    pub mod route;
}
#[path = "hermes-profiles"]
pub mod hermes_profiles {
    #[path = "route.rs"]
    pub mod route;
}
#[path = "jcode-settings"]
pub mod jcode_settings {
    #[path = "route.rs"]
    pub mod route;
}
#[path = "kilo-settings"]
pub mod kilo_settings {
    #[path = "route.rs"]
    pub mod route;
}
#[path = "omp-settings"]
pub mod omp_settings {
    #[path = "route.rs"]
    pub mod route;
}
#[path = "openclaw-settings"]
pub mod openclaw_settings {
    #[path = "route.rs"]
    pub mod route;
}
#[path = "opencode-settings"]
pub mod opencode_settings {
    #[path = "route.rs"]
    pub mod route;
}
#[path = "pi-settings"]
pub mod pi_settings {
    #[path = "route.rs"]
    pub mod route;
}
#[path = "smelt-settings"]
pub mod smelt_settings {
    #[path = "route.rs"]
    pub mod route;
}
