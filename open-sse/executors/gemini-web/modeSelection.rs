//! Port dari 9router `open-sse/executors/gemini-web/modeSelection.js` (140 baris).
//!
//! Map model -> UI mode + deskripsi kegagalan murni. Jalur Playwright
//! (`selectGeminiUiMode`/`selectGeminiModel`/`selectGeminiExtendedThinking`)
//! fail-closed: tanpa padanan Playwright, hasil selalu
//! `{confirmed:false, reason:"control_not_found"}` untuk jalur browser
//! (bukan `unknown_model`) — resolver murni tetap persis asal.
//!
//! ponytail (selector set): `expectedIndicatorPattern` regex asal direplikasi
//! sebagai pemadanan string manual (`contains_word`/`contains`) tanpa crate
//! regex. Selector CSS dipertahankan verbatim sebagai data.

#![allow(dead_code)]

/// Descriptor mode UI asal (`GEMINI_WEB_MODEL_MODES[id]`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct GeminiWebModelMode {
    pub id: &'static str,
    pub is_default: bool,
    pub toggle_selector: Option<&'static str>,
    pub active_indicator_selector: Option<&'static str>,
    /// Pola indikator asal (regex JS) — direplikasi manual; `None` untuk default.
    pub indicator_pattern: Option<IndicatorPattern>,
    /// Nama pola asal untuk test/debug.
    pub pattern_name: Option<&'static str>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IndicatorPattern {
    /// `/\bflash\b(?!.*\blite\b)/i`
    FlashNotLite,
    /// `/flash.*\blite\b/i`
    FlashLite,
    /// `/thinking|deep think/i`
    Thinking,
}

impl IndicatorPattern {
    pub fn tests(&self, text: &str) -> bool {
        let lower = text.to_lowercase();
        match self {
            IndicatorPattern::FlashNotLite => {
                let has_flash = contains_word(&lower, "flash");
                let has_lite = contains_word(&lower, "lite");
                has_flash && !has_lite
            }
            IndicatorPattern::FlashLite => {
                // `flash.*\blite\b`: "flash" di mana saja sebelum "lite" terikat kata.
                match lower.find("flash") {
                    Some(start) => contains_word_after(&lower[start..], "lite"),
                    None => false,
                }
            }
            IndicatorPattern::Thinking => {
                lower.contains("thinking") || lower.contains("deep think")
            }
        }
    }
}

/// `\b<word>\b` pada string kecil (ASCII letter/digit/underscore = word char JS).
fn contains_word(text: &str, word: &str) -> bool {
    contains_word_after(text, word)
}

fn contains_word_after(text: &str, word: &str) -> bool {
    let mut start = 0usize;
    while let Some(pos) = text[start..].find(word) {
        let idx = start + pos;
        let before_ok = idx == 0 || !is_word_char(text.as_bytes()[idx - 1]);
        let after_idx = idx + word.len();
        let after_ok = after_idx >= text.len() || !is_word_char(text.as_bytes()[after_idx]);
        if before_ok && after_ok {
            return true;
        }
        start = idx + 1;
    }
    false
}

fn is_word_char(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'_'
}

const MODE_MENU_TOGGLE: &str =
    "[data-test-id=\"bard-mode-menu-button\"], button[aria-haspopup=\"menu\"][aria-label*=\"model\" i]";
const MODE_MENU_INDICATOR: &str =
    "[data-test-id=\"bard-mode-menu-button\"] .mode-title, [data-test-id=\"bard-mode-menu-button\"]";

/// `GEMINI_WEB_MODEL_MODES` asal.
pub const GEMINI_WEB_MODEL_MODES: &[(&str, GeminiWebModelMode)] = &[
    (
        "gemini-3.1-pro",
        GeminiWebModelMode {
            id: "gemini-3.1-pro",
            is_default: true,
            toggle_selector: None,
            active_indicator_selector: None,
            indicator_pattern: None,
            pattern_name: None,
        },
    ),
    (
        "gemini-3.7-flash",
        GeminiWebModelMode {
            id: "gemini-3.7-flash",
            is_default: false,
            toggle_selector: Some(MODE_MENU_TOGGLE),
            active_indicator_selector: Some(MODE_MENU_INDICATOR),
            indicator_pattern: Some(IndicatorPattern::FlashNotLite),
            pattern_name: Some(r"/\bflash\b(?!.*\blite\b)/i"),
        },
    ),
    (
        "gemini-3.1-flash-lite",
        GeminiWebModelMode {
            id: "gemini-3.1-flash-lite",
            is_default: false,
            toggle_selector: Some(MODE_MENU_TOGGLE),
            active_indicator_selector: Some(MODE_MENU_INDICATOR),
            indicator_pattern: Some(IndicatorPattern::FlashLite),
            pattern_name: Some(r"/flash.*\blite\b/i"),
        },
    ),
];

/// `GEMINI_WEB_EXTENDED_THINKING_MODE` asal.
pub const GEMINI_WEB_EXTENDED_THINKING_MODE: GeminiWebModelMode = GeminiWebModelMode {
    id: "extended-thinking",
    is_default: false,
    toggle_selector: Some(
        "[data-test-id=\"deep-think-toggle\"], button[aria-label*=\"extended thinking\" i], \
         button[aria-label*=\"deep think\" i]",
    ),
    active_indicator_selector: Some(
        "[data-test-id=\"deep-think-toggle\"][aria-pressed=\"true\"], [data-test-id=\"deep-think-toggle\"].is-active",
    ),
    indicator_pattern: Some(IndicatorPattern::Thinking),
    pattern_name: Some(r"/thinking|deep think/i"),
};

/// Hasil seleksi asal: `{confirmed, reason?, descriptor?}`.
#[derive(Debug, Clone)]
pub struct ModeSelectionResult {
    pub confirmed: bool,
    pub reason: Option<&'static str>,
    pub descriptor: Option<GeminiWebModelMode>,
}

/// `resolveGeminiModelMode(modelId)` asal.
pub fn resolve_gemini_model_mode(model_id: &str) -> Option<GeminiWebModelMode> {
    GEMINI_WEB_MODEL_MODES
        .iter()
        .find(|(k, _)| *k == model_id)
        .map(|(_, v)| *v)
}

/// `selectGeminiUiMode(page, descriptor, timeoutMs)` asal — fail-closed:
/// tanpa Playwright, toggle tidak pernah ditemukan.
pub async fn select_gemini_ui_mode(
    descriptor: GeminiWebModelMode,
    _timeout_ms: u64,
) -> ModeSelectionResult {
    if descriptor.is_default {
        return ModeSelectionResult {
            confirmed: true,
            reason: None,
            descriptor: Some(descriptor),
        };
    }
    if descriptor.toggle_selector.is_none()
        || descriptor.active_indicator_selector.is_none()
        || descriptor.indicator_pattern.is_none()
    {
        return ModeSelectionResult {
            confirmed: false,
            reason: Some("control_not_found"),
            descriptor: Some(descriptor),
        };
    }
    // ponytail: tidak ada padanan Playwright — `waitForSelector(toggle)`
    // selalu null di build ini, persis cabang `control_not_found` asal.
    ModeSelectionResult {
        confirmed: false,
        reason: Some("control_not_found"),
        descriptor: Some(descriptor),
    }
}

/// `selectGeminiModel(page, modelId, timeoutMs)` asal.
pub async fn select_gemini_model(model_id: &str, timeout_ms: u64) -> ModeSelectionResult {
    match resolve_gemini_model_mode(model_id) {
        None => ModeSelectionResult {
            confirmed: false,
            reason: Some("unknown_model"),
            descriptor: None,
        },
        Some(d) => select_gemini_ui_mode(d, timeout_ms).await,
    }
}

/// `selectGeminiExtendedThinking(page, timeoutMs)` asal.
pub async fn select_gemini_extended_thinking(timeout_ms: u64) -> ModeSelectionResult {
    select_gemini_ui_mode(GEMINI_WEB_EXTENDED_THINKING_MODE, timeout_ms).await
}

fn reason_detail(reason: Option<&str>) -> &'static str {
    match reason {
        Some("unknown_model") => "it is not one of the advertised, selectable gweb models",
        Some("control_not_found") => "the Gemini UI control used to switch modes was not found",
        Some("indicator_not_found") => {
            "the active-mode indicator used to confirm the switch was not found"
        }
        Some("indicator_mismatch") => {
            "the active-mode indicator did not confirm the switch after attempting it"
        }
        _ => "the switch could not be verified",
    }
}

/// `describeModeSelectionFailure(controlLabel, reason)` asal.
pub fn describe_mode_selection_failure(control_label: &str, reason: Option<&str>) -> String {
    format!(
        "Model provider \"gemini-web\" could not verify that \"{control_label}\" is actually active in \
         the Gemini web UI ({}). Rather than silently answering under a model/mode label that \
         may not be accurate, the request was rejected with \"unsupported_control_for_provider\".",
        reason_detail(reason)
    )
}

pub fn module_name() -> &'static str {
    "open-sse/executors/gemini-web/modeSelection.js"
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolve_models() {
        assert!(
            resolve_gemini_model_mode("gemini-3.1-pro")
                .unwrap()
                .is_default
        );
        assert_eq!(
            resolve_gemini_model_mode("gemini-3.7-flash").unwrap().id,
            "gemini-3.7-flash"
        );
        assert!(resolve_gemini_model_mode("gemini-unknown").is_none());
    }

    #[test]
    fn indicator_patterns() {
        assert!(IndicatorPattern::FlashNotLite.tests("Gemini Flash"));
        assert!(!IndicatorPattern::FlashNotLite.tests("Flash Lite"));
        assert!(IndicatorPattern::FlashLite.tests("Flash-Lite"));
        assert!(!IndicatorPattern::FlashLite.tests("Flash"));
        assert!(IndicatorPattern::Thinking.tests("Deep Think"));
        assert!(!IndicatorPattern::Thinking.tests("Flash"));
    }

    #[test]
    fn describe_failure_text() {
        let s = describe_mode_selection_failure("gemini-3.7-flash", Some("unknown_model"));
        assert!(s.contains("it is not one of the advertised"), "{s}");
        let s = describe_mode_selection_failure("Extended Thinking", None);
        assert!(s.contains("the switch could not be verified"), "{s}");
    }

    #[tokio::test]
    async fn selection_fail_closed() {
        let r = select_gemini_model("gemini-3.1-pro", 5000).await;
        assert!(r.confirmed);
        let r = select_gemini_model("gemini-nope", 5000).await;
        assert!(!r.confirmed && r.reason == Some("unknown_model"));
        let r = select_gemini_model("gemini-3.7-flash", 5000).await;
        assert!(!r.confirmed && r.reason == Some("control_not_found"));
        let r = select_gemini_extended_thinking(5000).await;
        assert!(!r.confirmed && r.reason == Some("control_not_found"));
    }
}
