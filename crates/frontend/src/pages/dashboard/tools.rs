//! Data statis bersama L7-B: katalog CLI/MITM tools + media providers.
//!
//! ponytail: data disalin dari `cliToolsData.vue` (CLI_TOOLS/MITM_TOOLS) dan
//! `media-providers/[kind]/page.vue` (`previewProviders`); ganti dengan respons
//! API asal saat endpoint area ini terport. Guide steps/codeBlock lengkap
//! diringkas ke field yang dipakai kartu detail statis.

use leptos::prelude::*;

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct GuideStep {
    pub step: i32,
    pub title: &'static str,
    pub desc: &'static str,
    pub value: &'static str,
    pub typ: &'static str, // "", "apiKeySelector", "modelSelector"
    pub copyable: bool,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct ToolNote {
    pub typ: &'static str, // info|warning|error
    pub text: &'static str,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct ToolDef {
    pub id: &'static str,
    pub name: &'static str,
    pub image: &'static str,
    pub color: &'static str,
    pub description: &'static str,
    pub config_type: &'static str, // env|custom|guide|mitm
    pub default_command: &'static str,
    pub docs_url: &'static str,
    pub settings_file: &'static str,
    pub mitm_domain: &'static str,
    pub requires_external_url: bool,
    pub model_aliases: &'static [&'static str],
    pub default_models: &'static [(&'static str, &'static str, &'static str)], // id,name,alias
    pub notes: &'static [ToolNote],
    pub guide_steps: &'static [GuideStep],
    pub code_lang: &'static str,
    pub code_block: &'static str,
}

impl ToolDef {
    pub(crate) fn status_label(&self) -> (&'static str, &'static str) {
        if self.config_type == "guide" {
            ("Guide", "bg-blue-500/10 text-blue-600 dark:text-blue-400")
        } else {
            // ponytail: status asal dari /api/cli-tools/all-statuses; slice statis selalu "Unknown" seperti render awal asal.
            ("Unknown", "bg-gray-500/10 text-gray-500")
        }
    }
    pub(crate) fn replace_vars(&self, s: &str) -> String {
        s.replace("{{baseUrl}}", PREVIEW_BASE_URL)
            .replace("{{apiKey}}", PREVIEW_API_KEY)
            .replace(
                "{{model}}",
                self.default_models
                    .first()
                    .map(|m| m.2)
                    .unwrap_or("provider/model-id"),
            )
    }
}

// ponytail: static preview; ganti dengan respons API asal saat endpoint area ini terport.
pub(crate) const PREVIEW_BASE_URL: &str = "http://localhost:20128";
// ponytail: static preview; ganti dengan respons API asal saat endpoint area ini terport.
pub(crate) const PREVIEW_API_KEY: &str = "sk_9router";
// ponytail: static preview; ganti dengan respons API asal saat endpoint area ini terport.
pub(crate) const PREVIEW_MODELS: &[(&'static str, &'static str, &'static str)] = &[
    ("cc/claude-sonnet-4-5", "claude-sonnet-4-5", "anthropic"),
    ("cx/gpt-5.6-sol", "gpt-5.6-sol", "openai"),
    ("gemini/gemini-3.1-pro", "gemini-3.1-pro", "gemini"),
    ("oc/opencode-go", "opencode-go", "opencode"),
];

pub(crate) fn tool_by_id(id: &str) -> Option<&'static ToolDef> {
    CLI_TOOLS.iter().find(|t| t.id == id)
}

// ponytail: clipboard JS butuh feature web_sys Clipboard (bukan dependensi crate ini) — hanya set state copied lokal. Gagal clipboard -> tidak mengubah ikon sukses.
pub(crate) fn copy_local(text: &str, copied: RwSignal<Option<String>>, id: &str) {
    let _ = text;
    copied.set(Some(id.to_string()));
}

#[component]
#[allow(non_snake_case)]
pub(crate) fn ToolImage(
    #[prop(into)] src: String,
    #[prop(into)] alt: String,
    #[prop(into, optional)] class: Option<String>,
    #[prop(default = 32)] size: i32,
) -> impl IntoView {
    let (failed, set_failed) = signal(false);
    let cls = class
        .clone()
        .unwrap_or_else(|| "size-8 object-contain rounded-lg".to_string());
    let cls2 = cls.clone();
    let src2 = src.clone();
    let alt2 = alt.clone();
    view! {
        <Show when=move || !failed.get() fallback=|| view! { <span class="material-symbols-outlined text-[28px] text-primary">"terminal"</span> }>
            <img src=src2.clone() alt=alt2.clone() width=size height=size class=cls2.clone() loading="lazy" decoding="async" on:error=move |_| set_failed.set(true) />
        </Show>
    }
}

const fn t(
    id: &'static str,
    name: &'static str,
    image: &'static str,
    color: &'static str,
    description: &'static str,
    config_type: &'static str,
) -> ToolDef {
    ToolDef {
        id,
        name,
        image,
        color,
        description,
        config_type,
        default_command: "",
        docs_url: "",
        settings_file: "",
        mitm_domain: "",
        requires_external_url: false,
        model_aliases: &[],
        default_models: &[],
        notes: &[],
        guide_steps: &[],
        code_lang: "",
        code_block: "",
    }
}

pub(crate) const CLI_TOOLS: &[ToolDef] = &[
    ToolDef { default_models: &[("fable", "Claude Fable", "fable"), ("opus", "Claude Opus", "opus"), ("sonnet", "Claude Sonnet", "sonnet"), ("haiku", "Claude Haiku", "haiku")], settings_file: "~/.claude/settings.json", model_aliases: &["default", "sonnet", "opus", "fable", "haiku", "opusplan"], ..t("claude", "Claude Code", "/providers/claude.png", "#D97757", "Anthropic Claude Code CLI", "env") },
    t("openclaw", "Open Claw", "/providers/openclaw.png", "#FF6B35", "Open Claw AI Assistant", "custom"),
    t("codex", "OpenAI Codex CLI / App", "/providers/codex.png", "#10A37F", "OpenAI Codex CLI", "custom"),
    ToolDef {
        docs_url: "https://marketplace.visualstudio.com/items?itemName=hotrungnhan.9router-for-github-copilot",
        guide_steps: &[
            GuideStep { step: 1, title: "Install Extension", desc: "In VS Code, open Extensions (Ctrl+Shift+X or Cmd+Shift+X), search for '9Router for Github Copilot' and click Install.", value: "", typ: "", copyable: false },
            GuideStep { step: 2, title: "Configure Server", desc: "Press Cmd+Shift+P (or Ctrl+Shift+P), run '9Router: Configure Server', then enter your Server URL and API Key:", value: "{{baseUrl}}", typ: "", copyable: true },
            GuideStep { step: 3, title: "Select Model in Copilot Chat", desc: "Open Copilot Chat, click the model picker at the bottom → 'Manage Models...' → check the 9Router models to use.", value: "", typ: "", copyable: false },
        ],
        ..t("copilot", "GitHub Copilot", "/providers/copilot.png", "#1F6FEB", "GitHub Copilot in VS Code via 9Router extension", "guide")
    },
    t("opencode", "OpenCode", "/providers/opencode.png", "#E87040", "OpenCode AI Terminal Assistant", "custom"),
    t("cowork", "Claude Cowork", "/providers/claude.png", "#D97757", "Claude Desktop Cowork (third-party inference)", "custom"),
    ToolDef { model_aliases: &["delegation", "vision", "compression", "title_generation", "approval", "skills_hub", "mcp", "review", "memory_query_rewrite", "background_review", "curator", "monitor", "tts_audio_tags", "triage_specifier", "kanban_decomposer", "profile_describer", "goal_judge"], ..t("hermes", "Hermes Agent", "/providers/hermes.png", "#8B5CF6", "Nous Research self-improving AI agent", "custom") },
    t("droid", "Factory Droid", "/providers/droid.png", "#00D4FF", "Factory Droid AI Assistant", "custom"),
    ToolDef {
        requires_external_url: true,
        notes: &[
            ToolNote { typ: "warning", text: "Requires Cursor Pro account to use this feature." },
            ToolNote { typ: "cloudCheck", text: "Cursor routes requests through its own server, so local endpoint is not supported. Please enable Tunnel or Cloud Endpoint in Settings." },
        ],
        guide_steps: &[
            GuideStep { step: 1, title: "Open Settings", desc: "Go to Settings → Models", value: "", typ: "", copyable: false },
            GuideStep { step: 2, title: "Enable OpenAI API", desc: "Enable \"OpenAI API key\" option", value: "", typ: "", copyable: false },
            GuideStep { step: 3, title: "Base URL", desc: "", value: "{{baseUrl}}", typ: "", copyable: true },
            GuideStep { step: 4, title: "API Key", desc: "", value: "", typ: "apiKeySelector", copyable: false },
            GuideStep { step: 5, title: "Add Custom Model", desc: "Click \"View All Model\" → \"Add Custom Model\"", value: "", typ: "", copyable: false },
            GuideStep { step: 6, title: "Select Model", desc: "", value: "", typ: "modelSelector", copyable: false },
        ],
        ..t("cursor", "Cursor", "/providers/cursor.png", "#000000", "Cursor AI Code Editor", "guide")
    },
    t("cline", "Cline", "/providers/cline.png", "#5B9BD5", "Cline AI Coding Assistant", "custom"),
    t("kilo", "Kilo Code", "/providers/kilocode.png", "#FF6B6B", "Kilo Code AI Assistant", "custom"),
    ToolDef {
        guide_steps: &[
            GuideStep { step: 1, title: "Open Settings", desc: "Go to Roo Settings panel", value: "", typ: "", copyable: false },
            GuideStep { step: 2, title: "Select Provider", desc: "Choose API Provider → Ollama", value: "", typ: "", copyable: false },
            GuideStep { step: 3, title: "Base URL", desc: "", value: "{{baseUrl}}", typ: "", copyable: true },
            GuideStep { step: 4, title: "API Key", desc: "", value: "", typ: "apiKeySelector", copyable: false },
            GuideStep { step: 5, title: "Select Model", desc: "", value: "", typ: "modelSelector", copyable: false },
        ],
        ..t("roo", "Roo", "/providers/roo.png", "#FF6B6B", "Roo AI Assistant", "guide")
    },
    ToolDef {
        code_lang: "json",
        code_block: "{\n  \"apiBase\": \"{{baseUrl}}\",\n  \"title\": \"{{model}}\",\n  \"model\": \"{{model}}\",\n  \"provider\": \"openai\",\n  \"apiKey\": \"{{apiKey}}\"\n}",
        guide_steps: &[
            GuideStep { step: 1, title: "Open Config", desc: "Open Continue configuration file", value: "", typ: "", copyable: false },
            GuideStep { step: 2, title: "API Key", desc: "", value: "", typ: "apiKeySelector", copyable: false },
            GuideStep { step: 3, title: "Select Model", desc: "", value: "", typ: "modelSelector", copyable: false },
            GuideStep { step: 4, title: "Add Model Config", desc: "Add the following configuration to your models array:", value: "", typ: "", copyable: false },
        ],
        ..t("continue", "Continue", "/providers/continue.png", "#7C3AED", "Continue AI Assistant", "guide")
    },
    ToolDef {
        default_command: "amp",
        docs_url: "/docs?section=cli-tools&tool=amp",
        model_aliases: &["g25p", "g25f", "cs45", "g54"],
        notes: &[
            ToolNote { typ: "info", text: "Use 9Router model aliases to keep Amp shorthand mappings stable across provider updates." },
            ToolNote { typ: "warning", text: "Suggested shorthand examples: g25p → gemini/gemini-2.5-pro, g25f → gemini/gemini-2.5-flash, cs45 → cc/claude-sonnet-4-5-20250929." },
        ],
        code_lang: "bash",
        code_block: "export OPENAI_API_KEY=\"{{apiKey}}\"\nexport OPENAI_BASE_URL=\"{{baseUrl}}\"\namp --model \"{{model}}\"\n# Example shorthand aliases you can map locally:\n# g25p -> gemini/gemini-2.5-pro\n# cs45 -> cc/claude-sonnet-4-5-20250929",
        guide_steps: &[
            GuideStep { step: 1, title: "Install Amp", desc: "Install the Amp CLI using the package manager supported by your environment.", value: "", typ: "", copyable: false },
            GuideStep { step: 2, title: "API Key", desc: "", value: "", typ: "apiKeySelector", copyable: false },
            GuideStep { step: 3, title: "Base URL", desc: "", value: "{{baseUrl}}", typ: "", copyable: true },
            GuideStep { step: 4, title: "Select Model", desc: "", value: "", typ: "modelSelector", copyable: false },
            GuideStep { step: 5, title: "Add Shorthands", desc: "Map Amp shorthand names such as g25p or cs45 to 9Router aliases in your local config.", value: "", typ: "", copyable: false },
        ],
        ..t("amp", "Amp CLI", "/providers/amp.png", "#F97316", "Sourcegraph Amp coding assistant CLI", "guide")
    },
    ToolDef {
        default_command: "qwen",
        docs_url: "https://qwenlm.github.io/qwen-code-docs/en/users/configuration/model-providers/",
        model_aliases: &["coder-model", "qwen3-coder-plus", "qwen3-coder-flash", "vision-model", "claude-sonnet-4-6", "claude-opus-4-6-thinking", "gemini-3-flash", "gemini-3.1-pro-high"],
        default_models: &[("coder-model", "Coder Model (Qwen 3.6 Plus)", "coder-model"), ("qwen3-coder-plus", "Qwen 3 Coder Plus", "qwen3-coder-plus"), ("qwen3-coder-flash", "Qwen 3 Coder Flash", "qwen3-coder-flash"), ("vision-model", "Vision Model (Multimodal)", "vision-model"), ("claude-sonnet-4-6", "Claude Sonnet 4.6", "claude-sonnet-4-6"), ("claude-opus-4-6-thinking", "Claude Opus 4.6 Thinking", "claude-opus-4-6-thinking"), ("gemini-3.1-pro-high", "Gemini 3.1 Pro High", "gemini-3.1-pro-high"), ("gemini-3-flash", "Gemini 3 Flash", "gemini-3-flash")],
        notes: &[
            ToolNote { typ: "info", text: "Qwen Code supports multiple provider types (openai, anthropic, gemini) via modelProviders in settings.json. 9Router works as an OpenAI-compatible endpoint." },
            ToolNote { typ: "info", text: "Any model available in 9Router can be used — not just Qwen models. Select from Qwen, Claude, Gemini, GPT, and more." },
            ToolNote { typ: "warning", text: "Config path: Linux/macOS ~/.qwen/settings.json • Windows %USERPROFILE%\\.qwen\\settings.json" },
            ToolNote { typ: "error", text: "Qwen OAuth free tier was discontinued on 2026-04-15. Use 9Router with alicode/openrouter/anthropic/gemini providers instead." },
        ],
        code_lang: "json",
        code_block: "{\n  \"security\": {\n    \"auth\": {\n      \"selectedType\": \"openai\",\n      \"apiKey\": \"{{apiKey}}\",\n      \"baseUrl\": \"{{baseUrl}}\"\n    }\n  },\n  \"model\": {\n    \"name\": \"{{model}}\"\n  }\n}",
        guide_steps: &[
            GuideStep { step: 1, title: "Install Qwen Code", desc: "npm install -g @qwen-code/qwen-code", value: "", typ: "", copyable: false },
            GuideStep { step: 2, title: "API Key", desc: "", value: "", typ: "apiKeySelector", copyable: false },
            GuideStep { step: 3, title: "Base URL", desc: "", value: "{{baseUrl}}", typ: "", copyable: true },
            GuideStep { step: 4, title: "Select Model", desc: "", value: "", typ: "modelSelector", copyable: false },
            GuideStep { step: 5, title: "Save Config", desc: "Copy the JSON below to your ~/.qwen/settings.json file.", value: "", typ: "", copyable: false },
        ],
        ..t("qwen", "Qwen Code", "/providers/qwen.png", "#10B981", "Alibaba Qwen Code CLI — supports OpenAI, Anthropic & Gemini providers via 9Router", "guide")
    },
    ToolDef {
        default_command: "deepseek",
        docs_url: "https://github.com/DeepSeek-TUI/DeepSeek-TUI",
        model_aliases: &["deepseek-v4-pro", "deepseek-v4-flash", "deepseek-chat", "deepseek-reasoner"],
        default_models: &[("deepseek-v4-pro", "DeepSeek V4 Pro", "deepseek-v4-pro"), ("deepseek-v4-flash", "DeepSeek V4 Flash", "deepseek-v4-flash"), ("deepseek-chat", "DeepSeek V3 Chat", "deepseek-chat")],
        notes: &[
            ToolNote { typ: "info", text: "DeepSeek TUI uses ~/.deepseek/config.toml for configuration. 9Router will update the provider to 'openai' mode with your base_url, api_key, and model." },
            ToolNote { typ: "warning", text: "Config path: Linux/macOS ~/.deepseek/config.toml • Windows %USERPROFILE%\\.deepseek\\config.toml" },
        ],
        ..t("deepseek-tui", "DeepSeek TUI", "/providers/deepseek-tui.png", "#4D6BFE", "DeepSeek Terminal Coding Agent (Rust TUI)", "custom")
    },
    ToolDef {
        docs_url: "https://github.com/1jehuang/jcode",
        model_aliases: &["opus", "sonnet", "gpt6", "gemini"],
        default_models: &[("claude-opus-5", "Claude Opus 5", "opus"), ("claude-sonnet-4-6", "Claude Sonnet 4.6", "sonnet"), ("gpt-6.1-sol", "GPT 6.1 Sol", "gpt6"), ("gemini-3.1-pro", "Gemini 3.1 Pro", "gemini")],
        notes: &[
            ToolNote { typ: "info", text: "jcode is a Rust-based coding agent with semantic memory, multi-agent swarms, and extreme performance (27.8 MB RAM, 14ms boot)." },
            ToolNote { typ: "info", text: "Configure 9router as an OpenAI-compatible provider to route all jcode requests through 9router's optimization layer." },
            ToolNote { typ: "warning", text: "Requires jcode installed. Install via: curl -fsSL https://raw.githubusercontent.com/1jehuang/jcode/master/scripts/install.sh | bash" },
        ],
        ..t("jcode", "jcode", "/providers/jcode.png", "#FF6B35", "High-performance Rust-based coding agent harness", "custom")
    },
    ToolDef {
        default_command: "grok",
        docs_url: "https://x.ai/cli",
        notes: &[
            ToolNote { typ: "info", text: "Grok Build uses ~/.grok/config.toml. 9Router writes a [model.9router] custom model and sets it as the default." },
            ToolNote { typ: "info", text: "After Apply, run grok (or /model 9router) to use the routed model. Switch back anytime with /model grok-build." },
            ToolNote { typ: "warning", text: "Config path: Linux/macOS ~/.grok/config.toml • Windows %USERPROFILE%\\.grok\\config.toml" },
        ],
        ..t("grok-build", "Grok Build", "/providers/grok-cli.png", "#1DA1F2", "xAI Grok Build TUI coding agent", "custom")
    },
    ToolDef {
        notes: &[ToolNote { typ: "info", text: "Cognition Devin CLI — local binary called by the Devin CLI provider via ACP/stdio" }],
        guide_steps: &[
            GuideStep { step: 1, title: "Install Devin CLI", desc: "Install the Devin CLI binary for your platform.", value: "", typ: "", copyable: false },
            GuideStep { step: 2, title: "API Key", desc: "", value: "", typ: "apiKeySelector", copyable: false },
            GuideStep { step: 3, title: "Base URL", desc: "", value: "{{baseUrl}}", typ: "", copyable: true },
        ],
        ..t("devin", "Devin CLI", "/providers/devin-cli.png", "#6366F1", "Cognition Devin CLI — local binary called by the Devin CLI provider via ACP/stdio", "guide")
    },
    ToolDef {
        notes: &[ToolNote { typ: "info", text: "OpenDesign — claude.ai/design open-sourced! Agent-native design skills pack" }],
        guide_steps: &[
            GuideStep { step: 1, title: "Install OpenDesign", desc: "Install the OpenDesign skills pack.", value: "", typ: "", copyable: false },
            GuideStep { step: 2, title: "API Key", desc: "", value: "", typ: "apiKeySelector", copyable: false },
            GuideStep { step: 3, title: "Base URL", desc: "", value: "{{baseUrl}}", typ: "", copyable: true },
        ],
        ..t("opendesign", "OpenDesign", "/providers/opendesign.png", "#7C3AED", "OpenDesign — claude.ai/design open-sourced! Agent-native design skills pack", "guide")
    },
    ToolDef { notes: &[ToolNote { typ: "info", text: "Pi uses local config files; 9Router is configured as an OpenAI-compatible provider." }], ..t("pi", "Pi (pi-coding-agent)", "/providers/pi.svg", "#6366F1", "Pi coding agent — minimal, extensible agent harness (pi.dev)", "custom") },
    ToolDef { notes: &[ToolNote { typ: "info", text: "Oh My Pi uses ~/.config/omp/config.toml. 9Router will update the provider with your baseUrl, apiKey, and model." }], ..t("omp", "Oh My Pi", "/providers/omp.png", "#EC4899", "Oh My Pi terminal AI agent with auto-discovery support", "custom") },
    ToolDef { notes: &[ToolNote { typ: "info", text: "Crush uses ~/.config/crush/crush.json. 9Router registers as an openai-compat provider." }], ..t("crush", "Crush", "/providers/crush.png", "#FB923C", "Charm Crush terminal AI coding agent", "custom") },
    ToolDef { notes: &[ToolNote { typ: "info", text: "ForgeCode uses ~/.forge/config.toml. 9Router updates the [openai] section with your baseUrl, apiKey, and model." }], ..t("forge", "ForgeCode", "/providers/forge.png", "#EAB308", "Antinomy HQ ForgeCode agent harness", "custom") },
    ToolDef { notes: &[ToolNote { typ: "info", text: "Smelt uses ~/.smelt/config.json for OpenAI-compatible endpoint configuration." }], ..t("smelt", "Smelt", "/providers/smelt.svg", "#EF4444", "Smelt terminal AI coding assistant", "custom") },
    ToolDef { notes: &[ToolNote { typ: "info", text: "CodeWhale uses ~/.codewhale/config.toml. 9Router configures the [openai] provider with your base_url, api_key, and model." }], ..t("codewhale", "CodeWhale", "/providers/codewhale.svg", "#4F46E5", "CodeWhale terminal coding agent (successor to DeepSeek TUI)", "custom") },
];

pub(crate) const MITM_TOOLS: &[ToolDef] = &[
    ToolDef {
        mitm_domain: "daily-cloudcode-pa.googleapis.com",
        model_aliases: &[
            "gemini-4-carbon-high",
            "gemini-4-carbon-medium",
            "gemini-4-carbon-low",
            "gemini-4-argon-high",
            "claude-sonnet-5-5",
            "gpt-oss-120b-medium",
        ],
        default_models: &[
            (
                "gemini-4-carbon-high",
                "Gemini 4 Carbon (High)",
                "gemini-4-carbon-high",
            ),
            (
                "gemini-4-carbon-medium",
                "Gemini 4 Carbon (Medium)",
                "gemini-4-carbon-medium",
            ),
            (
                "gemini-4-carbon-low",
                "Gemini 4 Carbon (Low)",
                "gemini-4-carbon-low",
            ),
            (
                "gemini-4-argon-high",
                "Gemini 4 Argon (High)",
                "gemini-4-argon-high",
            ),
            (
                "gemini-4-argon-medium",
                "Gemini 4 Argon (Medium)",
                "gemini-4-argon-medium",
            ),
            (
                "gemini-4-argon-low",
                "Gemini 4 Argon (Low)",
                "gemini-4-argon-low",
            ),
            (
                "gemini-4-neon-xhigh",
                "Gemini 4 Neon (XHigh)",
                "gemini-4-neon-xhigh",
            ),
            (
                "gemini-4-neon-high",
                "Gemini 4 Neon (High)",
                "gemini-4-neon-high",
            ),
            (
                "gemini-4-neon-medium",
                "Gemini 4 Neon (Medium)",
                "gemini-4-neon-medium",
            ),
            (
                "gemini-4-neon-low",
                "Gemini 4 Neon (Low)",
                "gemini-4-neon-low",
            ),
            (
                "gemini-4-hydrogen-xhigh",
                "Gemini 4 Hydrogen (XHigh)",
                "gemini-4-hydrogen-xhigh",
            ),
            (
                "gemini-4-hydrogen-high",
                "Gemini 4 Hydrogen (High)",
                "gemini-4-hydrogen-high",
            ),
            (
                "gemini-4-hydrogen-medium",
                "Gemini 4 Hydrogen (Medium)",
                "gemini-4-hydrogen-medium",
            ),
            (
                "gemini-4-hydrogen-low",
                "Gemini 4 Hydrogen (Low)",
                "gemini-4-hydrogen-low",
            ),
            (
                "gemini-3.1-pro-high",
                "Gemini 3.1 Pro (High)",
                "gemini-3.1-pro-high",
            ),
            (
                "gemini-3.1-pro-low",
                "Gemini 3.1 Pro (Low)",
                "gemini-3.1-pro-low",
            ),
            (
                "claude-sonnet-5-5",
                "Claude Sonnet 5.5 (Thinking)",
                "claude-sonnet-5-5",
            ),
            (
                "claude-opus-5-5",
                "Claude Opus 5.5 (Thinking)",
                "claude-opus-5-5",
            ),
            (
                "gpt-oss-120b-medium",
                "GPT-OSS 120B (Medium)",
                "gpt-oss-120b-medium",
            ),
        ],
        ..t(
            "antigravity",
            "Antigravity",
            "/providers/antigravity.png",
            "#4285F4",
            "Google Antigravity IDE with MITM",
            "mitm",
        )
    },
    ToolDef {
        mitm_domain: "runtime.us-east-1.kiro.dev",
        default_models: &[
            ("auto", "Auto (Kiro Agent)", "auto"),
            ("claude-sonnet-5", "Claude Sonnet 5", "claude-sonnet-5"),
            (
                "claude-sonnet-4.5",
                "Claude Sonnet 4.5",
                "claude-sonnet-4.5",
            ),
            ("claude-sonnet-4", "Claude Sonnet 4", "claude-sonnet-4"),
            ("claude-haiku-4.5", "Claude Haiku 4.5", "claude-haiku-4.5"),
            ("deepseek-3.2", "DeepSeek 3.2", "deepseek-3.2"),
            ("minimax-m2.1", "MiniMax M2.1", "minimax-m2.1"),
            ("gpt-5.6-sol", "GPT 5.6 Sol", "gpt-5.6-sol"),
            ("gpt-5.6-terra", "GPT 5.6 Terra", "gpt-5.6-terra"),
            ("gpt-5.6-luna", "GPT 5.6 Luna", "gpt-5.6-luna"),
            ("simple-task", "Qwen3 Coder Next", "simple-task"),
        ],
        ..t(
            "kiro",
            "Kiro",
            "/providers/kiro.png",
            "#FF6B00",
            "Kiro IDE with MITM",
            "mitm",
        )
    },
];

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct MediaKind {
    pub id: &'static str,
    pub label: &'static str,
    pub icon: &'static str,
    pub method: &'static str,
    pub path: &'static str,
    pub is_new: bool,
}

// ponytail: static preview; ganti dengan respons API asal saat endpoint area ini terport.
pub(crate) const MEDIA_KINDS: &[MediaKind] = &[
    MediaKind {
        id: "embedding",
        label: "Embedding",
        icon: "data_array",
        method: "POST",
        path: "/v1/embeddings",
        is_new: false,
    },
    MediaKind {
        id: "image",
        label: "Text to Image",
        icon: "brush",
        method: "POST",
        path: "/v1/images/generations",
        is_new: false,
    },
    MediaKind {
        id: "imageToText",
        label: "Image to Text",
        icon: "image_search",
        method: "POST",
        path: "/v1/images/understanding",
        is_new: false,
    },
    MediaKind {
        id: "tts",
        label: "Text To Speech",
        icon: "record_voice_over",
        method: "POST",
        path: "/v1/audio/speech",
        is_new: false,
    },
    MediaKind {
        id: "stt",
        label: "Speech To Text",
        icon: "mic",
        method: "POST",
        path: "/v1/audio/transcriptions",
        is_new: false,
    },
    MediaKind {
        id: "webSearch",
        label: "Web Search",
        icon: "travel_explore",
        method: "POST",
        path: "/v1/search",
        is_new: false,
    },
    MediaKind {
        id: "webFetch",
        label: "Web Fetch",
        icon: "language",
        method: "POST",
        path: "/v1/web/fetch",
        is_new: false,
    },
    MediaKind {
        id: "video",
        label: "Video",
        icon: "movie",
        method: "POST",
        path: "/v1/videos/generations",
        is_new: false,
    },
    MediaKind {
        id: "music",
        label: "Music",
        icon: "music_note",
        method: "POST",
        path: "/v1/audio/music",
        is_new: false,
    },
    MediaKind {
        id: "systemone",
        label: "System One",
        icon: "psychology",
        method: "POST",
        path: "/v1/systemone",
        is_new: true,
    },
];

pub(crate) fn media_kind_by_id(id: &str) -> Option<&'static MediaKind> {
    MEDIA_KINDS.iter().find(|k| k.id == id)
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct MediaProvider {
    pub id: &'static str,
    pub name: &'static str,
    pub color: &'static str,
    pub text_icon: &'static str,
    pub alias: &'static str,
    pub priority: i32,
    pub no_auth: bool,
    pub kinds: &'static [&'static str],
    pub conns: &'static [(&'static str, &'static str, bool)], // id,status,active
    pub notice_text: &'static str,
    pub kind_notice_image: &'static str,
    pub api_key_url: &'static str,
}

// ponytail: static preview; ganti dengan respons API asal saat endpoint area ini terport.
pub(crate) const MEDIA_PROVIDERS: &[MediaProvider] = &[
    MediaProvider {
        id: "openrouter",
        name: "OpenRouter",
        color: "#F97316",
        text_icon: "OR",
        alias: "openrouter",
        priority: 10,
        no_auth: false,
        kinds: &[
            "llm",
            "embedding",
            "tts",
            "imageToText",
            "video",
            "systemone",
        ],
        conns: &[("conn-openrouter-1", "active", true)],
        notice_text: "",
        kind_notice_image: "",
        api_key_url: "",
    },
    MediaProvider {
        id: "openai",
        name: "OpenAI",
        color: "#10A37F",
        text_icon: "OA",
        alias: "openai",
        priority: 30,
        no_auth: false,
        kinds: &[
            "llm",
            "embedding",
            "tts",
            "stt",
            "image",
            "imageToText",
            "webSearch",
        ],
        conns: &[
            ("conn-openai-1", "active", true),
            ("conn-openai-2", "error", true),
        ],
        notice_text: "",
        kind_notice_image: "",
        api_key_url: "",
    },
    MediaProvider {
        id: "gemini",
        name: "Gemini",
        color: "#4285F4",
        text_icon: "GE",
        alias: "gemini",
        priority: 50,
        no_auth: false,
        kinds: &[
            "llm",
            "embedding",
            "image",
            "imageToText",
            "webSearch",
            "tts",
            "stt",
        ],
        conns: &[("conn-gemini-1", "error", true)],
        notice_text: "",
        kind_notice_image: "",
        api_key_url: "",
    },
    MediaProvider {
        id: "voyage-ai",
        name: "Voyage AI",
        color: "#0EA5E9",
        text_icon: "VG",
        alias: "voyage",
        priority: 40,
        no_auth: false,
        kinds: &["embedding"],
        conns: &[],
        notice_text: "",
        kind_notice_image: "",
        api_key_url: "",
    },
    MediaProvider {
        id: "together",
        name: "Together AI",
        color: "#0F6FFF",
        text_icon: "TG",
        alias: "together",
        priority: 60,
        no_auth: false,
        kinds: &["llm", "embedding"],
        conns: &[],
        notice_text: "",
        kind_notice_image: "",
        api_key_url: "",
    },
    MediaProvider {
        id: "mistral",
        name: "Mistral",
        color: "#FF7000",
        text_icon: "MI",
        alias: "mistral",
        priority: 80,
        no_auth: false,
        kinds: &["llm", "imageToText", "embedding"],
        conns: &[],
        notice_text: "",
        kind_notice_image: "",
        api_key_url: "",
    },
    MediaProvider {
        id: "codex",
        name: "OpenAI Codex",
        color: "#3B82F6",
        text_icon: "CO",
        alias: "cx",
        priority: 30,
        no_auth: false,
        kinds: &["llm", "image", "stt"],
        conns: &[("conn-codex-1", "success", false)],
        notice_text: "This service shares your existing connections.",
        kind_notice_image: "Image generation requires a Plus/Pro ChatGPT plan.",
        api_key_url: "https://platform.openai.com/api-keys",
    },
    MediaProvider {
        id: "black-forest-labs",
        name: "Black Forest Labs",
        color: "#111827",
        text_icon: "BF",
        alias: "black-forest-labs",
        priority: 50,
        no_auth: false,
        kinds: &["image"],
        conns: &[],
        notice_text: "",
        kind_notice_image: "",
        api_key_url: "",
    },
    MediaProvider {
        id: "edge-tts",
        name: "Edge TTS",
        color: "#0078D4",
        text_icon: "ET",
        alias: "edge-tts",
        priority: 5,
        no_auth: true,
        kinds: &["tts"],
        conns: &[],
        notice_text: "",
        kind_notice_image: "",
        api_key_url: "",
    },
    MediaProvider {
        id: "elevenlabs",
        name: "ElevenLabs",
        color: "#6C47FF",
        text_icon: "EL",
        alias: "el",
        priority: 999,
        no_auth: false,
        kinds: &["tts", "stt"],
        conns: &[],
        notice_text: "",
        kind_notice_image: "",
        api_key_url: "",
    },
    MediaProvider {
        id: "deepgram",
        name: "Deepgram",
        color: "#13EF93",
        text_icon: "DG",
        alias: "deepgram",
        priority: 20,
        no_auth: false,
        kinds: &["stt"],
        conns: &[],
        notice_text: "",
        kind_notice_image: "",
        api_key_url: "",
    },
    MediaProvider {
        id: "groq",
        name: "Groq",
        color: "#F55036",
        text_icon: "GQ",
        alias: "groq",
        priority: 60,
        no_auth: false,
        kinds: &["llm", "imageToText", "stt"],
        conns: &[("conn-groq-1", "active", true)],
        notice_text: "",
        kind_notice_image: "",
        api_key_url: "",
    },
    MediaProvider {
        id: "anthropic",
        name: "Anthropic",
        color: "#D97757",
        text_icon: "AN",
        alias: "anthropic",
        priority: 30,
        no_auth: false,
        kinds: &["llm", "imageToText"],
        conns: &[],
        notice_text: "",
        kind_notice_image: "",
        api_key_url: "",
    },
    MediaProvider {
        id: "xai",
        name: "xAI (Grok)",
        color: "#1DA1F2",
        text_icon: "XA",
        alias: "xai",
        priority: 280,
        no_auth: false,
        kinds: &[
            "llm",
            "imageToText",
            "webSearch",
            "image",
            "video",
            "stt",
            "tts",
        ],
        conns: &[],
        notice_text: "",
        kind_notice_image: "",
        api_key_url: "",
    },
    MediaProvider {
        id: "vertex",
        name: "Vertex AI",
        color: "#4285F4",
        text_icon: "VX",
        alias: "vertex",
        priority: 40,
        no_auth: false,
        kinds: &["llm", "imageToText", "video"],
        conns: &[],
        notice_text: "",
        kind_notice_image: "",
        api_key_url: "",
    },
    MediaProvider {
        id: "ollama-local",
        name: "Ollama Local",
        color: "#ffffffff",
        text_icon: "OL",
        alias: "ollama-local",
        priority: 50,
        no_auth: false,
        kinds: &["llm", "systemone", "tts", "embedding"],
        conns: &[],
        notice_text: "",
        kind_notice_image: "",
        api_key_url: "",
    },
    MediaProvider {
        id: "opencode",
        name: "OpenCode Free",
        color: "#E87040",
        text_icon: "OC",
        alias: "opencode",
        priority: 40,
        no_auth: true,
        kinds: &["llm", "systemone"],
        conns: &[],
        notice_text: "",
        kind_notice_image: "",
        api_key_url: "",
    },
    MediaProvider {
        id: "google-tts",
        name: "Google TTS",
        color: "#4285F4",
        text_icon: "GT",
        alias: "google-tts",
        priority: 999,
        no_auth: true,
        kinds: &["tts"],
        conns: &[],
        notice_text: "",
        kind_notice_image: "",
        api_key_url: "",
    },
    MediaProvider {
        id: "exa",
        name: "Exa",
        color: "#2563EB",
        text_icon: "EX",
        alias: "exa",
        priority: 999,
        no_auth: false,
        kinds: &["webSearch"],
        conns: &[],
        notice_text: "",
        kind_notice_image: "",
        api_key_url: "",
    },
    MediaProvider {
        id: "firecrawl",
        name: "Firecrawl",
        color: "#F59E0B",
        text_icon: "FC",
        alias: "firecrawl",
        priority: 999,
        no_auth: false,
        kinds: &["webFetch"],
        conns: &[],
        notice_text: "",
        kind_notice_image: "",
        api_key_url: "",
    },
];

pub(crate) fn media_provider_by_id(id: &str) -> Option<&'static MediaProvider> {
    MEDIA_PROVIDERS.iter().find(|p| p.id == id)
}

pub(crate) fn media_stats(
    p: &MediaProvider,
    disabled: &dyn Fn(&str) -> bool,
) -> (i64, i64, i64, bool) {
    let mut connected = 0i64;
    let mut error = 0i64;
    let mut all_disabled = !p.conns.is_empty();
    for (cid, status, active) in p.conns {
        let is_active = *active && !disabled(cid);
        if !is_active {
            all_disabled = all_disabled && !*active || disabled(cid);
        } else {
            all_disabled = false;
        }
        if *status == "active" || *status == "success" {
            connected += 1;
        }
        if *status == "error" || *status == "expired" || *status == "unavailable" {
            error += 1;
        }
    }
    (
        connected,
        error,
        p.conns.len() as i64,
        all_disabled && !p.conns.is_empty(),
    )
}
