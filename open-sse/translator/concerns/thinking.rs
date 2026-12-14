//! Port dari 9router `open-sse/translator/concerns/thinking.js`.
//! Concern: reasoning_effort ↔ provider-native thinking config.
//! Central source of truth for level↔budget maps (web-standard values).
//! Provider-specific application lives in thinkingUnified.js; this file is maps-only.
//! Mapping nama JS->Rust: `effortToBudget` -> `effort_to_budget`,
//! `effortToThinkingLevel` -> `effort_to_thinking_level`,
//! `budgetToLevel` -> `budget_to_level`, `budgetToEffort` -> `budget_to_effort`.

/// `EFFORT_LEVELS` (thinking.js asal) — Discrete effort levels, ordered low→high.
pub const EFFORT_LEVELS: &[&str] = &["minimal", "low", "medium", "high", "xhigh", "max"];

/// `LEVEL_TO_BUDGET` (thinking.js asal) — Web-standard level → budget_tokens
/// (Anthropic/Gemini docs).
pub const LEVEL_TO_BUDGET: &[(&str, i64)] = &[
    ("none", 0),
    ("minimal", 512),
    ("low", 1024),
    ("medium", 8192),
    ("high", 24576),
    ("xhigh", 32768),
    ("max", 128000),
];

/// `effortToBudget(effort)` — Returns budget_tokens for an effort level, or
/// `undefined` if unknown. 0 means "no thinking"; undefined means "effort
/// not recognized".
///
/// Perbedaan yang dipaksa bahasa: argumen JS `String(effort)` menerima tipe
/// apa pun; di Rust hanya `Option<&str>` (`None` ≈ JS falsy/undefined,
/// `Some("")` ≈ JS `""` falsy — keduanya -> `None`). Angka JS menjadi
/// string digit yang tidak cocok lookup apa pun -> juga `None` di Rust.
/// JS tidak me-trim di sini (`" high "` -> undefined); dipertahankan.
pub fn effort_to_budget(effort: Option<&str>) -> Option<i64> {
    let effort = effort.filter(|e| !e.is_empty())?;
    let key = effort.to_lowercase();
    LEVEL_TO_BUDGET.iter().find(|(k, _)| *k == key).map(|(_, v)| *v)
}

/// `effortToThinkingLevel(effort)` — OpenAI reasoning_effort → Gemini
/// thinkingLevel (gemini-3 enum: minimal|low|medium|high).
/// Gemini 3 cannot fully disable thinking; "none"/"off" map to "minimal".
/// "xhigh" is preserved (not collapsed to "high"): Gemini 4 Hydrogen serves it,
/// and the gemini-level clamp in thinkingUnified.js downgrades it to "high"
/// for models whose advertised levels lack xhigh. "max" is not a Gemini level.
///
/// Perbedaan yang dipaksa bahasa: JS `String(effort)` pada undefined
/// menghasilkan string `"undefined"` yang lolos sebagai level; di Rust
/// `None` diganti `""` (pemanggil nyata selalu mengirim effort asli).
pub fn effort_to_thinking_level(effort: Option<&str>) -> String {
    let e = effort.unwrap_or("").to_lowercase().trim().to_string();
    if e == "none" || e == "off" {
        return "minimal".to_string();
    }
    if e == "max" {
        return "high".to_string();
    }
    e
}

/// `budgetToLevel(budget)` — Numeric budget → nearest discrete level (reverse
/// map via thresholds). Returns `null` when budget <= 0 (no reasoning).
/// Thresholds are midpoints between LEVEL_TO_BUDGET values: max (128000) is
/// reachable, with the xhigh/max boundary at the 32768/128000 midpoint (80384).
///
/// Perbedaan yang dipaksa bahasa: JS `Number(budget)` menerima string dll.;
/// di Rust budget selalu `f64`. NaN (hasil `Number("abc")`/`Number(undefined)`
/// di JS, yang falsy-check `!b` menangkapnya) -> `None`, sama seperti JS.
pub fn budget_to_level(budget: f64) -> Option<&'static str> {
    let b = budget;
    if b.is_nan() || b <= 0.0 {
        return None;
    }
    if b <= 768.0 {
        return Some("minimal");
    }
    if b <= 4096.0 {
        return Some("low");
    }
    if b <= 16384.0 {
        return Some("medium");
    }
    if b <= 28672.0 {
        return Some("high");
    }
    if b <= 80384.0 {
        return Some("xhigh");
    }
    Some("max")
}

/// `budgetToEffort(budget)` — Gemini thinkingBudget (numeric) → OpenAI
/// reasoning_effort (antigravity reverse map).
///
/// Perbedaan yang dipaksa bahasa: sama seperti [`budget_to_level`] — JS
/// menerima tipe apa pun dengan koersi `<=`; di Rust hanya `f64`, dan NaN
/// -> `None` (JS `!budget` menangkap NaN karena NaN falsy).
pub fn budget_to_effort(budget: f64) -> Option<&'static str> {
    let b = budget;
    if b.is_nan() || b <= 0.0 {
        return None;
    }
    if b <= 2048.0 {
        return Some("low");
    }
    if b <= 16384.0 {
        return Some("medium");
    }
    Some("high")
}
