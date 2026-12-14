//! Port dari 9router `open-sse/providers/thinkingLevels.js` (136 baris).
//!
//! `getThinkingLevels(provider, model)` — port 1:1: normalisasi alias
//! `ag` -> `antigravity`, gate kiro, capabilities, pattern override
//! (first-match-wins), format default, filter `none` bila tidak bisa
//! disable. Urutan dan nilai konstanta persis asal.
//!
//! Perbedaan yang dipaksa bahasa / belum diport:
//! - `getProviderModels("cx")` (config/providerModels.js) belum terport
//!   sebagai file generik; cabang codex membaca `thinkingLevels` model
//!   dari registry entry `codex` (`crate::registry`), yang sumbernya sama
//!   (`PROVIDER_MODELS` dibangun dari registry di asal).
//! - `OPENAI_MAX_EFFORT_MODEL` adalah regex asal; diport manual tanpa
//!   crate regex (pola `(?:^|\/)gpt-(?:5\.6|6)(?:[.-]|$)` case-insensitive).

#![allow(dead_code)]

use crate::open_sse_config_kiro_constants::resolve_kiro_effort_path;
use crate::providers_capabilities;
use crate::providers_pricing;

// Shared level sets (deduped) — verified against provider docs + wire in thinkingUnified.applyFormat.
const L_BASE: &[&str] = &["none", "low", "medium", "high"]; // qwen, step, hunyuan, gemini-budget
const L_ON_OFF: &[&str] = &["none", "thinking"]; // zai (binary), minimax (adaptive)
const L_OPENAI: &[&str] = &["none", "minimal", "low", "medium", "high", "xhigh"]; // GPT-5.x / o-series (no "max")
const L_LEVEL_MAX: &[&str] = &["none", "low", "medium", "high", "max"]; // kimi
const L_BUDGET_X: &[&str] = &["none", "low", "medium", "high", "xhigh", "max"]; // claude-budget, claude-adaptive
const L_GEMINI: &[&str] = &["minimal", "low", "medium", "high"]; // gemini-3 thinkingLevel (no disable)
const L_HI_MAX: &[&str] = &["none", "high", "max"]; // deepseek (low/med→high, xhigh→max)

/// thinkingFormat → valid selectable levels (source of truth for UI options).
fn format_levels(format: &str) -> Option<&'static [&'static str]> {
    Some(match format {
        "openai" => L_OPENAI,
        "claude-adaptive" => L_BUDGET_X,
        "claude-budget" => L_BUDGET_X,
        "gemini-level" => L_GEMINI,
        "gemini-budget" => L_BASE,
        "zai" => L_ON_OFF,
        "qwen" => L_BASE,
        "kimi" => L_LEVEL_MAX,
        "deepseek" => L_HI_MAX,
        "commandcode" => &["none", "low", "medium", "high", "xhigh", "max"],
        "minimax" => L_ON_OFF,
        "hunyuan" => L_BASE,
        "step" => L_BASE,
        "nous" => L_BASE,
        _ => return None,
    })
}

const CODEX_GPT_5_6_LEVELS: &[&str] = &["none", "minimal", "low", "medium", "high", "xhigh", "max"];

// Opus/Sonnet 4.6 lack xhigh (Anthropic + Kiro docs) — keep the 4-level+max set.
const CLAUDE_NO_XHIGH: &[&str] = &["none", "low", "medium", "high", "max"];

const AG_CLAUDE_5_5_LEVELS: &[&str] = &["low", "medium", "high", "max"];

struct PatternThinking {
    provider: Option<&'static str>,
    pattern: &'static str,
    levels: &'static [&'static str],
}

// Model-name pattern overrides (glob, first match wins) — more precise than format default.
const PATTERN_THINKING: &[PatternThinking] = &[
    PatternThinking { provider: None, pattern: "*gemini-4-neon*", levels: &["low", "medium", "high", "xhigh"] },
    PatternThinking { provider: None, pattern: "*gemini-4-hydrogen*", levels: &["low", "medium", "high", "xhigh"] },
    PatternThinking { provider: None, pattern: "*gemini-4*", levels: &["low", "medium", "high"] },
    PatternThinking { provider: Some("antigravity"), pattern: "*claude*sonnet-5-5*", levels: AG_CLAUDE_5_5_LEVELS },
    PatternThinking { provider: Some("antigravity"), pattern: "*claude*sonnet-5.5*", levels: AG_CLAUDE_5_5_LEVELS },
    PatternThinking { provider: Some("antigravity"), pattern: "*claude*opus-5-5*", levels: AG_CLAUDE_5_5_LEVELS },
    PatternThinking { provider: Some("antigravity"), pattern: "*claude*opus-5.5*", levels: AG_CLAUDE_5_5_LEVELS },
    PatternThinking { provider: None, pattern: "*claude*4.6*", levels: CLAUDE_NO_XHIGH },
    PatternThinking { provider: None, pattern: "*claude*4-6*", levels: CLAUDE_NO_XHIGH },
    PatternThinking { provider: Some("codex"), pattern: "*gpt-6*", levels: CODEX_GPT_5_6_LEVELS },
    PatternThinking { provider: Some("codex"), pattern: "*gpt-5.6-sol*", levels: &["none", "minimal", "low", "medium", "high", "xhigh", "max", "ultra"] },
    PatternThinking { provider: Some("codex"), pattern: "*gpt-5.6-terra*", levels: &["none", "minimal", "low", "medium", "high", "xhigh", "max", "ultra"] },
    PatternThinking { provider: Some("codex"), pattern: "*gpt-5.6-luna*", levels: CODEX_GPT_5_6_LEVELS },
    PatternThinking { provider: None, pattern: "*codex*", levels: &["low", "medium", "high", "xhigh"] },
    // OpenCode Free (oc) MiMo rides the same OpenRouter-backed route as the rest of
    // that lane and takes the full OpenAI effort enum verbatim (probed live: all
    // seven values 200, anything else 400 "Invalid option"), so it owns the entry
    // ahead of the unqualified *mimo*v2.6* one below — that one describes Xiaomi's
    // own API, and its [none..xhigh] set would make max unreachable here (the
    // deepseek wire branch clamps max→high when the declared set lacks it).
    PatternThinking { provider: Some("opencode"), pattern: "*mimo*v2.6*", levels: &["none", "minimal", "low", "medium", "high", "xhigh", "max"] },
    PatternThinking { provider: None, pattern: "*mimo*v2.6*", levels: &["none", "low", "medium", "high", "xhigh"] },
    // mimo-v2.5-pro on opencode-go rejects reasoning_effort "max" (probed live); v2.5 accepts it.
    PatternThinking { provider: None, pattern: "*mimo*v2.5-pro*", levels: &["none", "low", "medium", "high", "xhigh"] },
    // DeepSeek v4.* (Alibaba MaaS, probed live): effort low|medium|high|xhigh|max
    // all 200 via output_config.effort; "none" is a 400 on the anthropic route
    // (disable thinking instead). none kept for the picker = disable.
    // ⚠️ The codebuddy-cn exact ids below MUST stay above this unqualified glob —
    // PATTERN_THINKING is first-match-wins, so a later provider-qualified entry
    // would never fire for dotted ids like deepseek-v4.1-flash.
    PatternThinking { provider: Some("codebuddy-cn"), pattern: "deepseek-v4-pro", levels: &["low", "high", "xhigh"] },
    PatternThinking { provider: Some("codebuddy-cn"), pattern: "deepseek-v4.1-flash", levels: &["low", "high", "max"] },
    // OpenCode Zen free tier (oc / ocz) — the free id of the same v4.1-flash model
    // publishes low|high|max as well, and unlike DeepSeek's own API the upstream
    // forwards the level verbatim (no low→high collapse). The generic
    // *deepseek-v4.* glob below would advertise medium/xhigh, which the model does
    // not serve, so this entry MUST stay above it.
    PatternThinking { provider: None, pattern: "*deepseek-v4.1-flash-free*", levels: &["low", "high", "max"] },
    PatternThinking { provider: None, pattern: "*deepseek-v4.*", levels: &["none", "low", "medium", "high", "xhigh", "max"] },
    // codebuddy-cn per-model effort sets — the server's product-config payload
    // publishes `reasoning.supportedEfforts` per model. NOTE: the chat endpoint
    // accepts any level you send (probed none/minimal/low/medium/high/xhigh/max
    // → all 200), but values outside a model's supportedEfforts are silently
    // clamped, so the declared set stays authoritative for the picker. Models
    // that publish no supportedEfforts (glm-5.1 / kimi-k3-1 / minimax-m3)
    // fall through to the openai format default.
    PatternThinking { provider: Some("codebuddy-cn"), pattern: "glm-5.3", levels: &["low", "high", "max"] },
    PatternThinking { provider: Some("codebuddy-cn"), pattern: "glm-5.3-flash", levels: &["low", "high", "max"] },
    PatternThinking { provider: Some("codebuddy-cn"), pattern: "glm-5.2", levels: &["high", "xhigh"] },
    PatternThinking { provider: Some("codebuddy-cn"), pattern: "kimi-k2.8-preview", levels: &["low", "medium", "high"] },
    PatternThinking { provider: Some("codebuddy-cn"), pattern: "hy3", levels: &["low", "high"] },
    PatternThinking { provider: Some("codebuddy-cn"), pattern: "hy4-preview", levels: &["high"] },
    // codebuddy-intl rides the same gateway catalog, so its deepseek levels match.
    PatternThinking { provider: Some("codebuddy-intl"), pattern: "deepseek-v4*", levels: &["low", "high", "xhigh"] },
    // MiniMax Code (mcode) — adaptive effort via output_config.effort. M3.1
    // always thinks (no none); M3 is switchable with none/high only, per the
    // magpie static catalog. M2.7 pair falls through to the claude-adaptive
    // set minus none (canDisable: false).
    PatternThinking { provider: Some("minimax-code"), pattern: "MiniMax-M3.1*", levels: &["low", "medium", "high", "xhigh", "max"] },
    PatternThinking { provider: Some("minimax-code"), pattern: "MiniMax-M3", levels: &["none", "high"] },
    PatternThinking { provider: Some("minimax-code-global"), pattern: "MiniMax-M3.1*", levels: &["low", "medium", "high", "xhigh", "max"] },
    PatternThinking { provider: Some("minimax-code-global"), pattern: "MiniMax-M3", levels: &["none", "high"] },
];

// OpenAI documents reasoning.effort "max" for GPT-5.6 and GPT-6 (#5186). The codex rows
// above already carry it; an OpenAI Compatible node serving the same ids gets the same
// set, otherwise the "openai" format list (no max) clamps max to xhigh on the wire.
// Port manual dari regex `/(?:^|\/)gpt-(?:5\.6|6)(?:[.-]|$)/i`.
fn openai_max_effort_model(base_id: &str) -> bool {
    let lower = base_id.to_lowercase();
    let mut start = 0usize;
    loop {
        let Some(rel) = lower[start..].find("gpt-") else { return false };
        let idx = start + rel;
        if idx != 0 && lower.as_bytes()[idx - 1] != b'/' {
            start = idx + 4;
            continue;
        }
        let rest = &lower[idx + 4..];
        if let Some(after) = rest.strip_prefix("5.6") {
            if after.is_empty() || after.starts_with(['.', '-']) {
                return true;
            }
        } else if let Some(after) = rest.strip_prefix('6') {
            if after.is_empty() || after.starts_with(['.', '-']) {
                return true;
            }
        }
        start = idx + 4;
    }
}

fn is_openai_compatible_node(provider: &str) -> bool {
    provider.starts_with("openai-compatible-")
}

/// `strip thinking suffix`: `String(model || "").replace(/\([^()]+\)\s*$/, "")`
/// (tanpa trim akhir seperti asal thinkingLevels — JS hanya replace).
fn base_id_of(model: &str) -> String {
    let trimmed_end = model.trim_end();
    if trimmed_end.ends_with(')') {
        if let Some(idx) = trimmed_end.rfind('(') {
            let inner = &trimmed_end[idx + 1..trimmed_end.len() - 1];
            if !inner.is_empty() && !inner.contains('(') && !inner.contains(')') {
                return trimmed_end[..idx].to_string();
            }
        }
    }
    model.to_string()
}

/// Cabang codex `modelLevels` asal:
/// `getProviderModels("cx").find(entry => entry.id === baseId)?.thinkingLevels`
/// — dibaca dari registry entry `codex` karena `PROVIDER_MODELS` asal
/// dibangun dari registry yang sama.
fn codex_model_levels(base_id: &str) -> Option<Vec<String>> {
    let def = crate::registry::by_id("codex")?;
    let models = def.models()?;
    let entry = models.iter().find(|m| {
        m.get("id")
            .and_then(|v| v.as_str())
            .is_some_and(|id| id == base_id)
    })?;
    let levels = crate::registry::Value::as_arr(entry.get("thinkingLevels")?)?;
    Some(
        levels
            .iter()
            .filter_map(|v| crate::registry::Value::as_str(v).map(str::to_string))
            .collect(),
    )
}

/// Returns valid thinking levels for a model, or null when the model has no reasoning.
/// `getThinkingLevels(provider, model)` — port 1:1.
pub fn get_thinking_levels(provider: Option<&str>, model: Option<&str>) -> Option<Vec<String>> {
    let model = model.unwrap_or("");
    let normalized_provider: &str = match provider {
        Some("ag") => "antigravity",
        Some(p) => p,
        None => "",
    };
    if normalized_provider == "kiro" && resolve_kiro_effort_path(Some(model)).is_none() {
        return None;
    }
    let caps = providers_capabilities::get_capabilities_for_model(
        Some(normalized_provider),
        model,
    );
    if !caps.reasoning {
        return None;
    }
    let base_id = base_id_of(model);
    let model_levels = if normalized_provider == "codex" {
        codex_model_levels(&base_id)
    } else {
        None
    };
    let hit = PATTERN_THINKING.iter().find(|entry| {
        (entry.provider.is_none() || entry.provider == Some(normalized_provider))
            && providers_pricing::match_pattern(entry.pattern, model)
    });
    let mut levels: Vec<String> = if let Some(ml) = model_levels {
        ml
    } else if let Some(h) = hit {
        h.levels.iter().map(|s| s.to_string()).collect()
    } else if is_openai_compatible_node(normalized_provider) && openai_max_effort_model(&base_id) {
        CODEX_GPT_5_6_LEVELS.iter().map(|s| s.to_string()).collect()
    } else if let Some(fmt) = caps.thinking_format.as_deref() {
        format_levels(fmt)
            .map(|lv| lv.iter().map(|s| s.to_string()).collect())
            .unwrap_or_else(|| L_BASE.iter().map(|s| s.to_string()).collect())
    } else {
        L_BASE.iter().map(|s| s.to_string()).collect()
    };
    if !caps.thinking_can_disable {
        levels.retain(|l| l != "none");
    }
    Some(levels)
}

pub fn module_name() -> &'static str {
    "open-sse/providers/thinkingLevels.js"
}
