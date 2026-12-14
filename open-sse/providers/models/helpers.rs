//! Port dari 9router `open-sse/providers/models/helpers.js` (66 baris).
//!
//! Fungsi yang langsung dipakai executor opencode-go/opencode-zen:
//! [`is_muse_spark_model`], [`is_opencode_free_tier_model`], dan
//! [`opencode_family_formats`] (fallback endpoint untuk model tak dikenal).
//! [`with_codex_review_models`] dan [`is_deepseek_model`] ikut diport 1:1.
//!
//! Deklarasi: file ini belum terdaftar di `src/main.rs`; dimuat lewat
//! deklarasi lokal SATU tempat di `open-sse/executors/index.rs`
//! (`crate::open_sse_executors::model_helpers`). Koordinator hoist ke
//! crate root sebagai `open_sse_providers_models_helpers` saat commit.

#![allow(dead_code)]

use serde_json::{json, Map, Value as JsonValue};

/// `FORMATS` (translator/formats.js) — nilai persis asal.
const OPENAI_FORMAT: &str = crate::open_sse_translator::FORMATS::OPENAI;
const OPENAI_RESPONSES_FORMAT: &str = crate::open_sse_translator::FORMATS::OPENAI_RESPONSES;
const CLAUDE_FORMAT: &str = crate::open_sse_translator::FORMATS::CLAUDE;

/// Codex auto-generates a "-review" variant for each llm model (review quota family).
pub const CODEX_REVIEW_SUFFIX: &str = "-review";

/// Strip suffix thinking `"model(level)"` lalu trim — pola
/// `/\([^()]+\)\s*$/` asal: hanya bila teks berakhir `)` dengan isi non-kosong
/// tanpa karakter kurung, dan kurung terakhir yang membuka.
pub fn strip_thinking_suffix(model_id: &str) -> String {
    let trimmed_end = model_id.trim_end();
    if trimmed_end.ends_with(')') {
        if let Some(idx) = trimmed_end.rfind('(') {
            let inner = &trimmed_end[idx + 1..trimmed_end.len() - 1];
            if !inner.is_empty() && !inner.contains('(') && !inner.contains(')') {
                return trimmed_end[..idx].trim().to_string();
            }
        }
    }
    model_id.trim().to_string()
}

/// `base` asal: strip thinking suffix, trim, lalu ambil segmen setelah `/`
/// terakhir (`clean.includes("/") ? clean.split("/").pop() : clean`).
fn base_model_segment(model_id: &str) -> String {
    let clean = strip_thinking_suffix(model_id);
    match clean.rfind('/') {
        Some(idx) => clean[idx + 1..].to_string(),
        None => clean,
    }
}

/// `withCodexReviewModels(models)` — setiap model llm (kind/type default
/// `"llm"`) yang belum ber-suffix `-review` mendapat pasangan varian
/// `-review` dengan `quotaFamily: "review"`.
pub fn with_codex_review_models(models: Vec<JsonValue>) -> Vec<JsonValue> {
    let mut out: Vec<JsonValue> = Vec::with_capacity(models.len());
    for model in models {
        let kind = model
            .get("kind")
            .and_then(JsonValue::as_str)
            .or_else(|| model.get("type").and_then(JsonValue::as_str))
            .unwrap_or("llm");
        let id = model
            .get("id")
            .and_then(JsonValue::as_str)
            .unwrap_or("")
            .to_string();
        if kind != "llm" || id.ends_with(CODEX_REVIEW_SUFFIX) {
            out.push(model);
            continue;
        }
        let name = model
            .get("name")
            .and_then(JsonValue::as_str)
            .unwrap_or("")
            .to_string();
        let upstream_model_id = model
            .get("upstreamModelId")
            .cloned()
            .filter(|v| !v.is_null())
            .unwrap_or_else(|| JsonValue::String(id.clone()));
        out.push(model.clone());
        let mut review = match model {
            JsonValue::Object(map) => map,
            _ => Map::new(),
        };
        review.insert("id".to_string(), JsonValue::String(format!("{id}{CODEX_REVIEW_SUFFIX}")));
        review.insert("name".to_string(), JsonValue::String(format!("{name} Review")));
        review.insert("upstreamModelId".to_string(), upstream_model_id);
        review.insert("quotaFamily".to_string(), JsonValue::String("review".to_string()));
        out.push(JsonValue::Object(review));
    }
    out
}

/// `isMuseSparkModel(modelId)` — `/^muse[-_]?spark(?:$|[-_:.\s])/i` pada
/// base id. `None`/kosong = false (JS `!modelId`).
pub fn is_muse_spark_model(model_id: Option<&str>) -> bool {
    let Some(model_id) = model_id else { return false };
    if model_id.is_empty() {
        return false;
    }
    let base = base_model_segment(model_id);
    let lower = base.to_lowercase();
    let Some(rest) = lower.strip_prefix("muse") else {
        return false;
    };
    let rest = match rest.strip_prefix('-').or_else(|| rest.strip_prefix('_')) {
        Some(r) => r,
        None => rest,
    };
    let Some(after) = rest.strip_prefix("spark") else {
        return false;
    };
    match after.chars().next() {
        None => true,
        Some(c) => c == '-' || c == '_' || c == ':' || c == '.' || c.is_whitespace(),
    }
}

/// `isDeepSeekModel(modelId)` — `/^deepseek-/i` pada base id.
pub fn is_deepseek_model(model_id: Option<&str>) -> bool {
    let Some(model_id) = model_id else { return false };
    if model_id.is_empty() {
        return false;
    }
    let base = base_model_segment(model_id);
    base.len() >= "deepseek-".len() && base[..9].eq_ignore_ascii_case("deepseek-")
}

/// `isOpencodeFreeTierModel(modelId)` — `/-free$/i` pada base id.
/// Id free-tier OpenCode Zen semua bersuffix `-free` (mis.
/// `"mimo-v2.6-flash-free"`, `"muse-spark-1.3-contributor-free"`).
pub fn is_opencode_free_tier_model(model_id: Option<&str>) -> bool {
    let Some(model_id) = model_id else { return false };
    if model_id.is_empty() {
        return false;
    }
    let base = base_model_segment(model_id);
    base.len() >= 5 && base[base.len() - 5..].eq_ignore_ascii_case("-free")
}

/// Satu keluarga endpoint `OPENCODE_FAMILIES` (helpers.js): format yang
/// didukung + targetFormat eksplisit bila dideklarasikan keluarga itu.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct OpencodeFamilyFormats {
    pub supported_formats: &'static [&'static str],
    pub target_format: Option<&'static str>,
}

/// `OPENCODE_FAMILIES` — urutan persis asal (first-match menang).
const OPENCODE_FAMILIES: &[OpencodeFamilyFormats] = &[
    // { match: /^(grok|gpt|muse[-_]?spark)/i, ... }
    OpencodeFamilyFormats {
        supported_formats: &[OPENAI_RESPONSES_FORMAT],
        target_format: Some(OPENAI_RESPONSES_FORMAT),
    },
    // { match: /^deepseek-v4-(pro|flash)/, ... } — tanpa flag i di asal.
    OpencodeFamilyFormats {
        supported_formats: &[OPENAI_FORMAT, CLAUDE_FORMAT, OPENAI_RESPONSES_FORMAT],
        target_format: None,
    },
    // { match: /^(minimax|qwen)/i, ... }
    OpencodeFamilyFormats {
        supported_formats: &[OPENAI_FORMAT, CLAUDE_FORMAT],
        target_format: None,
    },
    // { match: /^claude-/i, ... }
    OpencodeFamilyFormats {
        supported_formats: &[CLAUDE_FORMAT],
        target_format: None,
    },
];

/// Prefix regex keluarga ke-`index` untuk [`opencode_family_formats`].
/// `deepseek-v4-` sengaja case-sensitive persis regex asal (tanpa `/i`).
fn family_matches(index: usize, base: &str) -> bool {
    match index {
        0 => {
            let lower = base.to_lowercase();
            lower.starts_with("grok")
                || lower.starts_with("gpt")
                || is_muse_spark_family_prefix(&lower)
        }
        1 => {
            base.starts_with("deepseek-v4-pro") || base.starts_with("deepseek-v4-flash")
        }
        2 => {
            let lower = base.to_lowercase();
            lower.starts_with("minimax") || lower.starts_with("qwen")
        }
        3 => base.len() >= 7 && base[..7].eq_ignore_ascii_case("claude-"),
        _ => false,
    }
}

/// `/^(grok|gpt|muse[-_]?spark)/i` — cabang `muse[-_]?spark` pada teks
/// yang sudah lowercase.
fn is_muse_spark_family_prefix(lower: &str) -> bool {
    let Some(rest) = lower.strip_prefix("muse") else {
        return false;
    };
    let rest = match rest.strip_prefix('-').or_else(|| rest.strip_prefix('_')) {
        Some(r) => r,
        None => rest,
    };
    rest.starts_with("spark")
}

/// `opencodeFamilyFormats(modelId)` — keluarga endpoint untuk model
/// OpenCode di luar registry curated (modelsFetcher / passthrough ids).
/// Beda dengan [`is_muse_spark_model`] cs.: asal hanya strip suffix
/// thinking, TANPA split `/`.
pub fn opencode_family_formats(model_id: Option<&str>) -> Option<OpencodeFamilyFormats> {
    let model_id = model_id?;
    if model_id.is_empty() {
        return None;
    }
    let base = strip_thinking_suffix(model_id);
    OPENCODE_FAMILIES
        .iter()
        .enumerate()
        .find(|(index, _)| family_matches(*index, &base))
        .map(|(_, family)| *family)
}

/// Contoh pemakaian JSON untuk JSDoc (serde_json `json!` macro entry).
#[allow(dead_code)]
fn _json_example() -> JsonValue {
    json!({ "suffix": CODEX_REVIEW_SUFFIX })
}

pub fn module_name() -> &'static str {
    "open-sse/providers/models/helpers.js"
}
