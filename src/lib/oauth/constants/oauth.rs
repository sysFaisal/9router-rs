//! Port dari 9router `src/lib/oauth/constants/oauth.js` (275 baris).
//! Mapping JS → Rust: `CLAUDE_CONFIG` → `claude_config()`, dst.; field camelCase JS dipertahankan
//! sebagai nama field Rust (non_snake_case, sesuai konvensi port 1:1). Semua konstanta
//! `PROVIDER_OAUTH[id]` disalin dari registry asal (`open-sse/providers/registry/<id>.js`,
//! blok `oauth:`) — sumber kebenarannya registry, bukan file ini.
//! ponytail: config dibentuk oleh fungsi (bukan `static`) karena berisi Vec/String; upgrade ke
//! OnceLock bila profil ternyata butuh allocation-free.

#![allow(non_snake_case)]

use std::collections::HashMap;

/// Satu blok `oauth:` dari registry asal (PROVIDER_OAUTH[id]). Field yang tidak ada di
/// registry asal sebuah provider tetap `None`/`vec![]` — jangan diisi tebakan.
#[derive(Debug, Clone, Default)]
pub struct OAuthConfig {
    pub clientId: String,
    pub clientSecret: String,
    pub authorizeUrl: String,
    pub tokenUrl: String,
    pub userInfoUrl: String,
    pub scopes: Vec<String>,
    pub scope: String,
    pub codeChallengeMethod: String,
    /// `extraParams` (registry): pasangan key/value tambahan untuk URL authorize.
    pub extraParams: Vec<(String, String)>,
    pub fixedPort: u16,
    pub callbackPath: String,
    pub refreshLeadMs: i64,
    pub maxRefreshAgeMs: i64,
    pub trackRefreshAt: bool,
    pub deviceCodeUrl: String,
    pub refreshUrl: String,
    pub apiEndpoint: String,
    pub apiVersion: String,
    pub loadCodeAssistEndpoint: String,
    pub onboardUserEndpoint: String,
    pub loadCodeAssistUserAgent: String,
    pub ssoOidcEndpoint: String,
    pub registerClientUrl: String,
    pub deviceAuthUrl: String,
    pub startUrl: String,
    pub clientName: String,
    pub clientType: String,
    pub grantTypes: Vec<String>,
    pub issuerUrl: String,
    pub socialAuthEndpoint: String,
    pub socialLoginUrl: String,
    pub socialTokenUrl: String,
    pub socialRefreshUrl: String,
    pub authMethods: Vec<String>,
    pub openApiBaseUrl: String,
    pub centerBaseUrl: String,
    pub chatBaseUrl: String,
    pub deviceTokenUrl: String,
    pub loginUrl: String,
    pub quotaUsageUrl: String,
    pub pollInterval: i64,
    pub baseUrl: String,
    pub stateUrl: String,
    pub userAgent: String,
    pub platform: String,
    pub appBaseUrl: String,
    pub apiBaseUrl: String,
    pub tokenExchangeUrl: String,
    pub defaultBaseUrl: String,
    pub authorizeUrlPath: String,
    pub tokenUrlPath: String,
    pub userInfoUrlPath: String,
    pub providerId: String,
    pub cliInitUrl: String,
    pub cliPollUrl: String,
    pub businessLoginUrl: String,
    pub planApiKeyName: String,
    pub referrer: String,
    pub resource: String,
    pub initiateUrl: String,
    pub pollUrlBase: String,
    pub validationUrl: String,
    pub webAppUrl: String,
    pub modelsUrl: String,
    pub meUrl: String,
    pub callbackTimeoutMs: i64,
    pub authorizeDeviceUrl: String,
    pub chatEndpoint: String,
    pub modelsEndpoint: String,
    pub api3Endpoint: String,
    pub agentEndpoint: String,
    pub agentNonPrivacyEndpoint: String,
    pub clientVersion: String,
    pub clientType2: String,
    pub copilotTokenUrl: String,
    pub editorVersion: String,
    pub editorPluginVersion: String,
    pub refresh: String,
    /// Cursor registry oauth.dbKeys {accessToken, machineId} (pairs).
    pub dbKeys: Vec<(String, String)>,
    /// Zed registry oauth.rsaKeyExchange — flag RSA flow, bukan OAuth2.
    pub rsaKeyExchange: bool,
}

fn s(v: &str) -> String { v.to_string() }
fn vec_strs(v: &[&str]) -> Vec<String> { v.iter().map(|x| x.to_string()).collect() }

/// GOOGLE_OAUTH_CLIENT — dari `open-sse/providers/shared.js` (client publik Gemini CLI).
pub fn google_oauth_client() -> (String, String) {
    (s("681255809395-oo8ft2oprdrnp9e3aqf6av3hmdib135j.apps.googleusercontent.com"),
     s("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"))
}

/// ANTIGRAVITY_OAUTH_CLIENT — dari `open-sse/providers/shared.js`.
pub fn antigravity_oauth_client() -> (String, String) {
    (s("1071006060591-tmhssin2h21lcre235vtolojh4g403ep.apps.googleusercontent.com"),
     s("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"))
}

/// Platform enum Antigravity (ClientMetadata.Platform): darwin arm64→2, darwin→1,
/// linux arm64→4, linux→3, win32→5, lain→0. `std::env::consts` menggantikan os.platform()/arch().
pub fn oauth_platform_enum() -> i64 {
    match (std::env::consts::OS, std::env::consts::ARCH) {
        ("macos", "aarch64") => 2,
        ("macos", _) => 1,
        ("linux", "aarch64") => 4,
        ("linux", _) => 3,
        ("windows", _) => 5,
        _ => 0,
    }
}

/// getOAuthClientMetadata() → { ideType: 9, platform, pluginType: 2 }
pub fn get_oauth_client_metadata() -> serde_json::Value {
    serde_json::json!({ "ideType": 9, "platform": oauth_platform_enum(), "pluginType": 2 })
}

/// PROVIDER_OAUTH — peta id provider → blok `oauth:` registry asal. ID yang tidak punya
/// blok oauth di registry asal (mis. `openai`) TIDAK ada di peta, sama seperti asal:
/// `OPENAI_CONFIG` di JS menjadi `{}` kosong.
pub fn provider_oauth() -> HashMap<String, OAuthConfig> {
    let mut m: HashMap<String, OAuthConfig> = HashMap::new();
    let mut put = |id: &str, c: OAuthConfig| { m.insert(s(id), c); };

    // registry/antigravity.js — loadCodeAssistUserAgent = ANTIGRAVITY_IDE_USER_AGENT
    // ("antigravity/hub/2.33.0 darwin/arm64", src/mitm/antigravityIdeVersion.js).
    put("antigravity", OAuthConfig {
        authorizeUrl: s("https://accounts.google.com/o/oauth2/v2/auth"),
        tokenUrl: s("https://oauth2.googleapis.com/token"),
        userInfoUrl: s("https://www.googleapis.com/oauth2/v1/userinfo"),
        scopes: vec_strs(&[
            "https://www.googleapis.com/auth/cloud-platform",
            "https://www.googleapis.com/auth/userinfo.email",
            "https://www.googleapis.com/auth/userinfo.profile",
            "https://www.googleapis.com/auth/cclog",
            "https://www.googleapis.com/auth/experimentsandconfigs",
        ]),
        apiEndpoint: s("https://daily-cloudcode-pa.googleapis.com"),
        apiVersion: s("v1internal"),
        loadCodeAssistEndpoint: s("https://cloudcode-pa.googleapis.com/v1internal:loadCodeAssist"),
        onboardUserEndpoint: s("https://cloudcode-pa.googleapis.com/v1internal:onboardUser"),
        loadCodeAssistUserAgent: s("antigravity/hub/2.33.0 darwin/arm64"),
        refreshLeadMs: 300000,
        ..Default::default()
    });

    // registry/chatgpt.js (CHATGPT_* dari open-sse/config/chatgpt.js)
    put("chatgpt", OAuthConfig {
        clientId: s("dynamic_agent_client"),
        authorizeUrl: s("https://auth.openai.com/api/accounts/authorize"),
        tokenUrl: s("https://auth.openai.com/api/accounts/oauth/token"),
        scope: s("openid profile email offline_access resource.invoke chatgpt.tokens.use.direct"),
        resource: s("https://api.openai.com/v1"),
        codeChallengeMethod: s("S256"),
        fixedPort: 1456,
        callbackPath: s("/auth/callback"),
        ..Default::default()
    });

    // registry/claude.js
    put("claude", OAuthConfig {
        clientId: s("9d1c250a-e61b-44d9-88ed-5944d1962f5e"),
        authorizeUrl: s("https://claude.ai/oauth/authorize"),
        tokenUrl: s("https://api.anthropic.com/v1/oauth/token"),
        scopes: vec_strs(&["org:create_api_key", "user:profile", "user:inference"]),
        codeChallengeMethod: s("S256"),
        refreshLeadMs: 14400000,
        refresh: s("json"),
        ..Default::default()
    });

    // registry/cline.js
    put("cline", OAuthConfig {
        appBaseUrl: s("https://app.cline.bot"),
        apiBaseUrl: s("https://api.cline.bot"),
        authorizeUrl: s("https://api.cline.bot/api/v1/auth/authorize"),
        tokenExchangeUrl: s("https://api.cline.bot/api/v1/auth/token"),
        refreshUrl: s("https://api.cline.bot/api/v1/auth/refresh"),
        ..Default::default()
    });

    // registry/clinepass.js (sama cline, tokenUrl bukan tokenExchangeUrl)
    put("clinepass", OAuthConfig {
        appBaseUrl: s("https://app.cline.bot"),
        apiBaseUrl: s("https://api.cline.bot"),
        authorizeUrl: s("https://api.cline.bot/api/v1/auth/authorize"),
        tokenUrl: s("https://api.cline.bot/api/v1/auth/token"),
        refreshUrl: s("https://api.cline.bot/api/v1/auth/refresh"),
        ..Default::default()
    });

    // registry/codebuddy-cn.js
    put("codebuddy-cn", OAuthConfig {
        baseUrl: s("https://copilot.tencent.com"),
        stateUrl: s("https://copilot.tencent.com/v2/plugin/auth/state"),
        tokenUrl: s("https://copilot.tencent.com/v2/plugin/auth/token"),
        refreshUrl: s("https://copilot.tencent.com/v2/plugin/auth/token/refresh"),
        userAgent: s("CLI/2.63.2 CodeBuddy/2.63.2"),
        platform: s("CLI"),
        pollInterval: 5000,
        ..Default::default()
    });

    // registry/codebuddy-intl.js
    put("codebuddy-intl", OAuthConfig {
        baseUrl: s("https://www.codebuddy.ai"),
        stateUrl: s("https://www.codebuddy.ai/v2/plugin/auth/state"),
        tokenUrl: s("https://www.codebuddy.ai/v2/plugin/auth/token"),
        refreshUrl: s("https://www.codebuddy.ai/v2/plugin/auth/token/refresh"),
        userAgent: s("IDE/2.63.2 CodeBuddy/2.63.2"),
        platform: s("ide"),
        pollInterval: 5000,
        ..Default::default()
    });

    // registry/codex.js
    put("codex", OAuthConfig {
        clientId: s("app_EMoamEEZ73f0CkXaXp7hrann"),
        authorizeUrl: s("https://auth.openai.com/oauth/authorize"),
        tokenUrl: s("https://auth.openai.com/oauth/token"),
        scope: s("openid profile email offline_access"),
        codeChallengeMethod: s("S256"),
        fixedPort: 1455,
        callbackPath: s("/auth/callback"),
        extraParams: vec![
            (s("id_token_add_organizations"), s("true")),
            (s("codex_cli_simplified_flow"), s("true")),
            (s("originator"), s("codex_cli_rs")),
        ],
        refreshLeadMs: 600000,
        refresh: s("form"),
        maxRefreshAgeMs: 691200000,
        trackRefreshAt: true,
        ..Default::default()
    });

    // registry/cursor.js — termasuk dbKeys persis asal (bukan tebakan).
    put("cursor", OAuthConfig {
        apiEndpoint: s("https://api2.cursor.sh"),
        chatEndpoint: s("/aiserver.v1.ChatService/StreamUnifiedChatWithTools"),
        modelsEndpoint: s("/agent.v1.AgentService/GetUsableModels"),
        api3Endpoint: s("https://api3.cursor.sh"),
        agentEndpoint: s("https://agent.api5.cursor.sh"),
        agentNonPrivacyEndpoint: s("https://agentn.api5.cursor.sh"),
        clientVersion: s("3.12.17"),
        clientType2: s("ide"),
        dbKeys: vec![
            (s("accessToken"), s("cursorAuth/accessToken")),
            (s("machineId"), s("storage.serviceMachineId")),
        ],
        ..Default::default()
    });

    // registry/gemini-cli.js — entri dipertahankan sebagai OAuth2 karena
    // authorizeUrl/tokenUrl/userInfoUrl/scopes memang endpoint OAuth Google;
    // clientId/clientSecret sendiri TIDAK ada di blok ini (dari shared.js
    // GOOGLE_OAUTH_CLIENT, digabung di gemini_config()). Blok transport.auth
    // header registry bukan bagian blok oauth: dan bukan pengganti OAuth2.
    put("gemini-cli", OAuthConfig {
        authorizeUrl: s("https://accounts.google.com/o/oauth2/v2/auth"),
        tokenUrl: s("https://oauth2.googleapis.com/token"),
        userInfoUrl: s("https://www.googleapis.com/oauth2/v1/userinfo"),
        scopes: vec_strs(&[
            "https://www.googleapis.com/auth/cloud-platform",
            "https://www.googleapis.com/auth/userinfo.email",
            "https://www.googleapis.com/auth/userinfo.profile",
        ]),
        refresh: s("form"),
        ..Default::default()
    });

    // registry/github.js
    put("github", OAuthConfig {
        clientId: s("Iv1.b507a08c87ecfe98"),
        authorizeUrl: s("https://github.com/login/oauth/authorize"),
        deviceCodeUrl: s("https://github.com/login/device/code"),
        tokenUrl: s("https://github.com/login/oauth/access_token"),
        userInfoUrl: s("https://api.github.com/user"),
        scope: s("read:user"),
        apiVersion: s("2022-11-28"),
        copilotTokenUrl: s("https://api.github.com/copilot_internal/v2/token"),
        userAgent: s("GitHubCopilotChat/0.26.7"),
        editorVersion: s("vscode/1.85.0"),
        editorPluginVersion: s("copilot-chat/0.26.7"),
        ..Default::default()
    });

    // registry/gitlab.js
    put("gitlab", OAuthConfig {
        defaultBaseUrl: s("https://gitlab.com"),
        authorizeUrlPath: s("/oauth/authorize"),
        tokenUrlPath: s("/oauth/token"),
        userInfoUrlPath: s("/api/v4/user"),
        scope: s("api read_user"),
        codeChallengeMethod: s("S256"),
        ..Default::default()
    });

    // registry/glm.js
    put("glm", OAuthConfig {
        providerId: s("zai"),
        cliInitUrl: s("https://zcode.z.ai/api/v1/oauth/cli/init"),
        cliPollUrl: s("https://zcode.z.ai/api/v1/oauth/cli/poll"),
        businessLoginUrl: s("https://api.z.ai/api/auth/z/login"),
        apiBaseUrl: s("https://api.z.ai"),
        planApiKeyName: s("zcode-api-key"),
        ..Default::default()
    });

    // registry/google-ai-plan.js (GOOGLE_AI_PLAN_QUOTA_SCOPE)
    put("google-ai-plan", OAuthConfig {
        authorizeUrl: s("https://accounts.google.com/o/oauth2/v2/auth"),
        tokenUrl: s("https://oauth2.googleapis.com/token"),
        clientId: s("680186431664-n77kagmc2shlutibutg718vdv027dpl1.apps.googleusercontent.com"),
        clientSecret: s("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"),
        scopes: vec_strs(&[
            "openid", "email", "profile",
            "https://www.googleapis.com/auth/generative-language.peruserquota",
        ]),
        ..Default::default()
    });

    // registry/grok-cli.js
    put("grok-cli", OAuthConfig {
        clientId: s("b1a00492-073a-47ea-816f-4c329264a828"),
        deviceCodeUrl: s("https://auth.x.ai/oauth2/device/code"),
        tokenUrl: s("https://auth.x.ai/oauth2/token"),
        refreshUrl: s("https://auth.x.ai/oauth2/token"),
        scope: s("openid profile email offline_access grok-cli:access api:access conversations:read conversations:write"),
        referrer: s("grok-build"),
        refreshLeadMs: 300000,
        ..Default::default()
    });

    // registry/iflow.js
    put("iflow", OAuthConfig {
        clientId: s("10009311001"),
        clientSecret: s("4Z3YjXycVsQvyGF1etiNlIBB4RsqSDtW"),
        authorizeUrl: s("https://iflow.cn/oauth"),
        tokenUrl: s("https://iflow.cn/oauth/token"),
        userInfoUrl: s("https://iflow.cn/api/oauth/getUserInfo"),
        extraParams: vec![(s("loginMethod"), s("phone")), (s("type"), s("phone"))],
        refreshLeadMs: 86400000,
        ..Default::default()
    });

    // registry/kilocode.js
    put("kilocode", OAuthConfig {
        apiBaseUrl: s("https://api.kilo.ai"),
        initiateUrl: s("https://api.kilo.ai/api/device-auth/codes"),
        pollUrlBase: s("https://api.kilo.ai/api/device-auth/codes"),
        ..Default::default()
    });

    // registry/kimchi.js — F4 diverifikasi terhadap registry asal:
    // keempat field ini persis blok oauth registry (webAppUrl, validationUrl,
    // userInfoUrl, modelsUrl). meUrl/callbackPath/callbackTimeoutMs TIDAK ada
    // di registry asal maupun constants JS (undefined di JS untuk
    // services/kimchi.js) — nilai default di bawah tanpa sumber asal.
    // ponytail: jangan pakai sebagai kontrak asal; verifikasi ulang saat
    // providers/kimchi.rs diport, ganti dengan pembacaan registry nyata.
    put("kimchi", OAuthConfig {
        webAppUrl: s("https://app.kimchi.dev"),
        validationUrl: s("https://api.cast.ai/v1/llm/openai/supported-providers"),
        userInfoUrl: s("https://app.kimchi.dev/api/v1/me"),
        meUrl: s("https://app.kimchi.dev/api/v1/me"),
        modelsUrl: s("https://llm.kimchi.dev/v1/models/metadata?include_in_cli=true"),
        callbackPath: s("/callback"),
        callbackTimeoutMs: 300000,
        ..Default::default()
    });

    // registry/kimi.js
    put("kimi", OAuthConfig {
        clientId: s("17e5f671-d194-4dfb-9706-5516cb48c098"),
        deviceCodeUrl: s("https://auth.kimi.com/api/oauth/device_authorization"),
        tokenUrl: s("https://auth.kimi.com/api/oauth/token"),
        refreshUrl: s("https://auth.kimi.com/api/oauth/token"),
        refreshLeadMs: 300000,
        authorizeDeviceUrl: s("https://www.kimi.com/code/authorize_device"),
        ..Default::default()
    });

    // registry/kiro.js
    put("kiro", OAuthConfig {
        ssoOidcEndpoint: s("https://oidc.us-east-1.amazonaws.com"),
        registerClientUrl: s("https://oidc.us-east-1.amazonaws.com/client/register"),
        deviceAuthUrl: s("https://oidc.us-east-1.amazonaws.com/device_authorization"),
        tokenUrl: s("https://oidc.us-east-1.amazonaws.com/token"),
        startUrl: s("https://view.awsapps.com/start"),
        clientName: s("kiro-oauth-client"),
        clientType: s("public"),
        scopes: vec_strs(&[
            "codewhisperer:completions",
            "codewhisperer:analysis",
            "codewhisperer:conversations",
        ]),
        grantTypes: vec_strs(&[
            "urn:ietf:params:oauth:grant-type:device_code",
            "refresh_token",
        ]),
        issuerUrl: s("https://identitycenter.amazonaws.com/ssoins-722374e8c3c8e6c6"),
        socialAuthEndpoint: s("https://prod.us-east-1.auth.desktop.kiro.dev"),
        socialLoginUrl: s("https://prod.us-east-1.auth.desktop.kiro.dev/login"),
        socialTokenUrl: s("https://prod.us-east-1.auth.desktop.kiro.dev/oauth/token"),
        socialRefreshUrl: s("https://prod.us-east-1.auth.desktop.kiro.dev/refreshToken"),
        authMethods: vec_strs(&["builder-id", "idc", "google", "github", "import"]),
        ..Default::default()
    });

    // registry/minimax-code.js & minimax-code-global.js
    put("minimax-code", OAuthConfig {
        clientId: s("mcode-public"),
        deviceCodeUrl: s("https://account.minimax.cn/oauth2/device/code"),
        tokenUrl: s("https://account.minimax.cn/oauth2/token"),
        scope: s("agent.default"),
        refreshLeadMs: 600000,
        ..Default::default()
    });
    put("minimax-code-global", OAuthConfig {
        clientId: s("mcode-public"),
        deviceCodeUrl: s("https://account.minimax.io/oauth2/device/code"),
        tokenUrl: s("https://account.minimax.io/oauth2/token"),
        scope: s("agent.default"),
        refreshLeadMs: 600000,
        ..Default::default()
    });

    // registry/muse.js
    put("muse", OAuthConfig {
        clientId: s("1031625952748946"),
        deviceCodeUrl: s("https://auth.meta.com/oidc/device/authorization/"),
        tokenUrl: s("https://auth.meta.com/oidc/device/token/"),
        ..Default::default()
    });

    // registry/nous.js (NOUS_* dari open-sse/providers/shared.js)
    put("nous", OAuthConfig {
        clientId: s("hermes-cli"),
        authorizeUrl: s("https://portal.nousresearch.com"),
        deviceCodeUrl: s("https://portal.nousresearch.com/api/oauth/device/code"),
        tokenUrl: s("https://portal.nousresearch.com/api/oauth/token"),
        refreshUrl: s("https://portal.nousresearch.com/api/oauth/agent-key"),
        scope: s("inference:invoke inference:mint_agent_key"),
        ..Default::default()
    });

    // registry/qoder.js
    put("qoder", OAuthConfig {
        openApiBaseUrl: s("https://openapi.qoder.sh"),
        centerBaseUrl: s("https://center.qoder.sh"),
        chatBaseUrl: s("https://api3.qoder.sh"),
        deviceTokenUrl: s("https://openapi.qoder.sh/api/v1/deviceToken/poll"),
        refreshUrl: s("https://center.qoder.sh/algo/api/v3/user/refresh_token"),
        userInfoUrl: s("https://openapi.qoder.sh/api/v1/userinfo"),
        quotaUsageUrl: s("https://openapi.qoder.sh/api/v2/quota/usage"),
        loginUrl: s("https://qoder.com/device/selectAccounts"),
        ..Default::default()
    });

    // registry/qoder-cn.js
    put("qoder-cn", OAuthConfig {
        openApiBaseUrl: s("https://openapi.qoder.com.cn"),
        centerBaseUrl: s("https://gateway.qoder.com.cn"),
        chatBaseUrl: s("https://gateway.qoder.com.cn"),
        deviceTokenUrl: s("https://openapi.qoder.com.cn/api/v1/deviceToken/poll"),
        refreshUrl: s("https://gateway.qoder.com.cn/algo/api/v3/user/refresh_token"),
        userInfoUrl: s("https://openapi.qoder.com.cn/api/v1/userinfo"),
        quotaUsageUrl: s("https://openapi.qoder.com.cn/api/v2/quota/usage"),
        loginUrl: s("https://qoder.com.cn/device/selectAccounts"),
        ..Default::default()
    });

    // registry/trae.js — oauth block; TRAE_CONFIG penuh ada di bawah (bukan spread registry saja).
    put("trae", OAuthConfig {
        clientId: s("ono9krqynydwx5"),
        clientSecret: s("-"),
        platform: s("trae"),
        pollInterval: 1500,
        deviceCodeUrl: s("https://api.marscode.com/cloudide/api/v3/trae/GetLoginGuidance"),
        tokenUrl: s("https://api.marscode.com/cloudide/api/v3/trae/oauth/ExchangeToken"),
        refreshUrl: s("https://api.marscode.com/cloudide/api/v3/trae/oauth/ExchangeToken"),
        userInfoUrl: s("https://api.marscode.com/cloudide/api/v3/trae/GetUserInfo"),
        refresh: s("json"),
        ..Default::default()
    });

    // registry/windsurf.js
    put("windsurf", OAuthConfig {
        clientId: s("3GUryQ7ldAeKEuD2obYnppsnmj58eP5u"),
        clientSecret: s("AIzaSyDsOl-1XpT5err0Tcn0TFFod1H8gVGIycY"),
        authorizeUrl: s("https://identitytoolkit.googleapis.com/v1/accounts:signInWithPassword"),
        tokenUrl: s("https://register.windsurf.com/exa.seat_management_pb.SeatManagementService/RegisterUser"),
        baseUrl: s("https://server.codeium.com"),
        platform: s("windsurf"),
        ..Default::default()
    });

    // registry/xiaomi-mimo.js
    put("xiaomi-mimo", OAuthConfig {
        authorizeUrl: s("https://platform.xiaomimimo.com/authorize"),
        platform: s("u"),
        ..Default::default()
    });

    // registry/zed.js — rsaKeyExchange persis flag registry asal.
    put("zed", OAuthConfig {
        authorizeUrl: s("https://zed.dev/native_app_signin"),
        platform: s("zed"),
        rsaKeyExchange: true,
        ..Default::default()
    });

    // registry/opencode-go.js + opencode-zen.js sama-sama memakai
    // OPENCODE_CONSOLE_OAUTH (shared.js); opencode_console_config() di bawah
    // memuat nilai yang sama persis agar satu sumber nilai.
    put("opencode-go", opencode_console_oauth_block());
    put("opencode-zen", opencode_console_oauth_block());

    m
}

/// Ambil satu entri PROVIDER_OAUTH (copy), kosong bila id tak dikenal — sama seperti spread JS.
pub fn provider_oauth_entry(id: &str) -> OAuthConfig {
    provider_oauth().get(id).cloned().unwrap_or_default()
}

// ── CLAUDE_CONFIG / CODEX_CONFIG / OPENAI_CONFIG (spread PROVIDER_OAUTH apa adanya) ──
pub fn claude_config() -> OAuthConfig { provider_oauth_entry("claude") }
pub fn codex_config() -> OAuthConfig { provider_oauth_entry("codex") }
pub fn openai_config() -> OAuthConfig { provider_oauth_entry("openai") }
pub fn google_ai_plan_config() -> OAuthConfig { provider_oauth_entry("google-ai-plan") }
pub fn github_config() -> OAuthConfig { provider_oauth_entry("github") }
pub fn gitlab_config() -> OAuthConfig { provider_oauth_entry("gitlab") }
pub fn kilocode_config() -> OAuthConfig { provider_oauth_entry("kilocode") }
pub fn cline_config() -> OAuthConfig { provider_oauth_entry("cline") }
pub fn clinepass_config() -> OAuthConfig { provider_oauth_entry("clinepass") }
pub fn codebuddy_config() -> OAuthConfig { provider_oauth_entry("codebuddy-cn") }
pub fn codebuddy_intl_config() -> OAuthConfig { provider_oauth_entry("codebuddy-intl") }
pub fn kimchi_config() -> OAuthConfig { provider_oauth_entry("kimchi") }
pub fn grok_cli_config() -> OAuthConfig { provider_oauth_entry("grok-cli") }
pub fn muse_config() -> OAuthConfig { provider_oauth_entry("muse") }
pub fn glm_oauth_config() -> OAuthConfig { provider_oauth_entry("glm") }

/// GEMINI_CONFIG = { ...GOOGLE_OAUTH_CLIENT, ...PROVIDER_OAUTH["gemini-cli"] }
pub fn gemini_config() -> OAuthConfig {
    let (client_id, client_secret) = google_oauth_client();
    let mut c = provider_oauth_entry("gemini-cli");
    c.clientId = client_id;
    c.clientSecret = client_secret;
    c
}

/// ANTIGRAVITY_CONFIG = { ...ANTIGRAVITY_OAUTH_CLIENT, ...PROVIDER_OAUTH["antigravity"],
///   loadCodeAssistClientMetadata: JSON.stringify(getOAuthClientMetadata()) }
pub fn antigravity_config() -> OAuthConfig {
    let (client_id, client_secret) = antigravity_oauth_client();
    let mut c = provider_oauth_entry("antigravity");
    c.clientId = client_id;
    c.clientSecret = client_secret;
    c
}

/// loadCodeAssistClientMetadata ANTIGRAVITY_CONFIG (string JSON, key order JS: ideType, platform, pluginType).
pub fn antigravity_load_code_assist_client_metadata() -> String {
    serde_json::json!({ "ideType": 9, "platform": oauth_platform_enum(), "pluginType": 2 }).to_string()
}

/// QODER_CONFIG / QODER_CN_CONFIG
pub fn qoder_config() -> OAuthConfig { provider_oauth_entry("qoder") }
pub fn qoder_cn_config() -> OAuthConfig { provider_oauth_entry("qoder-cn") }

/// IFLOW_CONFIG
pub fn iflow_config() -> OAuthConfig { provider_oauth_entry("iflow") }

/// KIRO_CONFIG
pub fn kiro_config() -> OAuthConfig { provider_oauth_entry("kiro") }

/// CURSOR_CONFIG = { ...PROVIDER_OAUTH["cursor"], tokenStoragePaths: {...} }
pub fn cursor_config() -> OAuthConfig { provider_oauth_entry("cursor") }

/// tokenStoragePaths CURSOR_CONFIG (user-reference only).
pub fn cursor_token_storage_paths() -> HashMap<String, String> {
    HashMap::from([
        (s("linux"), s("~/.config/Cursor/User/globalStorage/state.vscdb")),
        (s("macos"), s("/Users/<user>/Library/Application Support/Cursor/User/globalStorage/state.vscdb")),
        (s("windows"), s("%APPDATA%\\Cursor\\User\\globalStorage\\state.vscdb")),
    ])
}

/// KIMI_CONFIG — clientId: env KIMI_CODING_OAUTH_CLIENT_ID || KIMI_OAUTH_CLIENT_ID || registry.
/// KIMI_CODING_CONFIG adalah alias nama yang sama di JS.
pub fn kimi_config() -> OAuthConfig {
    let mut c = provider_oauth_entry("kimi");
    if let Ok(v) = std::env::var("KIMI_CODING_OAUTH_CLIENT_ID") {
        if !v.is_empty() { c.clientId = v; }
    } else if let Ok(v) = std::env::var("KIMI_OAUTH_CLIENT_ID") {
        if !v.is_empty() { c.clientId = v; }
    }
    c
}

/// OPENCODE_CONSOLE_OAUTH (shared.js) — blok oauth bersama opencode-go dan
/// opencode-zen; dipakai provider_oauth() dan opencode_console_config() agar
/// nilai tidak bercabang. Field `server` asal dipetakan ke authorizeUrl
/// (satu-satunya field URL server di OAuthConfig).
fn opencode_console_oauth_block() -> OAuthConfig {
    OAuthConfig {
        clientId: s("opencode-cli"),
        authorizeUrl: s("https://opencode.ai/console"),
        deviceCodeUrl: s("https://opencode.ai/console/auth/device/code"),
        tokenUrl: s("https://opencode.ai/console/auth/device/token"),
        refreshUrl: s("https://opencode.ai/console/auth/device/token"),
        refresh: s("json"),
        refreshLeadMs: 300000,
        userAgent: s("opencode/1.18.31"),
        ..Default::default()
    }
}

/// OPENCODE_CONSOLE_CONFIG = PROVIDER_OAUTH["opencode-go"] = OPENCODE_CONSOLE_OAUTH (shared.js).
pub fn opencode_console_config() -> OAuthConfig {
    opencode_console_oauth_block()
}

/// ZED_HOSTED_CONFIG (literal di oauth.js asal, bukan registry).
pub fn zed_hosted_config() -> OAuthConfig {
    OAuthConfig {
        authorizeUrl: s("https://zed.dev"),
        baseUrl: s("https://cloud.zed.dev"),
        fixedPort: 58443,
        refreshLeadMs: 600000,
        ..Default::default()
    }
}

/// NOUS_CONFIG (literal di oauth.js asal).
pub fn nous_config() -> OAuthConfig {
    OAuthConfig {
        clientId: s("hermes-cli"),
        authorizeUrl: s("https://portal.nousresearch.com"),
        deviceCodeUrl: s("https://portal.nousresearch.com/api/oauth/device/code"),
        tokenUrl: s("https://portal.nousresearch.com/api/oauth/token"),
        refreshUrl: s("https://portal.nousresearch.com/api/oauth/agent-key"),
        baseUrl: s("https://inference-api.nousresearch.com/v1"),
        scope: s("inference:invoke inference:mint_agent_key"),
        ..Default::default()
    }
}

/// AWS_REGION_PATTERN = /^[a-z]{2}-[a-z]+-\d{1,2}$/ — SSRF guard (GHSA-6mwv-4mrm-5p3m).
/// Diimplementasikan manual (tanpa crate regex): dua huruf kecil, '-', satu/lebih huruf
/// kecil, '-', 1-2 digit, ujung-ke-ujung. Jangan longgarkan.
pub const AWS_REGION_PATTERN: &str = "^[a-z]{2}-[a-z]+-\\d{1,2}$";

pub fn aws_region_matches(region: &str) -> bool {
    let lower = |c: char| c.is_ascii_lowercase();
    let bytes = region.as_bytes();
    // pola: [a-z]{2}-[a-z]+-\d{1,2}
    if bytes.len() < 6 { return false; }
    if !lower(region.chars().nth(0).unwrap_or(' ')) || !lower(region.chars().nth(1).unwrap_or(' ')) { return false; }
    let mut i = 2;
    if bytes.get(i) != Some(&b'-') { return false; }
    i += 1;
    let start = i;
    while i < bytes.len() && bytes[i].is_ascii_lowercase() { i += 1; }
    if i == start { return false; }
    if bytes.get(i) != Some(&b'-') { return false; }
    i += 1;
    let digits = &region[i..];
    (digits.len() == 1 || digits.len() == 2) && digits.bytes().all(|b| b.is_ascii_digit())
}

/// assertValidAwsRegion(region) — throw "Invalid region" bila pola tak cocok; return region bila cocok.
pub fn assert_valid_aws_region(region: &str) -> Result<String, String> {
    if !aws_region_matches(region) {
        return Err(s("Invalid region"));
    }
    Ok(region.to_string())
}

/// TRAE_CONFIG (literal di oauth.js asal).
#[derive(Debug, Clone)]
pub struct TraeConfig {
    pub clientId: String,
    pub clientSecret: String,
    pub loginGuidanceUrls: Vec<String>,
    pub apiOrigins: Vec<String>,
    pub exchangeTokenPath: String,
    pub getUserInfoPath: String,
    pub authorizationPath: String,
    pub callbackPath: String,
    pub minAppVersion: String,
    pub defaultAppVersion: String,
    pub defaultAppType: String,
    pub defaultPluginVersion: String,
    pub defaultDeviceId: String,
    pub userAgent: String,
    pub webUrl: String,
    pub authScheme: String,
    pub tokenLifetimeDays: i64,
    pub oauthTimeoutMs: i64,
}

pub fn trae_config() -> TraeConfig {
    TraeConfig {
        clientId: s("ono9krqynydwx5"),
        clientSecret: s("-"),
        loginGuidanceUrls: vec_strs(&[
            "https://api.marscode.com/cloudide/api/v3/trae/GetLoginGuidance",
            "https://api.trae.ai/cloudide/api/v3/trae/GetLoginGuidance",
            "https://www.trae.ai/cloudide/api/v3/trae/GetLoginGuidance",
        ]),
        apiOrigins: vec_strs(&[
            "https://api.marscode.com",
            "https://api.trae.ai",
            "https://www.trae.ai",
            "https://www.marscode.com",
        ]),
        exchangeTokenPath: s("/cloudide/api/v3/trae/oauth/ExchangeToken"),
        getUserInfoPath: s("/cloudide/api/v3/trae/GetUserInfo"),
        authorizationPath: s("/authorization"),
        callbackPath: s("/callback"),
        minAppVersion: s("3.5.54"),
        defaultAppVersion: s("3.5.54"),
        defaultAppType: s("stable"),
        defaultPluginVersion: s("local"),
        defaultDeviceId: s("0"),
        userAgent: s("Trae/1.0.0 antigravity-cockpit-tools"),
        webUrl: s("https://www.trae.ai"),
        authScheme: s("Cloud-IDE-JWT"),
        tokenLifetimeDays: 14,
        oauthTimeoutMs: 600000,
    }
}

/// WINDSURF_CONFIG (literal di oauth.js asal).
#[derive(Debug, Clone)]
pub struct WindsurfConfig {
    pub clientId: String,
    pub authBaseUrl: String,
    pub signInPath: String,
    pub registerApiBaseUrl: String,
    pub registerPath: String,
    pub oneTimeAuthPath: String,
    pub currentUserPath: String,
    pub planStatusPath: String,
    pub userStatusPath: String,
    pub defaultApiServerUrl: String,
    pub firebaseApiKey: String,
    pub callbackPath: String,
    pub userAgent: String,
    pub oauthTimeoutMs: i64,
}

pub fn windsurf_config() -> WindsurfConfig {
    WindsurfConfig {
        clientId: s("3GUryQ7ldAeKEuD2obYnppsnmj58eP5u"),
        authBaseUrl: s("https://www.windsurf.com"),
        signInPath: s("/windsurf/signin"),
        registerApiBaseUrl: s("https://register.windsurf.com"),
        registerPath: s("/exa.seat_management_pb.SeatManagementService/RegisterUser"),
        oneTimeAuthPath: s("/exa.seat_management_pb.SeatManagementService/GetOneTimeAuthToken"),
        currentUserPath: s("/exa.seat_management_pb.SeatManagementService/GetCurrentUser"),
        planStatusPath: s("/exa.seat_management_pb.SeatManagementService/GetPlanStatus"),
        userStatusPath: s("/exa.seat_management_pb.SeatManagementService/GetUserStatus"),
        defaultApiServerUrl: s("https://server.codeium.com"),
        firebaseApiKey: s("AIzaSyDsOl-1XpT5err0Tcn0TFFod1H8gVGIycY"),
        callbackPath: s("/windsurf-auth-callback"),
        userAgent: s("antigravity-cockpit-tools"),
        oauthTimeoutMs: 600000,
    }
}

/// XIAOMI_MIMO_CONFIG (literal di oauth.js asal; platformUrl dari env MIMO_PLATFORM_URL).
pub fn xiaomi_mimo_config() -> OAuthConfig {
    OAuthConfig {
        authorizeUrl: std::env::var("MIMO_PLATFORM_URL").unwrap_or_else(|_| s("https://platform.xiaomimimo.com")),
        baseUrl: s("https://api.xiaomimimo.com/v1"),
        platform: s("mimocode"),
        callbackPath: s("/"),
        refreshLeadMs: 300000,
        ..Default::default()
    }
}

/// OAUTH_TIMEOUT = 300000 (5 menit)
pub const OAUTH_TIMEOUT: i64 = 300000;

/// PROVIDERS (id provider, oauth.js asal) — peta nama → id registry.
pub fn providers_map() -> HashMap<String, String> {
    HashMap::from([
        (s("CLAUDE"), s("claude")), (s("CODEX"), s("codex")), (s("GEMINI"), s("gemini-cli")),
        (s("QODER"), s("qoder")), (s("QODER_CN"), s("qoder-cn")), (s("IFLOW"), s("iflow")),
        (s("ANTIGRAVITY"), s("antigravity")), (s("OPENAI"), s("openai")), (s("GITHUB"), s("github")),
        (s("KIRO"), s("kiro")), (s("CURSOR"), s("cursor")), (s("KIMI"), s("kimi")),
        (s("KIMI_CODING"), s("kimi")), (s("KILOCODE"), s("kilocode")), (s("CLINE"), s("cline")),
        (s("CLINEPASS"), s("clinepass")), (s("GITLAB"), s("gitlab")), (s("CODEBUDDY"), s("codebuddy-cn")),
        (s("CODEBUDDY_INTL"), s("codebuddy-intl")), (s("KIMCHI"), s("kimchi")), (s("GROK_CLI"), s("grok-cli")),
        (s("TRAE"), s("trae")), (s("WINDSURF"), s("windsurf")), (s("GLM"), s("glm")),
        (s("ZED"), s("zed")), (s("NOUS"), s("nous")),
    ])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn aws_region_valid() {
        for r in ["us-east-1", "eu-west-2", "ap-south-1", "cn-north-1"] {
            assert!(aws_region_matches(r), "{r}");
            assert_eq!(assert_valid_aws_region(r).unwrap(), r);
        }
    }

    #[test]
    fn aws_region_rejects_bad() {
        for r in ["", "US-EAST-1", "us-east-1.evil.com", "us-east-1@evil.com", "u-east-1",
                 "usa-east-1", "us-east-123", "us-east-", "us--1", "us_east_1", "us-east-1/x",
                 "1a-east-1", "us-east1", "../us-east-1", "us-east-1 "] {
            assert!(!aws_region_matches(r), "{r:?}");
            assert_eq!(assert_valid_aws_region(r), Err(s("Invalid region")));
        }
    }

    #[test]
    fn opencode_cursor_zed_registry_blocks_restored() {
        let map = provider_oauth();
        let go = map.get("opencode-go").expect("opencode-go in provider_oauth");
        let zen = map.get("opencode-zen").expect("opencode-zen in provider_oauth");
        assert_eq!(go.clientId, "opencode-cli");
        assert_eq!(zen.clientId, go.clientId);
        assert_eq!(zen.deviceCodeUrl, go.deviceCodeUrl);
        assert_eq!(zen.tokenUrl, go.tokenUrl);
        assert_eq!(opencode_console_config().clientId, go.clientId);

        let cursor = provider_oauth_entry("cursor");
        assert_eq!(cursor.dbKeys, vec![
            (s("accessToken"), s("cursorAuth/accessToken")),
            (s("machineId"), s("storage.serviceMachineId")),
        ]);

        let zed = provider_oauth_entry("zed");
        assert!(zed.rsaKeyExchange);
        assert_eq!(zed.platform, "zed");
    }

    #[test]
    fn gemini_antigravity_clients_from_shared() {
        let g = gemini_config();
        assert_eq!(g.clientId, "681255809395-oo8ft2oprdrnp9e3aqf6av3hmdib135j.apps.googleusercontent.com");
        assert_eq!(g.clientSecret, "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");
        assert_eq!(g.scopes.len(), 3);
        let a = antigravity_config();
        assert_eq!(a.clientId, "1071006060591-tmhssin2h21lcre235vtolojh4g403ep.apps.googleusercontent.com");
        assert_eq!(a.scopes.len(), 5);
        assert!(antigravity_load_code_assist_client_metadata().contains("\"ideType\":9"));
    }
}
