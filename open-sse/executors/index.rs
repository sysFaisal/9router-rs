//! Port dari 9router `open-sse/executors/index.js` (slice Agent E Fase 4).
//!
//! Struktur map provider -> executor khusus dipertahankan mengikuti asal
//! supaya executor khusus bisa ditambah tanpa mengubah API `get_executor`.
//! Untuk slice ini semua provider jatuh ke [`default::DefaultExecutor`]
//! (sama seperti `getExecutor` asal untuk provider tanpa entri khusus);
//! map khusus masih kosong — tambahkan entri di [`SPECIALIZED_PROVIDERS`]
//! saat executor khusus (kiro, cursor, ...) diport, tanpa mengubah signature
//! publik.
//!
//! Tree root area ini adalah file ini sendiri; koordinator mendaftarkannya
//! di `src/main.rs` sebagai:
//!
//! ```ignore
//! #[path = "../open-sse/executors/index.rs"]
//! pub mod open_sse_executors;
//! ```
//!
//! Path publik hasil deklarasi: `crate::open_sse_executors::default::...`,
//! `crate::open_sse_executors::base::...`, `crate::open_sse_executors::get_executor`.
//!
//! Catatan kontrak: trait `ChatExecutor` chatCore memakai `async fn` di trait
//! sehingga tidak dyn-compatible (`Box<dyn ChatExecutor>` tidak bisa dibuat).
//! Karena itu `get_executor` mengembalikan enum konkret [`Executor`] yang
//! mengimplementasikan trait yang sama; pemanggil generik
//! (`handle_chat_core<E: ChatExecutor>(&executor, ...)`) tidak berubah.

#![allow(dead_code)]

use std::collections::HashMap;
use std::sync::Mutex;

use serde_json::Value as JsonValue;

#[path = "base.rs"]
pub mod base;

#[path = "default.rs"]
pub mod default_executor;

#[path = "ollama-local.rs"]
pub mod ollama_local;

#[path = "azure.rs"]
pub mod azure;

#[path = "claude.rs"]
pub mod claude;

#[path = "mistral.rs"]
pub mod mistral;

#[path = "kimi.rs"]
pub mod kimi;

#[path = "xiaomi-tokenplan.rs"]
pub mod xiaomi_tokenplan;

#[path = "gemini-cli.rs"]
pub mod gemini_cli_executor;

#[path = "chatgpt.rs"]
pub mod chatgpt;

#[path = "iflow.rs"]
pub mod iflow;

#[path = "kimchi.rs"]
pub mod kimchi;

#[path = "minimax-code.rs"]
pub mod minimax_code;

#[path = "vertex.rs"]
pub mod vertex;

#[path = "commandcode.rs"]
pub mod commandcode;

#[path = "codebuddy-cn.rs"]
pub mod codebuddy_cn;

#[path = "codebuddy-intl.rs"]
pub mod codebuddy_intl;

#[path = "mimo-free.rs"]
pub mod mimo_free;

#[path = "xiaomi-mimo.rs"]
pub mod xiaomi_mimo;

// ponytail (koordinator): helper akun MiMo (`shared/mimoAccount.js`) dipakai
// xiaomi-mimo — dideklarasikan SATU tempat di tree-root executors ini agar
// terkompilasi untuk slice ini; hoist ke deklarasi crate root bila pemakai
// lain (usage endpoint) masuk. Path: `crate::open_sse_executors::mimo_account`.
#[path = "../shared/mimoAccount.rs"]
pub mod mimo_account;

#[path = "github.rs"]
pub mod github;

#[path = "zed.rs"]
pub mod zed;

// AWS constants/credentials/sigv4/eventstream terdaftar sekali di crate root
// (`open_sse_config_aws_constants`, `open_sse_shared_aws_credentials`,
// `open_sse_utils_aws_sigv4`, `open_sse_utils_aws_event_stream`).

#[path = "bedrock.rs"]
pub mod bedrock;

#[path = "trae.rs"]
pub mod trae;

#[path = "opencode-go.rs"]
pub mod opencode_go;

#[path = "opencode-zen.rs"]
pub mod opencode_zen;

#[path = "opencode.rs"]
pub mod opencode;

// providers/models/helpers.rs terdaftar sekali di crate root (`open_sse_providers_models_helpers`).



#[path = "windsurf.rs"]
pub mod windsurf;

#[path = "uc-web.rs"]
pub mod uc_web;

#[path = "veoaifree-web.rs"]
pub mod veoaifree_web;

#[path = "perplexity-web.rs"]
pub mod perplexity_web;

#[path = "grok-cli.rs"]
pub mod grok_cli;

// ponytail (koordinator): config grok-cli (`open-sse/config/grokCli.rs`),
// slice providerModels (`open-sse/config/providerModels.rs`, HANYA
// `getModelUpstreamId` + helper murninya), dan `MEMORY_CONFIG`
// (`open-sse/config/runtimeConfig.rs`) belum terdaftar di `src/main.rs`
// (runtimeConfig sudah dideklarasikan lokal di `executors/opencode.rs`
// sebagai modul `runtime_config` — modul yang sama TIDAK boleh
// dideklarasikan ulang di sini). Deklarasikan SATU kali lokal di
// tree-root ini agar `grok-cli.rs` bisa import via
// `super::grok_cli_config` / `super::provider_models` /
// `super::runtime_config_grokcli`; hoist ke deklarasi crate root
// (`open_sse_config_grok_cli`, `open_sse_config_provider_models`,
// `open_sse_config_runtime_config`) saat koordinator menata dan
// menyatukan deklarasi runtimeConfig.
#[path = "../config/grokCli.rs"]
pub mod grok_cli_config;

#[path = "../config/providerModels.rs"]
pub mod provider_models;

#[path = "../config/runtimeConfig.rs"]
pub mod runtime_config_grokcli;

#[path = "google-ai-plan.rs"]
pub mod google_ai_plan;

// ponytail (koordinator): modul service Google AI Plan + DPoP + dedup refresh
// belum terdaftar di `src/main.rs` — dideklarasikan SATU kali lokal di
// tree-root executors ini agar terkompilasi untuk slice ini; hoist ke
// deklarasi crate root (`open_sse_utils_dpop`,
// `open_sse_services_google_ai_plan_auth`,
// `open_sse_services_token_refresh_dedup`) di main.rs saat koordinator menata.
// Path: `crate::open_sse_executors::open_sse_utils_dpop`,
// `crate::open_sse_executors::open_sse_services_google_ai_plan_auth`,
// `crate::open_sse_executors::open_sse_services_token_refresh_dedup`.
#[path = "../utils/dpop.rs"]
pub mod open_sse_utils_dpop;

#[path = "../services/googleAiPlanAuth.rs"]
pub mod open_sse_services_google_ai_plan_auth;

#[path = "../services/tokenRefresh/dedup.rs"]
pub mod open_sse_services_token_refresh_dedup;

#[path = "muse-web.rs"]
pub mod muse_web;

#[path = "antigravity.rs"]
pub mod antigravity;

// ponytail (koordinator): modul antigravity (config appConstants,
// defaultThinkingSignature, runtimeConfig HTTP_STATUS/timeout, service
// antigravity429Guard, util geminiLongDecode) belum terdaftar di
// `src/main.rs` — dideklarasikan SATU kali lokal di tree-root executors
// ini agar `antigravity.rs` bisa import via `super::app_constants` /
// `super::antigravity_429_guard` / `super::gemini_long_decode` /
// `super::default_thinking_signature` /
// `super::runtime_config_antigravity`; hoist ke deklarasi crate root
// (`open_sse_config_app_constants`, `open_sse_config_default_thinking_signature`,
// `open_sse_services_antigravity_429_guard`, `open_sse_utils_gemini_long_decode`)
// di main.rs saat koordinator menata. CATATAN: `runtimeConfig.rs` sudah
// dideklarasikan lokal di `executors/opencode.rs` (modul `runtime_config`)
// dan di tree-root ini untuk grok-cli (`runtime_config_grokcli`) — file
// yang sama TIDAK boleh dideklarasikan ulang; deklarasi
// `runtime_config_antigravity` di bawah memuat file yang sama untuk
// potongan HTTP_STATUS/STREAM_FIRST_CHUNK_TIMEOUT_MS yang dipakai
// antigravity (nilai identik asal; koordinator satukan saat hoist).
// Path: `crate::open_sse_executors::app_constants`,
// `crate::open_sse_executors::default_thinking_signature`,
// `crate::open_sse_executors::antigravity_429_guard`,
// `crate::open_sse_executors::gemini_long_decode`,
// `crate::open_sse_executors::runtime_config_antigravity`.
#[path = "../config/appConstants.rs"]
pub mod app_constants;

#[path = "../config/defaultThinkingSignature.rs"]
pub mod default_thinking_signature;

#[path = "../services/antigravity429Guard.rs"]
pub mod antigravity_429_guard;

#[path = "../utils/geminiLongDecode.rs"]
pub mod gemini_long_decode;

#[path = "../config/runtimeConfig.rs"]
pub mod runtime_config_antigravity;

// ponytail (koordinator): util SSE (`open-sse/utils/sse.rs`,
// `open-sse/utils/sseConstants.rs`) belum terdaftar di `src/main.rs` —
// dideklarasikan SATU kali lokal di tree-root ini (pola batch proxyFetch)
// agar `perplexity-web.rs` bisa import via `super::open_sse_utils_sse` /
// `super::open_sse_utils_sse_constants`. Hoist ke deklarasi crate root
// (`open_sse_utils_sse`, `open_sse_utils_sse_constants`) di main.rs saat
// koordinator menata; lalu ganti path import di perplexity-web.rs.
#[path = "../utils/sse.rs"]
pub mod open_sse_utils_sse;

#[path = "../utils/sseConstants.rs"]
pub mod open_sse_utils_sse_constants;

// ponytail (koordinator): util klasifikasi browser (bukan executor, tanpa
// varian Executor/SPECIALIZED_PROVIDERS) — dideklarasikan lokal di sini agar
// terkompilasi untuk slice ini; hoist ke deklarasi crate root bila perlu.
#[path = "browserExecutableCheck.rs"]
pub mod browser_executable_check;

// ponytail (koordinator): helper state machine done-terminator DeepSeek Web
// (bukan executor, tanpa varian Executor/SPECIALIZED_PROVIDERS/get_executor
// arm) — dideklarasikan lokal di sini agar terkompilasi untuk slice ini;
// hoist ke deklarasi crate root bila executor deepseek-web diport.
#[path = "deepseek-web-done-terminator.rs"]
pub mod deepseek_web_done_terminator;

// ponytail (koordinator): bridge/helper client-tool Grok Web (bukan executor,
// tanpa varian Executor/SPECIALIZED_PROVIDERS/get_executor arm) —
// dideklarasikan lokal SATU tempat di sini agar terkompilasi untuk slice ini;
// hoist ke deklarasi crate root (`open_sse_executors_grok_web_tools`) di
// src/main.rs bila executor grok-web diport.
#[path = "grok-web-tools.rs"]
pub mod grok_web_tools;

// ponytail (koordinator): helper tool-mode web-cookie (bukan provider
// executor, tanpa varian Executor/SPECIALIZED_PROVIDERS/get_executor
// arm) — dideklarasikan lokal di sini agar terkompilasi untuk slice ini;
// hoist ke deklarasi crate root (`open_sse_executors_chatgpt_web_tools`)
// di src/main.rs bila executor chatgpt-web/gemini-web diport.
#[path = "chatgptWebTools.rs"]
pub mod chatgpt_web_tools;

// ponytail (koordinator): executor grok-web + util/service-nya
// (`zstdCompat`, `webCookieAuth`, `grokTlsClient`):
// - util/service dideklarasikan SATU tempat di tree-root ini agar
//   terkompilasi (`crate::open_sse_executors::open_sse_utils_zstd_compat`,
//   `...::open_sse_utils_web_cookie_auth`,
//   `...::open_sse_services_grok_tls_client`) — hoist ke deklarasi
//   crate-root di `src/main.rs` saat koordinator menata; lalu ganti path
//   import di `grok-web.rs` (dan pemakai lain seperti muse-web).
// - executornya terdaftar di bawah sebagai varian/arms + entri
//   `SPECIALIZED_PROVIDERS`/`get_executor` persis key map asal
//   `index.js:66` (`"grok-web": new GrokWebExecutor()`).
#[path = "../utils/zstdCompat.rs"]
pub mod open_sse_utils_zstd_compat;

#[path = "../utils/webCookieAuth.rs"]
pub mod open_sse_utils_web_cookie_auth;

#[path = "../services/grokTlsClient.rs"]
pub mod open_sse_services_grok_tls_client;

#[path = "grok-web.rs"]
pub mod grok_web;

// ponytail (worker batch4 TEMP): deklarasi lokal sementara tiga executor
// web + submodulnya agar terkompilasi untuk test slice ini. Koordinator:
// hoist ke deklarasi crate root (`open_sse_executors_chatgpt_web`,
// `open_sse_executors_gemini_web`, `open_sse_executors_deepseek_web` +
// varian Executor/SPECIALIZED_PROVIDERS/get_executor) di src/main.rs.
#[path = "chatgpt-web.rs"]
pub mod chatgpt_web;
#[path = "cursor.rs"]
pub mod cursor_executor;

#[path = "kiro.rs"]
pub mod kiro_executor;

#[path = "codex.rs"]
pub mod codex_executor;

#[path = "qoder.rs"]
pub mod qoder_executor;

#[path = "devin-cli.rs"]
pub mod devin_cli_executor;


#[path = "gemini-web.rs"]
pub mod gemini_web;

#[path = "deepseek-web.rs"]
pub mod deepseek_web;

// zedAuth terdaftar sekali di crate root (`open_sse_shared_zed_auth`).

// streamHelpers dan providers/shared terdaftar sekali di crate root
// (`open_sse_utils_stream_helpers`, `open_sse_providers_shared`).

// proxyFetch, tokenRefresh, dan commandCodeHeaders terdaftar sekali
// di crate root (`open_sse_utils_proxy_fetch`,
// `open_sse_services_token_refresh`, `open_sse_shared_command_code_headers`).

pub use base::BaseExecutor;
pub use default_executor::DefaultExecutor;
pub use ollama_local::OllamaLocalExecutor;
pub use azure::AzureExecutor;
pub use claude::ClaudeExecutor;
pub use mistral::MistralExecutor;
pub use kimi::KimiExecutor;
pub use xiaomi_tokenplan::XiaomiTokenplanExecutor;
pub use gemini_cli_executor::GeminiCliExecutor;
pub use chatgpt::ChatGptExecutor;
pub use iflow::IFlowExecutor;
pub use kimchi::KimchiExecutor;
pub use minimax_code::MinimaxCodeExecutor;
pub use vertex::VertexExecutor;
pub use commandcode::CommandCodeExecutor;
pub use codebuddy_cn::CodeBuddyExecutor;
pub use codebuddy_intl::CodeBuddyIntlExecutor;
pub use mimo_free::MimoFreeExecutor;
pub use xiaomi_mimo::XiaomiMimoExecutor;
pub use zed::ZedExecutor;
pub use github::GithubExecutor;
pub use bedrock::BedrockExecutor;
pub use trae::TraeExecutor;
pub use opencode_go::OpenCodeGoExecutor;
pub use opencode_zen::OpenCodeZenExecutor;
pub use opencode::OpenCodeExecutor;
pub use windsurf::WindsurfExecutor;
pub use uc_web::UcWebExecutor;
pub use veoaifree_web::VeoAiFreeWebExecutor;
pub use perplexity_web::PerplexityWebExecutor;
pub use grok_cli::GrokCliExecutor;
pub use google_ai_plan::GoogleAiPlanExecutor;
pub use muse_web::MuseWebExecutor;
pub use antigravity::AntigravityExecutor;
pub use grok_web::GrokWebExecutor;
pub use deepseek_web::DeepSeekWebExecutor;
pub use gemini_web::GeminiWebExecutor;
pub use chatgpt_web::ChatGptWebExecutor;
pub use devin_cli_executor::DevinCliExecutor;
pub use qoder_executor::QoderExecutor;
pub use codex_executor::CodexExecutor;
pub use kiro_executor::KiroExecutor;
pub use cursor_executor::CursorExecutor;

/// Alias nama modul JS (`./default.js`) di dalam tree ini.
pub use default_executor as default;

/// Provider dengan executor khusus (map `executors` di index.js asal).
/// Key persis map JS asal: `azure`, `claude`, `ollama-local`
/// (index.js baris 46, 47, 78). Tambahkan entri lain saat executornya diport.
///
/// ponytail: isi bertahap mengikuti executor yang terport (kiro/cursor/dll. Fase 4+).
pub const SPECIALIZED_PROVIDERS: &[&str] = &[
    "azure",
    "claude",
    "ollama-local",
    "mistral",
    "kimi",
    "xiaomi-tokenplan",
    "gemini-cli",
    "chatgpt",
    "iflow",
    "kimchi",
    "minimax-code",
    "minimax-code-global",
    "vertex",
    "vertex-partner",
    "commandcode",
    "codebuddy-cn",
    "codebuddy-intl",
    "mimo-free",
    "mmf",
    "xiaomi-mimo",
    "github",
    "zed",
    "bedrock",
    "br",
    "bedrock-xai",
    "brx",
    "trae",
    "windsurf",
    "opencode-go",
    "opencode-zen",
    "opencode",
    "veoaifree-web",
    "uc-web",
    "perplexity-web",
    "google-ai-plan",
    "muse-web",
    "antigravity",
    "grok-cli",
    "gcli",
    "gb",
    "grok-web",
    "devin-cli",
    "chatgpt-web",
    "gemini-web",
    "deepseek-web",
    "cu",
    "cursor",
    "codex",
    "kiro",
    "qoder-cn",
    "qoder",
];

/// `hasSpecializedExecutor(provider)`.
pub fn has_specialized_executor(provider: &str) -> bool {
    SPECIALIZED_PROVIDERS.contains(&provider)
}

/// Executor konkret yang dipetakan dari provider seperti `getExecutor` asal.
/// Varian khusus ditambahkan saat executornya diport; menambah varian tidak
/// mengubah signature `get_executor`.
#[derive(Clone)]
pub enum Executor {
    Default(DefaultExecutor),
    /// `new OllamaLocalExecutor()` (index.js: `"ollama-local"`).
    OllamaLocal(OllamaLocalExecutor),
    /// `new AzureExecutor()` (index.js: `azure`).
    Azure(AzureExecutor),
    /// `new ClaudeExecutor()` (index.js: `claude`).
    Claude(ClaudeExecutor),
    /// `new MistralExecutor()` (index.js: `mistral`).
    Mistral(MistralExecutor),
    /// `new KimiExecutor()` (index.js: `kimi`).
    Kimi(KimiExecutor),
    /// `new XiaomiTokenplanExecutor()` (index.js: `xiaomi-tokenplan`).
    XiaomiTokenplan(XiaomiTokenplanExecutor),
    /// `new GeminiCLIExecutor()` (index.js: `gemini-cli`).
    GeminiCli(GeminiCliExecutor),
    /// `new ChatGptExecutor()` (index.js: `chatgpt`).
    ChatGpt(ChatGptExecutor),
    /// `new IFlowExecutor()` (index.js: `iflow`).
    Iflow(IFlowExecutor),
    /// `new KimchiExecutor()` (index.js: `kimchi`).
    Kimchi(KimchiExecutor),
    /// `new MinimaxCodeExecutor("minimax-code")` (index.js).
    MinimaxCode(MinimaxCodeExecutor),
    /// `new MinimaxCodeExecutor("minimax-code-global")` (index.js).
    MinimaxCodeGlobal(MinimaxCodeExecutor),
    /// `new VertexExecutor("vertex")` (index.js).
    Vertex(VertexExecutor),
    /// `new VertexExecutor("vertex-partner")` (index.js).
    VertexPartner(VertexExecutor),
    /// `new CommandCodeExecutor()` (index.js).
    CommandCode(CommandCodeExecutor),
    /// `new CodeBuddyExecutor()` (index.js: `codebuddy-cn`).
    CodeBuddyCn(CodeBuddyExecutor),
    /// `new CodeBuddyIntlExecutor()` (index.js: `codebuddy-intl`).
    CodeBuddyIntl(CodeBuddyIntlExecutor),
    /// `new MimoFreeExecutor()` (index.js: `mimo-free`).
    MimoFree(MimoFreeExecutor),
    /// `new MimoFreeExecutor()` (index.js: alias `mmf`).
    MimoFreeAlias(MimoFreeExecutor),
    /// `new XiaomiMimoExecutor()` (index.js: `xiaomi-mimo`).
    XiaomiMimo(XiaomiMimoExecutor),
    /// `new GithubExecutor()` (index.js: `github`).
    Github(GithubExecutor),
    /// `new ZedExecutor()` (index.js: `zed`).
    Zed(ZedExecutor),
    /// `new BedrockExecutor("bedrock")` (index.js: `bedrock`).
    Bedrock(BedrockExecutor),
    /// `new BedrockExecutor()` default `"bedrock"` (index.js alias `br`).
    BedrockAlias(BedrockExecutor),
    /// `new BedrockExecutor("bedrock-xai")` (index.js: `bedrock-xai`).
    BedrockXai(BedrockExecutor),
    /// `new BedrockExecutor("bedrock-xai")` (index.js alias `brx`).
    BedrockXaiAlias(BedrockExecutor),
    /// `new TraeExecutor()` (index.js: `trae`).
    Trae(TraeExecutor),
    /// `new WindsurfExecutor()` (index.js: `windsurf`).
    Windsurf(WindsurfExecutor),
    /// `new OpenCodeGoExecutor()` (index.js: `opencode-go`).
    OpenCodeGo(OpenCodeGoExecutor),
    /// `new OpenCodeZenExecutor()` (index.js: `opencode-zen`).
    OpenCodeZen(OpenCodeZenExecutor),
    /// `new OpenCodeExecutor()` (index.js: `opencode`).
    OpenCode(OpenCodeExecutor),
    /// `new UcWebExecutor()` (index.js: `uc-web`).
    UcWeb(UcWebExecutor),
    /// `new VeoAiFreeWebExecutor()` (index.js: `veoaifree-web`).
    VeoAiFreeWeb(VeoAiFreeWebExecutor),
    /// `new PerplexityWebExecutor()` (index.js: `perplexity-web`).
    PerplexityWeb(PerplexityWebExecutor),
    /// `new GoogleAiPlanExecutor()` (index.js: `google-ai-plan`).
    GoogleAiPlan(GoogleAiPlanExecutor),
    /// `new MuseWebExecutor()` (index.js: `muse-web`).
    MuseWeb(MuseWebExecutor),
    /// `new AntigravityExecutor()` (index.js: `antigravity`).
    Antigravity(AntigravityExecutor),
    /// `new GrokCliExecutor()` (index.js: `grok-cli`).
    GrokCli(GrokCliExecutor),
    /// `new GrokCliExecutor()` (index.js alias `gcli`).
    GrokCliAlias(GrokCliExecutor),
    /// `new GrokCliExecutor()` (index.js alias `gb`).
    GrokCliGb(GrokCliExecutor),
    /// `new GrokWebExecutor()` (index.js: `grok-web`).
    GrokWeb(GrokWebExecutor),
    /// `new QoderExecutor()` (index.js batch4).
    Qoder(QoderExecutor),
    /// `new QoderExecutor()` (index.js batch4).
    QoderCn(QoderExecutor),
    /// `new KiroExecutor()` (index.js batch4).
    Kiro(KiroExecutor),
    /// `new CodexExecutor()` (index.js batch4).
    Codex(CodexExecutor),
    /// `new CursorExecutor()` (index.js batch4).
    Cursor(CursorExecutor),
    /// `new CursorExecutor()` (index.js batch4).
    CursorAlias(CursorExecutor),
    /// `new DeepSeekWebExecutor()` (index.js batch4).
    DeepseekWeb(DeepSeekWebExecutor),
    /// `new GeminiWebExecutor()` (index.js batch4).
    GeminiWeb(GeminiWebExecutor),
    /// `new ChatGptWebExecutor()` (index.js batch4).
    ChatgptWeb(ChatGptWebExecutor),
    /// `new DevinCliExecutor()` (index.js batch4).
    DevinCli(DevinCliExecutor),
    /// Fallback untuk provider tanpa executor khusus — sama dengan
    /// `DefaultExecutor(provider)` asal (`getExecutor` fallback).
    Fallback(DefaultExecutor),
}

impl Executor {
    pub fn provider(&self) -> &str {
        match self {
            Executor::Default(e) => e.provider.as_str(),
            Executor::OllamaLocal(e) => e.get_provider(),
            Executor::Azure(e) => e.get_provider(),
            Executor::Claude(e) => e.get_provider(),
            Executor::Mistral(e) => e.get_provider(),
            Executor::Kimi(e) => e.get_provider(),
            Executor::XiaomiTokenplan(e) => e.get_provider(),
            Executor::GeminiCli(e) => e.get_provider(),
            Executor::ChatGpt(e) => e.get_provider(),
            Executor::Iflow(e) => e.get_provider(),
            Executor::Kimchi(e) => e.get_provider(),
            Executor::MinimaxCode(e) => e.get_provider(),
            Executor::MinimaxCodeGlobal(e) => e.get_provider(),
            Executor::Vertex(e) => e.get_provider(),
            Executor::VertexPartner(e) => e.get_provider(),
            Executor::CommandCode(e) => e.get_provider(),
            Executor::CodeBuddyCn(e) => e.get_provider(),
            Executor::CodeBuddyIntl(e) => e.get_provider(),
            Executor::MimoFree(e) => e.get_provider(),
            Executor::MimoFreeAlias(e) => e.get_provider(),
            Executor::XiaomiMimo(e) => e.get_provider(),
            Executor::Github(e) => e.get_provider(),
            Executor::Zed(e) => e.get_provider(),
            Executor::Bedrock(e) => e.get_provider(),
            Executor::BedrockAlias(e) => e.get_provider(),
            Executor::BedrockXai(e) => e.get_provider(),
            Executor::BedrockXaiAlias(e) => e.get_provider(),
            Executor::Trae(e) => e.get_provider(),
            Executor::Windsurf(e) => e.get_provider(),
            Executor::OpenCodeGo(e) => e.get_provider(),
            Executor::OpenCodeZen(e) => e.get_provider(),
            Executor::OpenCode(e) => e.get_provider(),
            Executor::UcWeb(e) => e.get_provider(),
            Executor::VeoAiFreeWeb(e) => e.get_provider(),
            Executor::PerplexityWeb(e) => e.get_provider(),
            Executor::GoogleAiPlan(e) => e.get_provider(),
            Executor::MuseWeb(e) => e.get_provider(),
            Executor::Antigravity(e) => e.get_provider(),
            Executor::GrokCli(e) => e.get_provider(),
            Executor::GrokCliAlias(e) => e.get_provider(),
            Executor::GrokCliGb(e) => e.get_provider(),
            Executor::GrokWeb(e) => e.get_provider(),
            Executor::DevinCli(e) => e.get_provider(),
            Executor::ChatgptWeb(e) => e.get_provider(),
            Executor::GeminiWeb(e) => e.get_provider(),
            Executor::DeepseekWeb(e) => e.get_provider(),
            Executor::CursorAlias(e) => e.get_provider(),
            Executor::Cursor(e) => e.get_provider(),
            Executor::Codex(e) => e.get_provider(),
            Executor::Kiro(e) => e.get_provider(),
            Executor::QoderCn(e) => e.get_provider(),
            Executor::Qoder(e) => e.get_provider(),
            Executor::Fallback(e) => e.provider.as_str(),
        }
    }

    /// `executor.noAuth` asal (flag `noAuth` transport registry, dibaca
    /// `BaseExecutor::new`). Varian tanpa `base`/`inner` publik memakai
    /// flag registry providernya sendiri; Varian
    /// `Fallback`/`Default` memakai `base.no_auth`.
    pub fn no_auth(&self) -> bool {
        match self {
            Executor::Default(e) => e.base.no_auth,
            Executor::OllamaLocal(e) => e.inner.base.no_auth,
            Executor::Azure(e) => e.inner.base.no_auth,
            Executor::Claude(e) => e.inner.base.no_auth,
            Executor::Mistral(e) => e.inner.base.no_auth,
            Executor::Kimi(e) => e.inner.base.no_auth,
            Executor::XiaomiTokenplan(e) => e.inner.base.no_auth,
            Executor::GeminiCli(e) => e.base.no_auth,
            Executor::ChatGpt(e) => e.base.no_auth,
            Executor::Iflow(e) => e.base.no_auth,
            Executor::Kimchi(e) => e.inner.base.no_auth,
            Executor::MinimaxCode(e) => e.inner.base.no_auth,
            Executor::MinimaxCodeGlobal(e) => e.inner.base.no_auth,
            Executor::Vertex(e) => e.base.no_auth,
            Executor::VertexPartner(e) => e.base.no_auth,
            Executor::CommandCode(e) => e.base.no_auth,
            Executor::CodeBuddyCn(e) => e.inner.base.no_auth,
            Executor::CodeBuddyIntl(e) => e.inner.base.no_auth,
            Executor::MimoFree(e) => e.base.no_auth,
            Executor::MimoFreeAlias(e) => e.base.no_auth,
            Executor::XiaomiMimo(e) => e.inner.base.no_auth,
            Executor::Github(e) => e.base.no_auth,
            Executor::Zed(e) => e.base.no_auth,
            Executor::Bedrock(e) => e.base.no_auth,
            Executor::BedrockAlias(e) => e.base.no_auth,
            Executor::BedrockXai(e) => e.base.no_auth,
            Executor::BedrockXaiAlias(e) => e.base.no_auth,
            Executor::Trae(e) => e.base.no_auth,
            Executor::Windsurf(e) => e.base.no_auth,
            Executor::OpenCodeGo(e) => e.inner.base.no_auth,
            Executor::OpenCodeZen(e) => e.inner.base.no_auth,
            Executor::OpenCode(e) => e.inner.base.no_auth,
            Executor::UcWeb(e) => e.base.no_auth,
            Executor::VeoAiFreeWeb(e) => e.base.no_auth,
            Executor::PerplexityWeb(e) => e.base.no_auth,
            Executor::GoogleAiPlan(e) => e.base.no_auth,
            Executor::MuseWeb(e) => e.base.no_auth,
            Executor::Antigravity(e) => e.base.no_auth,
            Executor::GrokCli(e) => e.base.no_auth,
            Executor::GrokCliAlias(e) => e.base.no_auth,
            Executor::GrokCliGb(e) => e.base.no_auth,
            Executor::GrokWeb(e) => e.base.no_auth,
            Executor::DevinCli(e) => e.base.no_auth,
            Executor::ChatgptWeb(e) => e.base.no_auth,
            Executor::GeminiWeb(e) => e.base.no_auth,
            Executor::DeepseekWeb(e) => e.base.no_auth,
            Executor::CursorAlias(e) => e.base.no_auth,
            Executor::Cursor(e) => e.base.no_auth,
            Executor::Codex(e) => e.base.no_auth,
            Executor::Kiro(e) => e.base.no_auth,
            Executor::QoderCn(e) => e.base.no_auth,
            Executor::Qoder(e) => e.base.no_auth,
            Executor::Fallback(e) => e.base.no_auth,
        }
    }

    /// `executor.refreshCredentials(credentials, log)` asal — dispatch
    /// seragam: varian dengan override memanggil method-nya sendiri;
    /// varian lain jatuh ke `BaseExecutor::refresh_credentials` (`None`,
    /// persis base JS). `QoderExecutor::refresh_credentials` sync tanpa
    /// argumen (selalu `None`) dipetakan apa adanya.
    pub async fn refresh_credentials(&self, credentials: &JsonValue) -> Option<JsonValue> {
        match self {
            Executor::Default(e) => e.refresh_credentials(credentials).await,
            Executor::GeminiCli(e) => e.refresh_credentials(credentials).await,
            Executor::ChatGpt(e) => e.refresh_credentials(credentials).await,
            Executor::MinimaxCode(e) => e.refresh_credentials(credentials).await,
            Executor::MinimaxCodeGlobal(e) => e.refresh_credentials(credentials).await,
            Executor::Vertex(e) => e.refresh_credentials(credentials).await,
            Executor::VertexPartner(e) => e.refresh_credentials(credentials).await,
            Executor::Github(e) => e.refresh_credentials(credentials).await,
            Executor::Zed(e) => e.refresh_credentials(credentials).await,
            Executor::Trae(e) => e.refresh_credentials(credentials).await,
            Executor::Windsurf(e) => e.refresh_credentials(credentials).await,
            Executor::GoogleAiPlan(e) => e.refresh_credentials(credentials).await,
            Executor::Antigravity(e) => e.refresh_credentials(credentials).await,
            Executor::GrokCli(e) => e.refresh_credentials(credentials).await,
            Executor::GrokCliAlias(e) => e.refresh_credentials(credentials).await,
            Executor::GrokCliGb(e) => e.refresh_credentials(credentials).await,
            Executor::Qoder(e) => e.refresh_credentials(),
            Executor::QoderCn(e) => e.refresh_credentials(),
            Executor::Kiro(e) => e.refresh_credentials(credentials).await,
            Executor::Codex(e) => e.refresh_credentials(credentials).await,
            Executor::Cursor(e) => e.refresh_credentials(credentials).await,
            Executor::CursorAlias(e) => e.refresh_credentials(credentials).await,
            Executor::Fallback(e) => e.refresh_credentials(credentials).await,
            Executor::OllamaLocal(e) => e.inner.base.refresh_credentials(credentials).await,
            Executor::Azure(e) => e.inner.base.refresh_credentials(credentials).await,
            Executor::Claude(e) => e.inner.base.refresh_credentials(credentials).await,
            Executor::Mistral(e) => e.inner.base.refresh_credentials(credentials).await,
            Executor::Kimi(e) => e.inner.base.refresh_credentials(credentials).await,
            Executor::XiaomiTokenplan(e) => e.inner.base.refresh_credentials(credentials).await,
            Executor::Iflow(e) => e.base.refresh_credentials(credentials).await,
            Executor::Kimchi(e) => e.inner.base.refresh_credentials(credentials).await,
            Executor::CommandCode(e) => e.base.refresh_credentials(credentials).await,
            Executor::CodeBuddyCn(e) => e.inner.base.refresh_credentials(credentials).await,
            Executor::CodeBuddyIntl(e) => e.inner.base.refresh_credentials(credentials).await,
            Executor::MimoFree(e) => e.base.refresh_credentials(credentials).await,
            Executor::MimoFreeAlias(e) => e.base.refresh_credentials(credentials).await,
            Executor::XiaomiMimo(e) => e.inner.base.refresh_credentials(credentials).await,
            Executor::Bedrock(e) => e.base.refresh_credentials(credentials).await,
            Executor::BedrockAlias(e) => e.base.refresh_credentials(credentials).await,
            Executor::BedrockXai(e) => e.base.refresh_credentials(credentials).await,
            Executor::BedrockXaiAlias(e) => e.base.refresh_credentials(credentials).await,
            Executor::OpenCodeGo(e) => e.inner.base.refresh_credentials(credentials).await,
            Executor::OpenCodeZen(e) => e.inner.base.refresh_credentials(credentials).await,
            Executor::OpenCode(e) => e.inner.base.refresh_credentials(credentials).await,
            Executor::UcWeb(e) => e.base.refresh_credentials(credentials).await,
            Executor::VeoAiFreeWeb(e) => e.base.refresh_credentials(credentials).await,
            Executor::PerplexityWeb(e) => e.base.refresh_credentials(credentials).await,
            Executor::MuseWeb(e) => e.base.refresh_credentials(credentials).await,
            Executor::GrokWeb(e) => e.base.refresh_credentials(credentials).await,
            Executor::DevinCli(e) => e.base.refresh_credentials(credentials).await,
            Executor::ChatgptWeb(e) => e.base.refresh_credentials(credentials).await,
            Executor::GeminiWeb(e) => e.base.refresh_credentials(credentials).await,
            Executor::DeepseekWeb(e) => e.base.refresh_credentials(credentials).await,
        }
    }
}

impl crate::open_sse_handlers::chat_core::ChatExecutor for Executor {
    async fn execute_streaming(
        &self,
        req: crate::open_sse_handlers::chat_core::ExecutorRequest,
    ) -> Result<reqwest::Response, String> {
        match self {
            Executor::Default(e) => e.execute_streaming(req).await,
            Executor::OllamaLocal(e) => e.execute_streaming(req).await,
            Executor::Azure(e) => e.execute_streaming(req).await,
            Executor::Claude(e) => e.execute_streaming(req).await,
            Executor::Mistral(e) => e.execute_streaming(req).await,
            Executor::Kimi(e) => e.execute_streaming(req).await,
            Executor::XiaomiTokenplan(e) => e.execute_streaming(req).await,
            Executor::GeminiCli(e) => e.execute_streaming(req).await,
            Executor::ChatGpt(e) => e.execute_streaming(req).await,
            Executor::Iflow(e) => e.execute_streaming(req).await,
            Executor::Kimchi(e) => e.execute_streaming(req).await,
            Executor::MinimaxCode(e) => e.execute_streaming(req).await,
            Executor::MinimaxCodeGlobal(e) => e.execute_streaming(req).await,
            Executor::Vertex(e) => e.execute_streaming(req).await,
            Executor::VertexPartner(e) => e.execute_streaming(req).await,
            Executor::CommandCode(e) => e.execute_streaming(req).await,
            Executor::CodeBuddyCn(e) => e.execute_streaming(req).await,
            Executor::CodeBuddyIntl(e) => e.execute_streaming(req).await,
            Executor::MimoFree(e) => e.execute_streaming(req).await,
            Executor::MimoFreeAlias(e) => e.execute_streaming(req).await,
            Executor::XiaomiMimo(e) => e.execute_streaming(req).await,
            Executor::Github(e) => e.execute_streaming(req).await,
            Executor::Zed(e) => e.execute_streaming(req).await,
            Executor::Bedrock(e) => e.execute_streaming(req).await,
            Executor::BedrockAlias(e) => e.execute_streaming(req).await,
            Executor::BedrockXai(e) => e.execute_streaming(req).await,
            Executor::BedrockXaiAlias(e) => e.execute_streaming(req).await,
            Executor::Trae(e) => e.execute_streaming(req).await,
            Executor::Windsurf(e) => e.execute_streaming(req).await,
            Executor::OpenCodeGo(e) => e.execute_streaming(req).await,
            Executor::OpenCodeZen(e) => e.execute_streaming(req).await,
            Executor::OpenCode(e) => e.execute_streaming(req).await,
            Executor::UcWeb(e) => e.execute_streaming(req).await,
            Executor::VeoAiFreeWeb(e) => e.execute_streaming(req).await,
            Executor::PerplexityWeb(e) => e.execute_streaming(req).await,
            Executor::GoogleAiPlan(e) => e.execute_streaming(req).await,
            Executor::MuseWeb(e) => e.execute_streaming(req).await,
            Executor::Antigravity(e) => e.execute_streaming(req).await,
            Executor::GrokCli(e) => e.execute_streaming(req).await,
            Executor::GrokCliAlias(e) => e.execute_streaming(req).await,
            Executor::GrokCliGb(e) => e.execute_streaming(req).await,
            Executor::GrokWeb(e) => e.execute_streaming(req).await,
            Executor::Qoder(e) => e.execute_streaming(req).await,
            Executor::QoderCn(e) => e.execute_streaming(req).await,
            Executor::Kiro(e) => e.execute_streaming(req).await,
            Executor::Codex(e) => e.execute_streaming(req).await,
            Executor::Cursor(e) => e.execute_streaming(req).await,
            Executor::CursorAlias(e) => e.execute_streaming(req).await,
            Executor::DeepseekWeb(e) => e.execute_streaming(req).await,
            Executor::GeminiWeb(e) => e.execute_streaming(req).await,
            Executor::ChatgptWeb(e) => e.execute_streaming(req).await,
            Executor::DevinCli(e) => e.execute_streaming(req).await,
            Executor::Fallback(e) => e.execute_streaming(req).await,
        }
    }

    async fn execute_json(
        &self,
        req: crate::open_sse_handlers::chat_core::ExecutorRequest,
    ) -> Result<reqwest::Response, String> {
        match self {
            Executor::Default(e) => e.execute_json(req).await,
            Executor::OllamaLocal(e) => e.execute_json(req).await,
            Executor::Azure(e) => e.execute_json(req).await,
            Executor::Claude(e) => e.execute_json(req).await,
            Executor::Mistral(e) => e.execute_json(req).await,
            Executor::Kimi(e) => e.execute_json(req).await,
            Executor::XiaomiTokenplan(e) => e.execute_json(req).await,
            Executor::GeminiCli(e) => e.execute_json(req).await,
            Executor::ChatGpt(e) => e.execute_json(req).await,
            Executor::Iflow(e) => e.execute_json(req).await,
            Executor::Kimchi(e) => e.execute_json(req).await,
            Executor::MinimaxCode(e) => e.execute_json(req).await,
            Executor::MinimaxCodeGlobal(e) => e.execute_json(req).await,
            Executor::Vertex(e) => e.execute_json(req).await,
            Executor::VertexPartner(e) => e.execute_json(req).await,
            Executor::CommandCode(e) => e.execute_json(req).await,
            Executor::CodeBuddyCn(e) => e.execute_json(req).await,
            Executor::CodeBuddyIntl(e) => e.execute_json(req).await,
            Executor::MimoFree(e) => e.execute_json(req).await,
            Executor::MimoFreeAlias(e) => e.execute_json(req).await,
            Executor::XiaomiMimo(e) => e.execute_json(req).await,
            Executor::Github(e) => e.execute_json(req).await,
            Executor::Zed(e) => e.execute_json(req).await,
            Executor::Bedrock(e) => e.execute_json(req).await,
            Executor::BedrockAlias(e) => e.execute_json(req).await,
            Executor::BedrockXai(e) => e.execute_json(req).await,
            Executor::BedrockXaiAlias(e) => e.execute_json(req).await,
            Executor::Trae(e) => e.execute_json(req).await,
            Executor::Windsurf(e) => e.execute_json(req).await,
            Executor::OpenCodeGo(e) => e.execute_json(req).await,
            Executor::OpenCodeZen(e) => e.execute_json(req).await,
            Executor::OpenCode(e) => e.execute_json(req).await,
            Executor::UcWeb(e) => e.execute_json(req).await,
            Executor::VeoAiFreeWeb(e) => e.execute_json(req).await,
            Executor::PerplexityWeb(e) => e.execute_json(req).await,
            Executor::GoogleAiPlan(e) => e.execute_json(req).await,
            Executor::MuseWeb(e) => e.execute_json(req).await,
            Executor::Antigravity(e) => e.execute_json(req).await,
            Executor::GrokCli(e) => e.execute_json(req).await,
            Executor::GrokCliAlias(e) => e.execute_json(req).await,
            Executor::GrokCliGb(e) => e.execute_json(req).await,
            Executor::GrokWeb(e) => e.execute_json(req).await,
            Executor::Qoder(e) => e.execute_json(req).await,
            Executor::QoderCn(e) => e.execute_json(req).await,
            Executor::Kiro(e) => e.execute_json(req).await,
            Executor::Codex(e) => e.execute_json(req).await,
            Executor::Cursor(e) => e.execute_json(req).await,
            Executor::CursorAlias(e) => e.execute_json(req).await,
            Executor::DeepseekWeb(e) => e.execute_json(req).await,
            Executor::GeminiWeb(e) => e.execute_json(req).await,
            Executor::ChatgptWeb(e) => e.execute_json(req).await,
            Executor::DevinCli(e) => e.execute_json(req).await,
            Executor::Fallback(e) => e.execute_json(req).await,
        }
    }

    fn no_auth(&self) -> bool {
        Executor::no_auth(self)
    }

    async fn refresh_credentials(
        &self,
        credentials: &serde_json::Value,
    ) -> Option<serde_json::Value> {
        Executor::refresh_credentials(self, credentials).await
    }
}

/// Cache `DefaultExecutor` per provider (`defaultCache` di index.js asal).
static DEFAULT_CACHE: Mutex<Option<HashMap<String, DefaultExecutor>>> = Mutex::new(None);

/// `getExecutor(provider)` — JS mapping: `getExecutor -> get_executor`.
/// Key persis map `executors` index.js asal (azure/claude/ollama-local).
pub fn get_executor(provider: &str) -> Executor {
    match provider {
        "ollama-local" => Executor::OllamaLocal(OllamaLocalExecutor::new()),
        "azure" => Executor::Azure(AzureExecutor::new()),
        "claude" => Executor::Claude(ClaudeExecutor::new()),
        "mistral" => Executor::Mistral(MistralExecutor::new()),
        "kimi" => Executor::Kimi(KimiExecutor::new()),
        "xiaomi-tokenplan" => Executor::XiaomiTokenplan(XiaomiTokenplanExecutor::new()),
        "gemini-cli" => Executor::GeminiCli(GeminiCliExecutor::new()),
        "chatgpt" => Executor::ChatGpt(ChatGptExecutor::new()),
        "iflow" => Executor::Iflow(IFlowExecutor::new()),
        "kimchi" => Executor::Kimchi(KimchiExecutor::new()),
        "minimax-code" => Executor::MinimaxCode(MinimaxCodeExecutor::new("minimax-code")),
        "minimax-code-global" => Executor::MinimaxCodeGlobal(MinimaxCodeExecutor::new("minimax-code-global")),
        "vertex" => Executor::Vertex(VertexExecutor::new("vertex")),
        "vertex-partner" => Executor::VertexPartner(VertexExecutor::new("vertex-partner")),
        "commandcode" => Executor::CommandCode(CommandCodeExecutor::new()),
        "codebuddy-cn" => Executor::CodeBuddyCn(CodeBuddyExecutor::new()),
        "codebuddy-intl" => Executor::CodeBuddyIntl(CodeBuddyIntlExecutor::new()),
        "mimo-free" => Executor::MimoFree(MimoFreeExecutor::new()),
        "mmf" => Executor::MimoFreeAlias(MimoFreeExecutor::new_alias()),
        "xiaomi-mimo" => Executor::XiaomiMimo(XiaomiMimoExecutor::new()),
        "github" => Executor::Github(GithubExecutor::new()),
        "zed" => Executor::Zed(ZedExecutor::new()),
        "bedrock" => Executor::Bedrock(BedrockExecutor::new("bedrock")),
        "br" => Executor::BedrockAlias(BedrockExecutor::new("bedrock")),
        "bedrock-xai" => Executor::BedrockXai(BedrockExecutor::new("bedrock-xai")),
        "brx" => Executor::BedrockXaiAlias(BedrockExecutor::new("bedrock-xai")),
        "trae" => Executor::Trae(TraeExecutor::new()),
        "windsurf" => Executor::Windsurf(WindsurfExecutor::new()),
        "opencode-go" => Executor::OpenCodeGo(OpenCodeGoExecutor::new()),
        "opencode-zen" => Executor::OpenCodeZen(OpenCodeZenExecutor::new()),
        "opencode" => Executor::OpenCode(OpenCodeExecutor::new()),
        "uc-web" => Executor::UcWeb(UcWebExecutor::new()),
        "veoaifree-web" => Executor::VeoAiFreeWeb(VeoAiFreeWebExecutor::new()),
        "perplexity-web" => Executor::PerplexityWeb(PerplexityWebExecutor::new()),
        "google-ai-plan" => Executor::GoogleAiPlan(GoogleAiPlanExecutor::new()),
        "muse-web" => Executor::MuseWeb(MuseWebExecutor::new()),
        "antigravity" => Executor::Antigravity(AntigravityExecutor::new()),
        "grok-cli" => Executor::GrokCli(GrokCliExecutor::new()),
        "gcli" => Executor::GrokCliAlias(GrokCliExecutor::new()),
        "gb" => Executor::GrokCliGb(GrokCliExecutor::new()),
        "grok-web" => Executor::GrokWeb(GrokWebExecutor::new()),
        "devin-cli" => Executor::DevinCli(DevinCliExecutor::new()),
        "chatgpt-web" => Executor::ChatgptWeb(ChatGptWebExecutor::new()),
        "gemini-web" => Executor::GeminiWeb(GeminiWebExecutor::new()),
        "deepseek-web" => Executor::DeepseekWeb(DeepSeekWebExecutor::new()),
        "cu" => Executor::CursorAlias(CursorExecutor::new()),
        "cursor" => Executor::Cursor(CursorExecutor::new()),
        "codex" => Executor::Codex(CodexExecutor::new()),
        "kiro" => Executor::Kiro(KiroExecutor::new()),
        "qoder-cn" => Executor::QoderCn(QoderExecutor::new("qoder-cn")),
        "qoder" => Executor::Qoder(QoderExecutor::new("qoder")),
        _ if has_specialized_executor(provider) => {
            // unreachable untuk SPECIALIZED_PROVIDERS saat ini; jalur ini
            // menjadi dispatch khusus saat executor baru diport (tambah
            // varian Executor + arm match di atas, signature tidak berubah).
            Executor::Default(DefaultExecutor::new(provider))
        }
        _ => Executor::Fallback(get_or_create_default(provider)),
    }
}

/// Default executor ter-cache per provider (clone murah provider+config JSON).
pub fn get_or_create_default(provider: &str) -> DefaultExecutor {
    let mut guard = DEFAULT_CACHE.lock().unwrap_or_else(|e| e.into_inner());
    let cache = guard.get_or_insert_with(HashMap::new);
    cache
        .entry(provider.to_string())
        .or_insert_with(|| DefaultExecutor::new(provider))
        .clone()
}

/// Executor default tanpa cache (untuk pemanggil yang butuh instance baru).
pub fn get_default_executor(provider: &str) -> DefaultExecutor {
    DefaultExecutor::new(provider)
}

pub fn module_name() -> &'static str {
    "open-sse/executors/index.js"
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[tokio::test]
    async fn uniform_dispatch_no_auth_and_refresh_none_for_base_variants() {
        // opencode transport carries noAuth:true in registry.
        assert!(get_executor("opencode").no_auth());
        assert!(!get_executor("claude").no_auth());
        // Base variants: refresh is None (fail-closed, no network).
        let creds = json!({ "refreshToken": "r", "accessToken": "a" });
        assert!(get_executor("claude").refresh_credentials(&creds).await.is_none());
        assert!(get_executor("qoder").refresh_credentials(&creds).await.is_none());
        assert!(get_executor("tidak-ada-provider-xyz").refresh_credentials(&creds).await.is_none());
        // Minimax OAuth tanpa refreshToken -> None persis asal.
        assert!(get_executor("minimax-code").refresh_credentials(&json!({ "accessToken": "a" })).await.is_none());
    }
}
