//! ponytail: port dari 9router `open-sse/providers/registry/index.js` — daftar statis semua provider.
//!
//! JS asal: `export default [p0, p1, ...]` (auto-generated, trae/devin-cli/windsurf
//! di-comment/hidden di asal). Di Rust: satu `ProviderDef` statis per file provider
//! (`pub static PROVIDER`), dirakit di `ALL` di bawah — urutan mengikuti `index.js`
//! asal, lalu provider yang di-hide assal (trae, devin-cli, windsurf) di akhir.
//! Total: 154 provider (155 file registry/*.js termasuk index.js ini).
//!
//! Bentuk data: JS asal shape-nya heterogen per provider (40 key top-level berbeda,
//! nested `transport`/`oauth`/`models[]`/`display`/`imageConfig.modelMap`/... bervariasi
//! per provider). Daripada men-typed-kan 154 shape berbeda (dan berisiko kehilangan
//! key), tiap provider disimpan sebagai slice berurutan `(&str, Value)` yang lossless
//! dan urutannya sama persis dengan object JS asal. Akses typed untuk field inti
//! (`id`, `priority`, `alias`, `display`, `transport`, `models`, `oauth`, ...)
//! disediakan sebagai accessor di bawah; field selain itu tetap reachable via
//! `get()`/`jget()` — tidak ada key yang hilang.
//!
//! `Value` hanya memakai `&str`/`&[&str]`/`&[(&str, Value)]` — tanpa alokasi runtime,
//! semua bisa jadi `static`/`const`.

/// Nilai JSON statis (cerminan nilai JS asal, urutan object dipertahankan).
pub enum Value {
    Null,
    Bool(bool),
    Int(i64),
    Float(f64),
    Str(&'static str),
    Arr(&'static [Value]),
    Obj(&'static [(&'static str, Value)]),
}

impl Value {
    pub fn as_str(&self) -> Option<&'static str> {
        match self {
            Value::Str(s) => Some(s),
            _ => None,
        }
    }
    pub fn as_bool(&self) -> Option<bool> {
        match self {
            Value::Bool(b) => Some(*b),
            _ => None,
        }
    }
    pub fn as_i64(&self) -> Option<i64> {
        match self {
            Value::Int(n) => Some(*n),
            Value::Float(f) => Some(*f as i64),
            _ => None,
        }
    }
    pub fn as_f64(&self) -> Option<f64> {
        match self {
            Value::Int(n) => Some(*n as f64),
            Value::Float(f) => Some(*f),
            _ => None,
        }
    }
    pub fn as_arr(&self) -> Option<&'static [Value]> {
        match self {
            Value::Arr(a) => Some(a),
            _ => None,
        }
    }
    pub fn as_obj(&self) -> Option<&'static [(&'static str, Value)]> {
        match self {
            Value::Obj(o) => Some(o),
            _ => None,
        }
    }
    /// Lookup key di object (urutan asal dipertahankan, first-match seperti JS).
    pub fn get(&self, key: &str) -> Option<&'static Value> {
        match self {
            Value::Obj(o) => o.iter().find(|(k, _)| *k == key).map(|(_, v)| v),
            _ => None,
        }
    }
    pub fn is_empty(&self) -> bool {
        match self {
            Value::Arr(a) => a.is_empty(),
            Value::Obj(o) => o.is_empty(),
            _ => false,
        }
    }
}

/// Satu provider registry (cerminan `export default {...}` di file JS asal).
pub struct ProviderDef {
    pub id: &'static str,
    /// Semua field provider, urut sama dengan object JS asal.
    pub fields: &'static [(&'static str, Value)],
}

impl ProviderDef {
    /// Lookup field top-level (mis. `"transport"`, `"oauth"`, `"models"`).
    pub fn get(&self, key: &str) -> Option<&'static Value> {
        self.fields.iter().find(|(k, _)| *k == key).map(|(_, v)| v)
    }
    /// Lookup nested, mis. `jget(&["transport", "baseUrl"])` / `jget(&["display", "name"])`.
    pub fn jget(&self, path: &[&str]) -> Option<&'static Value> {
        let mut cur: Option<&'static Value> = None;
        for (i, seg) in path.iter().enumerate() {
            cur = if i == 0 {
                self.get(seg)
            } else {
                match cur {
                    Some(v) => v.get(seg),
                    None => return None,
                }
            };
        }
        cur
    }
    pub fn priority(&self) -> Option<i64> {
        self.get("priority").and_then(|v| v.as_i64())
    }
    pub fn alias(&self) -> Option<&'static str> {
        self.get("alias").and_then(|v| v.as_str())
    }
    pub fn ui_alias(&self) -> Option<&'static str> {
        self.get("uiAlias").and_then(|v| v.as_str())
    }
    pub fn category(&self) -> Option<&'static str> {
        self.get("category").and_then(|v| v.as_str())
    }
    pub fn display(&self) -> Option<&'static Value> {
        self.get("display")
    }
    pub fn display_name(&self) -> Option<&'static str> {
        self.jget(&["display", "name"]).and_then(|v| v.as_str())
    }
    pub fn display_color(&self) -> Option<&'static str> {
        self.jget(&["display", "color"]).and_then(|v| v.as_str())
    }
    pub fn display_icon(&self) -> Option<&'static str> {
        self.jget(&["display", "icon"]).and_then(|v| v.as_str())
    }
    pub fn display_website(&self) -> Option<&'static str> {
        self.jget(&["display", "website"]).and_then(|v| v.as_str())
    }
    pub fn transport(&self) -> Option<&'static Value> {
        self.get("transport")
    }
    pub fn transport_base_url(&self) -> Option<&'static str> {
        self.jget(&["transport", "baseUrl"]).and_then(|v| v.as_str())
    }
    pub fn transport_base_urls(&self) -> Option<&'static [&'static str]> {
        // ponytail: hanya untuk bentuk statis; pemanggil yang butuh iterasi pakai as_arr().
        None
    }
    pub fn transport_format(&self) -> Option<&'static str> {
        self.jget(&["transport", "format"]).and_then(|v| v.as_str())
    }
    pub fn oauth(&self) -> Option<&'static Value> {
        self.get("oauth")
    }
    pub fn oauth_token_url(&self) -> Option<&'static str> {
        self.jget(&["oauth", "tokenUrl"])
            .and_then(|v| v.as_str())
            .or_else(|| self.jget(&["transport", "tokenUrl"]).and_then(|v| v.as_str()))
    }
    pub fn models(&self) -> Option<&'static [Value]> {
        self.get("models").and_then(|v| v.as_arr())
    }
    pub fn service_kinds(&self) -> Option<&'static [Value]> {
        self.get("serviceKinds").and_then(|v| v.as_arr())
    }
    pub fn hidden(&self) -> bool {
        self.get("hidden").and_then(|v| v.as_bool()).unwrap_or(false)
    }
}

// --- modul per-provider (satu file per provider, nama file tetap seperti stub asal) ---
#[path = "agnes.rs"]
pub mod agnes;
#[path = "alicode-intl.rs"]
pub mod alicode_intl;
#[path = "alicode.rs"]
pub mod alicode;
#[path = "alims-intl.rs"]
pub mod alims_intl;
#[path = "alitp-intl.rs"]
pub mod alitp_intl;
#[path = "anthropic.rs"]
pub mod anthropic;
#[path = "antigravity.rs"]
pub mod antigravity;
#[path = "api-airforce.rs"]
pub mod api_airforce;
#[path = "assemblyai.rs"]
pub mod assemblyai;
#[path = "atria.rs"]
pub mod atria;
#[path = "aws-polly.rs"]
pub mod aws_polly;
#[path = "azure.rs"]
pub mod azure;
#[path = "baidu.rs"]
pub mod baidu;
#[path = "bai.rs"]
pub mod bai;
#[path = "bazaarlink.rs"]
pub mod bazaarlink;
#[path = "bedrock.rs"]
pub mod bedrock;
#[path = "bedrock-xai.rs"]
pub mod bedrock_xai;
#[path = "blackbox.rs"]
pub mod blackbox;
#[path = "black-forest-labs.rs"]
pub mod black_forest_labs;
#[path = "bluesminds.rs"]
pub mod bluesminds;
#[path = "brave-search.rs"]
pub mod brave_search;
#[path = "byteplus.rs"]
pub mod byteplus;
#[path = "cartesia.rs"]
pub mod cartesia;
#[path = "cerebras.rs"]
pub mod cerebras;
#[path = "chatgpt.rs"]
pub mod chatgpt;
#[path = "chatgpt-web.rs"]
pub mod chatgpt_web;
#[path = "chutes.rs"]
pub mod chutes;
#[path = "claude.rs"]
pub mod Muse;
#[path = "cline.rs"]
pub mod cline;
#[path = "clinepass.rs"]
pub mod clinepass;
#[path = "cloudflare-ai.rs"]
pub mod cloudflare_ai;
#[path = "codebuddy-cn.rs"]
pub mod codebuddy_cn;
#[path = "codebuddy-intl.rs"]
pub mod codebuddy_intl;
#[path = "codex.rs"]
pub mod codex;
#[path = "cohere.rs"]
pub mod cohere;
#[path = "comfyui.rs"]
pub mod comfyui;
#[path = "commandcode.rs"]
pub mod commandcode;
#[path = "coqui.rs"]
pub mod coqui;
#[path = "cursor.rs"]
pub mod cursor;
#[path = "dahl.rs"]
pub mod dahl;
#[path = "deepgram.rs"]
pub mod deepgram;
#[path = "deeprelay.rs"]
pub mod deeprelay;
#[path = "deepseek.rs"]
pub mod deepseek;
#[path = "deepseek-web.rs"]
pub mod deepseek_web;
#[path = "desearch.rs"]
pub mod desearch;
#[path = "devin-cli.rs"]
pub mod devin_cli;
#[path = "edge-tts.rs"]
pub mod edge_tts;
#[path = "elevenlabs.rs"]
pub mod elevenlabs;
#[path = "exa.rs"]
pub mod exa;
#[path = "fal-ai.rs"]
pub mod fal_ai;
#[path = "featherless.rs"]
pub mod featherless;
#[path = "firecrawl.rs"]
pub mod firecrawl;
#[path = "fireworks.rs"]
pub mod fireworks;
#[path = "fish-audio.rs"]
pub mod fish_audio;
#[path = "gemini-cli.rs"]
pub mod gemini_cli;
#[path = "gemini.rs"]
pub mod gemini;
#[path = "gemini-web.rs"]
pub mod gemini_web;
#[path = "github.rs"]
pub mod github;
#[path = "gitlab.rs"]
pub mod gitlab;
#[path = "glm-cn.rs"]
pub mod glm_cn;
#[path = "glm.rs"]
pub mod glm;
#[path = "google-ai-plan.rs"]
pub mod google_ai_plan;
#[path = "google-pse.rs"]
pub mod google_pse;
#[path = "google-tts.rs"]
pub mod google_tts;
#[path = "grok-cli.rs"]
pub mod grok_cli;
#[path = "grok-web.rs"]
pub mod grok_web;
#[path = "groq.rs"]
pub mod groq;
#[path = "huggingface.rs"]
pub mod huggingface;
#[path = "hyperbolic.rs"]
pub mod hyperbolic;
#[path = "iflow.rs"]
pub mod iflow;
#[path = "inworld.rs"]
pub mod inworld;
#[path = "jina-ai.rs"]
pub mod jina_ai;
#[path = "jina-reader.rs"]
pub mod jina_reader;
#[path = "kilocode.rs"]
pub mod kilocode;
#[path = "kilo-gateway.rs"]
pub mod kilo_gateway;
#[path = "kimchi.rs"]
pub mod kimchi;
#[path = "kimi.rs"]
pub mod kimi;
#[path = "kiro.rs"]
pub mod kiro;
#[path = "linkup.rs"]
pub mod linkup;
#[path = "llm7.rs"]
pub mod llm7;
#[path = "local-device.rs"]
pub mod local_device;
#[path = "mimo-free.rs"]
pub mod mimo_free;
#[path = "minimax-cn.rs"]
pub mod minimax_cn;
#[path = "minimax-code-global.rs"]
pub mod minimax_code_global;
#[path = "minimax-code.rs"]
pub mod minimax_code;
#[path = "minimax.rs"]
pub mod minimax;
#[path = "mistral.rs"]
pub mod mistral;
#[path = "mmf.rs"]
pub mod mmf;
#[path = "morph.rs"]
pub mod morph;
#[path = "muse.rs"]
pub mod muse;
#[path = "muse-web.rs"]
pub mod muse_web;
#[path = "nace.rs"]
pub mod nace;
#[path = "nanobanana.rs"]
pub mod nanobanana;
#[path = "nebius.rs"]
pub mod nebius;
#[path = "nous.rs"]
pub mod nous;
#[path = "nvidia.rs"]
pub mod nvidia;
#[path = "ollama-local.rs"]
pub mod ollama_local;
#[path = "ollama.rs"]
pub mod ollama;
#[path = "ollama-search.rs"]
pub mod ollama_search;
#[path = "openai.rs"]
pub mod openai;
#[path = "opencode-go.rs"]
pub mod opencode_go;
#[path = "opencode-zen.rs"]
pub mod opencode_zen;
#[path = "opencode.rs"]
pub mod opencode;
#[path = "opendesign-go.rs"]
pub mod opendesign_go;
#[path = "openrouter.rs"]
pub mod openrouter;
#[path = "perplexity-agent.rs"]
pub mod perplexity_agent;
#[path = "perplexity.rs"]
pub mod perplexity;
#[path = "perplexity-web.rs"]
pub mod perplexity_web;
#[path = "playht.rs"]
pub mod playht;
#[path = "poolside.rs"]
pub mod poolside;
#[path = "qoder-cn.rs"]
pub mod qoder_cn;
#[path = "qoder.rs"]
pub mod qoder;
#[path = "qwencloud.rs"]
pub mod qwencloud;
#[path = "recraft.rs"]
pub mod recraft;
#[path = "runcrate.rs"]
pub mod runcrate;
#[path = "runwayml.rs"]
pub mod runwayml;
#[path = "sambanova.rs"]
pub mod sambanova;
#[path = "sdwebui.rs"]
pub mod sdwebui;
#[path = "searchapi.rs"]
pub mod searchapi;
#[path = "searxng.rs"]
pub mod searxng;
#[path = "selfhosted-embedding.rs"]
pub mod selfhosted_embedding;
#[path = "selfhosted-stt.rs"]
pub mod selfhosted_stt;
#[path = "selfhosted-tts.rs"]
pub mod selfhosted_tts;
#[path = "sensenova-intl.rs"]
pub mod sensenova_intl;
#[path = "sensenova.rs"]
pub mod sensenova;
#[path = "serper.rs"]
pub mod serper;
#[path = "siliconflow.rs"]
pub mod siliconflow;
#[path = "stability-ai.rs"]
pub mod stability_ai;
#[path = "synthetic.rs"]
pub mod synthetic;
#[path = "tavily.rs"]
pub mod tavily;
#[path = "tencent.rs"]
pub mod tencent;
#[path = "tinyfish.rs"]
pub mod tinyfish;
#[path = "together.rs"]
pub mod together;
#[path = "tokenharbor.rs"]
pub mod tokenharbor;
#[path = "tokenrouter.rs"]
pub mod tokenrouter;
#[path = "topaz.rs"]
pub mod topaz;
#[path = "tortoise.rs"]
pub mod tortoise;
#[path = "trae.rs"]
pub mod trae;
#[path = "uc-web.rs"]
pub mod uc_web;
#[path = "v1m.rs"]
pub mod v1m;
#[path = "venice.rs"]
pub mod venice;
#[path = "veoaifree-web.rs"]
pub mod veoaifree_web;
#[path = "vercel-ai-gateway.rs"]
pub mod vercel_ai_gateway;
#[path = "vertex.rs"]
pub mod vertex;
#[path = "vertex-partner.rs"]
pub mod vertex_partner;
#[path = "volcengine-ark.rs"]
pub mod volcengine_ark;
#[path = "voyage-ai.rs"]
pub mod voyage_ai;
#[path = "windsurf.rs"]
pub mod windsurf;
#[path = "xai.rs"]
pub mod xai;
#[path = "xiaomi-mimo.rs"]
pub mod xiaomi_mimo;
#[path = "xiaomi-tokenplan.rs"]
pub mod xiaomi_tokenplan;
#[path = "xquik.rs"]
pub mod xquik;
#[path = "youcom.rs"]
pub mod youcom;
#[path = "zed.rs"]
pub mod zed;

// Daftar statis — urutan mengikuti `index.js` 9router asal
// (provider yang di-hide di asal — trae, devin-cli, windsurf — ditambahkan di akhir).
pub static ALL: &[&ProviderDef] = &[
    &alicode_intl::PROVIDER,
    &alicode::PROVIDER,
    &anthropic::PROVIDER,
    &antigravity::PROVIDER,
    &assemblyai::PROVIDER,
    &aws_polly::PROVIDER,
    &azure::PROVIDER,
    &black_forest_labs::PROVIDER,
    &blackbox::PROVIDER,
    &brave_search::PROVIDER,
    &byteplus::PROVIDER,
    &cartesia::PROVIDER,
    &cerebras::PROVIDER,
    &chutes::PROVIDER,
    &Muse::PROVIDER,
    &cline::PROVIDER,
    &clinepass::PROVIDER,
    &cloudflare_ai::PROVIDER,
    &codebuddy_cn::PROVIDER,
    &codex::PROVIDER,
    &cohere::PROVIDER,
    &comfyui::PROVIDER,
    &commandcode::PROVIDER,
    &coqui::PROVIDER,
    &cursor::PROVIDER,
    &deepgram::PROVIDER,
    &deepseek::PROVIDER,
    &edge_tts::PROVIDER,
    &elevenlabs::PROVIDER,
    &exa::PROVIDER,
    &fal_ai::PROVIDER,
    &featherless::PROVIDER,
    &firecrawl::PROVIDER,
    &fireworks::PROVIDER,
    &gemini_cli::PROVIDER,
    &gemini::PROVIDER,
    &github::PROVIDER,
    &gitlab::PROVIDER,
    &glm_cn::PROVIDER,
    &glm::PROVIDER,
    &google_pse::PROVIDER,
    &google_tts::PROVIDER,
    &grok_cli::PROVIDER,
    &grok_web::PROVIDER,
    &groq::PROVIDER,
    &huggingface::PROVIDER,
    &hyperbolic::PROVIDER,
    &iflow::PROVIDER,
    &inworld::PROVIDER,
    &jina_ai::PROVIDER,
    &jina_reader::PROVIDER,
    &kilocode::PROVIDER,
    &kimchi::PROVIDER,
    &kimi::PROVIDER,
    &kiro::PROVIDER,
    &linkup::PROVIDER,
    &local_device::PROVIDER,
    &mimo_free::PROVIDER,
    &minimax_cn::PROVIDER,
    &minimax::PROVIDER,
    &mistral::PROVIDER,
    &mmf::PROVIDER,
    &nanobanana::PROVIDER,
    &nebius::PROVIDER,
    &nvidia::PROVIDER,
    &ollama_local::PROVIDER,
    &ollama::PROVIDER,
    &ollama_search::PROVIDER,
    &qoder_cn::PROVIDER,
    &openai::PROVIDER,
    &opencode_go::PROVIDER,
    &opencode_zen::PROVIDER,
    &opencode::PROVIDER,
    &openrouter::PROVIDER,
    &perplexity_web::PROVIDER,
    &perplexity::PROVIDER,
    &perplexity_agent::PROVIDER,
    &playht::PROVIDER,
    &qoder::PROVIDER,
    &recraft::PROVIDER,
    &runwayml::PROVIDER,
    &sdwebui::PROVIDER,
    &searchapi::PROVIDER,
    &searxng::PROVIDER,
    &serper::PROVIDER,
    &siliconflow::PROVIDER,
    &sensenova::PROVIDER,
    &stability_ai::PROVIDER,
    &tavily::PROVIDER,
    &together::PROVIDER,
    &topaz::PROVIDER,
    &tortoise::PROVIDER,
    &venice::PROVIDER,
    &vercel_ai_gateway::PROVIDER,
    &vertex_partner::PROVIDER,
    &vertex::PROVIDER,
    &volcengine_ark::PROVIDER,
    &voyage_ai::PROVIDER,
    &xai::PROVIDER,
    &xiaomi_mimo::PROVIDER,
    &xiaomi_tokenplan::PROVIDER,
    &youcom::PROVIDER,
    &alims_intl::PROVIDER,
    &codebuddy_intl::PROVIDER,
    &zed::PROVIDER,
    &api_airforce::PROVIDER,
    &baidu::PROVIDER,
    &bazaarlink::PROVIDER,
    &bluesminds::PROVIDER,
    &kilo_gateway::PROVIDER,
    &llm7::PROVIDER,
    &sambanova::PROVIDER,
    &tencent::PROVIDER,
    &morph::PROVIDER,
    &poolside::PROVIDER,
    &tokenrouter::PROVIDER,
    &selfhosted_stt::PROVIDER,
    &selfhosted_tts::PROVIDER,
    &selfhosted_embedding::PROVIDER,
    &fish_audio::PROVIDER,
    &alitp_intl::PROVIDER,
    &xquik::PROVIDER,
    &tokenharbor::PROVIDER,
    &dahl::PROVIDER,
    &atria::PROVIDER,
    &agnes::PROVIDER,
    &bai::PROVIDER,
    &tinyfish::PROVIDER,
    &v1m::PROVIDER,
    &muse::PROVIDER,
    &minimax_code::PROVIDER,
    &minimax_code_global::PROVIDER,
    &bedrock::PROVIDER,
    &bedrock_xai::PROVIDER,
    &nous::PROVIDER,
    &deepseek_web::PROVIDER,
    &gemini_web::PROVIDER,
    &muse_web::PROVIDER,
    &chatgpt_web::PROVIDER,
    &veoaifree_web::PROVIDER,
    &uc_web::PROVIDER,
    &runcrate::PROVIDER,
    &nace::PROVIDER,
    &sensenova_intl::PROVIDER,
    &synthetic::PROVIDER,
    &opendesign_go::PROVIDER,
    &deeprelay::PROVIDER,
    &qwencloud::PROVIDER,
    &desearch::PROVIDER,
    &google_ai_plan::PROVIDER,
    &chatgpt::PROVIDER,
    &devin_cli::PROVIDER,
    &trae::PROVIDER,
    &windsurf::PROVIDER,
];

/// Semua provider registry (urutan `index.js` asal, +3 hidden di akhir).
pub fn all() -> &'static [&'static ProviderDef] {
    ALL
}

/// Lookup provider berdasarkan `id` (mis. `"gemini-cli"`, `"kiro"`, `"opencode"`).
pub fn by_id(id: &str) -> Option<&'static ProviderDef> {
    ALL.iter().find(|p| p.id == id).copied()
}
