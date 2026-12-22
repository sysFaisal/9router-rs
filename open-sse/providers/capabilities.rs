//! Model capabilities — port dari 9router `open-sse/providers/capabilities.js` (1000 baris).
//!
//! Fallback order (first match wins), hasil di-merge di atas DEFAULT_CAPABILITIES:
//!   1. PROVIDER_CAPABILITIES[provider][model]  — override spesifik provider
//!   2. MODEL_CAPABILITIES[model]               — id kanonis persis (eksepsi)
//!   3. PATTERN_CAPABILITIES                    — glob match, urutan spesifik -> generik
//!   4. DEFAULT_CAPABILITIES                    — lantai aman (selalu dikembalikan)
//!
//! Tiga lapisan refine ekstra di JS:
//!   • katalog tersinkron (models.dev) — dibaca dari file, diinstal server via setCatalogSource
//!   • caps deklarasi user untuk model custom — di DB, diinstal via setCustomCapsSource
//!   • visionPatterns.js — deteksi vision berbasis nama, jalan terakhir
//!
//! Lapisan katalog models.dev ter-wire nyata: `refine()` membaca
//! `crate::open_sse_providers_catalog_override` bila slot terpasang
//! (`set_catalog_source` — dipasang `installCatalogSource` dari
//! `instrumentation.rs`, dicabut `setCatalogSource(null)` saat sync
//! mengumpulkan entri agar delta tidak relatif terhadap katalog lama).
//! Lapisan custom-caps (`customCapsOverride.rs`, tanpa padanan JS
//! upstream) tetap tidak dikonsumsi `refine()` — sama seperti JS asal.
//! Slot-nya `OnceLock<Mutex<bool>>` mengikuti pola repo (globalThis JS).

use serde::Serialize;
use serde_json::Value;
use std::collections::BTreeMap;
use std::sync::OnceLock;

use crate::providers_pricing;
use crate::providers_vision_patterns;

/// `{ min, max }` untuk thinkingFormat budget. JS: `thinkingRange: null` = tanpa clamp.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct ThinkingRange {
    pub min: i64,
    pub max: i64,
}

/// Capabilities lengkap untuk satu model — field persis JS, casing JSON persis
/// (rename serde). `thinkingFormat`/`thinkingRange` null di JS -> `None`
/// (di-skip saat serialisasi, jangan emit string "null").
/// Field opsional `thinkingOffType`/`forcedToolChoice`/`longDecode` hanya
/// muncul di sebagian entri tabel; `None`/`skip` berarti tidak dinyatakan —
/// persis JS `undefined` (tidak ada key), bukan `null`.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Capabilities {
    pub vision: bool,
    pub pdf: bool,
    #[serde(rename = "audioInput")]
    pub audio_input: bool,
    #[serde(rename = "videoInput")]
    pub video_input: bool,
    #[serde(rename = "imageOutput")]
    pub image_output: bool,
    #[serde(rename = "audioOutput")]
    pub audio_output: bool,
    pub search: bool,
    pub tools: bool,
    pub reasoning: bool,
    #[serde(rename = "thinkingFormat", skip_serializing_if = "Option::is_none")]
    pub thinking_format: Option<String>,
    #[serde(rename = "thinkingCanDisable")]
    pub thinking_can_disable: bool,
    #[serde(rename = "thinkingRange", skip_serializing_if = "Option::is_none")]
    pub thinking_range: Option<ThinkingRange>,
    #[serde(rename = "thinkingEffortSupported")]
    pub thinking_effort_supported: bool,
    #[serde(rename = "thinkingOffType", skip_serializing_if = "Option::is_none")]
    pub thinking_off_type: Option<String>,
    #[serde(rename = "forcedToolChoice", skip_serializing_if = "Option::is_none")]
    pub forced_tool_choice: Option<bool>,
    #[serde(rename = "longDecode", skip_serializing_if = "Option::is_none")]
    pub long_decode: Option<bool>,
    #[serde(rename = "contextWindow")]
    pub context_window: i64,
    #[serde(rename = "maxOutput")]
    pub max_output: i64,
}

impl Default for Capabilities {
    fn default() -> Self {
        default_capabilities()
    }
}

/// JS `DEFAULT_CAPABILITIES` — lantai aman; setiap hasil resolusi di-merge di atasnya.
pub fn default_capabilities() -> Capabilities {
    Capabilities {
        vision: false,
        pdf: false,
        audio_input: false,
        video_input: false,
        image_output: false,
        audio_output: false,
        search: false,
        tools: true,
        reasoning: false,
        thinking_format: None,
        thinking_can_disable: true,
        thinking_range: None,
        thinking_effort_supported: false,
        thinking_off_type: None,
        forced_tool_choice: None,
        long_decode: None,
        context_window: 200000,
        max_output: 64000,
    }
}

/// Delta tabel JS: setiap field `Option` — `None` = tidak dinyatakan entri
/// (JS `undefined`), `Some(x)` menimpa DEFAULT. thinking_format/range memakai
/// double-Option agar `Some(None)` = JS eksplisit `null` tetap bisa ditulis.
/// Semua field Copy sehingga `Delta { ..Delta::BASE }` legal di konteks const.
#[derive(Debug, Clone, Copy)]
pub struct Delta {
    vision: Option<bool>,
    pdf: Option<bool>,
    audio_input: Option<bool>,
    video_input: Option<bool>,
    image_output: Option<bool>,
    audio_output: Option<bool>,
    search: Option<bool>,
    tools: Option<bool>,
    reasoning: Option<bool>,
    thinking_format: Option<Option<&'static str>>,
    thinking_can_disable: Option<bool>,
    thinking_range: Option<Option<ThinkingRange>>,
    thinking_effort_supported: Option<bool>,
    thinking_off_type: Option<Option<&'static str>>,
    forced_tool_choice: Option<Option<bool>>,
    long_decode: Option<bool>,
    context_window: Option<i64>,
    max_output: Option<i64>,
}

impl Delta {
    const BASE: Delta = Delta {
        vision: None,
        pdf: None,
        audio_input: None,
        video_input: None,
        image_output: None,
        audio_output: None,
        search: None,
        tools: None,
        reasoning: None,
        thinking_format: None,
        thinking_can_disable: None,
        thinking_range: None,
        thinking_effort_supported: None,
        thinking_off_type: None,
        forced_tool_choice: None,
        long_decode: None,
        context_window: None,
        max_output: None,
    };

    /// `{ ...DEFAULT_CAPABILITIES, ...delta }` — merge JS persis.
    fn apply(&self) -> Capabilities {
        let mut c = default_capabilities();
        if let Some(v) = self.vision {
            c.vision = v;
        }
        if let Some(v) = self.pdf {
            c.pdf = v;
        }
        if let Some(v) = self.audio_input {
            c.audio_input = v;
        }
        if let Some(v) = self.video_input {
            c.video_input = v;
        }
        if let Some(v) = self.image_output {
            c.image_output = v;
        }
        if let Some(v) = self.audio_output {
            c.audio_output = v;
        }
        if let Some(v) = self.search {
            c.search = v;
        }
        if let Some(v) = self.tools {
            c.tools = v;
        }
        if let Some(v) = self.reasoning {
            c.reasoning = v;
        }
        if let Some(v) = self.thinking_format {
            c.thinking_format = v.map(str::to_string);
        }
        if let Some(v) = self.thinking_can_disable {
            c.thinking_can_disable = v;
        }
        if let Some(v) = self.thinking_range {
            c.thinking_range = v;
        }
        if let Some(v) = self.thinking_effort_supported {
            c.thinking_effort_supported = v;
        }
        if let Some(v) = self.thinking_off_type {
            c.thinking_off_type = v.map(str::to_string);
        }
        if let Some(v) = self.forced_tool_choice {
            c.forced_tool_choice = v;
        }
        if let Some(v) = self.long_decode {
            c.long_decode = Some(v);
        }
        if let Some(v) = self.context_window {
            c.context_window = v;
        }
        if let Some(v) = self.max_output {
            c.max_output = v;
        }
        c
    }
}

fn lookup_model(key: &str) -> Option<&'static Delta> {
    MODEL_CAPABILITIES.iter().find(|(k, _)| *k == key).map(|(_, v)| v)
}

static PROVIDER_LOOKUP: OnceLock<BTreeMap<&'static str, &'static [(&'static str, Delta)]>> =
    OnceLock::new();

fn provider_table(provider: &str) -> Option<&'static [(&'static str, Delta)]> {
    let map = PROVIDER_LOOKUP.get_or_init(|| {
        PROVIDER_CAPABILITIES.iter().copied().collect()
    });
    map.get(provider).copied()
}

fn provider_caps(provider: &str, key: &str) -> Option<&'static Delta> {
    provider_table(provider).and_then(|t| t.iter().find(|(k, _)| *k == key).map(|(_, v)| v))
}

static MODEL_CAPABILITIES: &[(&str, Delta)] = &[
    ("sensenova-6.8-flash-lite", Delta {  vision: Some(true), reasoning: Some(true), thinking_format: Some(Some("openai")), context_window: Some(1000000), max_output: Some(131072), ..Delta::BASE }),
    ("claude-fable-5-2", Delta {  vision: Some(true), pdf: Some(true), search: Some(true), reasoning: Some(true), thinking_format: Some(Some("claude-adaptive")), thinking_can_disable: Some(false), context_window: Some(1000000), max_output: Some(128000), ..Delta::BASE }),
    ("claude-fable-5-1", Delta {  vision: Some(true), pdf: Some(true), search: Some(true), reasoning: Some(true), thinking_format: Some(Some("claude-adaptive")), thinking_can_disable: Some(false), context_window: Some(1000000), max_output: Some(128000), ..Delta::BASE }),
    ("claude-haiku-5-5", Delta {  vision: Some(true), pdf: Some(true), search: Some(true), reasoning: Some(true), thinking_format: Some(Some("claude-adaptive")), context_window: Some(1000000), max_output: Some(128000), ..Delta::BASE }),
    ("claude-opus-5.5", Delta {  vision: Some(true), pdf: Some(true), search: Some(true), reasoning: Some(true), thinking_format: Some(Some("claude-adaptive")), thinking_can_disable: Some(false), forced_tool_choice: Some(Some(false)), context_window: Some(1000000), max_output: Some(128000), ..Delta::BASE }),
    ("claude-opus-5.5-thinking", Delta {  vision: Some(true), pdf: Some(true), search: Some(true), reasoning: Some(true), thinking_format: Some(Some("claude-adaptive")), thinking_can_disable: Some(false), forced_tool_choice: Some(Some(false)), context_window: Some(1000000), max_output: Some(128000), ..Delta::BASE }),
    ("claude-opus-5.5-agentic", Delta {  vision: Some(true), pdf: Some(true), search: Some(true), reasoning: Some(true), thinking_format: Some(Some("claude-adaptive")), thinking_can_disable: Some(false), forced_tool_choice: Some(Some(false)), context_window: Some(1000000), max_output: Some(128000), ..Delta::BASE }),
    ("claude-opus-5.5-thinking-agentic", Delta {  vision: Some(true), pdf: Some(true), search: Some(true), reasoning: Some(true), thinking_format: Some(Some("claude-adaptive")), thinking_can_disable: Some(false), forced_tool_choice: Some(Some(false)), context_window: Some(1000000), max_output: Some(128000), ..Delta::BASE }),
    ("claude-sonnet-5.5", Delta {  vision: Some(true), pdf: Some(true), search: Some(true), reasoning: Some(true), thinking_format: Some(Some("claude-adaptive")), thinking_off_type: Some(Some("between_tools")), forced_tool_choice: Some(Some(false)), context_window: Some(1000000), max_output: Some(128000), ..Delta::BASE }),
    ("claude-opus-5-5", Delta {  vision: Some(true), pdf: Some(true), search: Some(true), reasoning: Some(true), thinking_format: Some(Some("claude-adaptive")), thinking_can_disable: Some(false), forced_tool_choice: Some(Some(false)), context_window: Some(1000000), max_output: Some(128000), ..Delta::BASE }),
    ("claude-opus-5-5-thinking", Delta {  vision: Some(true), pdf: Some(true), search: Some(true), reasoning: Some(true), thinking_format: Some(Some("claude-adaptive")), thinking_can_disable: Some(false), forced_tool_choice: Some(Some(false)), context_window: Some(1000000), max_output: Some(128000), ..Delta::BASE }),
    ("claude-opus-5-5-max", Delta {  vision: Some(true), pdf: Some(true), search: Some(true), reasoning: Some(true), thinking_format: Some(Some("claude-adaptive")), thinking_can_disable: Some(false), forced_tool_choice: Some(Some(false)), context_window: Some(1000000), max_output: Some(128000), ..Delta::BASE }),
    ("claude-opus-5-5-high", Delta {  vision: Some(true), pdf: Some(true), search: Some(true), reasoning: Some(true), thinking_format: Some(Some("claude-adaptive")), thinking_can_disable: Some(false), forced_tool_choice: Some(Some(false)), context_window: Some(1000000), max_output: Some(128000), ..Delta::BASE }),
    ("claude-opus-5-5-medium", Delta {  vision: Some(true), pdf: Some(true), search: Some(true), reasoning: Some(true), thinking_format: Some(Some("claude-adaptive")), thinking_can_disable: Some(false), forced_tool_choice: Some(Some(false)), context_window: Some(1000000), max_output: Some(128000), ..Delta::BASE }),
    ("claude-opus-5-5-low", Delta {  vision: Some(true), pdf: Some(true), search: Some(true), reasoning: Some(true), thinking_format: Some(Some("claude-adaptive")), thinking_can_disable: Some(false), forced_tool_choice: Some(Some(false)), context_window: Some(1000000), max_output: Some(128000), ..Delta::BASE }),
    ("claude-opus-5", Delta {  vision: Some(true), pdf: Some(true), search: Some(true), reasoning: Some(true), thinking_format: Some(Some("claude-adaptive")), context_window: Some(1000000), max_output: Some(128000), ..Delta::BASE }),
    ("claude-opus-5-thinking", Delta {  vision: Some(true), pdf: Some(true), search: Some(true), reasoning: Some(true), thinking_format: Some(Some("claude-adaptive")), context_window: Some(1000000), max_output: Some(128000), ..Delta::BASE }),
    ("claude-opus-5-agentic", Delta {  vision: Some(true), pdf: Some(true), search: Some(true), reasoning: Some(true), thinking_format: Some(Some("claude-adaptive")), context_window: Some(1000000), max_output: Some(128000), ..Delta::BASE }),
    ("claude-opus-5-thinking-agentic", Delta {  vision: Some(true), pdf: Some(true), search: Some(true), reasoning: Some(true), thinking_format: Some(Some("claude-adaptive")), context_window: Some(1000000), max_output: Some(128000), ..Delta::BASE }),
    ("claude-opus-4.6", Delta {  vision: Some(true), pdf: Some(true), search: Some(true), reasoning: Some(true), thinking_format: Some(Some("claude-adaptive")), context_window: Some(1000000), max_output: Some(128000), ..Delta::BASE }),
    ("claude-opus-4.7", Delta {  vision: Some(true), pdf: Some(true), search: Some(true), reasoning: Some(true), thinking_format: Some(Some("claude-adaptive")), context_window: Some(1000000), max_output: Some(128000), ..Delta::BASE }),
    ("claude-opus-4-7", Delta {  vision: Some(true), pdf: Some(true), search: Some(true), reasoning: Some(true), thinking_format: Some(Some("claude-adaptive")), context_window: Some(1000000), max_output: Some(128000), ..Delta::BASE }),
    ("claude-opus-4.8", Delta {  vision: Some(true), pdf: Some(true), search: Some(true), reasoning: Some(true), thinking_format: Some(Some("claude-adaptive")), context_window: Some(1000000), max_output: Some(128000), ..Delta::BASE }),
    ("claude-opus-4-6", Delta {  vision: Some(true), pdf: Some(true), search: Some(true), reasoning: Some(true), thinking_format: Some(Some("claude-adaptive")), context_window: Some(1000000), max_output: Some(128000), ..Delta::BASE }),
    ("claude-opus-4-8", Delta {  vision: Some(true), pdf: Some(true), search: Some(true), reasoning: Some(true), thinking_format: Some(Some("claude-adaptive")), context_window: Some(1000000), max_output: Some(128000), ..Delta::BASE }),
    ("claude-opus-4.8-thinking", Delta {  vision: Some(true), pdf: Some(true), search: Some(true), reasoning: Some(true), thinking_format: Some(Some("claude-adaptive")), context_window: Some(1000000), max_output: Some(128000), ..Delta::BASE }),
    ("claude-opus-4-8-thinking", Delta {  vision: Some(true), pdf: Some(true), search: Some(true), reasoning: Some(true), thinking_format: Some(Some("claude-adaptive")), context_window: Some(1000000), max_output: Some(128000), ..Delta::BASE }),
    ("claude-sonnet-4.6", Delta {  vision: Some(true), pdf: Some(true), search: Some(true), reasoning: Some(true), thinking_format: Some(Some("claude-adaptive")), context_window: Some(1000000), max_output: Some(128000), ..Delta::BASE }),
    ("claude-sonnet-4-6", Delta {  vision: Some(true), pdf: Some(true), search: Some(true), reasoning: Some(true), thinking_format: Some(Some("claude-adaptive")), context_window: Some(1000000), max_output: Some(128000), ..Delta::BASE }),
    ("claude-sonnet-5-5", Delta {  vision: Some(true), pdf: Some(true), search: Some(true), reasoning: Some(true), thinking_format: Some(Some("claude-adaptive")), thinking_off_type: Some(Some("between_tools")), forced_tool_choice: Some(Some(false)), context_window: Some(1000000), max_output: Some(128000), ..Delta::BASE }),
    ("claude-sonnet-5-5-thinking", Delta {  vision: Some(true), pdf: Some(true), search: Some(true), reasoning: Some(true), thinking_format: Some(Some("claude-adaptive")), thinking_off_type: Some(Some("between_tools")), forced_tool_choice: Some(Some(false)), context_window: Some(1000000), max_output: Some(128000), ..Delta::BASE }),
    ("claude-sonnet-5-5-max", Delta {  vision: Some(true), pdf: Some(true), search: Some(true), reasoning: Some(true), thinking_format: Some(Some("claude-adaptive")), thinking_off_type: Some(Some("between_tools")), forced_tool_choice: Some(Some(false)), context_window: Some(1000000), max_output: Some(128000), ..Delta::BASE }),
    ("claude-sonnet-5-5-high", Delta {  vision: Some(true), pdf: Some(true), search: Some(true), reasoning: Some(true), thinking_format: Some(Some("claude-adaptive")), thinking_off_type: Some(Some("between_tools")), forced_tool_choice: Some(Some(false)), context_window: Some(1000000), max_output: Some(128000), ..Delta::BASE }),
    ("claude-sonnet-5-5-medium", Delta {  vision: Some(true), pdf: Some(true), search: Some(true), reasoning: Some(true), thinking_format: Some(Some("claude-adaptive")), thinking_off_type: Some(Some("between_tools")), forced_tool_choice: Some(Some(false)), context_window: Some(1000000), max_output: Some(128000), ..Delta::BASE }),
    ("claude-sonnet-5-5-low", Delta {  vision: Some(true), pdf: Some(true), search: Some(true), reasoning: Some(true), thinking_format: Some(Some("claude-adaptive")), thinking_off_type: Some(Some("between_tools")), forced_tool_choice: Some(Some(false)), context_window: Some(1000000), max_output: Some(128000), ..Delta::BASE }),
    ("claude-sonnet-5", Delta {  vision: Some(true), pdf: Some(true), search: Some(true), reasoning: Some(true), thinking_format: Some(Some("claude-adaptive")), context_window: Some(1000000), max_output: Some(128000), ..Delta::BASE }),
    ("claude-sonnet-5-thinking", Delta {  vision: Some(true), pdf: Some(true), search: Some(true), reasoning: Some(true), thinking_format: Some(Some("claude-adaptive")), context_window: Some(1000000), max_output: Some(128000), ..Delta::BASE }),
    ("claude-sonnet-5-agentic", Delta {  vision: Some(true), pdf: Some(true), search: Some(true), reasoning: Some(true), thinking_format: Some(Some("claude-adaptive")), context_window: Some(1000000), max_output: Some(128000), ..Delta::BASE }),
    ("claude-sonnet-5-thinking-agentic", Delta {  vision: Some(true), pdf: Some(true), search: Some(true), reasoning: Some(true), thinking_format: Some(Some("claude-adaptive")), context_window: Some(1000000), max_output: Some(128000), ..Delta::BASE }),
    ("gpt-image-1", Delta {  image_output: Some(true), tools: Some(false), ..Delta::BASE }),
    ("glm-5.3-flash", Delta {  vision: Some(true), pdf: Some(true), video_input: Some(true), reasoning: Some(true), thinking_format: Some(Some("zai")), thinking_can_disable: Some(false), context_window: Some(1000000), max_output: Some(131072), ..Delta::BASE }),
    ("glm-4.6v", Delta {  vision: Some(true), video_input: Some(true), reasoning: Some(true), thinking_format: Some(Some("zai")), context_window: Some(128000), max_output: Some(32768), ..Delta::BASE }),
    ("glm-4.5v", Delta {  vision: Some(true), video_input: Some(true), reasoning: Some(true), thinking_format: Some(Some("zai")), context_window: Some(64000), max_output: Some(16384), ..Delta::BASE }),
    ("glm-5.2", Delta {  reasoning: Some(true), thinking_format: Some(Some("zai")), thinking_can_disable: Some(false), thinking_effort_supported: Some(true), context_window: Some(1000000), max_output: Some(131072), ..Delta::BASE }),
    ("glm-5.3-flash-free", Delta {  vision: Some(true), pdf: Some(true), video_input: Some(true), reasoning: Some(true), thinking_format: Some(Some("openai")), thinking_can_disable: Some(false), context_window: Some(1000000), max_output: Some(128000), ..Delta::BASE }),
    ("deepseek-v4-flash-vision-exp", Delta {  vision: Some(true), reasoning: Some(true), thinking_format: Some(Some("deepseek")), context_window: Some(1000000), max_output: Some(384000), ..Delta::BASE }),
    ("deepseek-v4.1-flash", Delta {  vision: Some(true), reasoning: Some(true), thinking_format: Some(Some("deepseek")), context_window: Some(1000000), max_output: Some(384000), ..Delta::BASE }),
    ("deepseek-v4-1-flash", Delta {  vision: Some(true), reasoning: Some(true), thinking_format: Some(Some("deepseek")), context_window: Some(1000000), max_output: Some(384000), ..Delta::BASE }),
    ("deepseek-flash", Delta {  vision: Some(true), reasoning: Some(true), thinking_format: Some(Some("deepseek")), context_window: Some(128000), max_output: Some(64000), ..Delta::BASE }),
    ("vision-model", Delta {  vision: Some(true), reasoning: Some(true), thinking_format: Some(Some("qwen")), context_window: Some(1000000), ..Delta::BASE }),
    ("coder-model", Delta {  reasoning: Some(true), thinking_format: Some(Some("qwen")), context_window: Some(1000000), ..Delta::BASE }),
    ("kimi-k3", Delta {  vision: Some(true), video_input: Some(true), reasoning: Some(true), thinking_format: Some(Some("kimi")), thinking_can_disable: Some(false), context_window: Some(1048576), max_output: Some(131072), ..Delta::BASE }),
    ("k3", Delta {  vision: Some(true), video_input: Some(true), reasoning: Some(true), thinking_format: Some(Some("kimi")), thinking_can_disable: Some(false), context_window: Some(1048576), max_output: Some(131072), ..Delta::BASE }),
    ("kimi-k3.1-pro", Delta {  vision: Some(true), video_input: Some(true), reasoning: Some(true), thinking_format: Some(Some("kimi")), thinking_can_disable: Some(false), context_window: Some(1048576), max_output: Some(131072), ..Delta::BASE }),
    ("k3.1-pro", Delta {  vision: Some(true), video_input: Some(true), reasoning: Some(true), thinking_format: Some(Some("kimi")), thinking_can_disable: Some(false), context_window: Some(1048576), max_output: Some(131072), ..Delta::BASE }),
    ("k3.1-pro-highspeed", Delta {  vision: Some(true), video_input: Some(true), reasoning: Some(true), thinking_format: Some(Some("kimi")), thinking_can_disable: Some(false), context_window: Some(1048576), max_output: Some(131072), ..Delta::BASE }),
    ("kimi-for-coding", Delta {  vision: Some(true), video_input: Some(true), reasoning: Some(true), thinking_format: Some(Some("kimi")), thinking_can_disable: Some(false), context_window: Some(262144), max_output: Some(65536), ..Delta::BASE }),
    ("kimi-for-coding-highspeed", Delta {  vision: Some(true), video_input: Some(true), reasoning: Some(true), thinking_format: Some(Some("kimi")), thinking_can_disable: Some(false), context_window: Some(262144), max_output: Some(65536), ..Delta::BASE }),
    ("kimi-k2.7-code", Delta {  vision: Some(true), video_input: Some(true), reasoning: Some(true), thinking_format: Some(Some("kimi")), thinking_can_disable: Some(false), context_window: Some(262144), max_output: Some(65536), ..Delta::BASE }),
    ("kimi-k2.7-code-highspeed", Delta {  vision: Some(true), video_input: Some(true), reasoning: Some(true), thinking_format: Some(Some("kimi")), thinking_can_disable: Some(false), context_window: Some(262144), max_output: Some(65536), ..Delta::BASE }),
    ("muse-spark-1.2-contributor-free", Delta {  vision: Some(true), reasoning: Some(true), thinking_format: Some(Some("openai")), context_window: Some(1048576), max_output: Some(131072), ..Delta::BASE }),
    ("muse-spark-1.3-contributor-free", Delta {  vision: Some(true), reasoning: Some(true), thinking_format: Some(Some("openai")), context_window: Some(1048576), max_output: Some(131072), ..Delta::BASE }),
    ("union-alpha", Delta {  vision: Some(true), context_window: Some(262144), max_output: Some(131072), ..Delta::BASE }),
    ("space-bunny-free", Delta {  vision: Some(true), video_input: Some(true), reasoning: Some(true), thinking_format: Some(Some("openai")), context_window: Some(1048576), max_output: Some(524288), ..Delta::BASE }),
    ("space-bunny", Delta {  vision: Some(true), video_input: Some(true), reasoning: Some(true), thinking_format: Some(Some("openai")), context_window: Some(1048576), max_output: Some(524288), ..Delta::BASE }),
    ("big-pickle", Delta {  reasoning: Some(true), thinking_format: Some(Some("openai")), context_window: Some(200000), max_output: Some(32000), ..Delta::BASE }),
    ("exo-free", Delta {  vision: Some(true), reasoning: Some(true), thinking_format: Some(Some("openai")), context_window: Some(1048576), max_output: Some(131072), ..Delta::BASE }),
    ("fledge-alpha-free", Delta {  vision: Some(true), reasoning: Some(true), thinking_format: Some(Some("openai")), context_window: Some(1048576), max_output: Some(131072), ..Delta::BASE }),
    ("longcat-2.0", Delta {  reasoning: Some(true), thinking_format: Some(Some("openai")), context_window: Some(1000000), max_output: Some(131072), ..Delta::BASE }),
    ("longcat-2.0-free", Delta {  reasoning: Some(true), thinking_format: Some(Some("openai")), context_window: Some(1000000), max_output: Some(131072), ..Delta::BASE }),
    ("longcat-2.5-preview-free", Delta {  vision: Some(true), reasoning: Some(true), thinking_format: Some(Some("openai")), context_window: Some(1000000), max_output: Some(131072), ..Delta::BASE }),
    ("north-mini-code-free", Delta {  reasoning: Some(true), thinking_format: Some(Some("openai")), context_window: Some(256000), max_output: Some(64000), ..Delta::BASE }),
    ("ring-2.6-1t-free", Delta {  reasoning: Some(true), thinking_format: Some(Some("openai")), context_window: Some(262000), max_output: Some(66000), ..Delta::BASE }),
    ("x-preview-f-free", Delta {  vision: Some(true), video_input: Some(true), reasoning: Some(true), thinking_format: Some(Some("openai")), context_window: Some(1000000), max_output: Some(131072), ..Delta::BASE }),
    ("longcat-2.5-free", Delta {  reasoning: Some(true), thinking_format: Some(Some("openai")), context_window: Some(1000000), max_output: Some(262144), ..Delta::BASE }),
    ("iceman-free", Delta {  reasoning: Some(true), thinking_format: Some(Some("openai")), context_window: Some(262144), max_output: Some(131072), ..Delta::BASE }),
    ("inkling-2-small-free", Delta {  reasoning: Some(true), thinking_format: Some(Some("openai")), context_window: Some(1048576), max_output: Some(131072), ..Delta::BASE }),
    ("beam-free", Delta {  reasoning: Some(true), thinking_format: Some(Some("openai")), context_window: Some(1048576), max_output: Some(131072), ..Delta::BASE }),
    ("flint-40b-free", Delta {  reasoning: Some(true), thinking_format: Some(Some("openai")), context_window: Some(262144), max_output: Some(65536), ..Delta::BASE }),
    ("nemotron-3.5-super-vl-free", Delta {  reasoning: Some(true), thinking_format: Some(Some("openai")), context_window: Some(1048576), max_output: Some(131072), ..Delta::BASE }),
    ("jev-1.13-free", Delta {  reasoning: Some(false), thinking_format: Some(Some("openai")), context_window: Some(64000), max_output: Some(32000), ..Delta::BASE }),
    ("nemotron-3.5-lightning-free", Delta {  reasoning: Some(true), thinking_format: Some(Some("openai")), context_window: Some(262144), max_output: Some(262144), ..Delta::BASE }),
    ("hy4-flash-free", Delta {  reasoning: Some(true), thinking_format: Some(Some("openai")), context_window: Some(1048576), max_output: Some(65536), ..Delta::BASE }),
    ("tidepool-alpha-free", Delta {  reasoning: Some(true), thinking_format: Some(Some("openai")), context_window: Some(1048576), max_output: Some(131072), ..Delta::BASE }),
];

static PROVIDER_CAPABILITIES: &[(&str, &[(&str, Delta)])] = &[
    ("minimax", &[("MiniMax-M4", Delta {  vision: Some(true), tools: Some(true), reasoning: Some(true), thinking_format: Some(Some("claude-adaptive")), thinking_can_disable: Some(false), context_window: Some(1000000), max_output: Some(262144), ..Delta::BASE })] as &[(&str, Delta)]),
    ("mistral", &[("mistral-large-latest", Delta {  vision: Some(true), context_window: Some(1048576), ..Delta::BASE }), ("mistral-large-4", Delta {  vision: Some(true), context_window: Some(1048576), ..Delta::BASE }), ("mistral-large-4-0", Delta {  vision: Some(true), context_window: Some(1048576), ..Delta::BASE })] as &[(&str, Delta)]),
    ("nvidia", &[("nvidia/nemotron-3.5-bolt-e4b", Delta {  tools: Some(true), context_window: Some(128000), max_output: Some(8192), ..Delta::BASE }), ("nvidia/nemotron-3.5-lightning-30b-a3b", Delta {  tools: Some(false), reasoning: Some(true), thinking_format: Some(Some("openai")), context_window: Some(128000), max_output: Some(8192), ..Delta::BASE }), ("nvidia/nemotron-3-nano-omni-30b-a3b-reasoning", Delta {  tools: Some(false), reasoning: Some(true), thinking_format: Some(Some("openai")), context_window: Some(128000), max_output: Some(8192), ..Delta::BASE }), ("nvidia/nemotron-3-ultra-550b-a55b", Delta {  tools: Some(true), reasoning: Some(true), thinking_format: Some(Some("openai")), context_window: Some(1000000), max_output: Some(8192), ..Delta::BASE }), ("poolside/laguna-xs-2.1", Delta {  tools: Some(true), context_window: Some(200000), max_output: Some(32000), ..Delta::BASE }), ("meta/llama-guard-4-12b", Delta {  tools: Some(false), context_window: Some(128000), max_output: Some(4096), ..Delta::BASE }), ("nvidia/riva-translate-4b-instruct-v2", Delta {  tools: Some(false), context_window: Some(128000), max_output: Some(4096), ..Delta::BASE }), ("meta/llama-3.3-70b-instruct", Delta {  tools: Some(true), context_window: Some(128000), max_output: Some(4096), ..Delta::BASE }), ("minimaxai/minimax-m2.7", Delta {  tools: Some(false), reasoning: Some(true), thinking_format: Some(Some("openai")), thinking_can_disable: Some(false), context_window: Some(200000), max_output: Some(131072), ..Delta::BASE }), ("minimaxai/minimax-m3.1-flash", Delta {  vision: Some(true), tools: Some(true), reasoning: Some(true), thinking_format: Some(Some("openai")), thinking_can_disable: Some(false), context_window: Some(262144), max_output: Some(131072), ..Delta::BASE }), ("minimaxai/minimax-m3", Delta {  vision: Some(true), tools: Some(false), reasoning: Some(true), thinking_format: Some(Some("openai")), thinking_can_disable: Some(false), context_window: Some(512000), max_output: Some(131072), ..Delta::BASE }), ("z-ai/glm-5.2", Delta {  tools: Some(false), reasoning: Some(true), thinking_format: Some(Some("openai")), context_window: Some(200000), max_output: Some(128000), ..Delta::BASE }), ("deepseek-ai/deepseek-v4-pro", Delta {  tools: Some(true), reasoning: Some(true), thinking_format: Some(Some("openai")), context_window: Some(1000000), max_output: Some(65536), ..Delta::BASE }), ("deepseek-ai/deepseek-v4-flash", Delta {  tools: Some(true), reasoning: Some(true), thinking_format: Some(Some("openai")), context_window: Some(1000000), max_output: Some(65536), ..Delta::BASE })] as &[(&str, Delta)]),
    ("opencode-go", &[("glm-5.3-flash", Delta {  vision: Some(true), pdf: Some(true), video_input: Some(true), reasoning: Some(true), thinking_format: Some(Some("openai")), thinking_can_disable: Some(false), context_window: Some(1000000), max_output: Some(131072), ..Delta::BASE }), ("claude-haiku-5-5", Delta {  vision: Some(true), search: Some(true), reasoning: Some(true), thinking_format: Some(Some("claude-adaptive")), context_window: Some(1000000), max_output: Some(128000), ..Delta::BASE })] as &[(&str, Delta)]),
    ("github", &[("claude-haiku-5.5", Delta {  vision: Some(true), pdf: Some(true), search: Some(true), reasoning: Some(true), thinking_format: Some(Some("claude-adaptive")), context_window: Some(1000000), max_output: Some(128000), ..Delta::BASE })] as &[(&str, Delta)]),
    ("google-ai-plan", &[("gemini-flash-lite-latest", Delta {  vision: Some(true), audio_input: Some(true), video_input: Some(true), search: Some(true), reasoning: Some(true), thinking_format: Some(Some("gemini-level")), thinking_can_disable: Some(false), context_window: Some(1048576), max_output: Some(65536), ..Delta::BASE })] as &[(&str, Delta)]),
    ("opencode", &[("mimo-v2.6-flash-free", Delta {  vision: Some(true), audio_input: Some(true), video_input: Some(true), reasoning: Some(true), thinking_format: Some(Some("openai")), thinking_can_disable: Some(true), context_window: Some(1048576), max_output: Some(131072), ..Delta::BASE }), ("deepseek-v4.1-flash-free", Delta {  vision: Some(true), reasoning: Some(true), thinking_format: Some(Some("deepseek")), context_window: Some(330000), max_output: Some(128000), ..Delta::BASE })] as &[(&str, Delta)]),
    ("commandcode", &[("claude-haiku-5-5", Delta {  vision: Some(true), search: Some(true), reasoning: Some(true), thinking_format: Some(Some("commandcode")), thinking_effort_supported: Some(true), context_window: Some(1000000), max_output: Some(128000), ..Delta::BASE })] as &[(&str, Delta)]),
    ("codex", &[("gpt-6-astra", Delta {  vision: Some(true), search: Some(true), reasoning: Some(true), thinking_format: Some(Some("openai")), context_window: Some(272000), max_output: Some(128000), ..Delta::BASE }), ("gpt-6-sol", Delta {  vision: Some(true), search: Some(true), reasoning: Some(true), thinking_format: Some(Some("openai")), context_window: Some(272000), max_output: Some(128000), ..Delta::BASE }), ("gpt-6.1-sol", Delta {  vision: Some(true), search: Some(true), reasoning: Some(true), thinking_format: Some(Some("openai")), context_window: Some(272000), max_output: Some(128000), ..Delta::BASE }), ("gpt-6.1-terra", Delta {  vision: Some(true), search: Some(true), reasoning: Some(true), thinking_format: Some(Some("openai")), context_window: Some(500000), max_output: Some(128000), ..Delta::BASE }), ("gpt-6-luna", Delta {  vision: Some(true), search: Some(true), reasoning: Some(true), thinking_format: Some(Some("openai")), context_window: Some(272000), max_output: Some(128000), ..Delta::BASE }), ("gpt-6-astra[1m]", Delta {  vision: Some(true), search: Some(true), reasoning: Some(true), thinking_format: Some(Some("openai")), context_window: Some(872000), max_output: Some(128000), ..Delta::BASE }), ("gpt-6-sol[1m]", Delta {  vision: Some(true), search: Some(true), reasoning: Some(true), thinking_format: Some(Some("openai")), context_window: Some(872000), max_output: Some(128000), ..Delta::BASE }), ("gpt-6-luna[1m]", Delta {  vision: Some(true), search: Some(true), reasoning: Some(true), thinking_format: Some(Some("openai")), context_window: Some(872000), max_output: Some(128000), ..Delta::BASE }), ("gpt-5.6-sol[1m]", Delta {  vision: Some(true), search: Some(true), reasoning: Some(true), thinking_format: Some(Some("openai")), context_window: Some(872000), max_output: Some(128000), ..Delta::BASE }), ("gpt-5.6-terra[1m]", Delta {  vision: Some(true), search: Some(true), reasoning: Some(true), thinking_format: Some(Some("openai")), context_window: Some(872000), max_output: Some(128000), ..Delta::BASE }), ("gpt-5.6-luna[1m]", Delta {  vision: Some(true), search: Some(true), reasoning: Some(true), thinking_format: Some(Some("openai")), context_window: Some(872000), max_output: Some(128000), ..Delta::BASE }), ("gpt-5.6-sol", Delta {  vision: Some(true), search: Some(true), reasoning: Some(true), thinking_format: Some(Some("openai")), context_window: Some(372000), max_output: Some(128000), ..Delta::BASE }), ("gpt-5.6-sol-review", Delta {  vision: Some(true), search: Some(true), reasoning: Some(true), thinking_format: Some(Some("openai")), context_window: Some(372000), max_output: Some(128000), ..Delta::BASE }), ("gpt-5.6-terra", Delta {  vision: Some(true), search: Some(true), reasoning: Some(true), thinking_format: Some(Some("openai")), context_window: Some(272000), max_output: Some(128000), ..Delta::BASE }), ("gpt-5.6-terra-review", Delta {  vision: Some(true), search: Some(true), reasoning: Some(true), thinking_format: Some(Some("openai")), context_window: Some(272000), max_output: Some(128000), ..Delta::BASE }), ("gpt-5.6-luna", Delta {  vision: Some(true), search: Some(true), reasoning: Some(true), thinking_format: Some(Some("openai")), context_window: Some(272000), max_output: Some(128000), ..Delta::BASE }), ("gpt-5.6-luna-review", Delta {  vision: Some(true), search: Some(true), reasoning: Some(true), thinking_format: Some(Some("openai")), context_window: Some(272000), max_output: Some(128000), ..Delta::BASE })] as &[(&str, Delta)]),
    ("kiro", &[("auto", Delta {  vision: Some(true), ..Delta::BASE }), ("gpt-5.6-sol", Delta {  vision: Some(true), search: Some(true), reasoning: Some(true), thinking_format: Some(Some("openai")), context_window: Some(272000), max_output: Some(128000), ..Delta::BASE }), ("gpt-5.6-terra", Delta {  vision: Some(true), search: Some(true), reasoning: Some(true), thinking_format: Some(Some("openai")), context_window: Some(272000), max_output: Some(128000), ..Delta::BASE }), ("gpt-5.6-luna", Delta {  vision: Some(true), search: Some(true), reasoning: Some(true), thinking_format: Some(Some("openai")), context_window: Some(272000), max_output: Some(128000), ..Delta::BASE }), ("gpt-5.6-sol-thinking", Delta {  vision: Some(true), search: Some(true), reasoning: Some(true), thinking_format: Some(Some("openai")), context_window: Some(272000), max_output: Some(128000), ..Delta::BASE }), ("gpt-5.6-terra-thinking", Delta {  vision: Some(true), search: Some(true), reasoning: Some(true), thinking_format: Some(Some("openai")), context_window: Some(272000), max_output: Some(128000), ..Delta::BASE }), ("gpt-5.6-luna-thinking", Delta {  vision: Some(true), search: Some(true), reasoning: Some(true), thinking_format: Some(Some("openai")), context_window: Some(272000), max_output: Some(128000), ..Delta::BASE }), ("gpt-5.6-sol-agentic", Delta {  vision: Some(true), search: Some(true), reasoning: Some(true), thinking_format: Some(Some("openai")), context_window: Some(272000), max_output: Some(128000), ..Delta::BASE }), ("gpt-5.6-terra-agentic", Delta {  vision: Some(true), search: Some(true), reasoning: Some(true), thinking_format: Some(Some("openai")), context_window: Some(272000), max_output: Some(128000), ..Delta::BASE }), ("gpt-5.6-luna-agentic", Delta {  vision: Some(true), search: Some(true), reasoning: Some(true), thinking_format: Some(Some("openai")), context_window: Some(272000), max_output: Some(128000), ..Delta::BASE }), ("gpt-5.6-sol-thinking-agentic", Delta {  vision: Some(true), search: Some(true), reasoning: Some(true), thinking_format: Some(Some("openai")), context_window: Some(272000), max_output: Some(128000), ..Delta::BASE }), ("gpt-5.6-terra-thinking-agentic", Delta {  vision: Some(true), search: Some(true), reasoning: Some(true), thinking_format: Some(Some("openai")), context_window: Some(272000), max_output: Some(128000), ..Delta::BASE }), ("gpt-5.6-luna-thinking-agentic", Delta {  vision: Some(true), search: Some(true), reasoning: Some(true), thinking_format: Some(Some("openai")), context_window: Some(272000), max_output: Some(128000), ..Delta::BASE })] as &[(&str, Delta)]),
    ("devin-cli", &[("gpt-5.4-high", Delta {  vision: Some(true), search: Some(true), reasoning: Some(true), thinking_format: Some(Some("openai")), context_window: Some(200000), max_output: Some(128000), ..Delta::BASE }), ("gpt-5.4-medium", Delta {  vision: Some(true), search: Some(true), reasoning: Some(true), thinking_format: Some(Some("openai")), context_window: Some(200000), max_output: Some(128000), ..Delta::BASE }), ("gpt-5.4-low", Delta {  vision: Some(true), search: Some(true), reasoning: Some(true), thinking_format: Some(Some("openai")), context_window: Some(200000), max_output: Some(128000), ..Delta::BASE }), ("gpt-5.5-xhigh", Delta {  vision: Some(true), search: Some(true), reasoning: Some(true), thinking_format: Some(Some("openai")), context_window: Some(200000), max_output: Some(128000), ..Delta::BASE }), ("gpt-5.5-high", Delta {  vision: Some(true), search: Some(true), reasoning: Some(true), thinking_format: Some(Some("openai")), context_window: Some(200000), max_output: Some(128000), ..Delta::BASE }), ("gpt-5.5-medium", Delta {  vision: Some(true), search: Some(true), reasoning: Some(true), thinking_format: Some(Some("openai")), context_window: Some(200000), max_output: Some(128000), ..Delta::BASE }), ("gpt-5.5-low", Delta {  vision: Some(true), search: Some(true), reasoning: Some(true), thinking_format: Some(Some("openai")), context_window: Some(200000), max_output: Some(128000), ..Delta::BASE })] as &[(&str, Delta)]),
    ("codebuddy-cn", &[("glm-5.2", Delta {  vision: Some(true), reasoning: Some(true), thinking_format: Some(Some("openai")), thinking_can_disable: Some(true), context_window: Some(1000000), max_output: Some(131072), ..Delta::BASE }), ("glm-5.1", Delta {  vision: Some(true), reasoning: Some(true), thinking_format: Some(Some("openai")), thinking_can_disable: Some(false), context_window: Some(200000), max_output: Some(48000), ..Delta::BASE }), ("glm-5.0", Delta {  reasoning: Some(true), thinking_format: Some(Some("openai")), context_window: Some(200000), max_output: Some(48000), ..Delta::BASE }), ("glm-4.7", Delta {  reasoning: Some(true), thinking_format: Some(Some("openai")), context_window: Some(200000), max_output: Some(48000), ..Delta::BASE }), ("minimax-m3", Delta {  vision: Some(true), reasoning: Some(true), thinking_format: Some(Some("openai")), thinking_can_disable: Some(false), context_window: Some(512000), max_output: Some(524288), ..Delta::BASE }), ("kimi-k2.5", Delta {  vision: Some(true), reasoning: Some(true), thinking_format: Some(Some("openai")), thinking_can_disable: Some(false), context_window: Some(164000), max_output: Some(32000), ..Delta::BASE }), ("hy3-preview", Delta {  vision: Some(true), reasoning: Some(true), thinking_format: Some(Some("openai")), thinking_can_disable: Some(false), context_window: Some(192000), max_output: Some(64000), ..Delta::BASE }), ("deepseek-v4-flash", Delta {  reasoning: Some(true), thinking_format: Some(Some("openai")), thinking_can_disable: Some(false), context_window: Some(1000000), max_output: Some(50000), ..Delta::BASE }), ("deepseek-v3-2-volc", Delta {  reasoning: Some(true), thinking_format: Some(Some("openai")), thinking_can_disable: Some(false), context_window: Some(96000), max_output: Some(32000), ..Delta::BASE }), ("hy3", Delta {  vision: Some(true), reasoning: Some(true), thinking_format: Some(Some("openai")), thinking_can_disable: Some(false), context_window: Some(192000), max_output: Some(64000), ..Delta::BASE }), ("hy4-preview", Delta {  vision: Some(true), reasoning: Some(true), thinking_format: Some(Some("openai")), thinking_can_disable: Some(false), context_window: Some(1000000), max_output: Some(64000), ..Delta::BASE }), ("glm-5.3", Delta {  vision: Some(true), reasoning: Some(true), thinking_format: Some(Some("openai")), thinking_can_disable: Some(true), context_window: Some(1000000), max_output: Some(131072), ..Delta::BASE }), ("glm-5.3-flash", Delta {  vision: Some(true), reasoning: Some(true), thinking_format: Some(Some("openai")), thinking_can_disable: Some(true), context_window: Some(1000000), max_output: Some(131072), ..Delta::BASE }), ("kimi-k3-1", Delta {  vision: Some(true), reasoning: Some(true), thinking_format: Some(Some("openai")), thinking_can_disable: Some(false), context_window: Some(1000000), max_output: Some(1048576), ..Delta::BASE }), ("kimi-k2.8-preview", Delta {  vision: Some(true), reasoning: Some(true), thinking_format: Some(Some("openai")), thinking_can_disable: Some(true), context_window: Some(300000), max_output: Some(131072), ..Delta::BASE }), ("deepseek-v4-pro", Delta {  vision: Some(true), reasoning: Some(true), thinking_format: Some(Some("openai")), thinking_can_disable: Some(true), context_window: Some(1000000), max_output: Some(393216), ..Delta::BASE }), ("deepseek-v4.1-flash", Delta {  vision: Some(true), reasoning: Some(true), thinking_format: Some(Some("openai")), thinking_can_disable: Some(true), context_window: Some(1000000), max_output: Some(393216), ..Delta::BASE })] as &[(&str, Delta)]),
    ("poolside", &[("laguna-s-2.1", Delta {  reasoning: Some(true), thinking_format: Some(Some("openai")), context_window: Some(1000000), max_output: Some(32000), ..Delta::BASE }), ("laguna-xs-2.1", Delta {  reasoning: Some(true), thinking_format: Some(Some("openai")), context_window: Some(200000), max_output: Some(32000), ..Delta::BASE })] as &[(&str, Delta)]),
    ("ollama", &[("deepseek-v4.1-flash:cloud", Delta {  vision: Some(true), reasoning: Some(true), thinking_format: Some(Some("deepseek")), context_window: Some(1000000), max_output: Some(384000), ..Delta::BASE })] as &[(&str, Delta)]),
    ("alitp-intl", &[("qwen4-max", Delta {  vision: Some(true), video_input: Some(true), reasoning: Some(true), thinking_format: Some(Some("qwen")), context_window: Some(1000000), max_output: Some(393216), ..Delta::BASE }), ("qwen4-max-preview", Delta {  vision: Some(true), video_input: Some(true), reasoning: Some(true), thinking_format: Some(Some("qwen")), context_window: Some(1000000), max_output: Some(393216), ..Delta::BASE }), ("qwen3.8-max", Delta {  vision: Some(true), video_input: Some(true), reasoning: Some(true), thinking_format: Some(Some("qwen")), context_window: Some(1000000), max_output: Some(131072), ..Delta::BASE }), ("qwen3.8-flash", Delta {  vision: Some(true), reasoning: Some(true), thinking_format: Some(Some("qwen")), context_window: Some(1000000), max_output: Some(131072), ..Delta::BASE }), ("qwen3.7-max", Delta {  vision: Some(false), reasoning: Some(true), thinking_format: Some(Some("qwen")), context_window: Some(1000000), max_output: Some(131072), ..Delta::BASE }), ("qwen3.7-plus", Delta {  vision: Some(true), reasoning: Some(true), thinking_format: Some(Some("qwen")), context_window: Some(1000000), max_output: Some(131072), ..Delta::BASE }), ("deepseek-v4-pro-0813", Delta {  reasoning: Some(true), thinking_format: Some(Some("deepseek")), thinking_effort_supported: Some(true), context_window: Some(1000000), max_output: Some(393216), ..Delta::BASE })] as &[(&str, Delta)]),
    ("qwencloud", &[("qwen4-max", Delta {  vision: Some(true), video_input: Some(true), reasoning: Some(true), thinking_format: Some(Some("qwen")), context_window: Some(1000000), max_output: Some(393216), ..Delta::BASE }), ("qwen4-max-preview", Delta {  vision: Some(true), video_input: Some(true), reasoning: Some(true), thinking_format: Some(Some("qwen")), context_window: Some(1000000), max_output: Some(393216), ..Delta::BASE }), ("qwen3.8-max", Delta {  vision: Some(true), video_input: Some(true), reasoning: Some(true), thinking_format: Some(Some("qwen")), context_window: Some(1000000), max_output: Some(131072), ..Delta::BASE }), ("qwen3.8-flash", Delta {  vision: Some(true), reasoning: Some(true), thinking_format: Some(Some("qwen")), context_window: Some(1000000), max_output: Some(131072), ..Delta::BASE }), ("qwen3.7-max", Delta {  vision: Some(false), reasoning: Some(true), thinking_format: Some(Some("qwen")), context_window: Some(1000000), max_output: Some(131072), ..Delta::BASE }), ("qwen3.7-plus", Delta {  vision: Some(true), reasoning: Some(true), thinking_format: Some(Some("qwen")), context_window: Some(1000000), max_output: Some(131072), ..Delta::BASE }), ("deepseek-v4-pro-0813", Delta {  reasoning: Some(true), thinking_format: Some(Some("deepseek")), thinking_effort_supported: Some(true), context_window: Some(1000000), max_output: Some(393216), ..Delta::BASE })] as &[(&str, Delta)]),
    ("minimax-code", &[("MiniMax-M3.1-Flash-Preview", Delta {  vision: Some(true), reasoning: Some(true), thinking_format: Some(Some("claude-adaptive")), thinking_can_disable: Some(false), context_window: Some(512000), max_output: Some(128000), ..Delta::BASE }), ("MiniMax-M3", Delta {  vision: Some(true), reasoning: Some(true), thinking_format: Some(Some("claude-adaptive")), context_window: Some(512000), max_output: Some(128000), ..Delta::BASE }), ("MiniMax-M2.7", Delta {  reasoning: Some(true), thinking_format: Some(Some("claude-adaptive")), thinking_can_disable: Some(false), context_window: Some(200000), max_output: Some(128000), ..Delta::BASE }), ("MiniMax-M2.7-highspeed", Delta {  reasoning: Some(true), thinking_format: Some(Some("claude-adaptive")), thinking_can_disable: Some(false), context_window: Some(200000), max_output: Some(128000), ..Delta::BASE })] as &[(&str, Delta)]),
    ("nous", &[("meituan/longcat-2.0:free", Delta {  tools: Some(true), reasoning: Some(true), thinking_format: Some(Some("nous")), context_window: Some(1048756), max_output: Some(262144), ..Delta::BASE }), ("meituan/longcat-2.5-preview:free", Delta {  vision: Some(true), tools: Some(true), reasoning: Some(true), thinking_format: Some(Some("nous")), context_window: Some(1048576), max_output: Some(131072), ..Delta::BASE }), ("stepfun/step-5-preview:free", Delta {  vision: Some(true), video_input: Some(true), tools: Some(true), reasoning: Some(true), thinking_format: Some(Some("nous")), context_window: Some(1000000), max_output: Some(64000), ..Delta::BASE }), ("upstage/solar-mini4:free", Delta {  tools: Some(true), reasoning: Some(true), thinking_format: Some(Some("nous")), context_window: Some(524288), max_output: Some(131072), ..Delta::BASE }), ("stepfun/step-3.7-flash:free", Delta {  vision: Some(true), video_input: Some(true), tools: Some(true), reasoning: Some(true), thinking_format: Some(Some("nous")), context_window: Some(262144), max_output: Some(256000), ..Delta::BASE }), ("poolside/laguna-s-2.1:free", Delta {  tools: Some(true), reasoning: Some(true), thinking_format: Some(Some("nous")), context_window: Some(262144), max_output: Some(131072), ..Delta::BASE }), ("poolside/laguna-xs-2.1:free", Delta {  tools: Some(true), reasoning: Some(true), thinking_format: Some(Some("nous")), context_window: Some(262144), max_output: Some(32768), ..Delta::BASE }), ("stealth/missingno", Delta {  tools: Some(true), reasoning: Some(true), thinking_format: Some(Some("nous")), context_window: Some(262144), max_output: Some(131072), ..Delta::BASE })] as &[(&str, Delta)]),
    ("qoder", &[("auto", Delta {  context_window: Some(200000), max_output: Some(32768), ..Delta::BASE }), ("efficient", Delta {  context_window: Some(200000), max_output: Some(32768), ..Delta::BASE }), ("lite", Delta {  context_window: Some(200000), max_output: Some(32768), ..Delta::BASE }), ("ultimate", Delta {  vision: Some(true), reasoning: Some(true), context_window: Some(200000), max_output: Some(65536), ..Delta::BASE }), ("performance", Delta {  vision: Some(true), context_window: Some(200000), max_output: Some(65536), ..Delta::BASE }), ("qmodel_38max", Delta {  vision: Some(true), reasoning: Some(true), context_window: Some(200000), max_output: Some(65536), ..Delta::BASE }), ("qmodel_latest", Delta {  vision: Some(true), context_window: Some(200000), max_output: Some(65536), ..Delta::BASE }), ("qmodel", Delta {  vision: Some(true), context_window: Some(200000), max_output: Some(65536), ..Delta::BASE }), ("qfmodel", Delta {  vision: Some(true), reasoning: Some(true), context_window: Some(200000), max_output: Some(65536), ..Delta::BASE }), ("kmodel_latest", Delta {  vision: Some(true), context_window: Some(200000), max_output: Some(65536), ..Delta::BASE }), ("kmodel", Delta {  vision: Some(true), context_window: Some(200000), max_output: Some(65536), ..Delta::BASE }), ("gmodel", Delta {  vision: Some(true), reasoning: Some(true), context_window: Some(200000), max_output: Some(65536), ..Delta::BASE }), ("gfmodel", Delta {  vision: Some(true), reasoning: Some(true), context_window: Some(200000), max_output: Some(65536), ..Delta::BASE }), ("dmodel", Delta {  vision: Some(true), reasoning: Some(true), context_window: Some(200000), max_output: Some(65536), ..Delta::BASE }), ("dfmodel", Delta {  vision: Some(true), reasoning: Some(true), context_window: Some(200000), max_output: Some(65536), ..Delta::BASE }), ("mmodel", Delta {  vision: Some(true), context_window: Some(200000), max_output: Some(65536), ..Delta::BASE }), ("smodel", Delta {  vision: Some(true), reasoning: Some(true), context_window: Some(180000), max_output: Some(65536), ..Delta::BASE }), ("cmodel", Delta {  vision: Some(true), reasoning: Some(true), context_window: Some(180000), max_output: Some(65536), ..Delta::BASE })] as &[(&str, Delta)]),
    ("qoder-cn", &[("auto", Delta {  context_window: Some(200000), max_output: Some(32768), ..Delta::BASE }), ("efficient", Delta {  context_window: Some(200000), max_output: Some(32768), ..Delta::BASE }), ("lite", Delta {  context_window: Some(200000), max_output: Some(32768), ..Delta::BASE }), ("ultimate", Delta {  vision: Some(true), reasoning: Some(true), context_window: Some(200000), max_output: Some(65536), ..Delta::BASE }), ("performance", Delta {  vision: Some(true), context_window: Some(200000), max_output: Some(65536), ..Delta::BASE }), ("qmodel_38max", Delta {  vision: Some(true), reasoning: Some(true), context_window: Some(200000), max_output: Some(65536), ..Delta::BASE }), ("qmodel_latest", Delta {  vision: Some(true), context_window: Some(200000), max_output: Some(65536), ..Delta::BASE }), ("qmodel", Delta {  vision: Some(true), context_window: Some(200000), max_output: Some(65536), ..Delta::BASE }), ("qfmodel", Delta {  vision: Some(true), reasoning: Some(true), context_window: Some(200000), max_output: Some(65536), ..Delta::BASE }), ("kmodel_latest", Delta {  vision: Some(true), context_window: Some(200000), max_output: Some(65536), ..Delta::BASE }), ("kmodel", Delta {  vision: Some(true), context_window: Some(200000), max_output: Some(65536), ..Delta::BASE }), ("gmodel", Delta {  vision: Some(true), reasoning: Some(true), context_window: Some(200000), max_output: Some(65536), ..Delta::BASE }), ("gfmodel", Delta {  vision: Some(true), reasoning: Some(true), context_window: Some(200000), max_output: Some(65536), ..Delta::BASE }), ("dmodel", Delta {  vision: Some(true), reasoning: Some(true), context_window: Some(200000), max_output: Some(65536), ..Delta::BASE }), ("dfmodel", Delta {  vision: Some(true), reasoning: Some(true), context_window: Some(200000), max_output: Some(65536), ..Delta::BASE }), ("mmodel", Delta {  vision: Some(true), context_window: Some(200000), max_output: Some(65536), ..Delta::BASE }), ("smodel", Delta {  vision: Some(true), reasoning: Some(true), context_window: Some(180000), max_output: Some(65536), ..Delta::BASE }), ("cmodel", Delta {  vision: Some(true), reasoning: Some(true), context_window: Some(180000), max_output: Some(65536), ..Delta::BASE })] as &[(&str, Delta)]),
    ("cx", &[("gpt-6-astra", Delta {  vision: Some(true), search: Some(true), reasoning: Some(true), thinking_format: Some(Some("openai")), context_window: Some(272000), max_output: Some(128000), ..Delta::BASE }), ("gpt-6-sol", Delta {  vision: Some(true), search: Some(true), reasoning: Some(true), thinking_format: Some(Some("openai")), context_window: Some(272000), max_output: Some(128000), ..Delta::BASE }), ("gpt-6.1-sol", Delta {  vision: Some(true), search: Some(true), reasoning: Some(true), thinking_format: Some(Some("openai")), context_window: Some(272000), max_output: Some(128000), ..Delta::BASE }), ("gpt-6.1-terra", Delta {  vision: Some(true), search: Some(true), reasoning: Some(true), thinking_format: Some(Some("openai")), context_window: Some(500000), max_output: Some(128000), ..Delta::BASE }), ("gpt-6-luna", Delta {  vision: Some(true), search: Some(true), reasoning: Some(true), thinking_format: Some(Some("openai")), context_window: Some(272000), max_output: Some(128000), ..Delta::BASE }), ("gpt-6-astra[1m]", Delta {  vision: Some(true), search: Some(true), reasoning: Some(true), thinking_format: Some(Some("openai")), context_window: Some(872000), max_output: Some(128000), ..Delta::BASE }), ("gpt-6-sol[1m]", Delta {  vision: Some(true), search: Some(true), reasoning: Some(true), thinking_format: Some(Some("openai")), context_window: Some(872000), max_output: Some(128000), ..Delta::BASE }), ("gpt-6-luna[1m]", Delta {  vision: Some(true), search: Some(true), reasoning: Some(true), thinking_format: Some(Some("openai")), context_window: Some(872000), max_output: Some(128000), ..Delta::BASE }), ("gpt-5.6-sol[1m]", Delta {  vision: Some(true), search: Some(true), reasoning: Some(true), thinking_format: Some(Some("openai")), context_window: Some(872000), max_output: Some(128000), ..Delta::BASE }), ("gpt-5.6-terra[1m]", Delta {  vision: Some(true), search: Some(true), reasoning: Some(true), thinking_format: Some(Some("openai")), context_window: Some(872000), max_output: Some(128000), ..Delta::BASE }), ("gpt-5.6-luna[1m]", Delta {  vision: Some(true), search: Some(true), reasoning: Some(true), thinking_format: Some(Some("openai")), context_window: Some(872000), max_output: Some(128000), ..Delta::BASE }), ("gpt-5.6-sol", Delta {  vision: Some(true), search: Some(true), reasoning: Some(true), thinking_format: Some(Some("openai")), context_window: Some(372000), max_output: Some(128000), ..Delta::BASE }), ("gpt-5.6-sol-review", Delta {  vision: Some(true), search: Some(true), reasoning: Some(true), thinking_format: Some(Some("openai")), context_window: Some(372000), max_output: Some(128000), ..Delta::BASE }), ("gpt-5.6-terra", Delta {  vision: Some(true), search: Some(true), reasoning: Some(true), thinking_format: Some(Some("openai")), context_window: Some(272000), max_output: Some(128000), ..Delta::BASE }), ("gpt-5.6-terra-review", Delta {  vision: Some(true), search: Some(true), reasoning: Some(true), thinking_format: Some(Some("openai")), context_window: Some(272000), max_output: Some(128000), ..Delta::BASE }), ("gpt-5.6-luna", Delta {  vision: Some(true), search: Some(true), reasoning: Some(true), thinking_format: Some(Some("openai")), context_window: Some(272000), max_output: Some(128000), ..Delta::BASE }), ("gpt-5.6-luna-review", Delta {  vision: Some(true), search: Some(true), reasoning: Some(true), thinking_format: Some(Some("openai")), context_window: Some(272000), max_output: Some(128000), ..Delta::BASE })] as &[(&str, Delta)]),
    ("dv", &[("gpt-5.4-high", Delta {  vision: Some(true), search: Some(true), reasoning: Some(true), thinking_format: Some(Some("openai")), context_window: Some(200000), max_output: Some(128000), ..Delta::BASE }), ("gpt-5.4-medium", Delta {  vision: Some(true), search: Some(true), reasoning: Some(true), thinking_format: Some(Some("openai")), context_window: Some(200000), max_output: Some(128000), ..Delta::BASE }), ("gpt-5.4-low", Delta {  vision: Some(true), search: Some(true), reasoning: Some(true), thinking_format: Some(Some("openai")), context_window: Some(200000), max_output: Some(128000), ..Delta::BASE }), ("gpt-5.5-xhigh", Delta {  vision: Some(true), search: Some(true), reasoning: Some(true), thinking_format: Some(Some("openai")), context_window: Some(200000), max_output: Some(128000), ..Delta::BASE }), ("gpt-5.5-high", Delta {  vision: Some(true), search: Some(true), reasoning: Some(true), thinking_format: Some(Some("openai")), context_window: Some(200000), max_output: Some(128000), ..Delta::BASE }), ("gpt-5.5-medium", Delta {  vision: Some(true), search: Some(true), reasoning: Some(true), thinking_format: Some(Some("openai")), context_window: Some(200000), max_output: Some(128000), ..Delta::BASE }), ("gpt-5.5-low", Delta {  vision: Some(true), search: Some(true), reasoning: Some(true), thinking_format: Some(Some("openai")), context_window: Some(200000), max_output: Some(128000), ..Delta::BASE })] as &[(&str, Delta)]),
    ("devin", &[("gpt-5.4-high", Delta {  vision: Some(true), search: Some(true), reasoning: Some(true), thinking_format: Some(Some("openai")), context_window: Some(200000), max_output: Some(128000), ..Delta::BASE }), ("gpt-5.4-medium", Delta {  vision: Some(true), search: Some(true), reasoning: Some(true), thinking_format: Some(Some("openai")), context_window: Some(200000), max_output: Some(128000), ..Delta::BASE }), ("gpt-5.4-low", Delta {  vision: Some(true), search: Some(true), reasoning: Some(true), thinking_format: Some(Some("openai")), context_window: Some(200000), max_output: Some(128000), ..Delta::BASE }), ("gpt-5.5-xhigh", Delta {  vision: Some(true), search: Some(true), reasoning: Some(true), thinking_format: Some(Some("openai")), context_window: Some(200000), max_output: Some(128000), ..Delta::BASE }), ("gpt-5.5-high", Delta {  vision: Some(true), search: Some(true), reasoning: Some(true), thinking_format: Some(Some("openai")), context_window: Some(200000), max_output: Some(128000), ..Delta::BASE }), ("gpt-5.5-medium", Delta {  vision: Some(true), search: Some(true), reasoning: Some(true), thinking_format: Some(Some("openai")), context_window: Some(200000), max_output: Some(128000), ..Delta::BASE }), ("gpt-5.5-low", Delta {  vision: Some(true), search: Some(true), reasoning: Some(true), thinking_format: Some(Some("openai")), context_window: Some(200000), max_output: Some(128000), ..Delta::BASE })] as &[(&str, Delta)]),
    ("minimax-cn", &[("MiniMax-M4", Delta {  vision: Some(true), tools: Some(true), reasoning: Some(true), thinking_format: Some(Some("claude-adaptive")), thinking_can_disable: Some(false), context_window: Some(1000000), max_output: Some(262144), ..Delta::BASE })] as &[(&str, Delta)]),
    ("minimax-code-global", &[("MiniMax-M3.1-Flash-Preview", Delta {  vision: Some(true), reasoning: Some(true), thinking_format: Some(Some("claude-adaptive")), thinking_can_disable: Some(false), context_window: Some(512000), max_output: Some(128000), ..Delta::BASE }), ("MiniMax-M3", Delta {  vision: Some(true), reasoning: Some(true), thinking_format: Some(Some("claude-adaptive")), context_window: Some(512000), max_output: Some(128000), ..Delta::BASE }), ("MiniMax-M2.7", Delta {  reasoning: Some(true), thinking_format: Some(Some("claude-adaptive")), thinking_can_disable: Some(false), context_window: Some(200000), max_output: Some(128000), ..Delta::BASE }), ("MiniMax-M2.7-highspeed", Delta {  reasoning: Some(true), thinking_format: Some(Some("claude-adaptive")), thinking_can_disable: Some(false), context_window: Some(200000), max_output: Some(128000), ..Delta::BASE })] as &[(&str, Delta)]),
    ("sensenova-intl", &[("sensenova-6.8-flash", Delta {  vision: Some(true), reasoning: Some(true), thinking_format: Some(Some("openai")), context_window: Some(262144), max_output: Some(65536), ..Delta::BASE }), ("sensenova-6.8-flash-lite", Delta {  vision: Some(true), reasoning: Some(true), thinking_format: Some(Some("openai")), context_window: Some(262144), max_output: Some(65536), ..Delta::BASE }), ("sensenova-6.7-flash-lite", Delta {  vision: Some(true), reasoning: Some(true), thinking_format: Some(Some("openai")), context_window: Some(262144), max_output: Some(65536), ..Delta::BASE })] as &[(&str, Delta)]),
];

static PATTERN_CAPABILITIES: &[(&str, Delta)] = &[
    ("*claude*opus-5*", Delta {  vision: Some(true), pdf: Some(true), search: Some(true), reasoning: Some(true), thinking_format: Some(Some("claude-adaptive")), context_window: Some(1000000), max_output: Some(128000), ..Delta::BASE }),
    ("*claude*sonnet-5*", Delta {  vision: Some(true), pdf: Some(true), search: Some(true), reasoning: Some(true), thinking_format: Some(Some("claude-adaptive")), context_window: Some(1000000), max_output: Some(128000), ..Delta::BASE }),
    ("*claude*opus-4.6*", Delta {  vision: Some(true), pdf: Some(true), search: Some(true), reasoning: Some(true), thinking_format: Some(Some("claude-adaptive")), ..Delta::BASE }),
    ("*claude*opus-4.7*", Delta {  vision: Some(true), pdf: Some(true), search: Some(true), reasoning: Some(true), thinking_format: Some(Some("claude-adaptive")), ..Delta::BASE }),
    ("*claude*opus-4.8*", Delta {  vision: Some(true), pdf: Some(true), search: Some(true), reasoning: Some(true), thinking_format: Some(Some("claude-adaptive")), ..Delta::BASE }),
    ("*claude*sonnet-4.6*", Delta {  vision: Some(true), pdf: Some(true), search: Some(true), reasoning: Some(true), thinking_format: Some(Some("claude-adaptive")), ..Delta::BASE }),
    ("*claude*sonnet-4.7*", Delta {  vision: Some(true), pdf: Some(true), search: Some(true), reasoning: Some(true), thinking_format: Some(Some("claude-adaptive")), ..Delta::BASE }),
    ("*claude*haiku-5*", Delta {  vision: Some(true), pdf: Some(true), search: Some(true), reasoning: Some(true), thinking_format: Some(Some("claude-budget")), ..Delta::BASE }),
    ("*claude*haiku-4*", Delta {  vision: Some(true), pdf: Some(true), search: Some(true), reasoning: Some(true), thinking_format: Some(Some("claude-budget")), ..Delta::BASE }),
    ("*claude*opus-4*", Delta {  vision: Some(true), pdf: Some(true), search: Some(true), reasoning: Some(true), thinking_format: Some(Some("claude-budget")), ..Delta::BASE }),
    ("*claude*sonnet-4*", Delta {  vision: Some(true), pdf: Some(true), search: Some(true), reasoning: Some(true), thinking_format: Some(Some("claude-budget")), ..Delta::BASE }),
    ("*claude*haiku*", Delta {  vision: Some(true), search: Some(true), reasoning: Some(true), thinking_format: Some(Some("claude-budget")), ..Delta::BASE }),
    ("*claude*opus*", Delta {  vision: Some(true), search: Some(true), reasoning: Some(true), thinking_format: Some(Some("claude-budget")), ..Delta::BASE }),
    ("*claude*sonnet*", Delta {  vision: Some(true), search: Some(true), reasoning: Some(true), thinking_format: Some(Some("claude-budget")), ..Delta::BASE }),
    ("*claude*fable*", Delta {  vision: Some(true), pdf: Some(true), search: Some(true), reasoning: Some(true), thinking_format: Some(Some("claude-budget")), context_window: Some(1000000), max_output: Some(128000), ..Delta::BASE }),
    ("*claude*mythos*", Delta {  vision: Some(true), pdf: Some(true), search: Some(true), reasoning: Some(true), thinking_format: Some(Some("claude-budget")), context_window: Some(1000000), max_output: Some(128000), ..Delta::BASE }),
    ("*claude-3*", Delta {  vision: Some(true), ..Delta::BASE }),
    ("*claude*", Delta {  vision: Some(true), search: Some(true), reasoning: Some(true), thinking_format: Some(Some("claude-budget")), ..Delta::BASE }),
    ("*gemini*image*", Delta {  vision: Some(true), image_output: Some(true), context_window: Some(1048576), ..Delta::BASE }),
    ("*gemini-4-hydrogen*", Delta {  vision: Some(true), pdf: Some(true), audio_input: Some(true), video_input: Some(true), search: Some(true), reasoning: Some(true), thinking_format: Some(Some("gemini-level")), thinking_can_disable: Some(false), long_decode: Some(true), context_window: Some(1048576), max_output: Some(65536), ..Delta::BASE }),
    ("*gemini-4*", Delta {  vision: Some(true), audio_input: Some(true), video_input: Some(true), search: Some(true), reasoning: Some(true), thinking_format: Some(Some("gemini-level")), thinking_can_disable: Some(false), context_window: Some(1048576), max_output: Some(65536), ..Delta::BASE }),
    ("*gemini-3.8*", Delta {  vision: Some(true), audio_input: Some(true), video_input: Some(true), search: Some(true), reasoning: Some(true), thinking_format: Some(Some("gemini-level")), thinking_can_disable: Some(false), context_window: Some(1048576), max_output: Some(65536), ..Delta::BASE }),
    ("*gemini-3.7*", Delta {  vision: Some(true), audio_input: Some(true), video_input: Some(true), search: Some(true), reasoning: Some(true), thinking_format: Some(Some("gemini-level")), thinking_can_disable: Some(false), context_window: Some(1048576), max_output: Some(65536), ..Delta::BASE }),
    ("*gemini-3*pro*", Delta {  vision: Some(true), audio_input: Some(true), video_input: Some(true), search: Some(true), reasoning: Some(true), thinking_format: Some(Some("gemini-level")), thinking_can_disable: Some(false), context_window: Some(1048576), max_output: Some(65535), ..Delta::BASE }),
    ("*gemini-3*", Delta {  vision: Some(true), audio_input: Some(true), video_input: Some(true), search: Some(true), reasoning: Some(true), thinking_format: Some(Some("gemini-level")), thinking_can_disable: Some(false), context_window: Some(1048576), max_output: Some(65536), ..Delta::BASE }),
    ("*gemini-2.5*", Delta {  vision: Some(true), audio_input: Some(true), video_input: Some(true), search: Some(true), reasoning: Some(true), thinking_format: Some(Some("gemini-budget")), thinking_range: Some(Some(ThinkingRange { min: 0, max: 24576 })), context_window: Some(1048576), max_output: Some(65536), ..Delta::BASE }),
    ("*gemini-2*", Delta {  vision: Some(true), audio_input: Some(true), video_input: Some(true), search: Some(true), context_window: Some(1048576), max_output: Some(65536), ..Delta::BASE }),
    ("*gemini*", Delta {  vision: Some(true), search: Some(true), context_window: Some(1048576), ..Delta::BASE }),
    ("*gemma*", Delta {  vision: Some(true), context_window: Some(128000), ..Delta::BASE }),
    ("*nanobanana*", Delta {  vision: Some(true), image_output: Some(true), ..Delta::BASE }),
    ("*gpt-6*image*", Delta {  image_output: Some(true), ..Delta::BASE }),
    ("*gpt-6*", Delta {  vision: Some(true), search: Some(true), reasoning: Some(true), thinking_format: Some(Some("openai")), context_window: Some(1050000), max_output: Some(128000), ..Delta::BASE }),
    ("*gpt-5*image*", Delta {  image_output: Some(true), ..Delta::BASE }),
    ("*gpt-5*codex*", Delta {  search: Some(true), reasoning: Some(true), thinking_format: Some(Some("openai")), context_window: Some(400000), max_output: Some(128000), ..Delta::BASE }),
    ("*gpt-5.4-mini*", Delta {  vision: Some(true), search: Some(true), reasoning: Some(true), thinking_format: Some(Some("openai")), context_window: Some(400000), max_output: Some(128000), ..Delta::BASE }),
    ("*gpt-5.4-nano*", Delta {  vision: Some(true), search: Some(true), reasoning: Some(true), thinking_format: Some(Some("openai")), context_window: Some(400000), max_output: Some(128000), ..Delta::BASE }),
    ("*gpt-5.4*", Delta {  vision: Some(true), search: Some(true), reasoning: Some(true), thinking_format: Some(Some("openai")), context_window: Some(1050000), max_output: Some(128000), ..Delta::BASE }),
    ("*gpt-5.5*", Delta {  vision: Some(true), search: Some(true), reasoning: Some(true), thinking_format: Some(Some("openai")), context_window: Some(1050000), max_output: Some(128000), ..Delta::BASE }),
    ("*gpt-5.6*", Delta {  vision: Some(true), search: Some(true), reasoning: Some(true), thinking_format: Some(Some("openai")), context_window: Some(1050000), max_output: Some(128000), ..Delta::BASE }),
    ("*gpt-5*", Delta {  vision: Some(true), search: Some(true), reasoning: Some(true), thinking_format: Some(Some("openai")), context_window: Some(400000), max_output: Some(128000), ..Delta::BASE }),
    ("*gpt-4o*", Delta {  vision: Some(true), search: Some(true), context_window: Some(128000), max_output: Some(16384), ..Delta::BASE }),
    ("*gpt-4.1*", Delta {  vision: Some(true), context_window: Some(1000000), max_output: Some(32768), ..Delta::BASE }),
    ("*gpt-4-turbo*", Delta {  vision: Some(true), context_window: Some(128000), ..Delta::BASE }),
    ("*gpt-4*", Delta {  context_window: Some(128000), ..Delta::BASE }),
    ("*gpt-3.5*", Delta {  context_window: Some(16385), max_output: Some(4096), ..Delta::BASE }),
    ("*gpt-oss*", Delta {  reasoning: Some(true), thinking_format: Some(Some("openai")), context_window: Some(128000), ..Delta::BASE }),
    ("*o1-mini*", Delta {  reasoning: Some(true), thinking_format: Some(Some("openai")), context_window: Some(128000), ..Delta::BASE }),
    ("*o1*", Delta {  vision: Some(true), reasoning: Some(true), thinking_format: Some(Some("openai")), context_window: Some(200000), max_output: Some(100000), ..Delta::BASE }),
    ("*o3*", Delta {  vision: Some(true), reasoning: Some(true), thinking_format: Some(Some("openai")), context_window: Some(200000), max_output: Some(100000), ..Delta::BASE }),
    ("*o4*", Delta {  vision: Some(true), reasoning: Some(true), thinking_format: Some(Some("openai")), context_window: Some(200000), max_output: Some(100000), ..Delta::BASE }),
    ("*grok*image*", Delta {  image_output: Some(true), ..Delta::BASE }),
    ("*grok-code*", Delta {  reasoning: Some(true), thinking_format: Some(Some("openai")), context_window: Some(256000), ..Delta::BASE }),
    ("*grok-4.7*", Delta {  vision: Some(true), search: Some(true), reasoning: Some(true), thinking_format: Some(Some("openai")), context_window: Some(500000), max_output: Some(500000), ..Delta::BASE }),
    ("*grok-4.6*", Delta {  vision: Some(true), search: Some(true), reasoning: Some(true), thinking_format: Some(Some("openai")), context_window: Some(500000), max_output: Some(500000), ..Delta::BASE }),
    ("*grok-4.5*", Delta {  vision: Some(true), search: Some(true), reasoning: Some(true), thinking_format: Some(Some("openai")), context_window: Some(500000), max_output: Some(64000), ..Delta::BASE }),
    ("*grok-4*", Delta {  vision: Some(true), search: Some(true), reasoning: Some(true), thinking_format: Some(Some("openai")), context_window: Some(256000), ..Delta::BASE }),
    ("*grok-3*", Delta {  vision: Some(true), search: Some(true), reasoning: Some(true), thinking_format: Some(Some("openai")), context_window: Some(131072), ..Delta::BASE }),
    ("*grok*", Delta {  vision: Some(true), search: Some(true), reasoning: Some(true), thinking_format: Some(Some("openai")), context_window: Some(256000), ..Delta::BASE }),
    ("*qwen*vl*", Delta {  vision: Some(true), reasoning: Some(true), thinking_format: Some(Some("qwen")), context_window: Some(262144), ..Delta::BASE }),
    ("*qwen*omni*", Delta {  vision: Some(true), audio_input: Some(true), video_input: Some(true), reasoning: Some(true), thinking_format: Some(Some("qwen")), context_window: Some(262144), max_output: Some(65536), ..Delta::BASE }),
    ("*qwen*coder*", Delta {  reasoning: Some(true), thinking_format: Some(Some("qwen")), context_window: Some(1000000), ..Delta::BASE }),
    ("*qwen*max*", Delta {  vision: Some(true), reasoning: Some(true), thinking_format: Some(Some("qwen")), context_window: Some(1000000), max_output: Some(65536), ..Delta::BASE }),
    ("*qwen3.5*", Delta {  vision: Some(true), video_input: Some(true), reasoning: Some(true), thinking_format: Some(Some("qwen")), context_window: Some(1000000), max_output: Some(65536), ..Delta::BASE }),
    ("*qwen3.6*", Delta {  vision: Some(true), video_input: Some(true), reasoning: Some(true), thinking_format: Some(Some("qwen")), context_window: Some(1000000), max_output: Some(65536), ..Delta::BASE }),
    ("*qwen3.7*", Delta {  vision: Some(true), video_input: Some(true), reasoning: Some(true), thinking_format: Some(Some("qwen")), context_window: Some(1000000), max_output: Some(65536), ..Delta::BASE }),
    ("*qwen*plus*", Delta {  vision: Some(true), reasoning: Some(true), thinking_format: Some(Some("qwen")), context_window: Some(1000000), max_output: Some(65536), ..Delta::BASE }),
    ("*qwen*235b*", Delta {  reasoning: Some(true), thinking_format: Some(Some("qwen")), context_window: Some(262144), ..Delta::BASE }),
    ("*qwq*", Delta {  reasoning: Some(true), thinking_format: Some(Some("qwen")), thinking_can_disable: Some(false), context_window: Some(131072), ..Delta::BASE }),
    ("*qwen*", Delta {  reasoning: Some(true), thinking_format: Some(Some("qwen")), context_window: Some(262144), ..Delta::BASE }),
    ("*kimi*k3*", Delta {  vision: Some(true), video_input: Some(true), reasoning: Some(true), thinking_format: Some(Some("kimi")), thinking_can_disable: Some(false), context_window: Some(1048576), max_output: Some(131072), ..Delta::BASE }),
    ("*kimi*for-coding*", Delta {  vision: Some(true), video_input: Some(true), reasoning: Some(true), thinking_format: Some(Some("kimi")), thinking_can_disable: Some(false), context_window: Some(262144), max_output: Some(65536), ..Delta::BASE }),
    ("*kimi*k2.7*code*", Delta {  vision: Some(true), video_input: Some(true), reasoning: Some(true), thinking_format: Some(Some("kimi")), thinking_can_disable: Some(false), context_window: Some(262144), max_output: Some(65536), ..Delta::BASE }),
    ("*kimi*k2*", Delta {  vision: Some(true), reasoning: Some(true), thinking_format: Some(Some("kimi")), context_window: Some(262144), max_output: Some(262144), ..Delta::BASE }),
    ("*kimi*", Delta {  reasoning: Some(true), thinking_format: Some(Some("kimi")), context_window: Some(262144), ..Delta::BASE }),
    ("*glm-5.4*", Delta {  vision: Some(true), pdf: Some(true), video_input: Some(true), reasoning: Some(true), thinking_format: Some(Some("zai")), thinking_can_disable: Some(false), thinking_effort_supported: Some(true), context_window: Some(1000000), max_output: Some(128000), ..Delta::BASE }),
    ("*glm-5.3*", Delta {  reasoning: Some(true), thinking_format: Some(Some("zai")), thinking_can_disable: Some(false), thinking_effort_supported: Some(true), context_window: Some(1000000), max_output: Some(128000), ..Delta::BASE }),
    ("*glm-5.2*", Delta {  reasoning: Some(true), thinking_format: Some(Some("zai")), thinking_effort_supported: Some(true), context_window: Some(1000000), max_output: Some(128000), ..Delta::BASE }),
    ("*glm-5*", Delta {  reasoning: Some(true), thinking_format: Some(Some("zai")), context_window: Some(200000), max_output: Some(128000), ..Delta::BASE }),
    ("*glm-4.7*", Delta {  reasoning: Some(true), thinking_format: Some(Some("zai")), context_window: Some(200000), max_output: Some(128000), ..Delta::BASE }),
    ("*glm-4*", Delta {  reasoning: Some(true), thinking_format: Some(Some("zai")), context_window: Some(200000), ..Delta::BASE }),
    ("*glm*", Delta {  reasoning: Some(true), thinking_format: Some(Some("zai")), context_window: Some(200000), ..Delta::BASE }),
    ("*deepseek-v4.*", Delta {  vision: Some(true), reasoning: Some(true), thinking_format: Some(Some("deepseek")), thinking_effort_supported: Some(true), context_window: Some(1000000), max_output: Some(128000), ..Delta::BASE }),
    ("*deepseek-v4*", Delta {  reasoning: Some(true), thinking_format: Some(Some("deepseek")), thinking_effort_supported: Some(true), context_window: Some(1000000), max_output: Some(384000), ..Delta::BASE }),
    ("*reasoner*", Delta {  reasoning: Some(true), thinking_format: Some(Some("deepseek")), thinking_can_disable: Some(false), context_window: Some(128000), ..Delta::BASE }),
    ("*deepseek-r*", Delta {  reasoning: Some(true), thinking_format: Some(Some("deepseek")), thinking_can_disable: Some(false), context_window: Some(128000), ..Delta::BASE }),
    ("*deepseek-chat*", Delta {  context_window: Some(128000), ..Delta::BASE }),
    ("*deepseek*", Delta {  reasoning: Some(true), thinking_format: Some(Some("deepseek")), context_window: Some(128000), ..Delta::BASE }),
    ("*minimax*image*", Delta {  image_output: Some(true), ..Delta::BASE }),
    ("*minimax-m3*", Delta {  vision: Some(true), reasoning: Some(true), thinking_format: Some(Some("minimax")), context_window: Some(1000000), max_output: Some(131072), ..Delta::BASE }),
    ("*minimax-m2.7*", Delta {  vision: Some(true), reasoning: Some(true), thinking_format: Some(Some("minimax")), thinking_can_disable: Some(false), context_window: Some(204800), max_output: Some(131072), ..Delta::BASE }),
    ("*minimax-m2.5*", Delta {  vision: Some(true), reasoning: Some(true), thinking_format: Some(Some("minimax")), thinking_can_disable: Some(false), context_window: Some(204800), max_output: Some(131072), ..Delta::BASE }),
    ("*minimax*", Delta {  reasoning: Some(true), thinking_format: Some(Some("minimax")), thinking_can_disable: Some(false), context_window: Some(200000), max_output: Some(131072), ..Delta::BASE }),
    ("*mimo*v2.6*", Delta {  vision: Some(true), audio_input: Some(true), video_input: Some(true), reasoning: Some(true), thinking_format: Some(Some("deepseek")), thinking_can_disable: Some(false), context_window: Some(1048576), max_output: Some(131072), ..Delta::BASE }),
    ("*mimo*v2.5*", Delta {  vision: Some(true), audio_input: Some(true), video_input: Some(true), reasoning: Some(true), thinking_format: Some(Some("deepseek")), thinking_can_disable: Some(false), context_window: Some(1048576), max_output: Some(131072), ..Delta::BASE }),
    ("*mimo*omni*", Delta {  vision: Some(true), audio_input: Some(true), reasoning: Some(true), thinking_format: Some(Some("deepseek")), thinking_can_disable: Some(false), context_window: Some(262144), max_output: Some(131072), ..Delta::BASE }),
    ("*mimo*", Delta {  vision: Some(true), reasoning: Some(true), thinking_format: Some(Some("deepseek")), thinking_can_disable: Some(false), context_window: Some(262144), max_output: Some(131072), ..Delta::BASE }),
    ("*llama-4*", Delta {  vision: Some(true), context_window: Some(1000000), ..Delta::BASE }),
    ("*llama*", Delta {  context_window: Some(128000), ..Delta::BASE }),
    ("*codestral*", Delta {  context_window: Some(256000), ..Delta::BASE }),
    ("*mistral-large*", Delta {  vision: Some(true), context_window: Some(256000), ..Delta::BASE }),
    ("*mistral*", Delta {  context_window: Some(128000), ..Delta::BASE }),
    ("*command-a-vision*", Delta {  vision: Some(true), context_window: Some(128000), ..Delta::BASE }),
    ("*command*", Delta {  context_window: Some(128000), ..Delta::BASE }),
    ("*sonar*", Delta {  search: Some(true), context_window: Some(128000), ..Delta::BASE }),
    ("*pplx*", Delta {  search: Some(true), context_window: Some(128000), ..Delta::BASE }),
    ("*perplexity*", Delta {  search: Some(true), context_window: Some(128000), ..Delta::BASE }),
    ("*laguna-s-2.1*free*", Delta {  reasoning: Some(true), thinking_format: Some(Some("openai")), context_window: Some(200000), max_output: Some(32000), ..Delta::BASE }),
    ("*laguna-s-2.1*", Delta {  reasoning: Some(true), thinking_format: Some(Some("openai")), context_window: Some(1000000), max_output: Some(32000), ..Delta::BASE }),
    ("*laguna*", Delta {  reasoning: Some(true), thinking_format: Some(Some("openai")), context_window: Some(200000), max_output: Some(32000), ..Delta::BASE }),
    ("*muse*spark*", Delta {  vision: Some(true), reasoning: Some(true), thinking_format: Some(Some("openai")), context_window: Some(1048576), max_output: Some(131072), ..Delta::BASE }),
    ("*hunyuan*", Delta {  reasoning: Some(true), thinking_format: Some(Some("hunyuan")), context_window: Some(262144), max_output: Some(262144), ..Delta::BASE }),
    ("hy3*", Delta {  reasoning: Some(true), thinking_format: Some(Some("hunyuan")), context_window: Some(262144), max_output: Some(262144), ..Delta::BASE }),
    ("*step-*", Delta {  reasoning: Some(true), thinking_format: Some(Some("step")), context_window: Some(128000), ..Delta::BASE }),
    ("*nemotron*", Delta {  reasoning: Some(true), context_window: Some(128000), ..Delta::BASE }),
    ("*ling-*", Delta {  reasoning: Some(true), context_window: Some(128000), ..Delta::BASE }),
];

/// Mirror `MODEL_CAPABILITIES` JS (84 entri) — id kanonis persis, hanya delta vs DEFAULT.
pub fn model_capabilities() -> &'static [(&'static str, Delta)] {
    MODEL_CAPABILITIES
}

/// Mirror `PROVIDER_CAPABILITIES` JS (26 provider) — override per provider.
pub fn provider_capabilities() -> &'static [(&'static str, &'static [(&'static str, Delta)])] {
    PROVIDER_CAPABILITIES
}

/// Mirror `PATTERN_CAPABILITIES` JS (115 pola) — urutan DIPERTAHANKAN persis
/// (first-match wins; pola spesifik sebelum generik).
pub fn pattern_capabilities() -> &'static [(&'static str, Delta)] {
    PATTERN_CAPABILITIES
}

/// User-added model metadata can carry dashboard service kinds instead of the
/// runtime capability names used here. Map those typed model kinds into
/// input/output capabilities so custom vision models are not treated as
/// text-only. Mirror `SERVICE_KIND_CAPABILITIES` + `capabilitiesFromServiceKind`.
pub fn capabilities_from_service_kind(kind: &str) -> Option<Capabilities> {
    let delta = match kind {
        "imageToText" => Delta { vision: Some(true), ..Delta::BASE },
        "image" => Delta { image_output: Some(true), ..Delta::BASE },
        "stt" => Delta { audio_input: Some(true), ..Delta::BASE },
        "tts" => Delta { audio_output: Some(true), ..Delta::BASE },
        "embedding" => Delta { tools: Some(false), ..Delta::BASE },
        _ => return None,
    };
    // JS mengembalikan objek parsial `{ vision: true }` dsb — BUKAN hasil
    // merge penuh. Di sini dikembalikan Capabilities penuh ter-merge di atas
    // DEFAULT_CAPABILITIES: identik dengan hasil spread konsumen JS
    // `{ ...DEFAULT_CAPABILITIES, ...partial }`, bedanya hanya bentuk
    // parsialnya tidak bisa direpresentasikan sebagai struct bertipe.
    Some(delta.apply())
}

// ── Combo aggregation ────────────────────────────────────────────────────

/// Mirror `aggregateComboCapabilities` JS.
///
/// Union:        vision, pdf, audioInput, videoInput, imageOutput, audioOutput, search
/// Intersection: tools
/// Primary:      reasoning fields dari model pertama
/// Conservative: contextWindow = min; maxOutput = max
///
/// `combo_lookup` opsional: map nama combo -> daftar model (untuk resolusi
/// nested). Depth guard 6. Combo kosong / depth > 6 -> `None` (JS `null`).
///
/// ponytail: objek hasil JS tidak menampung `thinkingEffortSupported`
/// (key absen); struct Rust selalu menampilkannya dengan nilai dari model
/// pertama. Perbedaan hanya di serialisasi JSON, bukan semantik.
pub fn aggregate_combo_capabilities(
    combo_models: &[String],
    combo_lookup: Option<&BTreeMap<String, Vec<String>>>,
) -> Option<Capabilities> {
    aggregate_combo_capabilities_depth(combo_models, combo_lookup, 0)
}

fn aggregate_combo_capabilities_depth(
    combo_models: &[String],
    combo_lookup: Option<&BTreeMap<String, Vec<String>>>,
    depth: usize,
) -> Option<Capabilities> {
    if combo_models.is_empty() || depth > 6 {
        return None;
    }
    let all_caps: Vec<Capabilities> = combo_models
        .iter()
        .map(|full_id| {
            // Nested combo: bare name (tanpa slash) yang ada di lookup — rekursi.
            if !full_id.contains('/') {
                if let Some(models) = combo_lookup.and_then(|l| l.get(full_id.as_str())) {
                    return aggregate_combo_capabilities_depth(models, combo_lookup, depth + 1)
                        .unwrap_or_else(|| get_capabilities_for_model(None, full_id));
                }
            }
            let (provider, model) = match full_id.split_once('/') {
                Some((p, m)) => (Some(p), m),
                None => (None, full_id.as_str()),
            };
            get_capabilities_for_model(provider, model)
        })
        .collect();
    let first = &all_caps[0];
    Some(Capabilities {
        vision: all_caps.iter().any(|c| c.vision),
        pdf: all_caps.iter().any(|c| c.pdf),
        audio_input: all_caps.iter().any(|c| c.audio_input),
        video_input: all_caps.iter().any(|c| c.video_input),
        image_output: all_caps.iter().any(|c| c.image_output),
        audio_output: all_caps.iter().any(|c| c.audio_output),
        search: all_caps.iter().any(|c| c.search),
        tools: all_caps.iter().all(|c| c.tools),
        reasoning: first.reasoning,
        thinking_format: first.thinking_format.clone(),
        thinking_can_disable: first.thinking_can_disable,
        thinking_range: first.thinking_range,
        thinking_effort_supported: first.thinking_effort_supported,
        thinking_off_type: first.thinking_off_type.clone(),
        forced_tool_choice: first.forced_tool_choice,
        long_decode: first.long_decode,
        context_window: all_caps.iter().map(|c| c.context_window).min().unwrap_or(0),
        max_output: all_caps.iter().map(|c| c.max_output).max().unwrap_or(0),
    })
}

// ── Catalog / custom-caps sources (globalThis slot di JS) ─────────────────

fn catalog_source_slot() -> &'static std::sync::Mutex<bool> {
    static SLOT: OnceLock<std::sync::Mutex<bool>> = OnceLock::new();
    SLOT.get_or_init(|| std::sync::Mutex::new(false))
}

/// `setCatalogSource(source)` asal (globalThis `__9rCatalogSource`).
/// Argumen `Option<&str>` dipertahankan sebagai seam tanda tangan lama:
/// `Some(_)` = pasang reader katalog, `None` = cabut. Mengembalikan
/// apakah slot kini terpasang. Pembaca sungguhan ada di
/// `crate::open_sse_providers_catalog_override` (satu binary, tanpa
/// globalThis terpisah seperti bundle JS).
pub fn set_catalog_source(source: Option<&str>) -> bool {
    let installed = source.is_some();
    *catalog_source_slot().lock().unwrap_or_else(|e| e.into_inner()) = installed;
    installed
}

/// `getCatalogSource()` asal: true bila reader katalog terpasang.
pub fn catalog_source_installed() -> bool {
    *catalog_source_slot().lock().unwrap_or_else(|e| e.into_inner())
}

/// `setCustomCapsSource(source)` asal — pasangan slot katalog. JS asal
/// tidak punya padanan modul (tidak dikonsumsi `refine()`); slot ini hanya
/// mencatat niat instalasi agar pemanggil lama tetap jujur.
pub fn set_custom_caps_source(source: Option<&str>) -> bool {
    let installed = source.is_some();
    static SLOT: OnceLock<std::sync::Mutex<bool>> = OnceLock::new();
    let slot = SLOT.get_or_init(|| std::sync::Mutex::new(false));
    *slot.lock().unwrap_or_else(|e| e.into_inner()) = installed;
    installed
}

// ── Refine + resolusi ─────────────────────────────────────────────────────

/// Mirror fungsi `refine` JS persis: katalog tersinkron (modalities +
/// limits) bila slot terpasang, lalu name-heuristic vision. Hasil tetap
/// di-merge di atas DEFAULT_CAPABILITIES, strictly additive. Urutan
/// argumen mengikuti JS `refine(base, provider, model)` — `_catalog_provider`
/// param dipertahankan hanya sebagai seam tanda tangan lama (diabaikan;
/// JS memakai provider yang sama untuk modalities dan limits).
fn refine(base: Option<Capabilities>, _catalog_provider: Option<&str>, model: &str, provider: Option<&str>) -> Capabilities {
    let mut result = match base {
        Some(b) => {
            let mut d = default_capabilities();
            // `{ ...DEFAULT_CAPABILITIES, ...base }`: entri tabel sudah
            // di-apply di atas DEFAULT, jadi base lengkap — merge ulang tidak
            // mengubah apa pun, tapi dipertahankan persis demi 1:1.
            d.vision = b.vision;
            d.pdf = b.pdf;
            d.audio_input = b.audio_input;
            d.video_input = b.video_input;
            d.image_output = b.image_output;
            d.audio_output = b.audio_output;
            d.search = b.search;
            d.tools = b.tools;
            d.reasoning = b.reasoning;
            d.thinking_format = b.thinking_format;
            d.thinking_can_disable = b.thinking_can_disable;
            d.thinking_range = b.thinking_range;
            d.thinking_effort_supported = b.thinking_effort_supported;
            d.thinking_off_type = b.thinking_off_type;
            d.forced_tool_choice = b.forced_tool_choice;
            d.long_decode = b.long_decode;
            d.context_window = b.context_window;
            d.max_output = b.max_output;
            d
        }
        None => default_capabilities(),
    };
    if catalog_source_installed() {
        let catalog = crate::open_sse_providers_catalog_override::loaded_catalog_fn();
        if let Some(modalities) = catalog
            .models
            .get(&format!("{}:{}", provider.unwrap_or(""), base_id(model)))
        {
            let getb = |k: &str| modalities.get(k).and_then(|v| v.as_bool()) == Some(true);
            if getb("vision") { result.vision = true; }
            if getb("pdf") { result.pdf = true; }
            if getb("audioInput") { result.audio_input = true; }
            if getb("videoInput") { result.video_input = true; }
        }
        let limits = catalog.providers.get(provider.unwrap_or("")).and_then(|by_provider| {
            by_provider
                .get(model)
                .cloned()
                .or_else(|| by_provider.get(&base_id(model)).cloned())
        });
        if let Some(limits) = limits {
            if let Some(ctx) = limits.get("contextWindow").and_then(|v| v.as_i64()).filter(|n| *n > 0) {
                result.context_window = ctx;
            }
            if let Some(out) = limits.get("maxOutput").and_then(|v| v.as_i64()).filter(|n| *n > 0) {
                result.max_output = out;
            }
        }
    }
    if !result.vision && providers_vision_patterns::looks_like_vision_model(model) {
        result.vision = true;
    }
    result
}

/// `baseId(model)` catalogOverride asal: buang vendor + suffix `:`, lowercase.
fn base_id(model: &str) -> String {
    crate::open_sse_providers_catalog_override::base_id_pub(model)
}

/// `baseModel`: buang prefix vendor — `"anthropic/claude-opus-4.7"` -> `"claude-opus-4.7"`.
fn base_model(model: &str) -> &str {
    match model.rfind('/') {
        Some(i) => &model[i + 1..],
        None => model,
    }
}

/// JS: `baseModel.replace(/^glm-(\d+)-(\d+)(?=-|$)/i, "glm-$1.$2")`
/// — hanya di awal, hanya `glm-<digit>-<digit>` diakhiri `-` atau ujung string.
fn normalized_glm_model(base: &str) -> String {
    let lower = base.to_lowercase();
    let Some(rest) = lower.strip_prefix("glm-") else {
        return base.to_string();
    };
    let bytes = rest.as_bytes();
    let mut i = 0;
    while i < bytes.len() && bytes[i].is_ascii_digit() {
        i += 1;
    }
    if i == 0 || i >= bytes.len() || bytes[i] != b'-' {
        return base.to_string();
    }
    let first = &rest[..i];
    let mut j = i + 1;
    let start2 = j;
    while j < bytes.len() && bytes[j].is_ascii_digit() {
        j += 1;
    }
    if j == start2 {
        return base.to_string();
    }
    if j != bytes.len() && bytes[j] != b'-' {
        return base.to_string();
    }
    let second = &rest[start2..j];
    format!("glm-{first}.{second}{}", &rest[j..])
}

// Mirrors Command Code CLI `isKnownTextOnlyModel` (no image input). New models
// default to vision; only this denylist stays text-only.
const COMMANDCODE_TEXT_ONLY: &[&str] = &[
    "deepseek/deepseek-v4-pro",
    "deepseek/deepseek-v4-flash",
    "deepseek/deepseek-v4-flash-fast",
    "zai-org/glm-5.3",
    "zai-org/glm-5.2",
    "zai-org/glm-5.2-fast",
    "zai-org/glm-5.1",
    "zai-org/glm-5",
    "minimaxai/minimax-m2.7",
    "minimax/minimax-m2.7-free",
    "minimaxai/minimax-m2.5",
    "xiaomi/mimo-v2.5-pro",
    "qwen/qwen3.6-max-preview",
    "qwen/qwen3.7-max",
    "meituan/longcat-2.0:free",
    "stepfun/step-3.5-flash",
    "tencent/hy4-preview",
    "tencent/hy3",
    "tencent/hy3-paid",
    "nvidia/nemotron-3-ultra-550b-a55b",
    "poolside/laguna-s-2.1-free",
    "inclusionai/ling-3.0-flash-free",
    "inclusionai/ling-3.0-flash-sante:free",
];

fn is_commandcode_text_only(model: &str) -> bool {
    let key = model.to_lowercase();
    if COMMANDCODE_TEXT_ONLY.contains(&key.as_str()) {
        return true;
    }
    for id in COMMANDCODE_TEXT_ONLY {
        let base = match id.rfind('/') {
            Some(i) => &id[i + 1..],
            None => id,
        };
        if key == base || key.ends_with(&format!("/{base}")) {
            return true;
        }
    }
    false
}

/// Resolve capabilities for a model using the 4-step fallback chain,
/// merged over DEFAULT_CAPABILITIES so the result is always complete.
/// Mirror `getCapabilitiesForModel(provider, model, catalogProvider = provider)`.
///
/// Urutan rantai JS dipertahankan persis: cabang commandcode dulu, lalu
/// provider override (model lalu baseModel), exact (baseModel, model,
/// normalized glm- X-Y -> glm-X.Y), pattern match pertama (normalizedModel
/// lalu model), refine() terakhir.
pub fn get_capabilities_for_model(provider: Option<&str>, model: &str) -> Capabilities {
    get_capabilities_for_model_with_catalog(provider, model, provider)
}

/// Varian dengan `catalogProvider` eksplisit — di JS parameter ketiga
/// `getCapabilitiesForModel`. Deklarasi user (`customModels` kv) diterapkan
/// terakhir sehingga bisa menimpa heuristik nama maupun tabel statis.
pub fn get_capabilities_for_model_with_catalog(
    provider: Option<&str>,
    model: &str,
    catalog_provider: Option<&str>,
) -> Capabilities {
    let mut caps = get_capabilities_base(provider, model, catalog_provider);
    if let Some(declared) = crate::open_sse_providers_custom_caps_override::get_declared_caps(provider, Some(model)) {
        apply_declared_caps(&mut caps, &declared);
    }
    caps
}

fn apply_declared_caps(caps: &mut Capabilities, declared: &crate::open_sse_providers_custom_caps_override::MapView) {
    for (key, field) in [
        ("vision", &mut caps.vision),
        ("pdf", &mut caps.pdf),
        ("audioInput", &mut caps.audio_input),
        ("videoInput", &mut caps.video_input),
        ("imageOutput", &mut caps.image_output),
        ("audioOutput", &mut caps.audio_output),
        ("search", &mut caps.search),
        ("tools", &mut caps.tools),
        ("reasoning", &mut caps.reasoning),
        ("thinkingCanDisable", &mut caps.thinking_can_disable),
        ("thinkingEffortSupported", &mut caps.thinking_effort_supported),
    ] {
        if let Some(v) = declared.get(key) {
            *field = v;
        }
    }
    if let Some(v) = declared.get("forcedToolChoice") {
        caps.forced_tool_choice = Some(v);
    }
    if let Some(v) = declared.get("longDecode") {
        caps.long_decode = Some(v);
    }
    if let Some(s) = declared.get_value("thinkingFormat").and_then(Value::as_str) {
        let t = s.trim();
        caps.thinking_format = if t.is_empty() {
            None
        } else {
            Some(t.to_string())
        };
    }
    if let Some(s) = declared.get_value("thinkingOffType").and_then(Value::as_str) {
        let t = s.trim();
        caps.thinking_off_type = if t.is_empty() {
            None
        } else {
            Some(t.to_string())
        };
    }
    if let Some(obj) = declared.get_value("thinkingRange").and_then(Value::as_object) {
        if let (Some(min), Some(max)) = (
            obj.get("min").and_then(Value::as_i64),
            obj.get("max").and_then(Value::as_i64),
        ) {
            if min >= 0 && max >= 0 && min <= max {
                caps.thinking_range = Some(ThinkingRange { min, max });
            }
        }
    }
    if let Some(n) = declared
        .get_value("contextWindow")
        .and_then(Value::as_i64)
        .filter(|n| *n > 0)
    {
        caps.context_window = n;
    }
    if let Some(n) = declared
        .get_value("maxOutput")
        .and_then(Value::as_i64)
        .filter(|n| *n > 0)
    {
        caps.max_output = n;
    }
}

fn get_capabilities_base(
    provider: Option<&str>,
    model: &str,
    catalog_provider: Option<&str>,
) -> Capabilities {
    if model.is_empty() {
        return default_capabilities();
    }
    let base = base_model(model);

    // CommandCode wire is /alpha/generate for every model. Family patterns
    // (deepseek-v4 → thinkingFormat:deepseek, vision:false) must not win here.
    if matches!(provider, Some("commandcode") | Some("cmc")) {
        if let Some(d) = provider_caps("commandcode", model) {
            return d.apply();
        }
        if let Some(d) = provider_caps("commandcode", base) {
            return d.apply();
        }
        let mut c = default_capabilities();
        c.reasoning = true;
        c.thinking_format = Some("commandcode".to_string());
        c.thinking_effort_supported = true;
        c.vision = !is_commandcode_text_only(model);
        c.context_window = 1000000;
        // The Command Code gateway (including the `cmc` wire alias) rejects
        // max_tokens above 200000 (#5268).
        c.max_output = 200000;
        return c;
    }

    // 1. Provider-specific override (model lalu baseModel)
    if let Some(p) = provider {
        if let Some(d) = provider_caps(p, model) {
            return d.apply();
        }
        if let Some(d) = provider_caps(p, base) {
            return d.apply();
        }
    }

    // 2. Canonical exact (baseModel, model, normalized), lalu refine()
    let normalized = normalized_glm_model(base);
    let exact = lookup_model(base)
        .or_else(|| lookup_model(model))
        .or_else(|| lookup_model(&normalized));
    if let Some(d) = exact {
        return refine(Some(d.apply()), catalog_provider, model, provider);
    }

    // 3. Pattern match (first match wins), normalizedModel lalu model
    for (pattern, caps) in PATTERN_CAPABILITIES {
        if providers_pricing::match_pattern(pattern, &normalized)
            || providers_pricing::match_pattern(pattern, model)
        {
            return refine(Some(caps.apply()), catalog_provider, model, provider);
        }
    }

    // 4. Floor
    refine(None, catalog_provider, model, provider)
}

// Gemini 4 (Hydrogen/Carbon/Argon) drops sampling params and requires
// functionResponse-last merged user turns. Mirror regex JS persis:
// `/(?:^|\/)gemini-4(?:$|[-.])/i`.
pub fn is_gemini4_model(model: &str) -> bool {
    let m = model.to_lowercase();
    let chars: Vec<char> = m.chars().collect();
    let pat: Vec<char> = "gemini-4".chars().collect();
    if chars.len() < pat.len() {
        return false;
    }
    (0..=chars.len() - pat.len()).any(|i| {
        chars[i..i + pat.len()] == pat[..]
            && (i == 0 || chars[i - 1] == '/')
            && (i + pat.len() == chars.len()
                || matches!(chars[i + pat.len()], '-' | '.'))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn declared_caps_override_heuristics() {
        use crate::open_sse_providers_custom_caps_override::MapView;
        let mut caps = get_capabilities_base(None, "llava-1.5-7b", None);
        assert!(caps.vision);
        assert!(!caps.reasoning);
        let mut declared = std::collections::HashMap::new();
        declared.insert("vision".to_string(), serde_json::json!(false));
        declared.insert("reasoning".to_string(), serde_json::json!(true));
        declared.insert("thinkingFormat".to_string(), serde_json::json!("openai"));
        declared.insert("thinkingCanDisable".to_string(), serde_json::json!(false));
        declared.insert("thinkingEffortSupported".to_string(), serde_json::json!(true));
        declared.insert(
            "thinkingRange".to_string(),
            serde_json::json!({ "min": 1024, "max": 32768 }),
        );
        declared.insert("contextWindow".to_string(), serde_json::json!(128000));
        declared.insert("maxOutput".to_string(), serde_json::json!(64000));
        apply_declared_caps(&mut caps, &MapView::new(declared));
        assert!(!caps.vision);
        assert!(caps.reasoning);
        assert_eq!(caps.thinking_format.as_deref(), Some("openai"));
        assert!(!caps.thinking_can_disable);
        assert!(caps.thinking_effort_supported);
        assert_eq!(caps.thinking_range, Some(ThinkingRange { min: 1024, max: 32768 }));
        assert_eq!(caps.context_window, 128000);
        assert_eq!(caps.max_output, 64000);
    }

    #[test]
    fn default_floor() {
        let c = get_capabilities_for_model(None, "some-unknown-model-xyz");
        assert_eq!(c, default_capabilities());
        assert!(c.tools);
        assert!(!c.vision);
        assert_eq!(c.context_window, 200000);
        assert_eq!(c.max_output, 64000);
        assert_eq!(c.thinking_format, None);
        let empty = get_capabilities_for_model(None, "");
        assert_eq!(empty, default_capabilities());
    }

    #[test]
    fn exact_claude_opus_4_8() {
        let c = get_capabilities_for_model(Some("anthropic"), "claude-opus-4-8");
        assert!(c.vision);
        assert!(c.pdf);
        assert!(c.reasoning);
        assert!(c.search);
        assert_eq!(c.thinking_format.as_deref(), Some("claude-adaptive"));
        assert_eq!(c.context_window, 1000000);
        assert_eq!(c.max_output, 128000);
    }

    #[test]
    fn commandcode_text_only_vs_vision_default() {
        let text_only = get_capabilities_for_model(Some("commandcode"), "deepseek/deepseek-v4-pro");
        assert!(!text_only.vision);
        assert!(text_only.reasoning);
        assert_eq!(text_only.thinking_format.as_deref(), Some("commandcode"));
        assert_eq!(text_only.context_window, 1000000);
        assert_eq!(text_only.max_output, 200000);

        let vision = get_capabilities_for_model(Some("commandcode"), "some-new-vision-model");
        assert!(vision.vision);
        assert_eq!(vision.max_output, 200000);

        // cmc adalah wire alias yang sama.
        let alias = get_capabilities_for_model(Some("cmc"), "deepseek-v4-pro");
        assert!(!alias.vision);

        // Provider override commandcode menang atas fallback generik.
        let pinned = get_capabilities_for_model(Some("commandcode"), "claude-haiku-5-5");
        assert_eq!(pinned.context_window, 1000000);
        assert_eq!(pinned.thinking_format.as_deref(), Some("commandcode"));
    }

    #[test]
    fn glm_5_2_normalized_pattern() {
        // Exact entry glm-5.2 shadows pattern — tetap harus resolusi ke
        // thinkingEffortSupported:true + thinkingCanDisable:false.
        let c = get_capabilities_for_model(None, "glm-5-2");
        assert!(c.reasoning);
        assert_eq!(c.thinking_format.as_deref(), Some("zai"));
        assert!(c.thinking_effort_supported);
        assert!(!c.thinking_can_disable);
        assert_eq!(c.context_window, 1000000);
        assert_eq!(c.max_output, 131072);
        assert_eq!(normalized_glm_model("glm-5-2-turbo"), "glm-5.2-turbo");
    }

    #[test]
    fn pattern_first_match_gpt5_not_gpt4() {
        let c5 = get_capabilities_for_model(None, "gpt-5");
        assert!(c5.vision);
        assert!(c5.reasoning);
        assert_eq!(c5.thinking_format.as_deref(), Some("openai"));
        assert_eq!(c5.context_window, 400000);
        assert_eq!(c5.max_output, 128000);

        let c54 = get_capabilities_for_model(None, "gpt-5.4");
        assert_eq!(c54.context_window, 1050000);

        let c4 = get_capabilities_for_model(None, "gpt-4");
        assert_eq!(c4.context_window, 128000);
        assert!(!c4.reasoning);
    }

    #[test]
    fn aggregate_union_min_max_tools_every() {
        let models = vec![
            "anthropic/claude-opus-4-8".to_string(),
            "openai/gpt-4".to_string(),
        ];
        let agg = aggregate_combo_capabilities(&models, None).expect("combo");
        assert!(agg.vision); // union
        assert!(agg.pdf); // union (hanya claude)
        assert!(agg.tools); // every
        assert!(agg.reasoning); // dari first
        assert_eq!(agg.thinking_format.as_deref(), Some("claude-adaptive"));
        assert_eq!(agg.context_window, 128000); // min(1M, 128k)
        assert_eq!(agg.max_output, 128000); // max

        // tools = every: satu model tanpa tools meruntuhkan hasilnya.
        let with_text = vec![
            "openai/gpt-4".to_string(),
            "x/gpt-image-1".to_string(),
        ];
        let agg2 = aggregate_combo_capabilities(&with_text, None).expect("combo2");
        assert!(!agg2.tools);
        assert!(agg2.image_output); // union

        assert!(aggregate_combo_capabilities(&[], None).is_none());

        // Nested bare-name combo via lookup.
        let mut lookup = BTreeMap::new();
        lookup.insert(
            "my-combo".to_string(),
            vec!["anthropic/claude-opus-4-8".to_string()],
        );
        let nested = vec!["my-combo".to_string(), "openai/gpt-4".to_string()];
        let agg3 = aggregate_combo_capabilities(&nested, Some(&lookup)).expect("nested");
        assert!(agg3.vision);
        assert_eq!(agg3.context_window, 128000);
    }

    #[test]
    fn service_kind_all_kinds() {
        let v = capabilities_from_service_kind("imageToText").expect("imageToText");
        assert!(v.vision);
        let img = capabilities_from_service_kind("image").expect("image");
        assert!(img.image_output);
        let stt = capabilities_from_service_kind("stt").expect("stt");
        assert!(stt.audio_input);
        let tts = capabilities_from_service_kind("tts").expect("tts");
        assert!(tts.audio_output);
        let emb = capabilities_from_service_kind("embedding").expect("embedding");
        assert!(!emb.tools);
        assert!(capabilities_from_service_kind("chat").is_none());
        assert!(capabilities_from_service_kind("").is_none());
    }

    #[test]
    fn gemini4_detection() {
        assert!(is_gemini4_model("gemini-4-hydrogen"));
        assert!(is_gemini4_model("google/gemini-4-carbon"));
        assert!(is_gemini4_model("gemini-4"));
        assert!(is_gemini4_model("Gemini-4.5"));
        assert!(!is_gemini4_model("gemini-3.5"));
        assert!(!is_gemini4_model("my-gemini-4"));
        assert!(!is_gemini4_model(""));
    }

    #[test]
    fn json_casing_and_nulls() {
        let c = get_capabilities_for_model(Some("anthropic"), "claude-opus-4-8");
        let j = serde_json::to_value(&c).expect("json");
        assert_eq!(j["vision"], serde_json::json!(true));
        assert_eq!(j["thinkingFormat"], serde_json::json!("claude-adaptive"));
        assert_eq!(j["contextWindow"], serde_json::json!(1000000));
        assert_eq!(j["maxOutput"], serde_json::json!(128000));
        // thinkingRange null di JS -> None, TIDAK di-emit sebagai string "null"
        // maupun key null.
        assert!(j.get("thinkingRange").is_none());
        let g = get_capabilities_for_model(None, "gemini-2.5-pro");
        let jg = serde_json::to_value(&g).expect("json");
        assert_eq!(jg["thinkingRange"]["min"], serde_json::json!(0));
        assert_eq!(jg["thinkingRange"]["max"], serde_json::json!(24576));
    }
}
