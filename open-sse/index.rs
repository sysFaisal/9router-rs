//! Port dari 9router `open-sse/index.js` (78 baris).
//!
//! Barrel re-export permukaan publik `open-sse`: config, translator,
//! services, handlers, executors, utils. Urutan grup mengikuti asal.
//!
//! Perbedaan yang dipaksa port:
//! - `import "./utils/proxyFetch.js"` (patch global fetch) tidak punya
//!   padanan di Rust: modulnya terport sebagai
//!   `crate::open_sse_utils_proxy_fetch` (lihat [`init_proxy_fetch`]) dan
//!   tidak ada global fetch yang dipatch. Side-effect itu dinyatakan
//!   eksplisit di sini, bukan dihilangkan diam-diam.
//! - Konstanta JS object (`PROVIDERS`, `PROVIDER_MODELS`,
//!   `OAUTH_ENDPOINTS`, `CACHE_TTL`, `COOLDOWN_MS`, `BACKOFF_CONFIG`)
//!   menjadi fungsi/konstanta Rust dengan nama snake_case sesuai
//!   konvensi crate; nilai persis asal.
//! - `open-sse/config/appConstants.rs` existing hanya port parsial
//!   (konstanta antigravity). `OAUTH_ENDPOINTS` dan
//!   `CLAUDE_SYSTEM_PROMPT` dinyatakan di sini dari nilai asal
//!   `appConstants.js` (baris 190, 245) dengan seam di bawah:
//!   ponytail: koordinator hoist kedua nilai ini ke
//!   `open-sse/config/appConstants.rs` saat file itu terdaftar di crate
//!   root; asal JS keduanya hidup di sana, bukan di barrel.
//! - `config/providerModels.js` asal (helpers `getProviderModels`,
//!   `getDefaultModel`, …) belum terport sebagai modul tersendiri;
//!   `PROVIDER_MODELS` di sini adalah barrel `providers/index.rs`
//!   batch ini (`crate::open_sse_providers_index::provider_models()`),
//!   dan helpernya dinyatakan sebagai seam fail-closed di bawah.
//!   ponytail: port `config/providerModels.js` sebagai modulnya sendiri
//!   (helpers + `DOT_VERSION_PROVIDERS` + `findModel`), lalu barrel ini
//!   cukup re-export.
//! - Simbol services/handlers yang modul Rust-nya terport sebagian
//!   (`tokenRefresh.rs` hanya seam `parse_vertex_sa_json`, chatCore
//!   tanpa `isTokenExpiringSoon`, streamHandler tanpa
//!   `pipeWithDisconnect`/`createDisconnectAwareStream`) dinyatakan
//!   sebagai seam eksplisit per grup — bukan sukses palsu.

/// Side-effect `import "./utils/proxyFetch.js"` asal: di Rust tidak ada
/// global fetch untuk dipatch; modul proxy terport terpisah sebagai
/// `crate::open_sse_utils_proxy_fetch`. Fungsi ini hanya menandai
/// titik integrasi (pemanggil memanggil resolver proxy-fetch secara
/// eksplisit).
pub fn init_proxy_fetch() {
    // ponytail: seam — lihat header modul.
}

// ---------------------------------------------------------------------------
// Config
// ---------------------------------------------------------------------------

/// `PROVIDERS` asal (`config/providers.js`, dibangun `providers/index.js`).
pub use crate::open_sse_providers_index::providers as providers_map;

/// `PROVIDER_MODELS` asal (`config/providerModels.js` → `providers/index.js`).
pub use crate::open_sse_providers_index::provider_models as provider_models_map;

/// `PROVIDER_OAUTH` asal.
pub use crate::open_sse_providers_index::provider_oauth as provider_oauth_map;

/// `PROVIDER_MEDIA` asal.
pub use crate::open_sse_providers_index::provider_media as provider_media_map;

/// `CLAUDE_SYSTEM_PROMPT` asal (`config/appConstants.js:190`, verbatim).
pub const CLAUDE_SYSTEM_PROMPT: &str = "You are Claude Code, Anthropic's official CLI for Claude.";

/// Satu entri `OAUTH_ENDPOINTS.<provider>` asal (token/auth/deviceCode
/// bisa `undefined` di JS bila registry tak punya fieldnya).
#[derive(Debug, Clone, PartialEq)]
pub struct OAuthEndpoint {
    pub token: Option<String>,
    pub auth: Option<String>,
    pub device_code: Option<String>,
}

/// `OAUTH_ENDPOINTS` asal (`config/appConstants.js:245`).
/// `google`/`anthropic.auth` statis verbatim; sisanya dari
/// `PROVIDER_OAUTH` (`openai`←codex, `iflow`, `github.deviceCode`←
/// `deviceCodeUrl`, `anthropic.token`←claude.tokenUrl).
/// ponytail: lihat header — hoist ke `config/appConstants.rs`.
pub fn oauth_endpoints() -> std::collections::HashMap<&'static str, OAuthEndpoint> {
    let oauth = crate::open_sse_providers_index::provider_oauth();
    let field = |id: &str, key: &str| -> Option<String> {
        oauth
            .get(id)
            .and_then(|o| o.get(key))
            .and_then(|v| v.as_str())
            .map(|s| s.to_string())
    };
    let mut map = std::collections::HashMap::new();
    map.insert(
        "google",
        OAuthEndpoint {
            token: Some("https://oauth2.googleapis.com/token".to_string()),
            auth: Some("https://accounts.google.com/o/oauth2/auth".to_string()),
            device_code: None,
        },
    );
    map.insert(
        "openai",
        OAuthEndpoint {
            token: field("codex", "tokenUrl"),
            auth: field("codex", "authorizeUrl"),
            device_code: None,
        },
    );
    map.insert(
        "anthropic",
        OAuthEndpoint {
            token: field("claude", "tokenUrl"),
            auth: Some("https://api.anthropic.com/v1/oauth/authorize".to_string()),
            device_code: None,
        },
    );
    map.insert(
        "iflow",
        OAuthEndpoint {
            token: field("iflow", "tokenUrl"),
            auth: field("iflow", "authorizeUrl"),
            device_code: None,
        },
    );
    map.insert(
        "github",
        OAuthEndpoint {
            token: field("github", "tokenUrl"),
            auth: field("github", "authorizeUrl"),
            device_code: field("github", "deviceCodeUrl"),
        },
    );
    map
}

/// `CACHE_TTL` asal (`config/runtimeConfig.js`): detik.
pub const CACHE_TTL_USER_INFO_SECS: u32 = 300;
pub const CACHE_TTL_MODEL_ALIAS_SECS: u32 = 3600;

/// `DEFAULT_MAX_TOKENS` asal (`config/runtimeConfig.js`).
pub const DEFAULT_MAX_TOKENS: u32 = 64000;

/// `COOLDOWN_MS` asal (re-export runtimeConfig ← errorConfig).
pub use crate::open_sse_config_error_config::COOLDOWN_MS;

/// `BACKOFF_CONFIG` asal (re-export runtimeConfig ← errorConfig):
/// `[2000, 300000, 15]` — base, max, maxAttempts.
pub use crate::open_sse_config_error_config::BACKOFF_CONFIG;

// ---------------------------------------------------------------------------
// Config: providerModels helpers — seam (lihat header)
// ---------------------------------------------------------------------------

/// `getProviderModels(aliasOrId)` asal: `PROVIDER_MODELS[id] || []`.
/// ponytail SEAM: `findModel`/`DOT_VERSION_PROVIDERS` asal belum
/// terport; fungsi ini hanya melakukan lookup persis tanpa toleransi
/// dash/dot kiro. Koordinator port `config/providerModels.js` penuh.
pub fn get_provider_models(alias_or_id: &str) -> Vec<serde_json::Value> {
    match provider_models_map().get(alias_or_id) {
        Some(serde_json::Value::Array(items)) => items.clone(),
        _ => Vec::new(),
    }
}

/// `getDefaultModel(aliasOrId)` asal: `models?.[0]?.id || null`.
pub fn get_default_model(alias_or_id: &str) -> Option<String> {
    provider_models_map()
        .get(alias_or_id)
        .and_then(|v| v.as_array())
        .and_then(|items| items.first())
        .and_then(|m| m.get("id"))
        .and_then(|v| v.as_str())
        .filter(|s| !s.is_empty())
        .map(|s| s.to_string())
}

/// `isValidModel(aliasOrId, modelId, passthrough)` asal.
pub fn is_valid_model(
    alias_or_id: &str,
    model_id: &str,
    passthrough_providers: &std::collections::HashSet<String>,
) -> bool {
    if passthrough_providers.contains(alias_or_id) {
        return true;
    }
    get_provider_models(alias_or_id)
        .iter()
        .any(|m| m.get("id").and_then(|v| v.as_str()) == Some(model_id))
}

/// `findModelName(aliasOrId, modelId)` asal.
pub fn find_model_name(alias_or_id: &str, model_id: &str) -> String {
    for m in get_provider_models(alias_or_id) {
        if m.get("id").and_then(|v| v.as_str()) == Some(model_id) {
            if let Some(name) = m.get("name").and_then(|v| v.as_str()) {
                return name.to_string();
            }
        }
    }
    model_id.to_string()
}

/// `getModelTargetFormat(aliasOrId, modelId)` asal — seam parsial:
/// bentuk OpenCode/MuseSpark dan `modelTargetFormat` penuh belum
/// terport; di sini hanya cabang yang bisa dinyatakan tanpa fiktif:
/// tanpa entry model, format target tak diketahui (`None`), bukan
/// klaim format palsu.
pub fn get_model_target_format(alias_or_id: &str, model_id: &str) -> Option<String> {
    let _ = (alias_or_id, model_id);
    None
}

/// `PROVIDER_ID_TO_ALIAS` asal (`config/providerModels.js`): peta
/// id→alias dari registry. ponytail SEAM: dibangun dari
/// `crate::registry::all()` (`alias()` bila ada, selain itu id).
pub fn provider_id_to_alias() -> std::collections::HashMap<String, String> {
    let mut map = std::collections::HashMap::new();
    for entry in crate::registry::all() {
        map.insert(
            entry.id.to_string(),
            entry.alias().unwrap_or(entry.id).to_string(),
        );
    }
    map
}

/// `getModelsByProviderId(providerId)` asal: models untuk id (bukan
/// alias). ponytail SEAM: resolve id→alias→models tanpa
/// `findModel` toleransi kiro (lihat `get_provider_models`).
pub fn get_models_by_provider_id(provider_id: &str) -> Vec<serde_json::Value> {
    if let Some(models) = provider_models_map().get(provider_id) {
        if let serde_json::Value::Array(items) = models {
            return items.clone();
        }
    }
    let alias = provider_id_to_alias()
        .get(provider_id)
        .cloned()
        .unwrap_or_else(|| provider_id.to_string());
    get_provider_models(&alias)
}

// ---------------------------------------------------------------------------
// Translator
// ---------------------------------------------------------------------------

/// `FORMATS` asal (`translator/formats.js`).
pub use crate::open_sse_translator::FORMATS;

/// `register` asal.
pub use crate::open_sse_translator::register;
/// `translateRequest` asal.
pub use crate::open_sse_translator::translate_request;
/// `translateResponse` asal.
pub use crate::open_sse_translator::translate_response;
/// `needsTranslation` asal.
pub use crate::open_sse_translator::needs_translation;
/// `initState` asal.
pub use crate::open_sse_translator::init_state;
/// `initTranslators` asal.
pub use crate::open_sse_translator::init_translators;

// ---------------------------------------------------------------------------
// Services
// ---------------------------------------------------------------------------

/// `detectFormat` asal (`services/provider.js`).
pub use crate::open_sse_services_provider::detect_format;
/// `getTargetFormat` asal (`services/provider.js`).
pub use crate::open_sse_services_provider::get_target_format;

/// `parseModel` asal (`services/model.js`).
pub use crate::open_sse_services_model::parse_model;
/// `resolveModelAliasFromMap` asal.
pub use crate::open_sse_services_model::resolve_model_alias_from_map;
/// `getModelInfoCore` asal.
pub use crate::open_sse_services_model::get_model_info_core;

/// `checkFallbackError` asal (`services/accountFallback.js`).
pub use crate::open_sse_services_account_fallback::check_fallback_error;
/// `isAccountUnavailable` asal.
pub use crate::open_sse_services_account_fallback::is_account_unavailable;
/// `getUnavailableUntil` asal.
pub use crate::open_sse_services_account_fallback::get_unavailable_until;
/// `filterAvailableAccounts` asal.
pub use crate::open_sse_services_account_fallback::filter_available_accounts;

/// `TOKEN_EXPIRY_BUFFER_MS` asal (`services/tokenRefresh.js`):
/// didefinisikan di `oauthCredentialManager.rs` existing (replikasi
/// 1:1 nilai asal) dan di-re-export JS dari tokenRefresh.
pub use crate::open_sse_services_oauth_credential_manager::TOKEN_EXPIRY_BUFFER_MS;

/// Token-refresh per-provider asal (`services/tokenRefresh.js`:
/// `refreshAccessToken`, `refreshClaudeOAuthToken`, `refreshGoogleToken`,
/// `refreshCodexToken`, `refreshIflowToken`, `refreshGitHubToken`,
/// `refreshCopilotToken`, `getAccessToken`, `refreshTokenByProvider`):
/// ponytail SEAM — `open-sse/services/tokenRefresh.rs` existing hanya
/// port `parseVertexSaJson` + konstanta Google; sembilan fungsi itu
/// belum terport dan TIDAK dinyatakan di sini. Koordinator port
/// `services/tokenRefresh.js` penuh lalu re-export dari sana.
/// `refreshTokenByProvider` tersedia sebagai seam trait di
/// `oauthCredentialManager.rs` (`TokenRefresher`) sampai saat itu.

/// `CODEX_MAX_REFRESH_AGE_MS` asal: `PROVIDER_OAUTH.codex.maxRefreshAgeMs`.
pub use crate::open_sse_services_oauth_credential_manager::codex_max_refresh_age_ms;
/// `shouldRefreshCredentials` asal.
pub use crate::open_sse_services_oauth_credential_manager::should_refresh_credentials;
/// `refreshProviderCredentials` asal.
pub use crate::open_sse_services_oauth_credential_manager::refresh_provider_credentials;
/// `mergeRefreshedCredentials` asal.
pub use crate::open_sse_services_oauth_credential_manager::merge_refreshed_credentials;
/// `mergeProviderSpecificData` asal.
pub use crate::open_sse_services_oauth_credential_manager::merge_provider_specific_data;

// ---------------------------------------------------------------------------
// Handlers
// ---------------------------------------------------------------------------

/// `handleChatCore` asal (`handlers/chatCore.js`).
pub use crate::open_sse_handlers::chat_core::handle_chat_core;

/// `isTokenExpiringSoon` asal: ponytail SEAM — belum ada di
/// `handlers/chatCore.rs` existing; tidak dinyatakan (bukan sukses
/// palsu). Koordinator tambah bersama port chatCore penuh.

/// `createStreamController` asal (`utils/streamHandler.js`).
pub use crate::open_sse_utils_stream_handler::create_stream_controller;

/// `pipeWithDisconnect`, `createDisconnectAwareStream` asal:
/// ponytail SEAM — belum ada di `utils/streamHandler.rs` existing;
/// tidak dinyatakan di sini.

// ---------------------------------------------------------------------------
// Executors
// ---------------------------------------------------------------------------

/// `getExecutor` asal (`executors/index.js`).
pub use crate::open_sse_executors::get_executor;
/// `hasSpecializedExecutor` asal.
pub use crate::open_sse_executors::has_specialized_executor;

// ---------------------------------------------------------------------------
// Utils
// ---------------------------------------------------------------------------

/// `errorResponse` asal (`utils/error.js`).
pub use crate::open_sse_utils_error::error_response;
/// `formatProviderError` asal.
pub use crate::open_sse_utils_error::format_provider_error;

/// `createSSETransformStreamWithLogger` asal (`utils/stream.js`).
pub use crate::open_sse_utils_stream::create_sse_transform_stream_with_logger;
/// `createPassthroughStreamWithLogger` asal.
pub use crate::open_sse_utils_stream::create_passthrough_stream_with_logger;

pub fn module_name() -> &'static str {
    "open-sse/index.js"
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn barrel_surface_matches_js_groups() {
        // Config
        assert_eq!(CLAUDE_SYSTEM_PROMPT, "You are Claude Code, Anthropic's official CLI for Claude.");
        assert_eq!(CACHE_TTL_USER_INFO_SECS, 300);
        assert_eq!(CACHE_TTL_MODEL_ALIAS_SECS, 3600);
        assert_eq!(DEFAULT_MAX_TOKENS, 64000);
        assert_eq!(BACKOFF_CONFIG, [2000, 5 * 60 * 1000, 15]);

        let endpoints = oauth_endpoints();
        assert_eq!(
            endpoints["google"].token.as_deref(),
            Some("https://oauth2.googleapis.com/token")
        );
        assert_eq!(
            endpoints["anthropic"].auth.as_deref(),
            Some("https://api.anthropic.com/v1/oauth/authorize")
        );
        // openai/iflow/github dari PROVIDER_OAUTH registry.
        assert!(endpoints.contains_key("openai"));
        assert!(endpoints.contains_key("github"));

        // PROVIDERS dari registry batch ini tidak kosong.
        assert!(!providers_map().is_empty());
        assert!(!provider_models_map().is_empty());

        // providerModels helper seam (lookup persis).
        let some_alias = provider_id_to_alias()
            .values()
            .next()
            .cloned()
            .unwrap_or_default();
        let _ = get_models_by_provider_id(&some_alias);
        assert!(get_provider_models("definitely-not-a-provider").is_empty());
        assert_eq!(get_default_model("definitely-not-a-provider"), None);
        assert_eq!(find_model_name("x", "model-1"), "model-1");
        assert_eq!(get_model_target_format("x", "y"), None);

        // Translator registry re-export hidup.
        let _ = FORMATS::OPENAI;
        init_proxy_fetch();
    }
}
