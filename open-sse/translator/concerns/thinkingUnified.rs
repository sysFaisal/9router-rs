//! Port dari 9router `open-sse/translator/concerns/thinkingUnified.js`:
//! `stripThinkingSuffix`, `parseSuffix`, `extractThinking`,
//! `captureThinking` (+ `openAIThinkingDisplay` lokal), dan `applyThinking`
//! (+ `resolveFormat`/`applyFormat`/`stripAll` lokal) — intent tabel sama
//! persis asal. Dipakai pipeline `translate_request` di `index.rs`.
//!
//! Dependensi asal kini terport: `providers/capabilities.js` ->
//! `crate::providers_capabilities`, `providers/index.js` PROVIDERS ->
//! `crate::registry` (transport/transports per provider),
//! `concerns/thinking.js` -> `super::concerns_thinking` (tabel level single
//! source). `providers/thinkingLevels.js` belum terdaftar di crate root;
//! dimuat sebagai modul lokal `#[path]` mengikuti pola `executors/codex.rs`.

use serde_json::{json, Map, Value};

use crate::open_sse_translator::concerns_thinking::{
    budget_to_level, effort_to_budget, effort_to_thinking_level,
};
use crate::providers_capabilities::{get_capabilities_for_model, Capabilities, ThinkingRange};

/// `LEVEL_TO_BUDGET` (`concerns/thinking.js` asal) — single source di
/// `concerns/thinking.rs`; di-re-export agar pemakai lama path ini tetap jalan.
pub use crate::open_sse_translator::concerns_thinking::LEVEL_TO_BUDGET;

use crate::open_sse_providers_thinking_levels as thinking_levels;

/// `stripThinkingSuffix(model)` (thinkingUnified.js asal).
pub fn strip_thinking_suffix(model: &str) -> String {
    match model.rfind('(') {
        Some(i) if model.ends_with(')') && !model[i..].contains('(') => {
            // hanya bila isi kurung tidak mengandung '(' lagi (regex ^(.*)\([^()]+\)\s*$)
            let inner = &model[i + 1..model.len() - 1];
            if inner.contains('(') || inner.contains(')') {
                model.to_string()
            } else {
                model[..i].trim().to_string()
            }
        }
        _ => model.to_string(),
    }
}

/// Hasil `parseSuffix` asal: `{ cleanModel, override }`.
#[derive(Debug, Clone, PartialEq)]
pub enum ThinkingOverride {
    None,
    Auto,
    Level(String),
    Budget(i64),
}

/// `parseSuffix(model)` (thinkingUnified.js asal) — Parse model-name suffix
/// "model(value)" → { cleanModel, override }.
pub fn parse_suffix(model: &str) -> (String, Option<ThinkingOverride>) {
    let Some(open) = model.rfind('(') else {
        return (model.to_string(), None);
    };
    if !model.ends_with(')') {
        return (model.to_string(), None);
    }
    let inner = &model[open + 1..model.len() - 1];
    if inner.contains('(') || inner.contains(')') {
        return (model.to_string(), None);
    }
    let clean = model[..open].trim().to_string();
    let raw = inner.trim().to_lowercase();
    if raw == "none" || raw == "off" {
        return (clean, Some(ThinkingOverride::None));
    }
    if raw == "auto" {
        return (clean, Some(ThinkingOverride::Auto));
    }
    if raw == "ultra" {
        return (clean, Some(ThinkingOverride::Level(raw)));
    }
    if !raw.is_empty() && raw.bytes().all(|b| b.is_ascii_digit()) {
        if let Ok(n) = raw.parse::<i64>() {
            return (clean, Some(ThinkingOverride::Budget(n)));
        }
    }
    if effort_to_budget(Some(&raw)).is_some() {
        return (clean, Some(ThinkingOverride::Level(raw)));
    }
    (clean, None)
}

/// Intent thinking hasil `captureThinking`/`extractThinking` asal:
/// `{ mode, budget?, level?, display? }`.
#[derive(Debug, Clone, PartialEq)]
pub struct ThinkingIntent {
    pub mode: ThinkingMode,
    pub budget: Option<i64>,
    pub level: Option<String>,
    pub display: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ThinkingMode {
    None,
    Auto,
    Budget,
    Level,
}

fn num_f64(v: &Value) -> Option<f64> {
    v.as_f64().or_else(|| v.as_str().and_then(|s| s.parse::<f64>().ok()))
}

/// `extractThinking(body)` (thinkingUnified.js asal) — Extract unified thinking
/// intent from a request body (post-translation, mixed shapes).
/// Returns None when no thinking intent present.
pub fn extract_thinking(body: &Value) -> Option<ThinkingIntent> {
    if !body.is_object() {
        return None;
    }

    // Claude output_config.effort (explicit) — priority over adaptive thinking
    if let Some(oc) = body.get("output_config").and_then(|c| c.get("effort")).and_then(|e| e.as_str()).filter(|s| !s.is_empty()) {
        let e = oc.to_lowercase();
        if e == "none" || e == "off" {
            return Some(ThinkingIntent { mode: ThinkingMode::None, budget: None, level: None, display: None });
        }
        if e == "auto" {
            return Some(ThinkingIntent { mode: ThinkingMode::Auto, budget: None, level: None, display: None });
        }
        return Some(ThinkingIntent { mode: ThinkingMode::Level, budget: None, level: Some(e), display: None });
    }

    // OpenAI chat / Responses shape — check effort first (zai sends both thinking object and reasoning.effort)
    let effort: Option<String> = body
        .get("reasoning_effort")
        .and_then(|v| v.as_str())
        .map(|s| s.to_string())
        .or_else(|| {
            body.get("reasoning")
                .and_then(|r| r.get("effort"))
                .and_then(|v| v.as_str())
                .map(|s| s.to_string())
        });
    if let Some(effort) = effort.filter(|s| !s.is_empty()) {
        let e = effort.to_lowercase();
        if e == "none" || e == "off" {
            return Some(ThinkingIntent { mode: ThinkingMode::None, budget: None, level: None, display: None });
        }
        if e == "auto" {
            return Some(ThinkingIntent { mode: ThinkingMode::Auto, budget: None, level: None, display: None });
        }
        return Some(ThinkingIntent { mode: ThinkingMode::Level, budget: None, level: Some(e), display: None });
    }

    // Claude shape
    if let Some(t) = body.get("thinking").filter(|v| v.is_object()) {
        let ttype = t.get("type").and_then(|v| v.as_str());
        if ttype == Some("disabled") {
            return Some(ThinkingIntent { mode: ThinkingMode::None, budget: None, level: None, display: None });
        }
        if ttype == Some("adaptive") || ttype == Some("enabled") {
            if let Some(budget) = t.get("budget_tokens").and_then(num_f64).filter(|b| b.is_finite() && *b > 0.0) {
                return Some(ThinkingIntent {
                    mode: ThinkingMode::Budget,
                    budget: Some(budget as i64),
                    level: None,
                    display: None,
                });
            }
            return Some(ThinkingIntent { mode: ThinkingMode::Auto, budget: None, level: None, display: None });
        }
    }

    // Gemini shape (top-level, generationConfig, or request envelope)
    let tc = body
        .get("thinkingConfig")
        .filter(|v| v.is_object())
        .or_else(|| body.get("generationConfig").and_then(|g| g.get("thinkingConfig")).filter(|v| v.is_object()))
        .or_else(|| body.get("request").and_then(|r| r.get("generationConfig")).and_then(|g| g.get("thinkingConfig")).filter(|v| v.is_object()));
    if let Some(tc) = tc {
        if let Some(level) = tc.get("thinkingLevel").and_then(|v| v.as_str()) {
            return Some(ThinkingIntent {
                mode: ThinkingMode::Level,
                budget: None,
                level: Some(level.to_lowercase()),
                display: None,
            });
        }
        if let Some(tb) = tc.get("thinkingBudget").and_then(num_f64).filter(|b| b.is_finite()) {
            if tb == 0.0 {
                return Some(ThinkingIntent { mode: ThinkingMode::None, budget: None, level: None, display: None });
            }
            if tb < 0.0 {
                return Some(ThinkingIntent { mode: ThinkingMode::Auto, budget: None, level: None, display: None });
            }
            return Some(ThinkingIntent {
                mode: ThinkingMode::Budget,
                budget: Some(tb as i64),
                level: None,
                display: None,
            });
        }
    }

    // Qwen shape
    if body.get("enable_thinking").and_then(|v| v.as_bool()) == Some(false) {
        return Some(ThinkingIntent { mode: ThinkingMode::None, budget: None, level: None, display: None });
    }
    if body.get("enable_thinking").and_then(|v| v.as_bool()) == Some(true) {
        if let Some(tb) = body.get("thinking_budget").and_then(num_f64).filter(|b| b.is_finite() && *b > 0.0) {
            return Some(ThinkingIntent {
                mode: ThinkingMode::Budget,
                budget: Some(tb as i64),
                level: None,
                display: None,
            });
        }
        return Some(ThinkingIntent { mode: ThinkingMode::Auto, budget: None, level: None, display: None });
    }

    None
}

fn open_ai_thinking_display(body: &Value) -> Option<String> {
    // Responses API: reasoning.summary is the explicit request for reasoning text.
    if body.get("reasoning").is_some_and(|v| v.is_object()) {
        let summary = body["reasoning"].get("summary").and_then(|v| v.as_str());
        return match summary {
            Some(s) if !s.is_empty() && s != "none" => Some("summarized".to_string()),
            _ => None,
        };
    }
    // Chat Completions has no summary knob. A client setting reasoning_effort is
    // asking for reasoning, and reasoning_content is how it would receive it.
    if body.get("reasoning_effort").and_then(|v| v.as_str()).is_some() {
        return Some("summarized".to_string());
    }
    None
}

/// `captureThinking(body)` (thinkingUnified.js asal) — Capture thinking intent
/// from a body before format translation strips it.
pub fn capture_thinking(body: &Value) -> Option<ThinkingIntent> {
    let cfg = extract_thinking(body);
    let Some(mut cfg) = cfg else { return None };
    if cfg.mode == ThinkingMode::None {
        return Some(cfg);
    }
    if let Some(display) = open_ai_thinking_display(body) {
        cfg.display = Some(display);
    }
    Some(cfg)
}

// ---------------------------------------------------------------------------
// applyThinking (thinkingUnified.js asal) — intent table 1:1
// ---------------------------------------------------------------------------

/// `FORMAT_TO_NATIVE` asal — map target wire-format ke native thinking format.
fn format_to_native(target_format: &str) -> Option<&'static str> {
    Some(match target_format {
        "openai" | "openai-responses" | "openai-response" | "codex" => "openai",
        "claude" => "claude-budget",
        "gemini" | "gemini-cli" | "vertex" | "antigravity" => "gemini-budget",
        "kiro" => "kiro",
        "commandcode" => "commandcode",
        _ => return None,
    })
}

const NATIVE_ONLY_FORMATS: &[&str] = &["gemini-level", "gemini-budget", "claude-budget", "claude-adaptive", "kiro"];

fn is_openai_compatible_node(provider: Option<&str>) -> bool {
    provider.map(|p| p.starts_with("openai-compatible-")).unwrap_or(false)
}

/// `resolveFormat(targetFormat, model, provider)` asal: transports[] entry
/// per format menang atas `thinkingFormat` provider, yang menang atas
/// capability model; antigravity memetakan claude-* caps ke gemini-*.
fn resolve_format(target_format: &str, model: &str, provider: Option<&str>) -> String {
    if target_format == "commandcode" {
        return "commandcode".to_string();
    }
    if let Some(provider) = provider {
        if let Some(def) = crate::registry::by_id(provider) {
            if let Some(transports) = def.get("transports").and_then(|v| v.as_arr()) {
                for t in transports {
                    if t.get("format").and_then(|v| v.as_str()) == Some(target_format) {
                        if let Some(fmt) = t.get("thinkingFormat").and_then(|v| v.as_str()) {
                            return fmt.to_string();
                        }
                    }
                }
            }
            // JS: PROVIDERS[provider]?.thinkingFormat — buildTransport menyalin
            // transport (termasuk thinkingFormat) ke PROVIDERS[id], jadi field
            // ada di transport, bukan top-level registry entry.
            if let Some(fmt) = def.jget(&["transport", "thinkingFormat"]).and_then(|v| v.as_str()) {
                return fmt.to_string();
            }
        }
    }
    let caps = get_capabilities_for_model(provider, model);
    let caps_fmt = caps.thinking_format.as_deref();
    if target_format == "antigravity" {
        match caps_fmt {
            Some("claude-adaptive") => return "gemini-level".to_string(),
            Some("claude-budget") => return "gemini-budget".to_string(),
            _ => {}
        }
    }
    let is_openai_wire = target_format == "openai" || target_format == "openai-responses";
    if let Some(fmt) = caps_fmt {
        if !(is_openai_wire && NATIVE_ONLY_FORMATS.contains(&fmt)) {
            return fmt.to_string();
        }
    }
    format_to_native(target_format).unwrap_or("openai").to_string()
}

/// `toBudget(cfg, range)` asal. None = JS `undefined` (budget tak valid).
fn to_budget(cfg: &ThinkingIntent, range: Option<ThinkingRange>) -> Option<i64> {
    let mut budget: i64 = match cfg.mode {
        ThinkingMode::Budget => cfg.budget?,
        ThinkingMode::Level => effort_to_budget(cfg.level.as_deref())?,
        ThinkingMode::Auto => return Some(-1),
        ThinkingMode::None => return None,
    };
    if let Some(range) = range {
        if budget < range.min {
            budget = range.min;
        }
        if budget > range.max {
            budget = range.max;
        }
    }
    Some(budget)
}

/// `toLevel(cfg)` asal. None = JS `null`.
fn to_level(cfg: &ThinkingIntent) -> Option<String> {
    match cfg.mode {
        ThinkingMode::Level => cfg.level.clone(),
        ThinkingMode::Budget => {
            let b = cfg.budget? as f64;
            Some(budget_to_level(b).unwrap_or("medium").to_string())
        }
        ThinkingMode::Auto => Some("auto".to_string()),
        ThinkingMode::None => None,
    }
}

fn normalize_openai_level(level: &str, supported: Option<&[String]>) -> String {
    if level != "max" && level != "ultra" {
        return level.to_string();
    }
    let has = |lv: &str| supported.map(|s| s.iter().any(|x| x == lv)).unwrap_or(false);
    if has(level) {
        return level.to_string();
    }
    if level == "ultra" && has("max") {
        return "max".to_string();
    }
    "xhigh".to_string()
}

fn to_gemini_thinking_level(cfg: &ThinkingIntent, supported: Option<&[String]>) -> String {
    let raw = if cfg.mode == ThinkingMode::Auto {
        "high".to_string()
    } else {
        to_level(cfg).unwrap_or_else(|| "high".to_string())
    }
    .to_lowercase();
    let level = if raw == "ultra" { "max".to_string() } else { raw };
    if let Some(supported) = supported {
        if !supported.is_empty() {
            let has = |lv: &str| supported.iter().any(|x| x == lv);
            if has(&level) {
                return level;
            }
            if level == "max" && has("xhigh") {
                return "xhigh".to_string();
            }
            if (level == "max" || level == "xhigh") && has("high") {
                return "high".to_string();
            }
        }
    }
    effort_to_thinking_level(Some(&level))
}

fn to_kimi_reasoning_effort(cfg: &ThinkingIntent) -> Option<String> {
    let level = to_level(cfg)?;
    match level.as_str() {
        "auto" => Some("high".to_string()),
        "minimal" => Some("low".to_string()),
        "xhigh" => Some("max".to_string()),
        "low" | "medium" | "high" | "max" => Some(level),
        _ => None,
    }
}

fn gemini_budget_output_floor(budget: Option<i64>) -> i64 {
    match budget {
        None | Some(-1) => 32768,
        Some(b) if b <= 1024 => 8192,
        Some(b) if b <= 8192 => 16384,
        Some(b) if b <= 24576 => 32768,
        Some(_) => 65535,
    }
}

fn gemini_level_output_floor(level: &str) -> i64 {
    match level {
        "minimal" => 4096,
        "low" => 8192,
        "medium" => 16384,
        _ => 65535,
    }
}

fn set_field(body: &mut Value, key: &str, value: Value) {
    if let Some(obj) = body.as_object_mut() {
        obj.insert(key.to_string(), value);
    }
}

fn remove_field(body: &mut Value, key: &str) {
    if let Some(obj) = body.as_object_mut() {
        obj.remove(key);
    }
}

fn get_gemini_generation_config(body: &mut Value) -> &mut Map<String, Value> {
    fn ensure_gc(obj: &mut Map<String, Value>) -> &mut Map<String, Value> {
        // Default lokal: generationConfig object kosong bila slot absen/
        // bukan object. Dua langkah tanpa loop agar borrow tidak
        // tumpang-tindih: pertama pastikan slot adalah Object
        // (tulis ulang bila perlu), lalu ambil mutably — tidak bisa
        // gagal karena baru saja ditulis sebagai Object di atas.
        if !matches!(obj.get("generationConfig"), Some(Value::Object(_))) {
            obj.insert("generationConfig".to_string(), Value::Object(Map::new()));
        }
        obj.get_mut("generationConfig")
            .and_then(Value::as_object_mut)
            .expect("generationConfig just ensured to be an Object")
    }
    if body.get("request").is_some_and(|v| v.is_object()) {
        let req = body.get_mut("request").unwrap();
        let req_obj = req.as_object_mut().unwrap();
        return ensure_gc(req_obj);
    }
    let body_obj = body.as_object_mut().expect("object body");
    ensure_gc(body_obj)
}

fn set_gemini_thinking(body: &mut Value, tc: Value) {
    let gc = get_gemini_generation_config(body);
    gc.insert("thinkingConfig".to_string(), tc);
}

fn ensure_gemini_output_floor(body: &mut Value, floor: i64, caps: &Capabilities) {
    let cap = if caps.max_output > 0 { caps.max_output } else { floor };
    let target = floor.min(cap);
    let gc = get_gemini_generation_config(body);
    let current = gc.get("maxOutputTokens").and_then(|v| v.as_f64());
    if current.map(|c| !c.is_finite() || c < target as f64).unwrap_or(true) {
        gc.insert("maxOutputTokens".to_string(), json!(target));
    }
}

/// `stripAll(body)` asal — hapus semua field thinking yang dikenal.
fn strip_all(body: &mut Value) {
    for key in ["thinking", "reasoning_effort", "reasoning", "thinkingConfig", "enable_thinking", "thinking_budget", "output_config"] {
        remove_field(body, key);
    }
    if body.get("generationConfig").is_some_and(|v| v.is_object()) {
        if let Some(gc) = body.get_mut("generationConfig").and_then(|g| g.as_object_mut()) {
            gc.remove("thinkingConfig");
        }
    }
    let req_gc_thinking = body
        .get("request")
        .and_then(|r| r.get("generationConfig"))
        .and_then(|g| g.get("thinkingConfig"))
        .is_some();
    if req_gc_thinking {
        if let Some(gc) = body
            .get_mut("request")
            .and_then(|r| r.as_object_mut())
            .and_then(|r| r.get_mut("generationConfig"))
            .and_then(|g| g.as_object_mut())
        {
            gc.remove("thinkingConfig");
        }
    }
    if body.get("params").is_some_and(|v| v.is_object()) {
        if let Some(params) = body.get_mut("params").and_then(|p| p.as_object_mut()) {
            params.remove("reasoning_effort");
            params.remove("thinking");
        }
    }
}

/// `applyFormat(fmt, body, cfg, caps, supportedLevels, display, model, budgetPassthrough)` asal.
fn apply_format(
    fmt: &str,
    body: &mut Value,
    cfg: &ThinkingIntent,
    caps: &Capabilities,
    supported_levels: Option<&[String]>,
    display: Option<&str>,
    model: &str,
    budget_passthrough: bool,
) {
    let none = cfg.mode == ThinkingMode::None;
    let can_disable = caps.thinking_can_disable;
    // Model cannot disable thinking → clamp "none" to minimal effort instead.
    let clamped = ThinkingIntent {
        mode: ThinkingMode::Level,
        budget: None,
        level: Some("minimal".to_string()),
        display: None,
    };
    let eff: &ThinkingIntent = if none && !can_disable { &clamped } else { cfg };

    let has_level = |levels: &[&str], lv: &str| levels.iter().any(|x| *x == lv);

    match fmt {
        "openai" => {
            if none && can_disable {
                set_field(body, "reasoning_effort", Value::String("none".to_string()));
            } else if let Some(level) = to_level(eff) {
                let level = normalize_openai_level(&level, supported_levels);
                set_field(body, "reasoning_effort", Value::String(level));
            }
        }
        "openai-responses" => {
            // Responses API nests effort: reasoning:{effort,summary}; "none" =
            // omit reasoning entirely (strict upstreams reject reasoning_effort).
            if none && can_disable {
                remove_field(body, "reasoning");
            } else if let Some(level) = to_level(eff) {
                let level = normalize_openai_level(&level, supported_levels);
                let mut reasoning = match body.get("reasoning") {
                    Some(Value::Object(obj)) => obj.clone(),
                    _ => Map::new(),
                };
                reasoning.insert("effort".to_string(), Value::String(level));
                let has_summary = reasoning
                    .get("summary")
                    .and_then(|v| v.as_str())
                    .map(|s| !s.is_empty())
                    .unwrap_or(false);
                if !has_summary {
                    reasoning.insert("summary".to_string(), Value::String("auto".to_string()));
                }
                set_field(body, "reasoning", Value::Object(reasoning));
            }
            remove_field(body, "reasoning_effort");
        }
        "claude-adaptive" => {
            if none && can_disable {
                set_field(body, "thinking", json!({ "type": "disabled" }));
            } else {
                let level = to_level(eff);
                if can_disable {
                    let mut thinking = json!({ "type": "adaptive" });
                    if let Some(obj) = thinking.as_object_mut() {
                        if let Some(d) = display {
                            obj.insert("display".to_string(), Value::String(d.to_string()));
                        }
                    }
                    set_field(body, "thinking", thinking);
                } else if display.is_some()
                    && level.as_deref() != Some("minimal")
                    && model.to_lowercase().contains("claude")
                {
                    set_field(body, "thinking", json!({ "type": "adaptive", "display": display.unwrap() }));
                } else {
                    remove_field(body, "thinking");
                }
                // xhigh model-gated; Claude effort has no "minimal" (always-on clamp).
                let supported_has_xhigh = supported_levels.map(|s| has_level(s.iter().map(|x| x.as_str()).collect::<Vec<_>>().as_slice(), "xhigh")).unwrap_or(false);
                let effort = match level.as_deref() {
                    Some("auto") => "high",
                    Some("minimal") => "low",
                    Some("xhigh") if !supported_has_xhigh => "high",
                    Some(other) => other,
                    None => "high",
                };
                set_field(body, "output_config", json!({ "effort": effort }));
            }
        }
        "claude-budget" => {
            if none && can_disable {
                set_field(body, "thinking", json!({ "type": "disabled" }));
            } else {
                let budget = to_budget(eff, caps.thinking_range);
                let mut thinking = if budget == Some(-1) {
                    json!({ "type": "enabled" })
                } else {
                    json!({ "type": "enabled", "budget_tokens": budget.unwrap_or(8192) })
                };
                if let Some(obj) = thinking.as_object_mut() {
                    if let Some(d) = display {
                        obj.insert("display".to_string(), Value::String(d.to_string()));
                    }
                }
                set_field(body, "thinking", thinking);
            }
        }
        "gemini-level" => {
            let mut level = if none {
                "minimal".to_string()
            } else {
                to_gemini_thinking_level(eff, supported_levels)
            };
            if let Some(supported) = supported_levels {
                if !supported.is_empty() {
                    if let Some(lowest) = supported.iter().find(|l| l.as_str() != "none") {
                        if !supported.contains(&level) {
                            level = lowest.clone();
                        }
                    }
                }
            }
            let include_thoughts = level != "minimal";
            set_gemini_thinking(body, json!({ "thinkingLevel": level.clone(), "includeThoughts": include_thoughts }));
            ensure_gemini_output_floor(body, gemini_level_output_floor(&level), caps);
        }
        "gemini-budget" => {
            if none && can_disable {
                set_gemini_thinking(body, json!({ "thinkingBudget": 0, "includeThoughts": false }));
            } else {
                let budget = to_budget(eff, caps.thinking_range);
                set_gemini_thinking(body, json!({ "thinkingBudget": budget.unwrap_or(-1), "includeThoughts": true }));
                ensure_gemini_output_floor(body, gemini_budget_output_floor(budget), caps);
            }
        }
        "zai" => {
            // Z.ai ignores thinking.disabled → enable_thinking:false turns off.
            if none && can_disable {
                set_field(body, "enable_thinking", Value::Bool(false));
                remove_field(body, "thinking");
            } else {
                set_field(body, "thinking", json!({ "type": "enabled" }));
                if caps.thinking_effort_supported {
                    let lvl = to_level(eff);
                    let effort = match lvl.as_deref() {
                        Some("low") | Some("minimal") => "low",
                        Some("high") | Some("medium") => "high",
                        _ => "max",
                    };
                    set_field(body, "reasoning_effort", Value::String(effort.to_string()));
                }
            }
        }
        "qwen" => {
            if none && can_disable {
                set_field(body, "enable_thinking", Value::Bool(false));
            } else {
                set_field(body, "enable_thinking", Value::Bool(true));
                if let Some(budget) = to_budget(eff, caps.thinking_range) {
                    if budget > 0 {
                        set_field(body, "thinking_budget", json!(budget));
                    }
                }
            }
        }
        "deepseek" => {
            if none && can_disable {
                set_field(body, "thinking", json!({ "type": "disabled" }));
            } else {
                let passthrough_budget = if budget_passthrough && cfg.mode == ThinkingMode::Budget {
                    cfg.budget.filter(|b| *b > 0)
                } else {
                    None
                };
                let thinking = match passthrough_budget {
                    Some(b) => json!({ "type": "enabled", "budget_tokens": b }),
                    None => json!({ "type": "enabled" }),
                };
                set_field(body, "thinking", thinking);
                let level = to_level(eff);
                let has = |lv: &str| supported_levels.map(|s| s.iter().any(|x| x == lv)).unwrap_or(false);
                let want = match level.as_deref() {
                    Some("xhigh") | Some("max") => "max",
                    Some("low") | Some("minimal") if has("low") => "low",
                    _ => "high",
                };
                let final_effort = if want == "max" && supported_levels.is_some() && !has("max") {
                    "high"
                } else {
                    want
                };
                set_field(body, "reasoning_effort", Value::String(final_effort.to_string()));
            }
        }
        "kimi" => {
            if none && can_disable {
                set_field(body, "thinking", json!({ "type": "disabled" }));
            } else if let Some(effort) = to_kimi_reasoning_effort(eff) {
                set_field(body, "reasoning_effort", Value::String(effort));
            }
        }
        "minimax" => {
            let t = if none && can_disable { "disabled" } else { "adaptive" };
            set_field(body, "thinking", json!({ "type": t }));
        }
        "hunyuan" => {
            if none && can_disable {
                set_field(body, "thinking", json!({ "type": "disabled" }));
            } else {
                let budget = to_budget(eff, caps.thinking_range);
                let thinking = if budget == Some(-1) {
                    json!({ "type": "enabled" })
                } else {
                    json!({ "type": "enabled", "budget_tokens": budget.unwrap_or(8192) })
                };
                set_field(body, "thinking", thinking);
            }
        }
        "step" => {
            if !(none && can_disable) {
                if let Some(level) = to_level(eff) {
                    let effort = if level == "xhigh" || level == "max" { "high".to_string() } else { level };
                    set_field(body, "reasoning_effort", Value::String(effort));
                }
            }
        }
        "nous" => {
            if !(none && can_disable) {
                let level = if eff.mode == ThinkingMode::Auto {
                    Some("medium".to_string())
                } else {
                    to_level(eff)
                };
                let mut reasoning = json!({ "enabled": true });
                if let (Some(obj), Some(lvl)) = (reasoning.as_object_mut(), level) {
                    obj.insert("effort".to_string(), Value::String(lvl));
                }
                set_field(body, "reasoning", reasoning);
            }
        }
        "tokenrouter" => {
            // reasoning_effort enum rejects "none"/"auto"; omit field for those.
            if !none && eff.mode != ThinkingMode::Auto {
                if let Some(level) = to_level(eff) {
                    set_field(body, "reasoning_effort", Value::String(level));
                }
            }
        }
        "commandcode" => {
            // Native CLI sends reasoning_effort inside params of /alpha/generate.
            if !body.get("params").is_some_and(|v| v.is_object()) {
                set_field(body, "params", Value::Object(Map::new()));
            }
            if none && can_disable {
                if let Some(params) = body.get_mut("params").and_then(|p| p.as_object_mut()) {
                    params.remove("reasoning_effort");
                }
            } else {
                let raw_level = to_level(eff);
                let level = match raw_level.as_deref() {
                    Some("auto") => Some("high".to_string()),
                    Some("minimal") => Some("low".to_string()),
                    other => other.map(str::to_string),
                };
                let valid = ["off", "low", "medium", "high", "xhigh", "max"];
                if let Some(level) = level {
                    if valid.contains(&level.as_str()) {
                        if let Some(params) = body.get_mut("params").and_then(|p| p.as_object_mut()) {
                            params.insert("reasoning_effort".to_string(), Value::String(level));
                        }
                    }
                }
            }
        }
        // "kiro": handled via system-tag injection in openai-to-kiro; no body field.
        _ => {}
    }
}

fn override_to_intent(ov: &ThinkingOverride) -> ThinkingIntent {
    match ov {
        ThinkingOverride::None => ThinkingIntent { mode: ThinkingMode::None, budget: None, level: None, display: None },
        ThinkingOverride::Auto => ThinkingIntent { mode: ThinkingMode::Auto, budget: None, level: None, display: None },
        ThinkingOverride::Level(l) => ThinkingIntent { mode: ThinkingMode::Level, budget: None, level: Some(l.clone()), display: None },
        ThinkingOverride::Budget(b) => ThinkingIntent { mode: ThinkingMode::Budget, budget: Some(*b), level: None, display: None },
    }
}

/// `applyThinking(targetFormat, model, body, provider, intent)` asal — mutates
/// and returns body. No-op when the model has no reasoning capability
/// (stray thinking fields are stripped instead). `intent` is a pre-captured
/// config; `None` falls back to extracting from the current body (JS
/// `undefined` intent).
pub fn apply_thinking(
    target_format: &str,
    model: &str,
    body: &mut Value,
    provider: Option<&str>,
    intent: Option<&ThinkingIntent>,
) {
    if !body.is_object() {
        return;
    }
    let (clean_model, override_) = parse_suffix(model);
    let owned_override = override_.as_ref().map(override_to_intent);
    let cfg: ThinkingIntent = match owned_override {
        Some(c) => c,
        None => match intent {
            Some(c) => c.clone(),
            None => match extract_thinking(body) {
                Some(c) => c,
                None => {
                    // JS: cfg null → caps resolved first; non-reasoning still strips.
                    let caps = get_capabilities_for_model(provider, &clean_model);
                    if !caps.reasoning {
                        strip_all(body);
                    }
                    return;
                }
            },
        },
    };
    let caps = get_capabilities_for_model(provider, &clean_model);
    if !caps.reasoning {
        strip_all(body);
        return;
    }
    let fmt = resolve_format(target_format, &clean_model, provider);
    let supported_levels = thinking_levels::get_thinking_levels(provider, Some(&clean_model));
    // Anthropic `display` decides whether thinking text comes back; keep the
    // client's ask (body thinking.display wins, else captured intent display).
    let display = body
        .get("thinking")
        .and_then(|t| t.get("display"))
        .and_then(|v| v.as_str())
        .map(str::to_string)
        .or_else(|| intent.and_then(|i| i.display.clone()));
    strip_all(body);
    apply_format(
        &fmt,
        body,
        &cfg,
        &caps,
        supported_levels.as_deref(),
        display.as_deref(),
        &clean_model,
        is_openai_compatible_node(provider),
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn apply_thinking_openai_level_and_none() {
        let mut body = json!({ "messages": [], "thinking": {"type": "enabled", "budget_tokens": 4096} });
        apply_thinking("openai", "gpt-5", &mut body, None, Some(&ThinkingIntent {
            mode: ThinkingMode::Level,
            budget: None,
            level: Some("high".to_string()),
            display: None,
        }));
        assert_eq!(body.get("reasoning_effort").and_then(|v| v.as_str()), Some("high"));
        assert!(body.get("thinking").is_none());

        let mut body = json!({ "messages": [] });
        apply_thinking("openai", "gpt-5", &mut body, None, Some(&ThinkingIntent {
            mode: ThinkingMode::None,
            budget: None,
            level: None,
            display: None,
        }));
        assert_eq!(body.get("reasoning_effort").and_then(|v| v.as_str()), Some("none"));
    }

    #[test]
    fn apply_thinking_claude_budget_and_disabled() {
        // target claude + claude-sonnet-4-5 (caps pattern *claude*sonnet-4* →
        // claude-budget): Budget intent → thinking{enabled,budget_tokens}.
        let mut body = json!({ "messages": [], "reasoning_effort": "low" });
        apply_thinking("claude", "claude-sonnet-4-5", &mut body, None, Some(&ThinkingIntent {
            mode: ThinkingMode::Budget,
            budget: Some(4096),
            level: None,
            display: None,
        }));
        assert_eq!(body.get("thinking").and_then(|t| t.get("type")).and_then(|v| v.as_str()), Some("enabled"));
        assert_eq!(body.get("thinking").and_then(|t| t.get("budget_tokens")).and_then(|v| v.as_i64()), Some(4096));
        assert!(body.get("reasoning_effort").is_none());

        let mut body = json!({ "messages": [] });
        apply_thinking("claude", "claude-sonnet-4-5", &mut body, None, Some(&ThinkingIntent {
            mode: ThinkingMode::None,
            budget: None,
            level: None,
            display: None,
        }));
        assert_eq!(body.get("thinking").and_then(|t| t.get("type")).and_then(|v| v.as_str()), Some("disabled"));
    }

    #[test]
    fn apply_thinking_gemini_budget_sets_generation_config() {
        let mut body = json!({ "contents": [] });
        apply_thinking("gemini", "gemini-2.5-pro", &mut body, None, Some(&ThinkingIntent {
            mode: ThinkingMode::Level,
            budget: None,
            level: Some("low".to_string()),
            display: None,
        }));
        let gc = body.get("generationConfig").expect("generationConfig");
        assert_eq!(gc.get("thinkingConfig").and_then(|t| t.get("thinkingBudget")).and_then(|v| v.as_i64()), Some(1024));
        assert_eq!(gc.get("thinkingConfig").and_then(|t| t.get("includeThoughts")).and_then(|v| v.as_bool()), Some(true));
        let floor = gc.get("maxOutputTokens").and_then(|v| v.as_i64()).expect("output floor");
        assert!(floor >= 8192);
    }

    #[test]
    fn apply_thinking_suffix_override_wins_over_intent() {
        let mut body = json!({ "messages": [] });
        apply_thinking("openai", "gpt-5(high)", &mut body, None, Some(&ThinkingIntent {
            mode: ThinkingMode::Level,
            budget: None,
            level: Some("low".to_string()),
            display: None,
        }));
        assert_eq!(body.get("reasoning_effort").and_then(|v| v.as_str()), Some("high"));

        let mut body = json!({ "messages": [] });
        apply_thinking("openai", "gpt-5(none)", &mut body, None, None);
        assert_eq!(body.get("reasoning_effort").and_then(|v| v.as_str()), Some("none"));
    }

    #[test]
    fn apply_thinking_non_reasoning_model_strips_fields() {
        let mut body = json!({
            "messages": [],
            "thinking": {"type": "enabled"},
            "reasoning_effort": "high",
            "enable_thinking": true
        });
        apply_thinking("openai", "gpt-4", &mut body, None, None);
        assert!(body.get("thinking").is_none());
        assert!(body.get("reasoning_effort").is_none());
        assert!(body.get("enable_thinking").is_none());
    }
}
