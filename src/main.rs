//! 9road - Fase 0 scaffold entry point.
//! ponytail: skeleton only. Auth, gateway, OAuth, and DB schema land in later phases (see PLAN.md).

#![allow(non_snake_case, dead_code)]

use std::net::SocketAddr;
use std::path::PathBuf;

use anyhow::Context;
use sqlx::sqlite::SqlitePool;
use tokio::net::TcpListener;
use tracing::info;

mod proxy;

// Gateway trees (file Agent D memakai path absolut crate::sse_services /
// crate::sse_handlers / crate::open_sse_handlers::chat_core).
#[path = "sse/services/mod.rs"]
pub mod sse_services;
#[path = "sse/handlers/mod.rs"]
pub mod sse_handlers;
#[path = "../open-sse/handlers/mod.rs"]
pub mod open_sse_handlers;
#[path = "../open-sse/executors/index.rs"]
pub mod open_sse_executors;
#[path = "../open-sse/translator/index.rs"]
pub mod open_sse_translator;




#[path = "../open-sse/providers/pricing.rs"]
pub mod providers_pricing;
#[path = "../open-sse/providers/visionPatterns.rs"]
pub mod providers_vision_patterns;
#[path = "../open-sse/providers/capabilities.rs"]
pub mod providers_capabilities;

#[path = "../open-sse/providers/registry/index.rs"]
pub mod registry;
// --- batch1 wiring (port-config/transformer/shared/rtk) ---
#[path = "../open-sse/config/chatgpt.rs"]
pub mod open_sse_config_chatgpt;
#[path = "../open-sse/config/codexInstructions.rs"]
pub mod open_sse_config_codex_instructions;
#[path = "../open-sse/config/constants.rs"]
pub mod open_sse_config_constants;
#[path = "../open-sse/config/embeddingParams.rs"]
pub mod open_sse_config_embedding_params;
#[path = "../open-sse/config/errorConfig.rs"]
pub mod open_sse_config_error_config;
#[path = "../open-sse/config/googleTtsLanguages.rs"]
pub mod open_sse_config_google_tts_languages;
#[path = "../open-sse/config/kiroClient.rs"]
pub mod open_sse_config_kiro_client;
#[path = "../open-sse/config/models.rs"]
pub mod open_sse_config_models;
#[path = "../open-sse/config/ollamaModels.rs"]
pub mod open_sse_config_ollama_models;
#[path = "../open-sse/config/providers.rs"]
pub mod open_sse_config_providers;
#[path = "../open-sse/config/ttsModels.rs"]
pub mod open_sse_config_tts_models;
#[path = "../open-sse/transformer/responsesTransformer.rs"]
pub mod open_sse_transformer_responses;
#[path = "../open-sse/transformer/streamToJsonConverter.rs"]
pub mod open_sse_transformer_stream_to_json;
#[path = "../open-sse/shared/clineAuth.rs"]
pub mod open_sse_shared_cline_auth;
#[path = "../open-sse/shared/clineEnvelope.rs"]
pub mod open_sse_shared_cline_envelope;
#[path = "../open-sse/shared/kiroIdentity.rs"]
pub mod open_sse_shared_kiro_identity;
#[path = "../open-sse/shared/machineId.rs"]
pub mod open_sse_shared_machine_id;
#[path = "../open-sse/shared/qoder/constants.rs"]
pub mod open_sse_shared_qoder_constants;
#[path = "../open-sse/shared/qoder/encoding.rs"]
pub mod open_sse_shared_qoder_encoding;
#[path = "../open-sse/shared/qoder/contextTier.rs"]
pub mod open_sse_shared_qoder_context_tier;
#[path = "../open-sse/shared/qoder/cosy.rs"]
pub mod open_sse_shared_qoder_cosy;
#[path = "../open-sse/shared/qoder/queue.rs"]
pub mod open_sse_shared_qoder_queue;
#[path = "../open-sse/shared/qoder/attachments.rs"]
pub mod open_sse_shared_qoder_attachments;
#[path = "../open-sse/shared/qoder/sse.rs"]
pub mod open_sse_shared_qoder_sse;
#[path = "../open-sse/rtk/index.rs"]
pub mod open_sse_rtk;


#[path = "../open-sse/services/thoughtSignatureStore.rs"]
pub mod open_sse_services_thought_signature_store;
#[path = "../open-sse/services/claudeThinkingStore.rs"]
pub mod open_sse_services_claude_thinking_store;

#[path = "../open-sse/config/kiroConstants.rs"]
pub mod open_sse_config_kiro_constants;
#[path = "../open-sse/config/mediaConfig.rs"]
pub mod open_sse_config_media_config;
#[path = "../open-sse/utils/sessionManager.rs"]
pub mod open_sse_utils_session_manager;
#[path = "../open-sse/utils/clientDetector.rs"]
pub mod open_sse_utils_client_detector;
#[path = "../open-sse/services/kimi.rs"]
pub mod open_sse_services_kimi;
#[path = "../open-sse/services/kimchiModels.rs"]
pub mod open_sse_services_kimchi_models;
#[path = "../open-sse/utils/proxyFetch.rs"]
pub mod open_sse_utils_proxy_fetch;
#[path = "../open-sse/services/tokenRefresh.rs"]
pub mod open_sse_services_token_refresh;
#[path = "../open-sse/shared/commandCodeHeaders.rs"]
pub mod open_sse_shared_command_code_headers;
#[path = "../open-sse/utils/codebuddyStream.rs"]
pub mod open_sse_utils_codebuddy_stream;
#[path = "../open-sse/utils/streamHelpers.rs"]
pub mod open_sse_utils_stream_helpers;
#[path = "../open-sse/providers/shared.rs"]
pub mod open_sse_providers_shared;
#[path = "../open-sse/shared/zedAuth.rs"]
pub mod open_sse_shared_zed_auth;
#[path = "../open-sse/config/awsConstants.rs"]
pub mod open_sse_config_aws_constants;
#[path = "../open-sse/shared/awsCredentials.rs"]
pub mod open_sse_shared_aws_credentials;
#[path = "../open-sse/utils/awsSigv4.rs"]
pub mod open_sse_utils_aws_sigv4;
#[path = "../open-sse/utils/awsEventStream.rs"]
pub mod open_sse_utils_aws_event_stream;
#[path = "../open-sse/providers/models/helpers.rs"]
pub mod open_sse_providers_models_helpers;
#[path = "../open-sse/utils/kiroSessionReplay.rs"]
pub mod open_sse_utils_kiro_session_replay;

// --- existing 1:1 mirror stubs under src/ (contents owned by later-phase agents) ---
// Generated Fase 0: one #[path] leaf module per existing mirror stub under src/.
// proxy.rs is excluded here (declared as `mod proxy` above); regenerate if stubs are added/renamed.
#[path = "dashboardGuard.rs"]
mod stub_dashboardGuard;
#[path = "i18n/RuntimeI18nProvider.rs"]
mod stub_i18n_RuntimeI18nProvider;
#[path = "i18n/config.rs"]
mod stub_i18n_config;
#[path = "i18n/preference.rs"]
mod stub_i18n_preference;
#[path = "i18n/runtime.rs"]
mod stub_i18n_runtime;
#[path = "instrumentation.rs"]
mod stub_instrumentation;
#[path = "lib/appUpdater.rs"]
mod stub_lib_appUpdater;
#[path = "lib/auth/index.rs"]
pub mod auth;
#[path = "lib/cloudflare-worker-upload.rs"]
mod stub_lib_cloudflare_worker_upload;
#[path = "lib/comboPresets.rs"]
mod stub_lib_comboPresets;
#[path = "lib/consoleLogBuffer.rs"]
mod stub_lib_consoleLogBuffer;
#[path = "lib/dataDir.rs"]
mod stub_lib_dataDir;
#[path = "lib/db/index.rs"]
mod db;
#[path = "lib/disabledModelsDb.rs"]
mod stub_lib_disabledModelsDb;
#[path = "lib/grokBuildConfig.rs"]
mod stub_lib_grokBuildConfig;
#[path = "lib/headroom/detect.rs"]
mod stub_lib_headroom_detect;
#[path = "lib/headroom/process.rs"]
mod stub_lib_headroom_process;
#[path = "lib/localDb.rs"]
mod stub_lib_localDb;
#[path = "lib/mcp/stdioSseBridge.rs"]
mod stub_lib_mcp_stdioSseBridge;
#[path = "lib/mimoLoginSession.rs"]
mod stub_lib_mimoLoginSession;
#[path = "lib/mitmAliasCache.rs"]
mod stub_lib_mitmAliasCache;
#[path = "lib/modelCatalog/sync.rs"]
mod stub_lib_modelCatalog_sync;
#[path = "lib/network/connectionProxy.rs"]
mod stub_lib_network_connectionProxy;
#[path = "lib/network/initOutboundProxy.rs"]
mod stub_lib_network_initOutboundProxy;
#[path = "lib/network/netlifyRelay.rs"]
mod stub_lib_network_netlifyRelay;
#[path = "lib/network/outboundProxy.rs"]
mod stub_lib_network_outboundProxy;
#[path = "lib/network/proxyTest.rs"]
mod stub_lib_network_proxyTest;
#[path = "lib/oauth/providers.rs"]
pub mod oauth;
#[path = "lib/providerConnectionResponse.rs"]
mod stub_lib_providerConnectionResponse;
#[path = "lib/providerNormalization.rs"]
mod stub_lib_providerNormalization;
#[path = "lib/pxpipe/events.rs"]
mod stub_lib_pxpipe_events;
#[path = "lib/pxpipe/install.rs"]
mod stub_lib_pxpipe_install;
#[path = "lib/pxpipe/loader.rs"]
mod stub_lib_pxpipe_loader;
#[path = "lib/pxpipe/service.rs"]
mod stub_lib_pxpipe_service;
#[path = "lib/qoder/constants.rs"]
mod stub_lib_qoder_constants;
#[path = "lib/qoder/cosy.rs"]
mod stub_lib_qoder_cosy;
#[path = "lib/qoder/encoding.rs"]
mod stub_lib_qoder_encoding;
#[path = "lib/requestDetailsDb.rs"]
mod stub_lib_requestDetailsDb;
#[path = "lib/ttsVoices.rs"]
mod stub_lib_ttsVoices;
#[path = "lib/tunnel/cloudflare/cloudflared.rs"]
mod stub_lib_tunnel_cloudflare_cloudflared;
#[path = "lib/tunnel/cloudflare/config.rs"]
mod stub_lib_tunnel_cloudflare_config;
#[path = "lib/tunnel/cloudflare/healthCheck.rs"]
mod stub_lib_tunnel_cloudflare_healthCheck;
#[path = "lib/tunnel/cloudflare/manager.rs"]
mod stub_lib_tunnel_cloudflare_manager;
#[path = "lib/tunnel/cloudflare/pid.rs"]
mod stub_lib_tunnel_cloudflare_pid;
#[path = "lib/tunnel/index.rs"]
mod stub_lib_tunnel_index;
#[path = "lib/tunnel/shared/dnsResolver.rs"]
mod stub_lib_tunnel_shared_dnsResolver;
#[path = "lib/tunnel/shared/internetCheck.rs"]
mod stub_lib_tunnel_shared_internetCheck;
#[path = "lib/tunnel/shared/state.rs"]
mod stub_lib_tunnel_shared_state;
#[path = "lib/tunnel/shared/watchdogConfig.rs"]
mod stub_lib_tunnel_shared_watchdogConfig;
#[path = "lib/tunnel/tailscale/config.rs"]
mod stub_lib_tunnel_tailscale_config;
#[path = "lib/tunnel/tailscale/healthCheck.rs"]
mod stub_lib_tunnel_tailscale_healthCheck;
#[path = "lib/tunnel/tailscale/manager.rs"]
mod stub_lib_tunnel_tailscale_manager;
#[path = "lib/tunnel/tailscale/tailscale.rs"]
mod stub_lib_tunnel_tailscale_tailscale;
#[path = "lib/updater/updater.rs"]
mod stub_lib_updater_updater;
#[path = "lib/usageDb.rs"]
mod stub_lib_usageDb;
#[path = "mitm/antigravityIdeVersion.rs"]
mod stub_mitm_antigravityIdeVersion;
#[path = "mitm/cert/generate.rs"]
mod stub_mitm_cert_generate;
#[path = "mitm/cert/install.rs"]
mod stub_mitm_cert_install;
#[path = "mitm/cert/rootCA.rs"]
mod stub_mitm_cert_rootCA;
#[path = "mitm/config.rs"]
mod stub_mitm_config;
#[path = "mitm/dbReader.rs"]
mod stub_mitm_dbReader;
#[path = "mitm/dns/dnsConfig.rs"]
mod stub_mitm_dns_dnsConfig;
#[path = "mitm/handlers/antigravity.rs"]
mod stub_mitm_handlers_antigravity;
#[path = "mitm/handlers/base.rs"]
mod stub_mitm_handlers_base;
#[path = "mitm/handlers/copilot.rs"]
mod stub_mitm_handlers_copilot;
#[path = "mitm/handlers/cursor.rs"]
mod stub_mitm_handlers_cursor;
#[path = "mitm/handlers/kiro.rs"]
mod stub_mitm_handlers_kiro;
#[path = "mitm/logger.rs"]
mod stub_mitm_logger;
#[path = "mitm/manager.rs"]
mod stub_mitm_manager;
#[path = "mitm/paths.rs"]
mod stub_mitm_paths;
#[path = "mitm/server.rs"]
mod stub_mitm_server;
#[path = "mitm/winElevated.rs"]
mod stub_mitm_winElevated;
#[path = "models/index.rs"]
mod stub_models_index;
#[path = "shared/components/AddCustomEmbeddingModal.rs"]
mod stub_shared_components_AddCustomEmbeddingModal;
#[path = "shared/components/Avatar.rs"]
mod stub_shared_components_Avatar;
#[path = "shared/components/AzureDeploymentPoolFields.rs"]
mod stub_shared_components_AzureDeploymentPoolFields;
#[path = "shared/components/Badge.rs"]
mod stub_shared_components_Badge;
#[path = "shared/components/Button.rs"]
mod stub_shared_components_Button;
#[path = "shared/components/CapacityBadges.rs"]
mod stub_shared_components_CapacityBadges;
#[path = "shared/components/Card.rs"]
mod stub_shared_components_Card;
#[path = "shared/components/ChangelogModal.rs"]
mod stub_shared_components_ChangelogModal;
#[path = "shared/components/ComboFormModal.rs"]
mod stub_shared_components_ComboFormModal;
#[path = "shared/components/CursorAuthModal.rs"]
mod stub_shared_components_CursorAuthModal;
#[path = "shared/components/DonateModal.rs"]
mod stub_shared_components_DonateModal;
#[path = "shared/components/Drawer.rs"]
mod stub_shared_components_Drawer;
#[path = "shared/components/EditConnectionModal.rs"]
mod stub_shared_components_EditConnectionModal;
#[path = "shared/components/Footer.rs"]
mod stub_shared_components_Footer;
#[path = "shared/components/GitLabAuthModal.rs"]
mod stub_shared_components_GitLabAuthModal;
#[path = "shared/components/Header.rs"]
mod stub_shared_components_Header;
#[path = "shared/components/HeaderLanguage.rs"]
mod stub_shared_components_HeaderLanguage;
#[path = "shared/components/HeaderMenu.rs"]
mod stub_shared_components_HeaderMenu;
#[path = "shared/components/IFlowCookieModal.rs"]
mod stub_shared_components_IFlowCookieModal;
#[path = "shared/components/Input.rs"]
mod stub_shared_components_Input;
#[path = "shared/components/KiroAuthModal.rs"]
mod stub_shared_components_KiroAuthModal;
#[path = "shared/components/KiroOAuthWrapper.rs"]
mod stub_shared_components_KiroOAuthWrapper;
#[path = "shared/components/KiroSocialOAuthModal.rs"]
mod stub_shared_components_KiroSocialOAuthModal;
#[path = "shared/components/LanguageSwitcher.rs"]
mod stub_shared_components_LanguageSwitcher;
#[path = "shared/components/Loading.rs"]
mod stub_shared_components_Loading;
#[path = "shared/components/ManualConfigModal.rs"]
mod stub_shared_components_ManualConfigModal;
#[path = "shared/components/McpMarketplaceModal.rs"]
mod stub_shared_components_McpMarketplaceModal;
#[path = "shared/components/Modal.rs"]
mod stub_shared_components_Modal;
#[path = "shared/components/ModelSelectModal.rs"]
mod stub_shared_components_ModelSelectModal;
#[path = "shared/components/NineRemoteButton.rs"]
mod stub_shared_components_NineRemoteButton;
#[path = "shared/components/NineRemotePromoModal.rs"]
mod stub_shared_components_NineRemotePromoModal;
#[path = "shared/components/NoAuthProxyCard.rs"]
mod stub_shared_components_NoAuthProxyCard;
#[path = "shared/components/OAuthModal.rs"]
mod stub_shared_components_OAuthModal;
#[path = "shared/components/Pagination.rs"]
mod stub_shared_components_Pagination;
#[path = "shared/components/PricingModal.rs"]
mod stub_shared_components_PricingModal;
#[path = "shared/components/ProviderIcon.rs"]
mod stub_shared_components_ProviderIcon;
#[path = "shared/components/ProviderInfoCard.rs"]
mod stub_shared_components_ProviderInfoCard;
#[path = "shared/components/RequestLogger.rs"]
mod stub_shared_components_RequestLogger;
#[path = "shared/components/SegmentedControl.rs"]
mod stub_shared_components_SegmentedControl;
#[path = "shared/components/Select.rs"]
mod stub_shared_components_Select;
#[path = "shared/components/Sidebar.rs"]
mod stub_shared_components_Sidebar;
#[path = "shared/components/SmartPolicyModal.rs"]
mod stub_shared_components_SmartPolicyModal;
#[path = "shared/components/ThemeProvider.rs"]
mod stub_shared_components_ThemeProvider;
#[path = "shared/components/ThemeToggle.rs"]
mod stub_shared_components_ThemeToggle;
#[path = "shared/components/Toggle.rs"]
mod stub_shared_components_Toggle;
#[path = "shared/components/Tooltip.rs"]
mod stub_shared_components_Tooltip;
#[path = "shared/components/UsageStats.rs"]
mod stub_shared_components_UsageStats;
#[path = "shared/components/XiaomiMimoAuthModal.rs"]
mod stub_shared_components_XiaomiMimoAuthModal;
#[path = "shared/components/ZedAuthModal.rs"]
mod stub_shared_components_ZedAuthModal;
#[path = "shared/components/index.rs"]
mod stub_shared_components_index;
#[path = "shared/components/layouts/AuthLayout.rs"]
mod stub_shared_components_layouts_AuthLayout;
#[path = "shared/components/layouts/DashboardLayout.rs"]
mod stub_shared_components_layouts_DashboardLayout;
#[path = "shared/components/layouts/index.rs"]
mod stub_shared_components_layouts_index;
#[path = "shared/constants/apiKeys.rs"]
mod stub_shared_constants_apiKeys;
#[path = "shared/constants/cliTools.rs"]
mod stub_shared_constants_cliTools;
#[path = "shared/constants/colors.rs"]
mod stub_shared_constants_colors;
#[path = "shared/constants/config.rs"]
mod stub_shared_constants_config;
#[path = "shared/constants/coworkPlugins.rs"]
mod stub_shared_constants_coworkPlugins;
#[path = "shared/constants/index.rs"]
mod stub_shared_constants_index;
#[path = "shared/constants/keyAccess.rs"]
mod stub_shared_constants_keyAccess;
#[path = "shared/constants/locales.rs"]
mod stub_shared_constants_locales;
#[path = "shared/constants/mitmToolHosts.rs"]
mod stub_shared_constants_mitmToolHosts;
#[path = "shared/constants/models.rs"]
mod stub_shared_constants_models;
#[path = "shared/constants/monaco.rs"]
mod stub_shared_constants_monaco;
#[path = "shared/constants/providers.rs"]
mod stub_shared_constants_providers;
#[path = "shared/constants/providersDisplay.rs"]
mod stub_shared_constants_providersDisplay;
#[path = "shared/constants/skills.rs"]
mod stub_shared_constants_skills;
#[path = "shared/constants/ttsProviders.rs"]
mod stub_shared_constants_ttsProviders;
#[path = "shared/hooks/index.rs"]
mod stub_shared_hooks_index;
#[path = "shared/hooks/useCopyToClipboard.rs"]
mod stub_shared_hooks_useCopyToClipboard;
#[path = "shared/hooks/useModelCaps.rs"]
mod stub_shared_hooks_useModelCaps;
#[path = "shared/hooks/useTheme.rs"]
mod stub_shared_hooks_useTheme;
#[path = "shared/services/bootstrap.rs"]
mod stub_shared_services_bootstrap;
#[path = "shared/services/initializeApp.rs"]
mod stub_shared_services_initializeApp;
#[path = "shared/services/quotaAutoPing.rs"]
mod stub_shared_services_quotaAutoPing;
#[path = "shared/services/quotaPingSchedule.rs"]
mod stub_shared_services_quotaPingSchedule;
#[path = "shared/utils/api.rs"]
mod stub_shared_utils_api;
#[path = "shared/utils/apiKey.rs"]
mod stub_shared_utils_apiKey;
#[path = "shared/utils/bulkAdd.rs"]
mod stub_shared_utils_bulkAdd;
#[path = "shared/utils/clineAuth.rs"]
mod stub_shared_utils_clineAuth;
#[path = "shared/utils/cn.rs"]
mod stub_shared_utils_cn;
#[path = "shared/utils/connectionStatus.rs"]
mod stub_shared_utils_connectionStatus;
#[path = "shared/utils/index.rs"]
mod stub_shared_utils_index;
#[path = "shared/utils/keyAccess.rs"]
mod stub_shared_utils_keyAccess;
#[path = "shared/utils/keyLimits.rs"]
mod stub_shared_utils_keyLimits;
#[path = "shared/utils/machine.rs"]
mod stub_shared_utils_machine;
#[path = "shared/utils/machineId.rs"]
mod stub_shared_utils_machineId;
#[path = "shared/utils/modelSearchFilter.rs"]
mod stub_shared_utils_modelSearchFilter;
#[path = "shared/utils/piModels.rs"]
mod stub_shared_utils_piModels;
#[path = "shared/utils/providerCustomModels.rs"]
mod stub_shared_utils_providerCustomModels;
#[path = "shared/utils/providerIcon.rs"]
mod stub_shared_utils_providerIcon;
#[path = "shared/utils/providerModelsFetcher.rs"]
mod stub_shared_utils_providerModelsFetcher;
#[path = "shared/utils/proxyPoolSelection.rs"]
mod stub_shared_utils_proxyPoolSelection;
#[path = "shared/utils/selectableModels.rs"]
mod stub_shared_utils_selectableModels;
#[path = "shared/utils/ssrfGuard.rs"]
mod stub_shared_utils_ssrfGuard;
#[path = "sse/utils/logger.rs"]
mod stub_sse_utils_logger;
#[path = "store/headerFilterStore.rs"]
mod stub_store_headerFilterStore;
#[path = "store/headerSearchStore.rs"]
mod stub_store_headerSearchStore;
#[path = "store/index.rs"]
mod stub_store_index;
#[path = "store/notificationStore.rs"]
mod stub_store_notificationStore;
#[path = "store/providerStore.rs"]
mod stub_store_providerStore;
#[path = "store/settingsStore.rs"]
mod stub_store_settingsStore;
#[path = "store/themeStore.rs"]
mod stub_store_themeStore;
#[path = "store/userStore.rs"]
mod stub_store_userStore;
// --- end generated stub declarations ---

#[derive(Clone)]
pub struct AppState {
    pub db: SqlitePool,
    pub config: AppConfig,
}

#[derive(Clone, Debug)]
pub struct AppConfig {
    pub port: u16,
    pub data_dir: PathBuf,
}

fn env_port() -> u16 {
    match std::env::var("PORT") {
        Ok(v) => v.trim().parse().unwrap_or_else(|_| {
            tracing::warn!("invalid PORT value, falling back to 20228");
            20228
        }),
        Err(_) => 20228,
    }
}

/// Satu-satunya resolver DATA_DIR runtime: delegasi ke `db::paths::data_dir`
/// (env DATA_DIR else default `~/.9router` sesuai kontrak PLAN.md, dengan
/// guard EACCES + Windows-Unix-path seperti `dataDir.js` asal). Ekspansi
/// leading `~/` dilakukan di sini karena `paths.rs` tidak meng-expand-nya —
/// pola yang sama dipakai `DATA_DIR=~/...` di `.env`.
fn env_data_dir() -> PathBuf {
    if let Ok(dir) = std::env::var("DATA_DIR") {
        let dir = dir.trim();
        if let Some(rest) = dir.strip_prefix("~/") {
            let home = std::env::var("HOME").unwrap_or_else(|_| ".".to_string());
            return PathBuf::from(home).join(rest);
        }
    }
    crate::db::paths::data_dir()
}

async fn shutdown_signal() {
    let ctrl_c = async {
        tokio::signal::ctrl_c()
            .await
            .expect("install ctrl-c handler");
    };
    #[cfg(unix)]
    let terminate = async {
        tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())
            .expect("install SIGTERM handler")
            .recv()
            .await;
    };
    #[cfg(not(unix))]
    let terminate = std::future::pending::<()>();
    tokio::select! {
        _ = ctrl_c => {},
        _ = terminate => {},
    }
    info!("shutdown signal received, exiting gracefully");
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| "info".into()),
        )
        .init();

    let config = AppConfig {
        port: env_port(),
        data_dir: env_data_dir(),
    };
    tokio::fs::create_dir_all(config.data_dir.join("db"))
        .await
        .context("create data/db directory")?;
    // PRAGMA kontrak (WAL, synchronous=NORMAL, temp_store, mmap, cache,
    // foreign_keys, busy_timeout) lewat driver::connect_options — perbaikan
    // sub-temuan FAIL review DB e6ca109: pool polos di sini dulu tidak
    // menerapkan PRAGMA per-koneksi tersebut.
    let options = crate::db::driver::connect_options(
        &config.data_dir.join("db").join("data.sqlite"),
    );
    let db = SqlitePool::connect_with(options)
        .await
        .context("open sqlite database")?;
    crate::db::init_db(&db).await.context("initialize database schema")?;
    open_sse_services_thought_signature_store::set_db_pool(db.clone());

    let state = AppState {
        db,
        config: config.clone(),
    };
    let app = proxy::router(state);
    let addr = SocketAddr::from(([0, 0, 0, 0], config.port));
    let listener = TcpListener::bind(addr).await.context("bind listener")?;
    info!("9road listening on http://{}", addr);
    axum::serve(listener, app)
        .with_graceful_shutdown(shutdown_signal())
        .await?;
    Ok(())
}
