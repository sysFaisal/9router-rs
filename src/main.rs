//! 9road - Fase 0 scaffold entry point.
//! ponytail: skeleton only. Auth, gateway, OAuth, and DB schema land in later phases (see PLAN.md).

#![allow(non_snake_case, dead_code)]

use std::net::SocketAddr;
use std::path::PathBuf;

use anyhow::Context;
use sqlx::sqlite::{SqliteConnectOptions, SqlitePool};
use tokio::net::TcpListener;
use tracing::info;

mod proxy;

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
#[path = "lib/auth/dashboardSession.rs"]
mod stub_lib_auth_dashboardSession;
#[path = "lib/auth/loginLimiter.rs"]
mod stub_lib_auth_loginLimiter;
#[path = "lib/auth/oidc.rs"]
mod stub_lib_auth_oidc;
#[path = "lib/auth/saml.rs"]
mod stub_lib_auth_saml;
#[path = "lib/auth/trustedPeer.rs"]
mod stub_lib_auth_trustedPeer;
#[path = "lib/cloudflare-worker-upload.rs"]
mod stub_lib_cloudflare_worker_upload;
#[path = "lib/comboPresets.rs"]
mod stub_lib_comboPresets;
#[path = "lib/consoleLogBuffer.rs"]
mod stub_lib_consoleLogBuffer;
#[path = "lib/dataDir.rs"]
mod stub_lib_dataDir;
#[path = "lib/db/adapters/betterSqliteAdapter.rs"]
mod stub_lib_db_adapters_betterSqliteAdapter;
#[path = "lib/db/adapters/bunSqliteAdapter.rs"]
mod stub_lib_db_adapters_bunSqliteAdapter;
#[path = "lib/db/adapters/nodeSqliteAdapter.rs"]
mod stub_lib_db_adapters_nodeSqliteAdapter;
#[path = "lib/db/adapters/sqljsAdapter.rs"]
mod stub_lib_db_adapters_sqljsAdapter;
#[path = "lib/db/backup.rs"]
mod stub_lib_db_backup;
#[path = "lib/db/driver.rs"]
mod stub_lib_db_driver;
#[path = "lib/db/helpers/jsonCol.rs"]
mod stub_lib_db_helpers_jsonCol;
#[path = "lib/db/helpers/kvStore.rs"]
mod stub_lib_db_helpers_kvStore;
#[path = "lib/db/helpers/metaStore.rs"]
mod stub_lib_db_helpers_metaStore;
#[path = "lib/db/helpers/nullBytes.rs"]
mod stub_lib_db_helpers_nullBytes;
#[path = "lib/db/index.rs"]
mod stub_lib_db_index;
#[path = "lib/db/migrate.rs"]
mod stub_lib_db_migrate;
#[path = "lib/db/migrations/001-initial.rs"]
mod stub_lib_db_migrations_001_initial;
#[path = "lib/db/migrations/index.rs"]
mod stub_lib_db_migrations_index;
#[path = "lib/db/paths.rs"]
mod stub_lib_db_paths;
#[path = "lib/db/repos/aliasRepo.rs"]
mod stub_lib_db_repos_aliasRepo;
#[path = "lib/db/repos/apiKeysRepo.rs"]
mod stub_lib_db_repos_apiKeysRepo;
#[path = "lib/db/repos/combosRepo.rs"]
mod stub_lib_db_repos_combosRepo;
#[path = "lib/db/repos/connectionsRepo.rs"]
mod stub_lib_db_repos_connectionsRepo;
#[path = "lib/db/repos/disabledModelsRepo.rs"]
mod stub_lib_db_repos_disabledModelsRepo;
#[path = "lib/db/repos/nodesRepo.rs"]
mod stub_lib_db_repos_nodesRepo;
#[path = "lib/db/repos/pricingRepo.rs"]
mod stub_lib_db_repos_pricingRepo;
#[path = "lib/db/repos/proxyPoolsRepo.rs"]
mod stub_lib_db_repos_proxyPoolsRepo;
#[path = "lib/db/repos/requestDetailsRepo.rs"]
mod stub_lib_db_repos_requestDetailsRepo;
#[path = "lib/db/repos/settingsRepo.rs"]
mod stub_lib_db_repos_settingsRepo;
#[path = "lib/db/repos/usageRepo.rs"]
mod stub_lib_db_repos_usageRepo;
#[path = "lib/db/schema.rs"]
mod stub_lib_db_schema;
#[path = "lib/db/version.rs"]
mod stub_lib_db_version;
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
#[path = "lib/oauth/constants/oauth.rs"]
mod stub_lib_oauth_constants_oauth;
#[path = "lib/oauth/constants/xai.rs"]
mod stub_lib_oauth_constants_xai;
#[path = "lib/oauth/kiroExternalIdp.rs"]
mod stub_lib_oauth_kiroExternalIdp;
#[path = "lib/oauth/providerHelpers.rs"]
mod stub_lib_oauth_providerHelpers;
#[path = "lib/oauth/providers.rs"]
mod stub_lib_oauth_providers;
#[path = "lib/oauth/providers/_shared.rs"]
mod stub_lib_oauth_providers__shared;
#[path = "lib/oauth/providers/antigravity.rs"]
mod stub_lib_oauth_providers_antigravity;
#[path = "lib/oauth/providers/chatgpt.rs"]
mod stub_lib_oauth_providers_chatgpt;
#[path = "lib/oauth/providers/claude.rs"]
mod stub_lib_oauth_providers_claude;
#[path = "lib/oauth/providers/cline.rs"]
mod stub_lib_oauth_providers_cline;
#[path = "lib/oauth/providers/clinepass.rs"]
mod stub_lib_oauth_providers_clinepass;
#[path = "lib/oauth/providers/codebuddy-cn.rs"]
mod stub_lib_oauth_providers_codebuddy_cn;
#[path = "lib/oauth/providers/codebuddy-intl.rs"]
mod stub_lib_oauth_providers_codebuddy_intl;
#[path = "lib/oauth/providers/codex.rs"]
mod stub_lib_oauth_providers_codex;
#[path = "lib/oauth/providers/cursor.rs"]
mod stub_lib_oauth_providers_cursor;
#[path = "lib/oauth/providers/gemini-cli.rs"]
mod stub_lib_oauth_providers_gemini_cli;
#[path = "lib/oauth/providers/github.rs"]
mod stub_lib_oauth_providers_github;
#[path = "lib/oauth/providers/gitlab.rs"]
mod stub_lib_oauth_providers_gitlab;
#[path = "lib/oauth/providers/glm.rs"]
mod stub_lib_oauth_providers_glm;
#[path = "lib/oauth/providers/google-ai-plan.rs"]
mod stub_lib_oauth_providers_google_ai_plan;
#[path = "lib/oauth/providers/grok-cli.rs"]
mod stub_lib_oauth_providers_grok_cli;
#[path = "lib/oauth/providers/iflow.rs"]
mod stub_lib_oauth_providers_iflow;
#[path = "lib/oauth/providers/index.rs"]
mod stub_lib_oauth_providers_index;
#[path = "lib/oauth/providers/kilocode.rs"]
mod stub_lib_oauth_providers_kilocode;
#[path = "lib/oauth/providers/kimchi.rs"]
mod stub_lib_oauth_providers_kimchi;
#[path = "lib/oauth/providers/kimi.rs"]
mod stub_lib_oauth_providers_kimi;
#[path = "lib/oauth/providers/kiro.rs"]
mod stub_lib_oauth_providers_kiro;
#[path = "lib/oauth/providers/minimax-code.rs"]
mod stub_lib_oauth_providers_minimax_code;
#[path = "lib/oauth/providers/minimax-code-global.rs"]
mod stub_lib_oauth_providers_minimax_code_global;
#[path = "lib/oauth/providers/minimax-code-shared.rs"]
mod stub_lib_oauth_providers_minimax_code_shared;
#[path = "lib/oauth/providers/muse.rs"]
mod stub_lib_oauth_providers_muse;
#[path = "lib/oauth/providers/nous.rs"]
mod stub_lib_oauth_providers_nous;
#[path = "lib/oauth/providers/opencode-console.rs"]
mod stub_lib_oauth_providers_opencode_console;
#[path = "lib/oauth/providers/opendesign.rs"]
mod stub_lib_oauth_providers_opendesign;
#[path = "lib/oauth/providers/qoder.rs"]
mod stub_lib_oauth_providers_qoder;
#[path = "lib/oauth/providers/qoder-cn.rs"]
mod stub_lib_oauth_providers_qoder_cn;
#[path = "lib/oauth/providers/trae.rs"]
mod stub_lib_oauth_providers_trae;
#[path = "lib/oauth/providers/windsurf.rs"]
mod stub_lib_oauth_providers_windsurf;
#[path = "lib/oauth/providers/xai.rs"]
mod stub_lib_oauth_providers_xai;
#[path = "lib/oauth/providers/xiaomi-mimo.rs"]
mod stub_lib_oauth_providers_xiaomi_mimo;
#[path = "lib/oauth/providers/zed.rs"]
mod stub_lib_oauth_providers_zed;
#[path = "lib/oauth/services/antigravity.rs"]
mod stub_lib_oauth_services_antigravity;
#[path = "lib/oauth/services/claude.rs"]
mod stub_lib_oauth_services_claude;
#[path = "lib/oauth/services/codex.rs"]
mod stub_lib_oauth_services_codex;
#[path = "lib/oauth/services/cursor.rs"]
mod stub_lib_oauth_services_cursor;
#[path = "lib/oauth/services/gemini.rs"]
mod stub_lib_oauth_services_gemini;
#[path = "lib/oauth/services/github.rs"]
mod stub_lib_oauth_services_github;
#[path = "lib/oauth/services/iflow.rs"]
mod stub_lib_oauth_services_iflow;
#[path = "lib/oauth/services/index.rs"]
mod stub_lib_oauth_services_index;
#[path = "lib/oauth/services/kimchi.rs"]
mod stub_lib_oauth_services_kimchi;
#[path = "lib/oauth/services/kiro.rs"]
mod stub_lib_oauth_services_kiro;
#[path = "lib/oauth/services/oauth.rs"]
mod stub_lib_oauth_services_oauth;
#[path = "lib/oauth/services/openai.rs"]
mod stub_lib_oauth_services_openai;
#[path = "lib/oauth/services/qoder.rs"]
mod stub_lib_oauth_services_qoder;
#[path = "lib/oauth/services/xai.rs"]
mod stub_lib_oauth_services_xai;
#[path = "lib/oauth/utils/banner.rs"]
mod stub_lib_oauth_utils_banner;
#[path = "lib/oauth/utils/ideDetect.rs"]
mod stub_lib_oauth_utils_ideDetect;
#[path = "lib/oauth/utils/pkce.rs"]
mod stub_lib_oauth_utils_pkce;
#[path = "lib/oauth/utils/server.rs"]
mod stub_lib_oauth_utils_server;
#[path = "lib/oauth/utils/ui.rs"]
mod stub_lib_oauth_utils_ui;
#[path = "lib/oauth/utils/zedCredentials.rs"]
mod stub_lib_oauth_utils_zedCredentials;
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
#[path = "sse/handlers/chat.rs"]
mod stub_sse_handlers_chat;
#[path = "sse/handlers/embeddings.rs"]
mod stub_sse_handlers_embeddings;
#[path = "sse/handlers/fetch.rs"]
mod stub_sse_handlers_fetch;
#[path = "sse/handlers/imageGeneration.rs"]
mod stub_sse_handlers_imageGeneration;
#[path = "sse/handlers/search.rs"]
mod stub_sse_handlers_search;
#[path = "sse/handlers/stt.rs"]
mod stub_sse_handlers_stt;
#[path = "sse/handlers/systemone.rs"]
mod stub_sse_handlers_systemone;
#[path = "sse/handlers/tts.rs"]
mod stub_sse_handlers_tts;
#[path = "sse/handlers/videoGeneration.rs"]
mod stub_sse_handlers_videoGeneration;
#[path = "sse/services/antigravityQuota.rs"]
mod stub_sse_services_antigravityQuota;
#[path = "sse/services/auth.rs"]
mod stub_sse_services_auth;
#[path = "sse/services/backgroundTokenRefresh.rs"]
mod stub_sse_services_backgroundTokenRefresh;
#[path = "sse/services/claudeQuotaRecovery.rs"]
mod stub_sse_services_claudeQuotaRecovery;
#[path = "sse/services/codexQuotaRecovery.rs"]
mod stub_sse_services_codexQuotaRecovery;
#[path = "sse/services/keyAccess.rs"]
mod stub_sse_services_keyAccess;
#[path = "sse/services/model.rs"]
mod stub_sse_services_model;
#[path = "sse/services/systemoneRouter.rs"]
mod stub_sse_services_systemoneRouter;
#[path = "sse/services/tokenRefresh.rs"]
mod stub_sse_services_tokenRefresh;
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

fn env_data_dir() -> PathBuf {
    if let Ok(dir) = std::env::var("DATA_DIR") {
        let dir = dir.trim();
        if !dir.is_empty() {
            // Expand a leading "~/" so DATA_DIR=~/.9road from .env works literally.
            if let Some(rest) = dir.strip_prefix("~/") {
                let home = std::env::var("HOME").unwrap_or_else(|_| ".".to_string());
                return PathBuf::from(home).join(rest);
            }
            return PathBuf::from(dir);
        }
    }
    // ponytail: default ~/.9road, deliberately NOT ~/.9router (Fase 0 isolation).
    // Upgrade path: Fase 1A reconciles with PLAN.md DB-compat location.
    let home = std::env::var("HOME").unwrap_or_else(|_| ".".to_string());
    PathBuf::from(home).join(".9road")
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
    let options = SqliteConnectOptions::new()
        .filename(config.data_dir.join("db").join("data.sqlite"))
        .create_if_missing(true);
    let db = SqlitePool::connect_with(options)
        .await
        .context("open sqlite database")?;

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
