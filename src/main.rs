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
#[path = "../open-sse/providers/thinkingLevels.rs"]
pub mod open_sse_providers_thinking_levels;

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
#[path = "../open-sse/index.rs"]
pub mod open_sse_index;
#[path = "../open-sse/lib/deepseek-pow-hash.rs"]
pub mod open_sse_lib_deepseek_pow_hash;
#[path = "../open-sse/lib/deepseek-pow.rs"]
pub mod open_sse_lib_deepseek_pow;
#[path = "../open-sse/lib/deepseek-pow-worker.rs"]
pub mod open_sse_lib_deepseek_pow_worker;
#[path = "../open-sse/patternSearch.rs"]
pub mod pattern_search_simple;
#[path = "../open-sse/providers/REGISTRY_TEMPLATE.rs"]
pub mod open_sse_providers_registry_template;
#[path = "../open-sse/providers/azureDeployment.rs"]
pub mod open_sse_providers_azure_deployment;
#[path = "../open-sse/providers/catalogOverride.rs"]
pub mod open_sse_providers_catalog_override;
#[path = "../open-sse/providers/customCapsOverride.rs"]
pub mod open_sse_providers_custom_caps_override;
#[path = "../open-sse/providers/index.rs"]
pub mod open_sse_providers_index;
#[path = "../open-sse/providers/schema.rs"]
pub mod open_sse_providers_schema;
#[path = "../open-sse/providers/models/schema.rs"]
pub mod open_sse_providers_models_schema;
#[path = "../open-sse/providers/models/namePatterns.rs"]
pub mod open_sse_providers_models_name_patterns;
#[path = "../open-sse/utils/claudeToolTypeSelfCheck.rs"]
pub mod open_sse_utils_claude_tool_type_self_check;
#[path = "store/settingsStore.rs"]
pub mod store_settings;
#[path = "store/themeStore.rs"]
pub mod store_theme;
#[path = "store/userStore.rs"]
pub mod store_user;
#[path = "../open-sse/handlers/embeddingProviders/_base.rs"]
pub mod open_sse_handlers_embedding_providers_base;
#[path = "../open-sse/handlers/embeddingProviders/gemini.rs"]
pub mod open_sse_handlers_embedding_providers_gemini;
#[path = "../open-sse/handlers/embeddingProviders/github.rs"]
pub mod open_sse_handlers_embedding_providers_github;
#[path = "../open-sse/handlers/embeddingProviders/index.rs"]
pub mod open_sse_handlers_embedding_providers_index;
#[path = "../open-sse/handlers/embeddingProviders/ollamaLocal.rs"]
pub mod open_sse_handlers_embedding_providers_ollama_local;
#[path = "../open-sse/handlers/embeddingProviders/openaiCompatNode.rs"]
pub mod open_sse_handlers_embedding_providers_openai_compat_node;
#[path = "../open-sse/handlers/embeddingProviders/openai.rs"]
pub mod open_sse_handlers_embedding_providers_openai;
#[path = "../open-sse/handlers/embeddingProviders/selfhostedEmbedding.rs"]
pub mod open_sse_handlers_embedding_providers_selfhosted_embedding;
#[path = "../open-sse/handlers/embeddingsCore.rs"]
pub mod open_sse_handlers_embeddings_core;
#[path = "../open-sse/handlers/sttCore.rs"]
pub mod open_sse_handlers_stt_core;
#[path = "../open-sse/handlers/codexStt.rs"]
pub mod open_sse_handlers_codex_stt;
#[path = "../open-sse/handlers/codexSttAudio.rs"]
pub mod open_sse_handlers_codex_stt_audio;
#[path = "../open-sse/handlers/geminiLiveStt.rs"]
pub mod open_sse_handlers_gemini_live_stt;
#[path = "../open-sse/handlers/imageProviders/_base.rs"]
pub mod open_sse_handlers_image_providers__base;
#[path = "../open-sse/handlers/imageProviders/antigravity.rs"]
pub mod open_sse_handlers_image_providers_antigravity;
#[path = "../open-sse/handlers/imageProviders/blackForestLabs.rs"]
pub mod open_sse_handlers_image_providers_black_forest_labs;
#[path = "../open-sse/handlers/imageProviders/chatgpt-web.rs"]
pub mod open_sse_handlers_image_providers_chatgpt_web;
#[path = "../open-sse/handlers/imageProviders/cloudflareAi.rs"]
pub mod open_sse_handlers_image_providers_cloudflare_ai;
#[path = "../open-sse/handlers/imageProviders/codex.rs"]
pub mod open_sse_handlers_image_providers_codex;
#[path = "../open-sse/handlers/imageProviders/comfyui.rs"]
pub mod open_sse_handlers_image_providers_comfyui;
#[path = "../open-sse/handlers/imageProviders/falAi.rs"]
pub mod open_sse_handlers_image_providers_fal_ai;
#[path = "../open-sse/handlers/imageProviders/gemini.rs"]
pub mod open_sse_handlers_image_providers_gemini;
#[path = "../open-sse/handlers/imageProviders/gemini-web.rs"]
pub mod open_sse_handlers_image_providers_gemini_web;
#[path = "../open-sse/handlers/imageProviders/grok-web.rs"]
pub mod open_sse_handlers_image_providers_grok_web;
#[path = "../open-sse/handlers/imageProviders/huggingface.rs"]
pub mod open_sse_handlers_image_providers_huggingface;
#[path = "../open-sse/handlers/imageProviders/index.rs"]
pub mod open_sse_handlers_image_providers_index;
#[path = "../open-sse/handlers/imageProviders/muse-web.rs"]
pub mod open_sse_handlers_image_providers_muse_web;
#[path = "../open-sse/handlers/imageProviders/nanobanana.rs"]
pub mod open_sse_handlers_image_providers_nanobanana;
#[path = "../open-sse/handlers/imageProviders/openai.rs"]
pub mod open_sse_handlers_image_providers_openai;
#[path = "../open-sse/handlers/imageProviders/runwayml.rs"]
pub mod open_sse_handlers_image_providers_runwayml;
#[path = "../open-sse/handlers/imageProviders/sdwebui.rs"]
pub mod open_sse_handlers_image_providers_sdwebui;
#[path = "../open-sse/handlers/imageProviders/stabilityAi.rs"]
pub mod open_sse_handlers_image_providers_stability_ai;
#[path = "../open-sse/handlers/imageProviders/uc-web.rs"]
pub mod open_sse_handlers_image_providers_uc_web;
#[path = "../open-sse/handlers/imageProviders/veoaifree-web.rs"]
pub mod open_sse_handlers_image_providers_veoaifree_web;
#[path = "../open-sse/handlers/imageGenerationCore.rs"]
pub mod open_sse_handlers_image_generation_core;
#[path = "../open-sse/handlers/videoCore.rs"]
pub mod open_sse_handlers_video_core;
#[path = "../open-sse/handlers/videoProviders/index.rs"]
pub mod open_sse_handlers_video_providers_index;
#[path = "../open-sse/handlers/videoProviders/openrouter.rs"]
pub mod open_sse_handlers_video_providers_openrouter;
#[path = "../open-sse/handlers/videoProviders/vertex.rs"]
pub mod open_sse_handlers_video_providers_vertex;
#[path = "../open-sse/handlers/responsesHandler.rs"]
pub mod open_sse_handlers_responses_handler;
#[path = "../open-sse/handlers/search/index.rs"]
pub mod open_sse_handlers_search_index;
#[path = "../open-sse/handlers/search/callers.rs"]
pub mod open_sse_handlers_search_callers;
#[path = "../open-sse/handlers/search/chatSearch.rs"]
pub mod open_sse_handlers_search_chat_search;
#[path = "../open-sse/handlers/search/normalizers.rs"]
pub mod open_sse_handlers_search_normalizers;
#[path = "../open-sse/handlers/fetch/index.rs"]
pub mod open_sse_handlers_fetch_index;
#[path = "../open-sse/handlers/systemoneCore.rs"]
pub mod open_sse_handlers_systemone_core;
#[path = "../open-sse/handlers/ttsCore.rs"]
pub mod open_sse_handlers_tts_core;
#[path = "../open-sse/handlers/ttsProviders/_base.rs"]
pub mod open_sse_handlers_tts_providers_base;
#[path = "../open-sse/handlers/ttsProviders/edgeTts.rs"]
pub mod open_sse_handlers_tts_providers_edge_tts;
#[path = "../open-sse/handlers/ttsProviders/elevenlabs.rs"]
pub mod open_sse_handlers_tts_providers_elevenlabs;
#[path = "../open-sse/handlers/ttsProviders/gemini.rs"]
pub mod open_sse_handlers_tts_providers_gemini;
#[path = "../open-sse/handlers/ttsProviders/genericFormats.rs"]
pub mod open_sse_handlers_tts_providers_generic_formats;
#[path = "../open-sse/handlers/ttsProviders/googleTts.rs"]
pub mod open_sse_handlers_tts_providers_google_tts;
#[path = "../open-sse/handlers/ttsProviders/index.rs"]
pub mod open_sse_handlers_tts_providers_index;
#[path = "../open-sse/handlers/ttsProviders/localDevice.rs"]
pub mod open_sse_handlers_tts_providers_local_device;
#[path = "../open-sse/handlers/ttsProviders/minimax.rs"]
pub mod open_sse_handlers_tts_providers_minimax;
#[path = "../open-sse/handlers/ttsProviders/ollamaLocal.rs"]
pub mod open_sse_handlers_tts_providers_ollama_local;
#[path = "../open-sse/handlers/ttsProviders/openai.rs"]
pub mod open_sse_handlers_tts_providers_openai;
#[path = "../open-sse/handlers/ttsProviders/openrouter.rs"]
pub mod open_sse_handlers_tts_providers_openrouter;
#[path = "../open-sse/handlers/ttsProviders/selfhostedTts.rs"]
pub mod open_sse_handlers_tts_providers_selfhosted_tts;
#[path = "../open-sse/handlers/ttsProviders/xai.rs"]
pub mod open_sse_handlers_tts_providers_xai;
#[path = "../open-sse/handlers/ttsProviders/xiaomi-mimo.rs"]
pub mod open_sse_handlers_tts_providers_xiaomi_mimo;
#[path = "../open-sse/services/accountFallback.rs"]
pub mod open_sse_services_account_fallback;
#[path = "../open-sse/services/browserPool.rs"]
pub mod open_sse_services_browser_pool;
#[path = "../open-sse/services/browserProfileCache.rs"]
pub mod open_sse_services_browser_profile_cache;
#[path = "../open-sse/services/capacityAdapter.rs"]
pub mod open_sse_services_capacity_adapter;
#[path = "../open-sse/services/claudeTlsClient.rs"]
pub mod open_sse_services_claude_tls_client;
#[path = "../open-sse/services/combo.rs"]
pub mod open_sse_services_combo;
#[path = "../open-sse/services/compact.rs"]
pub mod open_sse_services_compact;
#[path = "../open-sse/services/emptyFailover.rs"]
pub mod open_sse_services_empty_failover;
#[path = "../open-sse/services/lazyRuntime.rs"]
pub mod open_sse_services_lazy_runtime;
#[path = "../open-sse/services/minimaxCodeLease.rs"]
pub mod open_sse_services_minimax_code_lease;
#[path = "../open-sse/services/minimaxCodeUsage.rs"]
pub mod open_sse_services_minimax_code_usage;
#[path = "../open-sse/services/model.rs"]
pub mod open_sse_services_model;
#[path = "../open-sse/services/oauthCredentialManager.rs"]
pub mod open_sse_services_oauth_credential_manager;
#[path = "../open-sse/services/obscura.rs"]
pub mod open_sse_services_obscura;
#[path = "../open-sse/services/projectId.rs"]
pub mod open_sse_services_project_id;
#[path = "../open-sse/services/provider.rs"]
pub mod open_sse_services_provider;
#[path = "../open-sse/services/systemoneRouter.rs"]
pub mod open_sse_services_systemone_router;
#[path = "../open-sse/services/virtualDisplay.rs"]
pub mod open_sse_services_virtual_display;
#[path = "../open-sse/services/webIdentity.rs"]
pub mod open_sse_services_web_identity;
#[path = "../open-sse/services/webLogin.rs"]
pub mod open_sse_services_web_login;
#[path = "../open-sse/services/webLoginConfig.rs"]
pub mod open_sse_services_web_login_config;
#[path = "../open-sse/services/clinepassModels.rs"]
pub mod open_sse_services_clinepass_models;
#[path = "../open-sse/services/commandcodeModels.rs"]
pub mod open_sse_services_commandcode_models;
#[path = "../open-sse/services/copilotModels.rs"]
pub mod open_sse_services_copilot_models;
#[path = "../open-sse/services/cursorModels.rs"]
pub mod open_sse_services_cursor_models;
#[path = "../open-sse/services/desearch.rs"]
pub mod open_sse_services_desearch;
#[path = "../open-sse/services/grokCliModels.rs"]
pub mod open_sse_services_grok_cli_models;
#[path = "../open-sse/services/kiroModels.rs"]
pub mod open_sse_services_kiro_models;
#[path = "../open-sse/services/minimaxModels.rs"]
pub mod open_sse_services_minimax_models;
#[path = "../open-sse/services/nous.rs"]
pub mod open_sse_services_nous;
#[path = "../open-sse/services/qoderModels.rs"]
pub mod open_sse_services_qoder_models;
#[path = "../open-sse/services/tokenRefresh/providers.rs"]
pub mod open_sse_services_token_refresh_providers;
#[path = "../open-sse/services/usage/antigravity-weekly.rs"]
pub mod open_sse_services_usage_antigravity_weekly;
#[path = "../open-sse/services/usage/claude.rs"]
pub mod open_sse_services_usage_claude;
#[path = "../open-sse/services/usage/clinepass.rs"]
pub mod open_sse_services_usage_clinepass;
#[path = "../open-sse/services/usage/codebuddy-cn.rs"]
pub mod open_sse_services_usage_codebuddy_cn;
#[path = "../open-sse/services/usage/codex.rs"]
pub mod open_sse_services_usage_codex;
#[path = "../open-sse/services/usage/commandcode.rs"]
pub mod open_sse_services_usage_commandcode;
#[path = "../open-sse/services/usage/cursor.rs"]
pub mod open_sse_services_usage_cursor;
#[path = "../open-sse/services/usage/deeprelay.rs"]
pub mod open_sse_services_usage_deeprelay;
#[path = "../open-sse/services/usage/deepseek.rs"]
pub mod open_sse_services_usage_deepseek;
#[path = "../open-sse/services/usage/github.rs"]
pub mod open_sse_services_usage_github;
#[path = "../open-sse/services/usage/glm.rs"]
pub mod open_sse_services_usage_glm;
#[path = "../open-sse/services/usage/google-ai-plan.rs"]
pub mod open_sse_services_usage_google_ai_plan;
#[path = "../open-sse/services/usage/google.rs"]
pub mod open_sse_services_usage_google;
#[path = "../open-sse/services/usage/grok-cli.rs"]
pub mod open_sse_services_usage_grok_cli;
#[path = "../open-sse/services/usage/grokCliQuotaFrame.rs"]
pub mod open_sse_services_usage_grok_cli_quota_frame;
#[path = "../open-sse/services/usage/groq.rs"]
pub mod open_sse_services_usage_groq;
#[path = "../open-sse/services/usage/kimi.rs"]
pub mod open_sse_services_usage_kimi;
#[path = "../open-sse/services/usage/kiro.rs"]
pub mod open_sse_services_usage_kiro;
#[path = "../open-sse/services/usage/minimax.rs"]
pub mod open_sse_services_usage_minimax;
#[path = "../open-sse/services/usage/misc.rs"]
pub mod open_sse_services_usage_misc;
#[path = "../open-sse/services/usage/opencode-go.rs"]
pub mod open_sse_services_usage_opencode_go;
#[path = "../open-sse/services/usage/opencode-zen.rs"]
pub mod open_sse_services_usage_opencode_zen;
#[path = "../open-sse/services/usage/opendesign.rs"]
pub mod open_sse_services_usage_opendesign;
#[path = "../open-sse/services/usage/shared.rs"]
pub mod open_sse_services_usage_shared;
#[path = "../open-sse/services/usage/synthetic.rs"]
pub mod open_sse_services_usage_synthetic;
#[path = "../open-sse/services/usage/xiaomi-mimo.rs"]
pub mod open_sse_services_usage_xiaomi_mimo;
#[path = "../open-sse/services/usage/zed.rs"]
pub mod open_sse_services_usage_zed;
#[path = "../open-sse/services/usage.rs"]
pub mod open_sse_services_usage;
#[path = "../open-sse/utils/bypassHandler.rs"]
pub mod open_sse_utils_bypass_handler;
#[path = "../open-sse/utils/claudeCliVersion.rs"]
pub mod open_sse_utils_claude_cli_version;
#[path = "../open-sse/utils/claudeCloaking.rs"]
pub mod open_sse_utils_claude_cloaking;
#[path = "../open-sse/utils/claudeSignature.rs"]
pub mod open_sse_utils_claude_signature;
#[path = "../open-sse/utils/codexToolSchema.rs"]
pub mod open_sse_utils_codex_tool_schema;
#[path = "../open-sse/utils/cursorChecksum.rs"]
pub mod open_sse_utils_cursor_checksum;
#[path = "../open-sse/utils/http2Client.rs"]
pub mod open_sse_utils_http2_client;
#[path = "../open-sse/utils/cursorProtobuf.rs"]
pub mod open_sse_utils_cursor_protobuf;
#[path = "../open-sse/utils/cursorSession.rs"]
pub mod open_sse_utils_cursor_session;
#[path = "../open-sse/utils/debugLog.rs"]
pub mod open_sse_utils_debug_log;
#[path = "../open-sse/utils/error.rs"]
pub mod open_sse_utils_error;
#[path = "../open-sse/utils/geminiCookies.rs"]
pub mod open_sse_utils_gemini_cookies;
#[path = "../open-sse/utils/kiroCreateResponse.rs"]
pub mod open_sse_utils_kiro_create_response;
#[path = "../open-sse/utils/modelMarkers.rs"]
pub mod open_sse_utils_model_markers;
#[path = "../open-sse/utils/ollamaTransform.rs"]
pub mod open_sse_utils_ollama_transform;
#[path = "../open-sse/utils/requestLogger.rs"]
pub mod open_sse_utils_request_logger;
#[path = "../open-sse/utils/responsesJsonIdleTimeout.rs"]
pub mod open_sse_utils_responses_json_idle_timeout;
#[path = "../open-sse/utils/responsesStreamHelpers.rs"]
pub mod open_sse_utils_responses_stream_helpers;
#[path = "../open-sse/utils/stream.rs"]
pub mod open_sse_utils_stream;
#[path = "../open-sse/utils/streamHandler.rs"]
pub mod open_sse_utils_stream_handler;
#[path = "../open-sse/utils/toolDeduper.rs"]
pub mod open_sse_utils_tool_deduper;
#[path = "../open-sse/utils/upstreamHeaders.rs"]
pub mod open_sse_utils_upstream_headers;
#[path = "../open-sse/utils/usageTracking.rs"]
pub mod open_sse_utils_usage_tracking;
#[path = "../open-sse/utils/writableDataDir.rs"]
pub mod open_sse_utils_writable_data_dir;
#[path = "../open-sse/utils/dpop.rs"]
pub mod open_sse_utils_dpop;
#[path = "../open-sse/utils/opencodeFingerprint.rs"]
pub mod open_sse_utils_opencode_fingerprint;
#[path = "../open-sse/utils/sse.rs"]
pub mod open_sse_utils_sse;
#[path = "../open-sse/utils/sseConstants.rs"]
pub mod open_sse_utils_sse_constants;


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
pub mod i18n_runtime_provider;
#[path = "i18n/config.rs"]
pub mod i18n_config;
#[path = "i18n/preference.rs"]
pub mod i18n_preference;
#[path = "i18n/runtime.rs"]
pub mod i18n_runtime;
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
/// (env DATA_DIR else default `~/.9road` sesuai kontrak PLAN.md, dengan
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

// Pemicu graceful shutdown dari handler POST /api/version/shutdown:
// main memasang oneshot receiver di sini; handler mengirim () lewat
// trigger_graceful_shutdown(). One-time per proses (Take saat dipasang).
static SHUTDOWN_TX: std::sync::OnceLock<
    std::sync::Mutex<Option<tokio::sync::oneshot::Sender<()>>>,
> = std::sync::OnceLock::new();

pub(crate) fn trigger_graceful_shutdown() {
    let cell = SHUTDOWN_TX.get_or_init(|| std::sync::Mutex::new(None));
    if let Ok(mut guard) = cell.lock() {
        if let Some(tx) = guard.take() {
            let _ = tx.send(());
        }
    }
}

async fn shutdown_signal() {
    let (tx, rx) = tokio::sync::oneshot::channel::<()>();
    let cell = SHUTDOWN_TX.get_or_init(|| std::sync::Mutex::new(None));
    if let Ok(mut guard) = cell.lock() {
        *guard = Some(tx);
    }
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
        _ = rx => {},
    }
    info!("shutdown signal received, exiting gracefully");
}

/// Helper MITM port 443: dipanggil parent via `sudo <exe> __mitm-server`
/// bila proses dashboard bukan root dan bind :443 gagal izin. Hanya
/// menjalankan transport MITM lalu keluar dengan error apa adanya;
/// tidak membuka dashboard/API dan tidak menerima secret lewat argv/env.
async fn run_mitm_server_helper() -> anyhow::Result<()> {
    crate::stub_mitm_server::run_server()
        .await
        .map_err(|e| anyhow::anyhow!(e))
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    if std::env::args().nth(1).as_deref() == Some("__mitm-server") {
        return run_mitm_server_helper().await;
    }
    if std::env::args().nth(1).as_deref() == Some("__updater") {
        crate::stub_lib_updater_updater::run_updater().await;
        return Ok(());
    }
    // Console Log capture: output tracing diteruskan ke buffer
    // /api/translator/console-logs/stream agar halaman Console Log live,
    // setara tambalan console.* asal. Writer ad-hoc per panggilan agar
    // tidak perlu tipe global baru; format tetap default fmt ke stderr.
    struct ConsoleCaptureWriter;
    impl std::io::Write for ConsoleCaptureWriter {
        fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
            let _ = std::io::stderr().write_all(buf);
            if let Ok(s) = std::str::from_utf8(buf) {
                for line in s.split_inclusive('\n') {
                    crate::stub_lib_consoleLogBuffer::capture_line(line);
                }
            }
            Ok(buf.len())
        }
        fn flush(&mut self) -> std::io::Result<()> {
            std::io::stderr().flush()
        }
    }
    impl<'w> tracing_subscriber::fmt::MakeWriter<'w> for ConsoleCaptureWriter {
        type Writer = ConsoleCaptureWriter;
        fn make_writer(&'w self) -> Self::Writer {
            ConsoleCaptureWriter
        }
    }
    // ponytail: tracing fmt menulis per-event sebagai satu buffer utuh;
    // event tanpa newline tetap tertangkap karena split_inclusive('\n')
    // mengembalikan sisa buffer sebagai satu item terakhir. Writer capture
    // juga meneruskan buffer mentah ke stderr agar log file/systemd tidak
    // kosong (feature registry tracing-subscriber tidak aktif di Cargo.toml).
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| "info".into()),
        )
        .with_writer(ConsoleCaptureWriter)
        .init();
    crate::stub_lib_consoleLogBuffer::init_console_log_capture();
    // Seam Xiaomi login: tukar passToken dengan service-session cookie via
    // `get_mimo_account_cookie` asli (hook async; pemanggil meng-await).
    // Token/cookie tidak pernah di-log; kegagalan -> None (fail-closed).
    crate::stub_lib_mimoLoginSession::set_service_exchange_hook(|region, pass_token, user_id, c_user_id, proxy_url| {
        Box::pin(async move {
            let mut psd = serde_json::Map::new();
            psd.insert("mimoPassToken".to_string(), serde_json::Value::String(pass_token));
            if !region.is_empty() {
                psd.insert("region".to_string(), serde_json::Value::String(region));
            }
            if let Some(v) = user_id {
                if !v.is_empty() {
                    psd.insert("mimoUserId".to_string(), serde_json::Value::String(v));
                }
            }
            if let Some(v) = c_user_id {
                if !v.is_empty() {
                    psd.insert("mimoCUserId".to_string(), serde_json::Value::String(v));
                }
            }
            let psd = serde_json::Value::Object(psd);
            let proxy_options = match &proxy_url {
                Some(u) if !u.trim().is_empty() => {
                    let mut obj = serde_json::Map::new();
                    obj.insert("enabled".to_string(), serde_json::Value::Bool(true));
                    obj.insert("url".to_string(), serde_json::Value::String(u.clone()));
                    crate::open_sse_utils_proxy_fetch::ProxyOptions::from_json(Some(
                        &serde_json::Value::Object(obj),
                    ))
                }
                _ => crate::open_sse_utils_proxy_fetch::ProxyOptions::default(),
            };
            crate::open_sse_executors::mimo_account::get_mimo_account_cookie(
                Some(&psd),
                Some(&proxy_options),
            )
            .await
        })
    });
    // instrumentation.js register(): init console capture -> install
    // catalog source -> start model catalog sync (idempoten internal).
    crate::stub_instrumentation::register();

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
    crate::stub_lib_tunnel_shared_state::set_settings_db_pool(db.clone());
    open_sse_services_thought_signature_store::set_db_pool(db.clone());
    // Batch 5: isi seam pool customCapsOverride + hook dashboardGuard.
    open_sse_providers_custom_caps_override::set_custom_caps_db_pool(db.clone());
    proxy::init_dashboard_guard(db.clone());
    // Quota auto-ping scheduler (configureQuotaAutoPing asal): mulai hanya
    // bila ada opt-in tersimpan; perubahan settings mengonfigurasi ulang.
    match crate::db::repos::settingsRepo::get_settings(&db).await {
        Ok(saved_settings) => {
            crate::stub_shared_services_quotaAutoPing::configure_quota_auto_ping(&db, &saved_settings);
        }
        Err(e) => {
            tracing::warn!("[AutoPing] initial configure failed: {e}");
        }
    }
    // bootstrap.js asal: initializeApp sekali (signal handler segera,
    // heavy startup ditunda 3s — lihat initializeApp.rs).
    crate::stub_shared_services_bootstrap::bootstrap(&db);

    let state = AppState {
        db,
        config: config.clone(),
    };
    let app = proxy::router(state);
    let addr = SocketAddr::from(([0, 0, 0, 0], config.port));
    let listener = TcpListener::bind(addr).await.context("bind listener")?;
    info!("9road listening on http://{}", addr);
    axum::serve(
        listener,
        app.into_make_service_with_connect_info::<SocketAddr>(),
    )
    .with_graceful_shutdown(shutdown_signal())
    .await?;
    Ok(())
}
