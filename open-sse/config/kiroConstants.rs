//! Port dari 9router `open-sse/config/kiroConstants.js`.
//! Kiro-specific constants and helpers.
//! Mapping nama JS->Rust: `resolveDefaultProfileArn` -> `resolve_default_profile_arn`,
//! `normalizeKiroUpstreamModelId` -> `normalize_kiro_upstream_model_id`,
//! `resolveKiroModelIntent` -> `resolve_kiro_model_intent`,
//! `applyKiroThinkingOverride` -> `apply_kiro_thinking_override`,
//! `resolveKiroThinkingBudget` -> `resolve_kiro_thinking_budget`,
//! `extractKiroEffortLevel` -> `extract_kiro_effort_level`,
//! `buildKiroAdditionalModelRequestFields` -> `build_kiro_additional_model_request_fields`,
//! `resolveKiroEffortPath` -> `resolve_kiro_effort_path`,
//! `supportsKiroAdditionalModelRequestFields` -> `supports_kiro_additional_model_request_fields`,
//! `usesKiroNativeGptEffort` -> `uses_kiro_native_gpt_effort`,
//! `buildKiroAdditionalModelRequestFieldsForModel` -> `build_kiro_additional_model_request_fields_for_model`,
//! `isThinkingEnabled` -> `is_thinking_enabled`, `isAgenticModel` -> `is_agentic_model`,
//! `stripAgenticSuffix` -> `strip_agentic_suffix`, `isThinkingModel` -> `is_thinking_model`,
//! `stripThinkingSuffix` -> `strip_thinking_suffix`, `resolveKiroModel` -> `resolve_kiro_model`,
//! `buildThinkingSystemPrefix` -> `build_thinking_system_prefix`.
//!
//! Perbedaan yang dipaksa bahasa:
//! - `Set` JS (`KIRO_ENDPOINT_FALLBACK_STATUSES`, `KIRO_RUNTIME_REGIONS`) menjadi
//!   slice statis `&[...]`; `KIRO_DEFAULT_PROFILE_ARNS` (object JS) menjadi dua
//!   konstanta `KIRO_DEFAULT_PROFILE_ARN_BUILDER_ID` / `..._SOCIAL` plus
//!   `KIRO_DEFAULT_PROFILE_ARN` (back-compat builder-id, persis asal).
//! - Argumen JS opsional (`headers`, `model`, `effortPath`, `budget`) menjadi
//!   `Option<...>`; `None` mewakili `undefined`. `headers` hanya menerima bentuk
//!   object polos (`Value::Object`); bentuk `Headers.get()` JS tidak ada padanannya
//!   di `Value` dan tidak dipakai pemanggil Rust mana pun.
//! - Regex JS (`ANTHROPIC_SNAPSHOT_SUFFIX`, versi Claude, jalur effort GPT)
//!   diterjemahkan manual per segmen — tidak ada crate regex di workspace.
//! - `parseSuffix`/`extractThinking` dipakai apa adanya dari
//!   `concerns/thinkingUnified.rs` (sudah terport), `effortToBudget` dari
//!   `concerns/thinking.rs` (sudah terport penuh); ketiganya di-tree di crate root
//!   sebagai `crate::open_sse_translator::concerns_thinking_unified` /
//!   `::concerns_thinking`.
//! - `applyKiroThinkingOverride` JS mengembalikan body yang sama bila override
//!   falsy; di Rust selalu mengembalikan `Value` baru (clone) — isi identik.
//! - `resolveKiroModelIntent` mengembalikan object JS `{ model, upstream, agentic,
//!   thinking, thinkingOverride }`; di Rust berupa [`KiroModelIntent`].
//! - `clampKiroThinkingBudget` adalah fungsi privat asal; di sini juga privat.

use serde_json::{Map, Value};

use crate::open_sse_translator::concerns_thinking::effort_to_budget;
use crate::open_sse_translator::concerns_thinking_unified::{
    extract_thinking, parse_suffix, ThinkingIntent, ThinkingMode, ThinkingOverride,
};

/// `KIRO_AGENTIC_SUFFIX`.
pub const KIRO_AGENTIC_SUFFIX: &str = "-agentic";
/// `KIRO_THINKING_SUFFIX`.
pub const KIRO_THINKING_SUFFIX: &str = "-thinking";
/// `KIRO_TOOL_NAME_MAX_LENGTH`.
pub const KIRO_TOOL_NAME_MAX_LENGTH: usize = 64;
/// `KIRO_TOOL_DESCRIPTION_MAX_LENGTH`.
pub const KIRO_TOOL_DESCRIPTION_MAX_LENGTH: usize = 10237;
/// `KIRO_TOOL_ID_MAX_LENGTH`.
pub const KIRO_TOOL_ID_MAX_LENGTH: usize = 64;
/// `KIRO_CODEWHISPERER_TARGET`.
pub const KIRO_CODEWHISPERER_TARGET: &str =
    "AmazonCodeWhispererStreamingService.GenerateAssistantResponse";
/// `KIRO_ENDPOINT_FALLBACK_STATUSES` (Set JS -> slice).
pub const KIRO_ENDPOINT_FALLBACK_STATUSES: &[i64] = &[401, 403, 404];
/// `KIRO_RUNTIME_REGIONS` (Set JS -> slice). Regions the Kiro runtime data plane
/// serves. Only one of these may be spliced into the hostname that receives the
/// bearer token.
pub const KIRO_RUNTIME_REGIONS: &[&str] = &["us-east-1", "eu-central-1"];

/// `KIRO_DEFAULT_PROFILE_ARNS["builder-id"]`.
pub const KIRO_DEFAULT_PROFILE_ARN_BUILDER_ID: &str =
    "arn:aws:codewhisperer:us-east-1:638616132270:profile/AAAACCCCXXXX";
/// `KIRO_DEFAULT_PROFILE_ARNS.social`.
pub const KIRO_DEFAULT_PROFILE_ARN_SOCIAL: &str =
    "arn:aws:codewhisperer:us-east-1:699475941385:profile/EHGA3GRVQMUK";
/// `KIRO_DEFAULT_PROFILE_ARN` — back-compat single default (Builder ID).
pub const KIRO_DEFAULT_PROFILE_ARN: &str = KIRO_DEFAULT_PROFILE_ARN_BUILDER_ID;

/// `resolveDefaultProfileArn(authMethod)` — Resolve the shared default
/// profileArn for a given auth method.
pub fn resolve_default_profile_arn(auth_method: Option<&str>) -> &'static str {
    let social = auth_method == Some("google") || auth_method == Some("github");
    if social {
        KIRO_DEFAULT_PROFILE_ARN_SOCIAL
    } else {
        KIRO_DEFAULT_PROFILE_ARN_BUILDER_ID
    }
}

/// `KIRO_THINKING_BUDGET_DEFAULT`.
pub const KIRO_THINKING_BUDGET_DEFAULT: i64 = 16000;
/// `KIRO_THINKING_BUDGET_MAX` — Kiro rejects or ignores a thinking budget above
/// this ceiling.
pub const KIRO_THINKING_BUDGET_MAX: i64 = 32000;

/// `/-\\d{8}$/` manual: buang `-` + tepat 8 digit di akhir string.
fn strip_snapshot_suffix(id: &str) -> &str {
    let bytes = id.as_bytes();
    if bytes.len() > 9
        && bytes[bytes.len() - 9] == b'-'
        && bytes[bytes.len() - 8..].iter().all(|b| b.is_ascii_digit())
    {
        &id[..id.len() - 9]
    } else {
        id
    }
}

/// `normalizeKiroUpstreamModelId(model)` — Fold an Anthropic model id onto the
/// Kiro upstream alias. Unknown ids are returned untouched.
pub fn normalize_kiro_upstream_model_id(model: &str) -> String {
    if model.is_empty() {
        return model.to_string();
    }
    let id_owned = model.to_lowercase();
    let id = strip_snapshot_suffix(&id_owned);
    let has = |needle: &str| id.contains(needle);
    if has("sonnet") {
        if has("5.5") || has("5-5") {
            return "claude-sonnet-5.5".to_string();
        }
        if has("4.6") || has("4-6") {
            return "claude-sonnet-4.6".to_string();
        }
        if has("sonnet-5") || has("sonnet.5") {
            return "claude-sonnet-5".to_string();
        }
        if has("4.5") || has("4-5") {
            return "claude-sonnet-4.5".to_string();
        }
        if has("sonnet-4") || has("sonnet.4") {
            return "claude-sonnet-4".to_string();
        }
        return "claude-sonnet-4.5".to_string();
    }
    if has("fable") {
        return "claude-fable-5".to_string();
    }
    if has("opus") {
        if has("5.5") || has("5-5") {
            return "claude-opus-5.5".to_string();
        }
        if has("opus-5") || has("opus.5") || has("opus 5") {
            return "claude-opus-5".to_string();
        }
        if has("4.8") || has("4-8") {
            return "claude-opus-4.8".to_string();
        }
        if has("4.7") || has("4-7") {
            return "claude-opus-4.7".to_string();
        }
        if has("4.5") || has("4-5") {
            return "claude-opus-4.5".to_string();
        }
        return "claude-opus-4.6".to_string();
    }
    if has("haiku") {
        return if has("5.5") || has("5-5") {
            "claude-haiku-5.5".to_string()
        } else {
            "claude-haiku-4.5".to_string()
        };
    }
    if id == "auto" {
        return "auto".to_string();
    }
    if has("deepseek") {
        return "deepseek-3.2".to_string();
    }
    if has("glm") {
        return "glm-5".to_string();
    }
    if has("minimax") {
        return if has("2.5") || has("2-5") {
            "minimax-m2.5".to_string()
        } else {
            "minimax-m2.1".to_string()
        };
    }
    if has("qwen") {
        return "qwen3-coder-next".to_string();
    }
    if has("kimi") {
        return "kimi-k3".to_string();
    }
    if has("gpt") {
        if has("terra") {
            return "gpt-5.6-terra".to_string();
        }
        if has("luna") {
            return "gpt-5.6-luna".to_string();
        }
        if has("sol") || has("5.6") || has("5-6") {
            return "gpt-5.6-sol".to_string();
        }
        return model.to_string();
    }
    model.to_string()
}

/// Hasil `resolveKiroModel(model)` asal: `{ upstream, agentic, thinking }`.
#[derive(Debug, Clone, PartialEq)]
pub struct KiroModelResolution {
    pub upstream: String,
    pub agentic: bool,
    pub thinking: bool,
}

/// Hasil `resolveKiroModelIntent(model)` asal:
/// `{ model, upstream, agentic, thinking, thinkingOverride }`.
#[derive(Debug, Clone, PartialEq)]
pub struct KiroModelIntent {
    /// `model` asal — model bersih sesudah suffix `model(level)` dikonsumsi.
    pub model: String,
    pub upstream: String,
    pub agentic: bool,
    pub thinking: bool,
    /// `thinkingOverride` asal (`None` ≈ JS `null`).
    pub thinking_override: Option<ThinkingOverride>,
}

/// `resolveKiroModelIntent(model)` — Resolve a Kiro model after consuming the
/// generic `model(level)` suffix. The suffix is a 9router request override, not
/// part of Kiro's upstream model id.
pub fn resolve_kiro_model_intent(model: &str) -> KiroModelIntent {
    let (clean_model, override_) = parse_suffix(model);
    let resolved = resolve_kiro_model(&clean_model);
    KiroModelIntent {
        model: clean_model,
        upstream: resolved.upstream,
        agentic: resolved.agentic,
        thinking: resolved.thinking,
        thinking_override: override_,
    }
}

/// `applyKiroThinkingOverride(body, override)` — Apply a parsed `model(level)`
/// override without mutating the caller's body.
pub fn apply_kiro_thinking_override(body: &Value, override_: Option<&ThinkingOverride>) -> Value {
    let Some(override_) = override_ else {
        return body.clone();
    };
    let base = match body {
        Value::Object(map) => map.clone(),
        _ => Map::new(),
    };
    match override_ {
        ThinkingOverride::Budget(budget) => {
            let mut next = base;
            next.remove("output_config");
            next.remove("reasoning_effort");
            next.remove("reasoning");
            let mut thinking = Map::new();
            thinking.insert("type".to_string(), Value::String("enabled".to_string()));
            thinking.insert("budget_tokens".to_string(), Value::from(*budget));
            next.insert("thinking".to_string(), Value::Object(thinking));
            Value::Object(next)
        }
        other => {
            let effort = match other {
                ThinkingOverride::Level(level) => level.clone(),
                ThinkingOverride::Auto => "auto".to_string(),
                ThinkingOverride::None => "none".to_string(),
                ThinkingOverride::Budget(_) => unreachable!("budget handled above"),
            };
            let mut next = base;
            let existing = next
                .get("output_config")
                .and_then(|v| v.as_object())
                .cloned()
                .unwrap_or_default();
            let mut output_config = existing;
            output_config.insert("effort".to_string(), Value::String(effort));
            next.insert("output_config".to_string(), Value::Object(output_config));
            Value::Object(next)
        }
    }
}

/// `KIRO_AGENTIC_SYSTEM_PROMPT` (salin utuh dari asal, sudah `.trim()`).
pub const KIRO_AGENTIC_SYSTEM_PROMPT: &str = r###"# CRITICAL: CHUNKED WRITE PROTOCOL (MANDATORY)

You MUST follow these rules for ALL file operations. Violation causes server timeouts and task failure.

## ABSOLUTE LIMITS
- **MAXIMUM 350 LINES** per single write/edit operation - NO EXCEPTIONS
- **RECOMMENDED 300 LINES** or less for optimal performance
- **NEVER** write entire files in one operation if >300 lines

## MANDATORY CHUNKED WRITE STRATEGY

### For NEW FILES (>300 lines total):
1. FIRST: Write initial chunk (first 250-300 lines) using write_to_file/fsWrite
2. THEN: Append remaining content in 250-300 line chunks using file append operations
3. REPEAT: Continue appending until complete

### For EDITING EXISTING FILES:
1. Use surgical edits (apply_diff/targeted edits) - change ONLY what's needed
2. NEVER rewrite entire files - use incremental modifications
3. Split large refactors into multiple small, focused edits

### For LARGE CODE GENERATION:
1. Generate in logical sections (imports, types, functions separately)
2. Write each section as a separate operation
3. Use append operations for subsequent sections

## EXAMPLES OF CORRECT BEHAVIOR

CORRECT: Writing a 600-line file
- Operation 1: Write lines 1-300 (initial file creation)
- Operation 2: Append lines 301-600

CORRECT: Editing multiple functions
- Operation 1: Edit function A
- Operation 2: Edit function B
- Operation 3: Edit function C

WRONG: Writing 500 lines in single operation -> TIMEOUT
WRONG: Rewriting entire file to change 5 lines -> TIMEOUT
WRONG: Generating massive code blocks without chunking -> TIMEOUT

## WHY THIS MATTERS
- Server has 2-3 minute timeout for operations
- Large writes exceed timeout and FAIL completely
- Chunked writes are FASTER and more RELIABLE
- Failed writes waste time and require retry

REMEMBER: When in doubt, write LESS per operation. Multiple small operations > one large operation."###;

/// `resolveKiroThinkingBudget(body, headers, model)` — Resolve the Kiro thinking
/// budget requested by a client. Explicit `none`/`off`/disabled wins and returns
/// `None` (no prefix injected). `build_thinking_system_prefix` performs Kiro's
/// final 1..32000 clamp.
pub fn resolve_kiro_thinking_budget(
    body: &Value,
    headers: Option<&Value>,
    model: Option<&str>,
) -> Option<i64> {
    if let Some(cfg) = extract_thinking(body) {
        let ThinkingIntent { mode, budget, level, .. } = cfg;
        match mode {
            ThinkingMode::None => return None,
            ThinkingMode::Budget => return budget,
            ThinkingMode::Level => {
                let level = level.unwrap_or_default();
                if level == "disabled" {
                    return None;
                }
                return Some(
                    effort_to_budget(Some(&level)).unwrap_or(KIRO_THINKING_BUDGET_DEFAULT),
                );
            }
            ThinkingMode::Auto => return Some(KIRO_THINKING_BUDGET_DEFAULT),
        }
    }

    if let Some(headers) = headers {
        if let Some(beta) = pick_header(headers, "anthropic-beta") {
            if beta.to_lowercase().contains("interleaved-thinking") {
                return Some(KIRO_THINKING_BUDGET_DEFAULT);
            }
        }
    }

    if contains_thinking_mode_tag(body) {
        return Some(KIRO_THINKING_BUDGET_DEFAULT);
    }

    if let Some(model) = model.filter(|m| !m.is_empty()) {
        let m = model.to_lowercase();
        if m.contains("thinking") || m.contains("-reason") {
            return Some(KIRO_THINKING_BUDGET_DEFAULT);
        }
    }

    None
}

fn is_sep(c: char) -> bool {
    c == '/' || c == '.'
}

/// `parseClaudeVersion(model)` privat asal, manual per segmen:
/// pola `(?:^|[/.])claude(?:[/.][a-z]+)*[/.](\\d+)(?:[/.](\\d+))?(?:[/.]|$)`
/// atas string yang di-lowercase dan `-` diganti `.`.
fn parse_claude_version(model: &str) -> Option<(i64, Option<i64>)> {
    let normalized = model.to_lowercase().replace('-', ".");
    let chars: Vec<char> = normalized.chars().collect();
    let needle: Vec<char> = "claude".chars().collect();
    let mut start = 0usize;
    while let Some(rel) = find_subslice(&chars[start..], &needle) {
        let idx = start + rel;
        start = idx + 1;
        let preceded = idx == 0 || is_sep(chars[idx - 1]);
        if !preceded {
            continue;
        }
        let rest: String = chars[idx + needle.len()..].iter().collect();
        if !rest.starts_with(|c| is_sep(c)) {
            continue;
        }
        let segments: Vec<&str> = rest.split(is_sep).collect();
        // segments[0] adalah "" (sebelum separator pertama); sisanya segmen.
        let segs = &segments[1..];
        let mut i = 0usize;
        while i < segs.len()
            && !segs[i].is_empty()
            && segs[i].bytes().all(|b| b.is_ascii_lowercase())
        {
            i += 1;
        }
        if i >= segs.len() {
            continue;
        }
        let Ok(major) = parse_digits(segs[i]) else { continue };
        let minor = if i + 1 < segs.len() {
            parse_digits(segs[i + 1]).ok()
        } else {
            None
        };
        return Some((major, minor));
    }
    None
}

fn find_subslice(haystack: &[char], needle: &[char]) -> Option<usize> {
    if needle.is_empty() || haystack.len() < needle.len() {
        return None;
    }
    haystack.windows(needle.len()).position(|w| w == needle)
}

fn parse_digits(s: &str) -> Result<i64, ()> {
    if s.is_empty() || !s.bytes().all(|b| b.is_ascii_digit()) {
        return Err(());
    }
    // Saturating seperti Number JS untuk digit run sangat panjang.
    let mut value: i64 = 0;
    for b in s.bytes() {
        value = value.saturating_mul(10).saturating_add((b - b'0') as i64);
    }
    Ok(value)
}

// Kiro effort tiers per model (kiro.dev docs + live additionalModelRequestFieldsSchema):
// 4.6 Claude models cap at low|medium|high|max; 4.7+ add xhigh. Unknown models stay conservative.
fn kiro_model_lacks_xhigh(model: Option<&str>) -> bool {
    let Some(model) = model else { return true };
    match parse_claude_version(model) {
        None => true,
        Some((major, minor)) => major == 4 && minor.is_some_and(|m| m <= 6),
    }
}

/// effort mentah body mengikuti `body?.output_config?.effort ??
/// body?.reasoning_effort ?? body.reasoning?.effort` asal (rantai nullish).
fn raw_effort(body: &Value) -> Option<String> {
    let nullish = |v: Option<&Value>| -> Option<String> {
        match v {
            None | Some(Value::Null) => None,
            Some(Value::String(s)) => Some(s.clone()),
            Some(other) => Some(other.to_string()),
        }
    };
    if let Some(e) = nullish(body.get("output_config").and_then(|c| c.get("effort"))) {
        return Some(e);
    }
    if let Some(e) = nullish(body.get("reasoning_effort")) {
        return Some(e);
    }
    match body.get("reasoning") {
        Some(r @ Value::Object(_)) => nullish(r.get("effort")),
        _ => None,
    }
}

/// `extractKiroEffortLevel(body, model)`.
pub fn extract_kiro_effort_level(body: &Value, model: Option<&str>) -> Option<&'static str> {
    let effort = raw_effort(body)?;
    let normalized = effort.to_lowercase();
    match normalized.as_str() {
        "none" | "off" | "disabled" => None,
        "xhigh" => Some(if kiro_model_lacks_xhigh(model) { "high" } else { "xhigh" }),
        "max" => Some("max"),
        "low" => Some("low"),
        "medium" => Some("medium"),
        "high" => Some("high"),
        _ => None,
    }
}

fn extract_kiro_gpt_effort_level(body: &Value) -> Option<&'static str> {
    let effort = raw_effort(body)?;
    let normalized = effort.to_lowercase();
    match normalized.as_str() {
        "max" => Some("xhigh"),
        "low" => Some("low"),
        "medium" => Some("medium"),
        "high" => Some("high"),
        "xhigh" => Some("xhigh"),
        _ => None,
    }
}

/// `buildKiroAdditionalModelRequestFields(body, effortPath = "output_config", model)`.
/// `effort_path: None` mewakili default asal `"output_config"`.
pub fn build_kiro_additional_model_request_fields(
    body: &Value,
    effort_path: Option<&str>,
    model: Option<&str>,
) -> Option<Value> {
    let effort_path = effort_path.unwrap_or("output_config");
    let effort = if effort_path == "reasoning" {
        extract_kiro_gpt_effort_level(body)?
    } else {
        extract_kiro_effort_level(body, model)?
    };
    if effort_path == "reasoning" {
        // Mirrors Kiro CLI/KAS buildEffortRequestFields("reasoning") for GPT.
        let mut reasoning = Map::new();
        reasoning.insert("effort".to_string(), Value::String(effort.to_string()));
        let mut out = Map::new();
        out.insert("reasoning".to_string(), Value::Object(reasoning));
        return Some(Value::Object(out));
    }
    // Explicit Kiro tiers take precedence over injected OpenAI effort fields.
    let has_output_config_effort = body
        .get("output_config")
        .and_then(|c| c.get("effort"))
        .is_some_and(|v| !v.is_null());
    if has_output_config_effort {
        let mut thinking = Map::new();
        thinking.insert("type".to_string(), Value::String("adaptive".to_string()));
        thinking.insert("display".to_string(), Value::String("summarized".to_string()));
        let mut output_config = Map::new();
        output_config.insert("effort".to_string(), Value::String(effort.to_string()));
        let mut out = Map::new();
        out.insert("thinking".to_string(), Value::Object(thinking));
        out.insert("output_config".to_string(), Value::Object(output_config));
        return Some(Value::Object(out));
    }
    // Kiro streams reasoning for OpenAI callers only with an enabled budget.
    let budget = resolve_kiro_thinking_budget(body, None, None);
    let mut thinking = Map::new();
    thinking.insert("type".to_string(), Value::String("enabled".to_string()));
    thinking.insert(
        "budget_tokens".to_string(),
        Value::from(clamp_kiro_thinking_budget(budget)),
    );
    let mut out = Map::new();
    out.insert("thinking".to_string(), Value::Object(thinking));
    Some(Value::Object(out))
}

/// `/(?:^|[/.])gpt[/.]5[/.]6(?:[/.]|$)/` manual per segmen atas string ternormalisasi.
fn is_gpt_56(normalized: &str) -> bool {
    let segs: Vec<&str> = normalized.split(is_sep).collect();
    segs.windows(3).any(|w| w[0] == "gpt" && w[1] == "5" && w[2] == "6")
}

/// `resolveKiroEffortPath(model)`.
pub fn resolve_kiro_effort_path(model: Option<&str>) -> Option<&'static str> {
    let model = model?;
    let normalized = model.to_lowercase().replace('-', ".");
    if is_gpt_56(&normalized) {
        return Some("reasoning");
    }
    if !normalized.contains("claude") {
        return None;
    }
    let (major, minor) = parse_claude_version(model)?;
    let date_suffix_minor = minor.is_some_and(|m| m >= 1000);
    // Kiro rejected additionalModelRequestFields on legacy 4.5 models in live smoke.
    // Default future Claude/Kiro models to supported so new model releases do not
    // need a code allowlist update.
    if major < 4 || (major == 4 && (minor.is_none() || minor.is_some_and(|m| m <= 5) || date_suffix_minor)) {
        None
    } else {
        Some("output_config")
    }
}

/// `supportsKiroAdditionalModelRequestFields(model)`.
pub fn supports_kiro_additional_model_request_fields(model: Option<&str>) -> bool {
    resolve_kiro_effort_path(model).is_some()
}

/// `usesKiroNativeGptEffort(body, model)`.
pub fn uses_kiro_native_gpt_effort(body: &Value, model: Option<&str>) -> bool {
    resolve_kiro_effort_path(model) == Some("reasoning")
        && extract_kiro_gpt_effort_level(body).is_some()
}

/// `buildKiroAdditionalModelRequestFieldsForModel(body, model)`.
pub fn build_kiro_additional_model_request_fields_for_model(
    body: &Value,
    model: Option<&str>,
) -> Option<Value> {
    let effort_path = resolve_kiro_effort_path(model)?;
    build_kiro_additional_model_request_fields(body, Some(effort_path), model)
}

/// `isThinkingEnabled(body, headers, model)` — thin wrapper over
/// resolveKiroThinkingBudget (single source of truth).
pub fn is_thinking_enabled(body: &Value, headers: Option<&Value>, model: Option<&str>) -> bool {
    resolve_kiro_thinking_budget(body, headers, model).is_some()
}

/// `isAgenticModel(model)`.
pub fn is_agentic_model(model: Option<&str>) -> bool {
    model.is_some_and(|m| m.ends_with(KIRO_AGENTIC_SUFFIX))
}

/// `stripAgenticSuffix(model)`.
pub fn strip_agentic_suffix(model: &str) -> String {
    if is_agentic_model(Some(model)) {
        model[..model.len() - KIRO_AGENTIC_SUFFIX.len()].to_string()
    } else {
        model.to_string()
    }
}

/// `isThinkingModel(model)`.
pub fn is_thinking_model(model: Option<&str>) -> bool {
    model.is_some_and(|m| m.ends_with(KIRO_THINKING_SUFFIX))
}

/// `stripThinkingSuffix(model)` (kiroConstants.js asal — suffix `-thinking`,
/// bukan suffix kurung `thinkingUnified.js`).
pub fn strip_thinking_suffix(model: &str) -> String {
    if is_thinking_model(Some(model)) {
        model[..model.len() - KIRO_THINKING_SUFFIX.len()].to_string()
    } else {
        model.to_string()
    }
}

/// `resolveKiroModel(model)` — Resolve a 9router model id to the real upstream
/// Kiro model id, plus flags describing which behaviours the suffixes implied.
pub fn resolve_kiro_model(model: &str) -> KiroModelResolution {
    let mut upstream = model.to_string();
    let mut agentic = false;
    let mut thinking = false;
    if is_agentic_model(Some(&upstream)) {
        agentic = true;
        upstream = strip_agentic_suffix(&upstream);
    }
    if is_thinking_model(Some(&upstream)) {
        thinking = true;
        upstream = strip_thinking_suffix(&upstream);
    }
    KiroModelResolution {
        upstream: normalize_kiro_upstream_model_id(&upstream),
        agentic,
        thinking,
    }
}

fn clamp_kiro_thinking_budget(budget: Option<i64>) -> i64 {
    let b = budget.unwrap_or(KIRO_THINKING_BUDGET_DEFAULT);
    let b = if b == 0 { KIRO_THINKING_BUDGET_DEFAULT } else { b };
    b.clamp(1, KIRO_THINKING_BUDGET_MAX)
}

/// `buildThinkingSystemPrefix(budget = KIRO_THINKING_BUDGET_DEFAULT)` — Build
/// the magic system-prompt prefix that turns Kiro reasoning on.
pub fn build_thinking_system_prefix(budget: Option<i64>) -> String {
    let safe_budget = clamp_kiro_thinking_budget(budget);
    format!("<thinking_mode>enabled</thinking_mode>\n<max_thinking_length>{safe_budget}</max_thinking_length>")
}

fn pick_header(headers: &Value, name: &str) -> Option<String> {
    let Value::Object(map) = headers else { return None };
    let lower = name.to_lowercase();
    for (key, value) in map {
        if key.to_lowercase() == lower {
            return value.as_str().map(|s| s.to_string());
        }
    }
    None
}

fn contains_thinking_mode_tag(body: &Value) -> bool {
    let messages = body.get("messages").and_then(|m| m.as_array());
    if let Some(messages) = messages {
        for msg in messages {
            if msg.is_null() {
                continue;
            }
            let role = msg.get("role").and_then(|r| r.as_str());
            if role != Some("system") && role != Some("user") {
                continue;
            }
            match msg.get("content") {
                Some(Value::String(content)) => {
                    if contains_tag_in_text(content) {
                        return true;
                    }
                }
                Some(Value::Array(parts)) => {
                    for part in parts {
                        if let Some(text) = part.get("text").and_then(|t| t.as_str()) {
                            if contains_tag_in_text(text) {
                                return true;
                            }
                        }
                    }
                }
                _ => {}
            }
        }
    }
    if let Some(system) = body.get("system").and_then(|s| s.as_str()) {
        if contains_tag_in_text(system) {
            return true;
        }
    }
    false
}

fn contains_tag_in_text(text: &str) -> bool {
    if text.is_empty() {
        return false;
    }
    if !text.contains("<thinking_mode>") {
        return false;
    }
    text.contains("<thinking_mode>enabled</thinking_mode>")
        || text.contains("<thinking_mode>interleaved</thinking_mode>")
}
