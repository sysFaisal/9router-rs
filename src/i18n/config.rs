//! Port dari 9router `src/i18n/config.js` (190 baris).
//!
//! Daftar locale, nama lokal native, `normalizeLocale`, dan
//! `isSupportedLocale` — dipertahankan persis termasuk urutan array dan
//! cabang-cabang eksplisit `normalizeLocale` asal.

/// `LOCALES` asal (urutan persis).
pub const LOCALES: &[&str] = &[
    "en", "vi", "zh-CN", "zh-TW", "ja", "pt-BR", "pt-PT", "ko", "es", "de", "fr", "he", "ar",
    "ru", "pl", "cs", "nl", "tr", "uk", "tl", "id", "km", "th", "hi", "bn", "ur", "ro", "sv",
    "it", "el", "hu", "fi", "da", "no", "fa",
];

/// `DEFAULT_LOCALE` asal.
pub const DEFAULT_LOCALE: &str = "en";

/// `LOCALE_COOKIE` asal.
pub const LOCALE_COOKIE: &str = "locale";

/// `LOCALE_NAMES` asal: nama native per locale.
pub fn locale_name(locale: &str) -> Option<&'static str> {
    Some(match locale {
        "en" => "English",
        "vi" => "Tiếng Việt",
        "zh-CN" => "简体中文",
        "zh-TW" => "繁體中文",
        "ja" => "日本語",
        "pt-BR" => "Português (Brasil)",
        "pt-PT" => "Português (Portugal)",
        "ko" => "한국어",
        "es" => "Español",
        "de" => "Deutsch",
        "fr" => "Français",
        "he" => "עברית",
        "ar" => "العربية",
        "ru" => "Русский",
        "pl" => "Polski",
        "cs" => "Čeština",
        "nl" => "Nederlands",
        "tr" => "Türkçe",
        "uk" => "Українська",
        "tl" => "Tagalog",
        "id" => "Indonesia",
        "th" => "ไทย",
        "km" => "ខ្មែរ",
        "hi" => "हिन्दी",
        "bn" => "বাংলা",
        "ur" => "اردو",
        "ro" => "Română",
        "sv" => "Svenska",
        "it" => "Italiano",
        "el" => "Ελληνικά",
        "hu" => "Magyar",
        "fi" => "Suomi",
        "da" => "Dansk",
        "no" => "Norsk",
        "fa" => "فارسی",
        _ => return None,
    })
}

/// `normalizeLocale(locale)` asal: cabang eksplisit per locale yang
/// dikenal; `"zh"` dipetakan ke `"zh-CN"`; selain itu default `"en"`.
/// Input `None` mewakili nilai undefined JS, yang jatuh ke default.
pub fn normalize_locale(locale: Option<&str>) -> &'static str {
    match locale {
        Some("zh") | Some("zh-CN") => "zh-CN",
        Some("en") => "en",
        Some("vi") => "vi",
        Some("zh-TW") => "zh-TW",
        Some("ja") => "ja",
        Some("pt-BR") => "pt-BR",
        Some("pt-PT") => "pt-PT",
        Some("ko") => "ko",
        Some("es") => "es",
        Some("de") => "de",
        Some("fr") => "fr",
        Some("he") => "he",
        Some("ar") => "ar",
        Some("ru") => "ru",
        Some("pl") => "pl",
        Some("cs") => "cs",
        Some("nl") => "nl",
        Some("tr") => "tr",
        Some("uk") => "uk",
        Some("tl") => "tl",
        Some("id") => "id",
        Some("th") => "th",
        Some("km") => "km",
        Some("hi") => "hi",
        Some("bn") => "bn",
        Some("ur") => "ur",
        Some("ro") => "ro",
        Some("sv") => "sv",
        Some("it") => "it",
        Some("el") => "el",
        Some("hu") => "hu",
        Some("fi") => "fi",
        Some("da") => "da",
        Some("no") => "no",
        Some("fa") => "fa",
        _ => DEFAULT_LOCALE,
    }
}

/// `isSupportedLocale(locale)` asal: `LOCALES.includes(locale)`.
pub fn is_supported_locale(locale: Option<&str>) -> bool {
    match locale {
        Some(locale) => LOCALES.contains(&locale),
        None => false,
    }
}

pub fn module_name() -> &'static str {
    "src/i18n/config.js"
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn locales_and_names_match_js() {
        assert_eq!(LOCALES.len(), 35);
        assert_eq!(LOCALES[0], "en");
        assert_eq!(LOCALES[34], "fa");
        assert_eq!(locale_name("vi"), Some("Tiếng Việt"));
        assert_eq!(locale_name("zh-CN"), Some("简体中文"));
        assert_eq!(locale_name("xx"), None);
        // Semua locale punya nama native.
        for locale in LOCALES {
            assert!(locale_name(locale).is_some(), "missing name for {locale}");
        }
    }

    #[test]
    fn normalize_matches_js_branches() {
        assert_eq!(normalize_locale(Some("zh")), "zh-CN");
        assert_eq!(normalize_locale(Some("zh-CN")), "zh-CN");
        assert_eq!(normalize_locale(Some("pt-BR")), "pt-BR");
        assert_eq!(normalize_locale(Some("en")), "en");
        assert_eq!(normalize_locale(Some("xx-YY")), "en");
        assert_eq!(normalize_locale(None), "en");
        assert!(is_supported_locale(Some("fa")));
        assert!(!is_supported_locale(Some("zh")));
        assert!(!is_supported_locale(None));
    }
}
