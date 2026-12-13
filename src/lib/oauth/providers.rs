//! Tree root area OAuth (Agent F) — file ini adalah `crate::oauth` setelah
//! koordinator mendaftarkannya di `src/main.rs` dengan satu baris:
//!
//! ```ignore
//! #[path = "lib/oauth/providers.rs"]
//! pub mod oauth;
//! ```
//!
//! Hapus semua deklarasi flat `stub_lib_oauth_*` untuk file di bawah folder
//! ini dari `src/main.rs`; ganti dengan satu deklarasi `pub mod oauth` itu.
//! Isi tree dinyatakan di sini agar tidak edit `src/main.rs` dan referensi
//! internal dapat memakai `crate::oauth::...` / `super::...` tree.
//!
//! Isi port Agent F: `constants`, `utils`, `services`, `providerHelpers`,
//! `kiroExternalIdp`. Folder `providers/` dideklarasikan di bawah oleh
//! worker F2 (registry provider OAuth 1:1 dari `src/lib/oauth/providers/*.js`).
//!
//! Referensi internal memakai path tree relatif (`super::services::oauth`,
//! `super::constants::oauth`, `super::utils::pkce`), bukan flat stub.

#[path = "constants"]
pub mod constants {
    #[path = "oauth.rs"]
    pub mod oauth;
    #[path = "xai.rs"]
    pub mod xai;
}

#[path = "utils"]
pub mod utils {
    #[path = "banner.rs"]
    pub mod banner;
    #[path = "ideDetect.rs"]
    pub mod ideDetect;
    #[path = "pkce.rs"]
    pub mod pkce;
    #[path = "server.rs"]
    pub mod server;
    #[path = "ui.rs"]
    pub mod ui;
    #[path = "zedCredentials.rs"]
    pub mod zedCredentials;
}

#[path = "services"]
pub mod services {
    #[path = "antigravity.rs"]
    pub mod antigravity;
    #[path = "claude.rs"]
    pub mod claude;
    #[path = "codex.rs"]
    pub mod codex;
    #[path = "cursor.rs"]
    pub mod cursor;
    #[path = "gemini.rs"]
    pub mod gemini;
    #[path = "github.rs"]
    pub mod github;
    #[path = "http.rs"]
    pub mod http;
    #[path = "iflow.rs"]
    pub mod iflow;
    #[path = "index.rs"]
    pub mod index;
    #[path = "kimchi.rs"]
    pub mod kimchi;
    #[path = "kiro.rs"]
    pub mod kiro;
    #[path = "oauth.rs"]
    pub mod oauth;
    #[path = "openai.rs"]
    pub mod openai;
    #[path = "qoder.rs"]
    pub mod qoder;
    #[path = "types.rs"]
    pub mod types;
    #[path = "xai.rs"]
    pub mod xai;

    pub use self::antigravity::AntigravityService;
    pub use self::claude::ClaudeService;
    pub use self::codex::CodexService;
    pub use self::cursor::CursorService;
    pub use self::gemini::GeminiCliService;
    pub use self::github::GitHubService;
    pub use self::iflow::IFlowService;
    pub use self::kimchi::KimchiService;
    pub use self::kiro::KiroService;
    pub use self::oauth::OAuthService;
    pub use self::openai::OpenAIService;
    pub use self::qoder::QoderService;
    pub use self::xai::XaiService;
}

#[path = "providerHelpers.rs"]
pub mod providerHelpers;

#[path = "kiroExternalIdp.rs"]
pub mod kiroExternalIdp;

#[path = "providers"]
pub mod providers {
    #[path = "_shared.rs"]
    pub mod _shared;
    #[path = "antigravity.rs"]
    pub mod antigravity;
    #[path = "chatgpt.rs"]
    pub mod chatgpt;
    #[path = "claude.rs"]
    pub mod claude;
    #[path = "cline.rs"]
    pub mod cline;
    #[path = "clinepass.rs"]
    pub mod clinepass;
    #[path = "codebuddy-cn.rs"]
    pub mod codebuddy_cn;
    #[path = "codebuddy-intl.rs"]
    pub mod codebuddy_intl;
    #[path = "codex.rs"]
    pub mod codex;
    #[path = "cursor.rs"]
    pub mod cursor;
    #[path = "gemini-cli.rs"]
    pub mod gemini_cli;
    #[path = "github.rs"]
    pub mod github;
    #[path = "gitlab.rs"]
    pub mod gitlab;
    #[path = "glm.rs"]
    pub mod glm;
    #[path = "google-ai-plan.rs"]
    pub mod google_ai_plan;
    #[path = "grok-cli.rs"]
    pub mod grok_cli;
    #[path = "iflow.rs"]
    pub mod iflow;
    #[path = "index.rs"]
    pub mod index;
    #[path = "kilocode.rs"]
    pub mod kilocode;
    #[path = "kimchi.rs"]
    pub mod kimchi;
    #[path = "kimi.rs"]
    pub mod kimi;
    #[path = "kiro.rs"]
    pub mod kiro;
    #[path = "minimax-code-global.rs"]
    pub mod minimax_code_global;
    #[path = "minimax-code.rs"]
    pub mod minimax_code;
    #[path = "minimax-code-shared.rs"]
    pub mod minimax_code_shared;
    #[path = "muse.rs"]
    pub mod muse;
    #[path = "nous.rs"]
    pub mod nous;
    #[path = "opencode-console.rs"]
    pub mod opencode_console;
    #[path = "opendesign.rs"]
    pub mod opendesign;
    #[path = "qoder-cn.rs"]
    pub mod qoder_cn;
    #[path = "qoder.rs"]
    pub mod qoder;
    #[path = "trae.rs"]
    pub mod trae;
    #[path = "windsurf.rs"]
    pub mod windsurf;
    #[path = "xai.rs"]
    pub mod xai;
    #[path = "xiaomi-mimo.rs"]
    pub mod xiaomi_mimo;
    #[path = "zed.rs"]
    pub mod zed;
}
