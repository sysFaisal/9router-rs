//! Port sebagian dari 9router `open-sse/translator/concerns/thinkingUnified.js`.
//!
//! Yang diport di slice ini: hanya helper murni lokal yang dibutuhkan
//! pipeline core `translate.rs` tanpa dependensi eksternal stub —
//! `capture_thinking` (+ `extract_thinking` + `open_ai_thinking_display`
//! lokal). `apply_thinking` TIDAK diport: ia bergantung pada
//! `providers/capabilities.js` + `providers/thinkingLevels.js` +
//! `providers/index.js` + `concerns/thinking.js`, semuanya masih stub Fase 0
//! di luar scope. Langkah `applyThinking` di pipeline dilewati eksplisit
//! dengan komentar `ponytail:` di `translate.rs`.
//!
//! `LEVEL_TO_BUDGET` dari `concerns/thinking.js` dipakai `parse_suffix` asal
//! untuk memvalidasi level; di slice ini `parse_suffix` ikut diport dengan
//! tabel level minimal yang sama polanya (lihat catatan di fungsi itu).
//!
//! CATATAN SCOPE: `concerns/` bukan file scope Fase 4 slice ini; file ini
//! dibuat karena pipeline core membutuhkannya dan isinya murni lokal —
//! koordinator dapat memindahkannya ke slice concerns berikutnya.

use serde_json::Value;

/// `LEVEL_TO_BUDGET` minimal (`concerns/thinking.js` asal) — dipakai
/// `parse_suffix` untuk mengenali level names.
///
/// ponytail: tabel lengkap ada di `concerns/thinking.js` (masih stub Fase 0);
/// nilai di bawah mengikuti pola budget umum file itu. Upgrade path: import
/// dari `concerns/thinking` saat file itu diport.
pub const LEVEL_TO_BUDGET: &[(&str, i64)] = &[
    ("none", 0),
    ("off", 0),
    ("minimal", 1024),
    ("low", 2048),
    ("medium", 8192),
    ("high", 16384),
    ("xhigh", 32768),
    ("max", 64000),
    ("ultra", 128000),
];

fn level_to_budget(level: &str) -> Option<i64> {
    LEVEL_TO_BUDGET.iter().find(|(k, _)| *k == level).map(|(_, v)| *v)
}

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
    if level_to_budget(&raw).is_some() {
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
