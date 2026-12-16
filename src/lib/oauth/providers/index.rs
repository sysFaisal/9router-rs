//! port dari 9router src/lib/oauth/providers/index.js
//!
//! Registry provider OAuth: PROVIDERS (id → modul provider), getProvider
//! (alias kimi-coding → kimi; opencode-go/opencode-zen → opencode-console;
//! opendesign-go → opendesign), generateAuthData, exchangeTokens,
//! requestDeviceCode, pollForToken, backfillCodexEmails (logika patch murni;
//! I/O DB milik handler — `backfill_codex_patch` di bawah).
//!
//! Bentuk hasil poll meniru JS persis: {success:true,tokens} |
//! {success:false,error,errorDescription,pending?,fatal?} |
//! {success:false,error:"exchange_failed",fatal:true} bila postExchange gagal.

#![allow(non_snake_case)]

use ::anyhow::{anyhow, Result};
use std::sync::atomic::{AtomicBool, Ordering};

use serde_json::Value;

use crate::oauth::constants::oauth::OAuthConfig;
use crate::oauth::providerHelpers::{extract_codex_account_info, fetch_kiro_profile_arn};
use crate::oauth::utils::pkce::generate_pkce;

// Re-export helper (JS: export { extractCodexAccountInfo, fetchKiroProfileArn }).
pub use crate::oauth::providerHelpers::{extract_codex_account_info as extract_codex_account_info_re, fetch_kiro_profile_arn as fetch_kiro_profile_arn_re};

/// Id kanonis provider (setelah alias).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProviderId {
    Claude,
    Codex,
    Chatgpt,
    Xai,
    GrokCli,
    Muse,
    GeminiCli,
    Antigravity,
    GoogleAiPlan,
    Iflow,
    Qoder,
    QoderCn,
    Github,
    Kiro,
    Cursor,
    Kimi,
    Kilocode,
    Cline,
    Clinepass,
    Gitlab,
    CodebuddyCn,
    CodebuddyIntl,
    Kimchi,
    Trae,
    Windsurf,
    Zed,
    Glm,
    MinimaxCode,
    MinimaxCodeGlobal,
    Nous,
    OpencodeConsole,
    Opendesign,
}

impl ProviderId {
    /// Nama kanonis (kunci PROVIDERS asal selain alias billing).
    pub fn canonical_name(self) -> &'static str {
        match self {
            ProviderId::Claude => "claude",
            ProviderId::Codex => "codex",
            ProviderId::Chatgpt => "chatgpt",
            ProviderId::Xai => "xai",
            ProviderId::GrokCli => "grok-cli",
            ProviderId::Muse => "muse",
            ProviderId::GeminiCli => "gemini-cli",
            ProviderId::Antigravity => "antigravity",
            ProviderId::GoogleAiPlan => "google-ai-plan",
            ProviderId::Iflow => "iflow",
            ProviderId::Qoder => "qoder",
            ProviderId::QoderCn => "qoder-cn",
            ProviderId::Github => "github",
            ProviderId::Kiro => "kiro",
            ProviderId::Cursor => "cursor",
            ProviderId::Kimi => "kimi",
            ProviderId::Kilocode => "kilocode",
            ProviderId::Cline => "cline",
            ProviderId::Clinepass => "clinepass",
            ProviderId::Gitlab => "gitlab",
            ProviderId::CodebuddyCn => "codebuddy-cn",
            ProviderId::CodebuddyIntl => "codebuddy-intl",
            ProviderId::Kimchi => "kimchi",
            ProviderId::Trae => "trae",
            ProviderId::Windsurf => "windsurf",
            ProviderId::Zed => "zed",
            ProviderId::Glm => "glm",
            ProviderId::MinimaxCode => "minimax-code",
            ProviderId::MinimaxCodeGlobal => "minimax-code-global",
            ProviderId::Nous => "nous",
            ProviderId::OpencodeConsole => "opencode-console",
            ProviderId::Opendesign => "opendesign",
        }
    }

    /// flowType provider asal.
    pub fn flow_type(self) -> &'static str {
        match self {
            ProviderId::Claude
            | ProviderId::Codex
            | ProviderId::Chatgpt
            | ProviderId::Xai
            | ProviderId::Gitlab
            | ProviderId::GoogleAiPlan => "authorization_code_pkce",
            ProviderId::GeminiCli
            | ProviderId::Antigravity
            | ProviderId::Iflow
            | ProviderId::Cline
            | ProviderId::Clinepass
            | ProviderId::Trae
            | ProviderId::Windsurf
            | ProviderId::Zed => "authorization_code",
            ProviderId::Cursor => "import_token",
            ProviderId::Kimchi => "browser_token",
            ProviderId::GrokCli
            | ProviderId::Muse
            | ProviderId::Qoder
            | ProviderId::QoderCn
            | ProviderId::Github
            | ProviderId::Kiro
            | ProviderId::Kimi
            | ProviderId::Kilocode
            | ProviderId::CodebuddyCn
            | ProviderId::CodebuddyIntl
            | ProviderId::Glm
            | ProviderId::MinimaxCode
            | ProviderId::MinimaxCodeGlobal
            | ProviderId::Nous
            | ProviderId::OpencodeConsole
            | ProviderId::Opendesign => "device_code",
        }
    }

    /// fixedPort provider asal (None bila JS undefined).
    pub fn fixed_port(self) -> Option<u16> {
        match self {
            ProviderId::Codex => Some(1455),
            ProviderId::Xai => Some(56121),
            ProviderId::Chatgpt => Some(1456),
            _ => None,
        }
    }

    /// callbackPath provider asal (default registry "/callback").
    pub fn callback_path(self) -> &'static str {
        match self {
            ProviderId::Codex | ProviderId::Chatgpt => "/auth/callback",
            ProviderId::Windsurf => "/windsurf-auth-callback",
            ProviderId::Zed => "/",
            _ => "/callback",
        }
    }
}

/// getProviderNames() — urutan Object.keys(PROVIDERS) asal (termasuk alias).
pub fn provider_names() -> Vec<&'static str> {
    vec![
        "claude", "codex", "chatgpt", "xai", "grok-cli", "muse", "gemini-cli",
        "antigravity", "google-ai-plan", "iflow", "qoder", "qoder-cn", "github",
        "kiro", "cursor", "kimi", "kilocode", "cline", "clinepass", "gitlab",
        "codebuddy-cn", "codebuddy-intl", "kimchi", "trae", "windsurf", "zed",
        "glm", "minimax-code", "minimax-code-global", "nous", "opencode-go",
        "opencode-zen", "opendesign-go",
    ]
}

/// getProvider(name) — resolve alias; unknown → Err `Unknown provider: {name}`.
pub fn get_provider(name: &str) -> Result<ProviderId> {
    let id = match name {
        "claude" => ProviderId::Claude,
        "codex" => ProviderId::Codex,
        "chatgpt" => ProviderId::Chatgpt,
        "xai" => ProviderId::Xai,
        "grok-cli" => ProviderId::GrokCli,
        "muse" => ProviderId::Muse,
        "gemini-cli" => ProviderId::GeminiCli,
        "antigravity" => ProviderId::Antigravity,
        "google-ai-plan" => ProviderId::GoogleAiPlan,
        "iflow" => ProviderId::Iflow,
        "qoder" => ProviderId::Qoder,
        "qoder-cn" => ProviderId::QoderCn,
        "github" => ProviderId::Github,
        "kiro" => ProviderId::Kiro,
        "cursor" => ProviderId::Cursor,
        "kimi" | "kimi-coding" => ProviderId::Kimi,
        "kilocode" => ProviderId::Kilocode,
        "cline" => ProviderId::Cline,
        "clinepass" => ProviderId::Clinepass,
        "gitlab" => ProviderId::Gitlab,
        "codebuddy-cn" => ProviderId::CodebuddyCn,
        "codebuddy-intl" => ProviderId::CodebuddyIntl,
        "kimchi" => ProviderId::Kimchi,
        "trae" => ProviderId::Trae,
        "windsurf" => ProviderId::Windsurf,
        "zed" => ProviderId::Zed,
        "glm" => ProviderId::Glm,
        "minimax-code" => ProviderId::MinimaxCode,
        "minimax-code-global" => ProviderId::MinimaxCodeGlobal,
        "nous" => ProviderId::Nous,
        "opencode-go" | "opencode-zen" => ProviderId::OpencodeConsole,
        "opendesign-go" => ProviderId::Opendesign,
        _ => anyhow::bail!("Unknown provider: {}", name),
    };
    Ok(id)
}

fn meta_str(meta: &Value, key: &str) -> String {
    meta.get(key).and_then(|v| v.as_str()).unwrap_or("").to_string()
}

/// Hasil generateAuthData (bentuk return JS asal).
#[derive(Debug, Clone)]
pub struct AuthData {
    pub auth_url: Option<String>,
    pub state: String,
    pub code_verifier: String,
    pub code_challenge: String,
    pub redirect_uri: String,
    pub flow_type: &'static str,
    pub fixed_port: Option<u16>,
    pub callback_path: String,
    pub system_id: Option<String>,
    pub nonce: Option<String>,
}

/// generateAuthData(providerName, redirectUri, meta)
pub async fn generate_auth_data(provider_name: &str, redirect_uri: &str, meta: &Value) -> Result<AuthData> {
    let id = get_provider(provider_name)?;
    let flow_type = id.flow_type();
    let pkce_bytes = if id == ProviderId::Xai { 96 } else { 32 };
    let pkce = generate_pkce(pkce_bytes);

    // prepareConfig per provider (xai discovery, trae guidance, chatgpt nonce,
    // zed RSA). State/verifier override mengikuti JS.
    let mut state = pkce.state.clone();
    let mut code_verifier = pkce.code_verifier.clone();
    let mut system_id: Option<String> = None;
    let mut nonce_out: Option<String> = None;

    // Tempatkan hasil prepare yang dipakai buildAuthUrl.
    let mut chatgpt_prepared: Option<crate::oauth::providers::chatgpt::ChatgptPrepared> = None;
    let mut trae_prepared: Option<crate::oauth::providers::trae::TraePrepared> = None;
    let mut xai_cfg: Option<crate::oauth::constants::xai::XaiConfig> = None;

    match id {
        ProviderId::Xai => {
            xai_cfg = Some(crate::oauth::providers::xai::prepare_config().await?);
        }
        ProviderId::Trae => {
            let cfg = crate::oauth::providers::trae::config();
            let prep = crate::oauth::providers::trae::prepare_config(&cfg).await?;
            // Trae memakai loginTraceID sebagai matcher callback.
            state = prep.login_trace_id.clone();
            trae_prepared = Some(prep);
        }
        ProviderId::Chatgpt => {
            let prep = crate::oauth::providers::chatgpt::prepare_config(&meta_str(meta, "clientId"));
            nonce_out = Some(prep.nonce.clone());
            chatgpt_prepared = Some(prep);
        }
        ProviderId::Zed => {
            // prepareConfig zed: RSA-2048 keygen via createZedNativeAuthData.
            let port = meta.get("nativeAppPort").and_then(|v| v.as_i64()).and_then(|p| u16::try_from(p).ok());
            let prepared = crate::oauth::providers::zed::prepare_config(port).await?;
            if let Some(sid) = prepared.get("systemId").and_then(|v| v.as_str()) {
                system_id = Some(sid.to_string());
            }
            if let Some(v) = prepared.get("privateKeyVerifier").and_then(|v| v.as_str()) {
                code_verifier = v.to_string();
            }
        }
        _ => {}
    }

    let auth_url: Option<String> = if flow_type == "device_code" {
        None
    } else if flow_type == "authorization_code_pkce" {
        Some(match id {
            ProviderId::Claude => crate::oauth::providers::claude::build_auth_url(
                &crate::oauth::providers::claude::config(), redirect_uri, &state, &pkce.code_challenge),
            ProviderId::Codex => crate::oauth::providers::codex::build_auth_url(
                &crate::oauth::providers::codex::config(), redirect_uri, &state, &pkce.code_challenge),
            ProviderId::Chatgpt => crate::oauth::providers::chatgpt::build_auth_url(
                chatgpt_prepared.as_ref().unwrap(), redirect_uri, &state, &pkce.code_challenge),
            ProviderId::Xai => {
                let cfg = xai_cfg.as_ref().unwrap();
                crate::oauth::providers::xai::build_auth_url(&cfg.authorizeUrl, redirect_uri, &state, &pkce.code_challenge)
            }
            ProviderId::Gitlab => crate::oauth::providers::gitlab::build_auth_url(
                &crate::oauth::providers::gitlab::config(), redirect_uri, &state, &pkce.code_challenge, meta),
            ProviderId::GoogleAiPlan => crate::oauth::providers::google_ai_plan::build_auth_url(
                &crate::oauth::providers::google_ai_plan::config(), redirect_uri, &state, &pkce.code_challenge, meta),
            _ => anyhow::bail!("Provider {} ({}) has no PKCE buildAuthUrl", provider_name, flow_type),
        })
    } else {
        // authorization_code / browser_token / import_token
        Some(match id {
            ProviderId::GeminiCli => crate::oauth::providers::gemini_cli::build_auth_url(
                &crate::oauth::providers::gemini_cli::config(), redirect_uri, &state),
            ProviderId::Antigravity => crate::oauth::providers::antigravity::build_auth_url(
                &crate::oauth::providers::antigravity::config(), redirect_uri, &state),
            ProviderId::Iflow => crate::oauth::providers::iflow::build_auth_url(
                &crate::oauth::providers::iflow::config(), redirect_uri, &state),
            ProviderId::Cline => crate::oauth::providers::cline::build_auth_url(
                &crate::oauth::providers::cline::config(), redirect_uri),
            ProviderId::Clinepass => crate::oauth::providers::clinepass::build_auth_url(
                &crate::oauth::providers::clinepass::config(), redirect_uri),
            ProviderId::Gitlab => crate::oauth::providers::gitlab::build_auth_url(
                &crate::oauth::providers::gitlab::config(), redirect_uri, &state, &pkce.code_challenge, meta),
            ProviderId::Kimchi => crate::oauth::providers::kimchi::build_auth_url(
                &crate::oauth::providers::kimchi::config(), redirect_uri, &state),
            ProviderId::Trae => {
                let prep = trae_prepared.as_ref().unwrap();
                crate::oauth::providers::trae::build_auth_url_parts(&prep.login_host, &prep.login_trace_id, redirect_uri)
            }
            ProviderId::Windsurf => crate::oauth::providers::windsurf::build_auth_url(
                &crate::oauth::providers::windsurf::config(), redirect_uri, &state),
            ProviderId::Cursor => anyhow::bail!("cursor uses import_token flow; no buildAuthUrl (validate_import_token instead)"),
            _ => anyhow::bail!("Provider {} ({}) has no buildAuthUrl", provider_name, flow_type),
        })
    };

    Ok(AuthData {
        auth_url,
        state,
        code_verifier,
        code_challenge: pkce.code_challenge,
        redirect_uri: redirect_uri.to_string(),
        flow_type,
        fixed_port: id.fixed_port(),
        callback_path: id.callback_path().to_string(),
        system_id,
        nonce: nonce_out,
    })
}

fn device_only_err(id: ProviderId, name: &str) -> anyhow::Error {
    anyhow!("Provider {} ({}) is {} flow; use poll_for_token/request_device_code", name, id.canonical_name(), id.flow_type())
}

/// exchangeTokens(providerName, code, redirectUri, codeVerifier, state, meta)
pub async fn exchange_tokens(
    provider_name: &str,
    code: &str,
    redirect_uri: &str,
    code_verifier: &str,
    state: &str,
    meta: &Value,
) -> Result<Value> {
    let id = get_provider(provider_name)?;
    match id {
        ProviderId::Claude => {
            let t = crate::oauth::providers::claude::exchange_token(
                &crate::oauth::providers::claude::config(), code, redirect_uri, code_verifier, state).await?;
            Ok(crate::oauth::providers::claude::map_tokens(&t))
        }
        ProviderId::Codex => {
            let t = crate::oauth::providers::codex::exchange_token(
                &crate::oauth::providers::codex::config(), code, redirect_uri, code_verifier).await?;
            Ok(crate::oauth::providers::codex::map_tokens(&t))
        }
        ProviderId::Chatgpt => {
            let cfg: OAuthConfig = crate::oauth::providers::chatgpt::config();
            let prepared = crate::oauth::providers::chatgpt::prepare_config(&meta_str(meta, "clientId"));
            let t = crate::oauth::providers::chatgpt::exchange_token(
                &cfg, code, redirect_uri, code_verifier, state,
                &meta_str(meta, "nonce"), &meta_str(meta, "clientId"), &prepared.issued_client_id).await?;
            Ok(crate::oauth::providers::chatgpt::map_tokens(&t))
        }
        ProviderId::Xai => {
            let cfg = crate::oauth::providers::xai::prepare_config().await?;
            let t = crate::oauth::providers::xai::exchange_token(&cfg.tokenUrl, code, redirect_uri, code_verifier).await?;
            Ok(crate::oauth::providers::xai::map_tokens(&t))
        }
        ProviderId::GeminiCli => {
            let t = crate::oauth::providers::gemini_cli::exchange_token(
                &crate::oauth::providers::gemini_cli::config(), code, redirect_uri).await?;
            let extra = crate::oauth::providers::gemini_cli::post_exchange(&t).await?;
            Ok(crate::oauth::providers::gemini_cli::map_tokens(&t, Some(&extra)))
        }
        ProviderId::Antigravity => {
            let t = crate::oauth::providers::antigravity::exchange_token(
                &crate::oauth::providers::antigravity::config(), code, redirect_uri).await?;
            let extra = crate::oauth::providers::antigravity::post_exchange(&t).await?;
            Ok(crate::oauth::providers::antigravity::map_tokens(&t, Some(&extra)))
        }
        ProviderId::GoogleAiPlan => {
            let t = crate::oauth::providers::google_ai_plan::exchange_token(
                &crate::oauth::providers::google_ai_plan::config(), code, redirect_uri, code_verifier, state).await?;
            Ok(crate::oauth::providers::google_ai_plan::map_tokens(&t))
        }
        ProviderId::Iflow => {
            let t = crate::oauth::providers::iflow::exchange_token(
                &crate::oauth::providers::iflow::config(), code, redirect_uri).await?;
            let extra = crate::oauth::providers::iflow::post_exchange(&t).await?;
            Ok(crate::oauth::providers::iflow::map_tokens(&t, Some(&extra)))
        }
        ProviderId::Cline => {
            let t = crate::oauth::providers::cline::exchange_token(
                &crate::oauth::providers::cline::config(), code, redirect_uri).await?;
            Ok(crate::oauth::providers::cline::map_tokens(&t))
        }
        ProviderId::Clinepass => {
            let t = crate::oauth::providers::clinepass::exchange_token(
                &crate::oauth::providers::clinepass::config(), code, redirect_uri).await?;
            Ok(crate::oauth::providers::clinepass::map_tokens(&t))
        }
        ProviderId::Gitlab => {
            let t = crate::oauth::providers::gitlab::exchange_token(
                &crate::oauth::providers::gitlab::config(), code, redirect_uri, code_verifier, state, meta).await?;
            Ok(crate::oauth::providers::gitlab::map_tokens(&t))
        }
        ProviderId::Kimchi => {
            let t = crate::oauth::providers::kimchi::exchange_token(
                &crate::oauth::providers::kimchi::config(), code).await?;
            Ok(crate::oauth::providers::kimchi::map_tokens(&t))
        }
        ProviderId::Trae => {
            let cfg = crate::oauth::providers::trae::config();
            let t = crate::oauth::providers::trae::exchange_token(&cfg, code).await?;
            let extra = crate::oauth::providers::trae::post_exchange(&t).await?;
            Ok(crate::oauth::providers::trae::map_tokens(&t, Some(&extra)))
        }
        ProviderId::Windsurf => {
            let cfg = crate::oauth::providers::windsurf::config();
            let t = crate::oauth::providers::windsurf::exchange_token(&cfg, code, redirect_uri, code_verifier, state).await?;
            let extra = crate::oauth::providers::windsurf::post_exchange(&t).await?;
            Ok(crate::oauth::providers::windsurf::map_tokens(&t, Some(&extra)))
        }
        ProviderId::Zed => {
            let system_id = meta.get("systemId").and_then(|v| v.as_str()).unwrap_or("");
            let t = crate::oauth::providers::zed::exchange_token(code, code_verifier, Some(system_id)).await?;
            let extra = crate::oauth::providers::zed::post_exchange(&t).await?;
            Ok(crate::oauth::providers::zed::map_tokens(&t, Some(&extra)))
        }
        ProviderId::Cursor => Err(anyhow!("cursor uses import_token flow; use validate_import_token + map_tokens")),
        _ => Err(device_only_err(id, provider_name)),
    }
}

/// requestDeviceCode(providerName, codeChallenge, options)
pub async fn request_device_code(provider_name: &str, code_challenge: &str, options: &Value) -> Result<Value> {
    let id = get_provider(provider_name)?;
    if id.flow_type() != "device_code" {
        anyhow::bail!("Provider {} does not support device code flow", provider_name);
    }
    match id {
        ProviderId::Github => crate::oauth::providers::github::request_device_code(
            &crate::oauth::providers::github::config()).await,
        ProviderId::Kiro => {
            let opts = crate::oauth::providers::kiro::KiroRequestOptions {
                region: options.get("region").and_then(|v| v.as_str()).map(|s| s.to_string()),
                start_url: options.get("startUrl").and_then(|v| v.as_str()).map(|s| s.to_string()),
                auth_method: options.get("authMethod").and_then(|v| v.as_str()).map(|s| s.to_string()),
            };
            crate::oauth::providers::kiro::request_device_code(
                &crate::oauth::providers::kiro::config(), code_challenge, &opts).await
        }
        ProviderId::Kimi => crate::oauth::providers::kimi::request_device_code(
            &crate::oauth::providers::kimi::config()).await,
        ProviderId::Kilocode => crate::oauth::providers::kilocode::request_device_code(
            &crate::oauth::providers::kilocode::config()).await,
        ProviderId::GrokCli => crate::oauth::providers::grok_cli::request_device_code(
            &crate::oauth::providers::grok_cli::config()).await,
        ProviderId::Muse => crate::oauth::providers::muse::request_device_code(
            &crate::oauth::providers::muse::config()).await,
        ProviderId::Nous => crate::oauth::providers::nous::request_device_code(
            &crate::oauth::providers::nous::config()).await,
        ProviderId::Glm => crate::oauth::providers::glm::request_device_code(
            &crate::oauth::providers::glm::config()).await,
        ProviderId::CodebuddyCn => crate::oauth::providers::codebuddy_cn::request_device_code(
            &crate::oauth::providers::codebuddy_cn::config()).await,
        ProviderId::CodebuddyIntl => crate::oauth::providers::codebuddy_intl::request_device_code(
            &crate::oauth::providers::codebuddy_intl::config()).await,
        ProviderId::Qoder => crate::oauth::providers::qoder::provider().request_device_code().await,
        ProviderId::QoderCn => crate::oauth::providers::qoder_cn::provider().request_device_code().await,
        ProviderId::OpencodeConsole => crate::oauth::providers::opencode_console::request_device_code(
            &crate::oauth::providers::opencode_console::config()).await,
        ProviderId::Opendesign => crate::oauth::providers::opendesign::request_device_code().await,
        ProviderId::MinimaxCode => crate::oauth::providers::minimax_code::request_device_code(code_challenge).await,
        ProviderId::MinimaxCodeGlobal => crate::oauth::providers::minimax_code_global::request_device_code(code_challenge).await,
        _ => Err(device_only_err(id, provider_name)),
    }
}

struct PollRaw {
    ok: bool,
    data: Value,
    fatal: bool,
}

fn poll_err_value(error: &str, description: Option<String>, pending: bool, fatal: bool) -> Value {
    let mut v = serde_json::json!({
        "success": false,
        "error": error,
        "errorDescription": description.unwrap_or_default(),
    });
    if pending { v["pending"] = serde_json::json!(true); }
    if fatal { v["fatal"] = serde_json::json!(true); }
    v
}

/// pollForToken(providerName, deviceCode, codeVerifier, extraData)
/// Mengembalikan bentuk hasil JS persis (bukan Err) untuk hasil poll normal;
/// Err hanya untuk pemakaian salah (provider non-device / unknown).
pub async fn poll_for_token(
    provider_name: &str,
    device_code: &str,
    code_verifier: &str,
    extra_data: &Value,
) -> Result<Value> {
    let id = get_provider(provider_name)?;
    if id.flow_type() != "device_code" {
        anyhow::bail!("Provider {} does not support device code flow", provider_name);
    }

    // Ambil {ok, data, fatal?} + callable postExchange/mapTokens per provider.
    let raw: PollRaw;
    // postExchange dijalankan hanya untuk provider yang memilikinya (JS).
    let has_post = matches!(id,
        ProviderId::Github | ProviderId::GrokCli | ProviderId::Muse
        | ProviderId::Nous | ProviderId::Opendesign);

    raw = match id {
        ProviderId::Github => {
            let r = crate::oauth::providers::github::poll_token(
                &crate::oauth::providers::github::config(), device_code).await?;
            PollRaw { ok: r.get("ok").and_then(|v| v.as_bool()).unwrap_or(false),
                      data: r.get("data").cloned().unwrap_or(Value::Null), fatal: false }
        }
        ProviderId::Kiro => {
            let extra = crate::oauth::providers::kiro::KiroPollExtra::from_value(extra_data);
            let r = crate::oauth::providers::kiro::poll_token(
                &crate::oauth::providers::kiro::config(), device_code, code_verifier, &extra).await?;
            PollRaw { ok: r.get("ok").and_then(|v| v.as_bool()).unwrap_or(false),
                      data: r.get("data").cloned().unwrap_or(Value::Null), fatal: false }
        }
        ProviderId::Kimi => {
            let r = crate::oauth::providers::kimi::poll_token(
                &crate::oauth::providers::kimi::config(), device_code, code_verifier, extra_data).await?;
            PollRaw { ok: r.get("ok").and_then(|v| v.as_bool()).unwrap_or(false),
                      data: r.get("data").cloned().unwrap_or(Value::Null), fatal: false }
        }
        ProviderId::Kilocode => {
            let r = crate::oauth::providers::kilocode::poll_token(
                &crate::oauth::providers::kilocode::config(), device_code).await?;
            PollRaw { ok: r.get("ok").and_then(|v| v.as_bool()).unwrap_or(false),
                      data: r.get("data").cloned().unwrap_or(Value::Null), fatal: false }
        }
        ProviderId::GrokCli => {
            let r = crate::oauth::providers::grok_cli::poll_token(
                &crate::oauth::providers::grok_cli::config(), device_code).await?;
            PollRaw { ok: r.get("ok").and_then(|v| v.as_bool()).unwrap_or(false),
                      data: r.get("data").cloned().unwrap_or(Value::Null), fatal: false }
        }
        ProviderId::Muse => {
            let r = crate::oauth::providers::muse::poll_token(
                &crate::oauth::providers::muse::config(), device_code).await?;
            PollRaw { ok: r.get("ok").and_then(|v| v.as_bool()).unwrap_or(false),
                      data: r.get("data").cloned().unwrap_or(Value::Null), fatal: false }
        }
        ProviderId::Nous => {
            let r = crate::oauth::providers::nous::poll_token(
                &crate::oauth::providers::nous::config(), device_code).await?;
            PollRaw { ok: r.get("ok").and_then(|v| v.as_bool()).unwrap_or(false),
                      data: r.get("data").cloned().unwrap_or(Value::Null), fatal: false }
        }
        ProviderId::Glm => {
            let r = crate::oauth::providers::glm::poll_token(
                &crate::oauth::providers::glm::config(), device_code, code_verifier, extra_data).await?;
            PollRaw { ok: r.get("ok").and_then(|v| v.as_bool()).unwrap_or(false),
                      data: r.get("data").cloned().unwrap_or(Value::Null), fatal: false }
        }
        ProviderId::CodebuddyCn => {
            let r = crate::oauth::providers::codebuddy_cn::poll_token(
                &crate::oauth::providers::codebuddy_cn::config(), device_code).await?;
            PollRaw { ok: r.get("ok").and_then(|v| v.as_bool()).unwrap_or(false),
                      data: r.get("data").cloned().unwrap_or(Value::Null), fatal: false }
        }
        ProviderId::CodebuddyIntl => {
            let r = crate::oauth::providers::codebuddy_intl::poll_token(
                &crate::oauth::providers::codebuddy_intl::config(), device_code).await?;
            PollRaw { ok: r.get("ok").and_then(|v| v.as_bool()).unwrap_or(false),
                      data: r.get("data").cloned().unwrap_or(Value::Null), fatal: false }
        }
        ProviderId::Qoder => {
            let r = crate::oauth::providers::qoder::provider().poll_token(device_code, code_verifier, extra_data).await?;
            PollRaw { ok: r.get("ok").and_then(|v| v.as_bool()).unwrap_or(false),
                      data: r.get("data").cloned().unwrap_or(Value::Null), fatal: false }
        }
        ProviderId::QoderCn => {
            let r = crate::oauth::providers::qoder_cn::provider().poll_token(device_code, code_verifier, extra_data).await?;
            PollRaw { ok: r.get("ok").and_then(|v| v.as_bool()).unwrap_or(false),
                      data: r.get("data").cloned().unwrap_or(Value::Null), fatal: false }
        }
        ProviderId::OpencodeConsole => {
            let r = crate::oauth::providers::opencode_console::poll_token(
                &crate::oauth::providers::opencode_console::config(), device_code).await?;
            PollRaw { ok: r.get("ok").and_then(|v| v.as_bool()).unwrap_or(false),
                      data: r.get("data").cloned().unwrap_or(Value::Null), fatal: false }
        }
        ProviderId::Opendesign => {
            let r = crate::oauth::providers::opendesign::poll_token(device_code, code_verifier, extra_data).await?;
            PollRaw { ok: r.get("ok").and_then(|v| v.as_bool()).unwrap_or(false),
                      data: r.get("data").cloned().unwrap_or(Value::Null),
                      fatal: r.get("fatal").and_then(|v| v.as_bool()).unwrap_or(false) }
        }
        ProviderId::MinimaxCode => {
            let r = crate::oauth::providers::minimax_code::poll_token(device_code, code_verifier, extra_data).await?;
            PollRaw { ok: r.get("ok").and_then(|v| v.as_bool()).unwrap_or(false),
                      data: r.get("data").cloned().unwrap_or(Value::Null), fatal: false }
        }
        ProviderId::MinimaxCodeGlobal => {
            let r = crate::oauth::providers::minimax_code_global::poll_token(device_code, code_verifier, extra_data).await?;
            PollRaw { ok: r.get("ok").and_then(|v| v.as_bool()).unwrap_or(false),
                      data: r.get("data").cloned().unwrap_or(Value::Null), fatal: false }
        }
        _ => return Err(device_only_err(id, provider_name)),
    };

    if raw.ok {
        let access_token = raw.data.get("access_token").and_then(|v| v.as_str()).unwrap_or("").to_string();
        if !access_token.is_empty() {
            // postExchange (bila ada); gagal = fatal exchange_failed (JS).
            let mut extra: Option<Value> = None;
            if has_post {
                let post_result: Result<Value> = match id {
                    ProviderId::Github => crate::oauth::providers::github::post_exchange(&raw.data).await,
                    ProviderId::GrokCli => crate::oauth::providers::grok_cli::post_exchange(&raw.data).await,
                    ProviderId::Muse => crate::oauth::providers::muse::post_exchange(&raw.data).await,
                    ProviderId::Nous => crate::oauth::providers::nous::post_exchange(&raw.data).await,
                    ProviderId::Opendesign => crate::oauth::providers::opendesign::post_exchange(&raw.data).await,
                    _ => Err(anyhow!("provider has no post_exchange")),
                };
                match post_result {
                    Ok(v) => extra = Some(v),
                    Err(e) => {
                        return Ok(serde_json::json!({
                            "success": false,
                            "error": "exchange_failed",
                            "errorDescription": e.to_string(),
                            "fatal": true,
                        }));
                    }
                }
            }
            let mut tokens: Value = match id {
                ProviderId::Github => crate::oauth::providers::github::map_tokens(&raw.data, extra.as_ref()),
                ProviderId::Kiro => crate::oauth::providers::kiro::map_tokens(&raw.data),
                ProviderId::Kimi => crate::oauth::providers::kimi::map_tokens(&raw.data),
                ProviderId::Kilocode => crate::oauth::providers::kilocode::map_tokens(&raw.data),
                ProviderId::GrokCli => crate::oauth::providers::grok_cli::map_tokens(&raw.data, extra.as_ref()),
                ProviderId::Muse => crate::oauth::providers::muse::map_tokens(&raw.data, extra.as_ref()),
                ProviderId::Nous => crate::oauth::providers::nous::map_tokens(&raw.data, extra.as_ref()),
                ProviderId::Glm => crate::oauth::providers::glm::map_tokens(&raw.data),
                ProviderId::CodebuddyCn => crate::oauth::providers::codebuddy_cn::map_tokens(&raw.data),
                ProviderId::CodebuddyIntl => crate::oauth::providers::codebuddy_intl::map_tokens(&raw.data),
                ProviderId::Qoder => crate::oauth::providers::qoder::map_tokens(&raw.data),
                ProviderId::QoderCn => crate::oauth::providers::qoder::map_tokens(&raw.data),
                ProviderId::OpencodeConsole => crate::oauth::providers::opencode_console::map_tokens(&raw.data),
                ProviderId::Opendesign => crate::oauth::providers::opendesign::map_tokens(&raw.data, extra.as_ref()),
                ProviderId::MinimaxCode => crate::oauth::providers::minimax_code::map_tokens(&raw.data),
                ProviderId::MinimaxCodeGlobal => crate::oauth::providers::minimax_code_global::map_tokens(&raw.data),
                _ => return Err(device_only_err(id, provider_name)),
            };
            // Kiro: lengkapi profileArn yang hilang (JS index.js).
            if id == ProviderId::Kiro {
                let missing = tokens.get("providerSpecificData")
                    .and_then(|p| p.get("profileArn"))
                    .map(|v| v.is_null())
                    .unwrap_or(true);
                if missing {
                    if let Some(arn) = fetch_kiro_profile_arn(&access_token).await {
                        if let Some(psd) = tokens.get_mut("providerSpecificData").and_then(|p| p.as_object_mut()) {
                            psd.insert("profileArn".into(), Value::String(arn));
                        }
                    }
                }
            }
            return Ok(serde_json::json!({ "success": true, "tokens": tokens }));
        }
        // ok tapi tanpa access_token
        let err = raw.data.get("error").and_then(|v| v.as_str()).unwrap_or("").to_string();
        let desc = raw.data.get("error_description").and_then(|v| v.as_str())
            .or_else(|| raw.data.get("message").and_then(|v| v.as_str()))
            .map(|s| s.to_string());
        if err == "authorization_pending" || err == "slow_down" {
            return Ok(poll_err_value(&err, desc, err == "authorization_pending", false));
        }
        let error_name = if err.is_empty() { "no_access_token".to_string() } else { err };
        let description = desc.unwrap_or_else(|| "No access token received".to_string());
        return Ok(poll_err_value(&error_name, Some(description), false, false));
    }

    // !ok
    let err = raw.data.get("error").and_then(|v| v.as_str()).unwrap_or("").to_string();
    let desc = raw.data.get("error_description").and_then(|v| v.as_str()).map(|s| s.to_string());
    Ok(poll_err_value(&err, desc, false, raw.fatal))
}

// ── backfillCodexEmails (logika patch murni; I/O DB di handler) ──

static CODEX_BACKFILL_DONE: AtomicBool = AtomicBool::new(false);

/// Patch untuk satu koneksi codex yang kurang email/account-info; None bila
/// koneksi tidak memenuhi syarat atau tak ada yang perlu dipatch (JS 1:1).
pub fn codex_backfill_patch(conn: &Value) -> Option<Value> {
    if conn.get("provider").and_then(|v| v.as_str()) != Some("codex") { return None; }
    if conn.get("authType").and_then(|v| v.as_str()) != Some("oauth") { return None; }
    let id_token = conn.get("idToken").and_then(|v| v.as_str()).unwrap_or("");
    if id_token.is_empty() { return None; }
    let has_email = conn.get("email").and_then(|v| v.as_str()).map(|s| !s.is_empty()).unwrap_or(false);
    let has_account_info = conn.get("providerSpecificData")
        .and_then(|p| p.get("chatgptAccountId"))
        .and_then(|v| v.as_str()).map(|s| !s.is_empty()).unwrap_or(false);
    if has_email && has_account_info { return None; }
    let info = extract_codex_account_info(id_token);
    if info.email.is_none() && info.chatgpt_account_id.is_none() { return None; }
    let mut patch = serde_json::Map::new();
    if !has_email {
        if let Some(e) = &info.email { patch.insert("email".into(), Value::String(e.clone())); }
    }
    if info.chatgpt_account_id.is_some() || info.chatgpt_plan_type.is_some() {
        let mut psd = conn.get("providerSpecificData").cloned().unwrap_or_else(|| serde_json::json!({}));
        if let Some(obj) = psd.as_object_mut() {
            obj.insert("chatgptAccountId".into(),
                info.chatgpt_account_id.clone().map(Value::String).unwrap_or(Value::Null));
            obj.insert("chatgptPlanType".into(),
                info.chatgpt_plan_type.clone().map(Value::String).unwrap_or(Value::Null));
        }
        patch.insert("providerSpecificData".into(), psd);
    }
    if patch.is_empty() { None } else { Some(Value::Object(patch)) }
}

/// backfillCodexEmails(connections) — daftar (id, patch) yang perlu ditulis
/// handler ke DB. Guard run-once dipertahankan; `reset` untuk tes/manual.
pub fn backfill_codex_emails(connections: &[Value]) -> Vec<(String, Value)> {
    if CODEX_BACKFILL_DONE.swap(true, Ordering::SeqCst) { return Vec::new(); }
    let mut out = Vec::new();
    for conn in connections {
        if let Some(patch) = codex_backfill_patch(conn) {
            if let Some(id) = conn.get("id").and_then(|v| v.as_str()) {
                out.push((id.to_string(), patch));
            }
        }
    }
    out
}

/// Reset guard run-once (tes).
pub fn reset_codex_backfill_guard() {
    CODEX_BACKFILL_DONE.store(false, Ordering::SeqCst);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn registry_aliases_and_unknown() {
        assert_eq!(get_provider("kimi-coding").unwrap(), ProviderId::Kimi);
        assert_eq!(get_provider("opencode-go").unwrap(), ProviderId::OpencodeConsole);
        assert_eq!(get_provider("opencode-zen").unwrap(), ProviderId::OpencodeConsole);
        assert_eq!(get_provider("opendesign-go").unwrap(), ProviderId::Opendesign);
        let err = get_provider("nope").unwrap_err().to_string();
        assert!(err.contains("Unknown provider: nope"), "{err}");
        let names = provider_names();
        assert_eq!(names.len(), 33);
        assert!(names.contains(&"opendesign-go"));
    }

    #[tokio::test]
    async fn generate_auth_data_gemini_shape_no_network() {
        let d = generate_auth_data("gemini-cli", "http://localhost:9999/callback", &serde_json::json!({})).await.unwrap();
        assert!(d.auth_url.unwrap().contains("state="));
        assert!(!d.state.is_empty());
        assert_eq!(d.callback_path, "/callback");
    }

    #[tokio::test]
    async fn poll_for_token_rejects_non_device() {
        let err = poll_for_token("claude", "dc", "", &serde_json::json!({})).await.unwrap_err().to_string();
        assert!(err.contains("does not support device code flow"), "{err}");
    }
}
