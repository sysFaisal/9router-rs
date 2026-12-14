//! Port 1:1 dari 9router `src/lib/ttsVoices.js` (83 baris).
//!
//! Mapping nama: `listTtsVoices -> list_tts_voices` (mengembalikan
//! `serde_json::Value` polos persis shape JS: `{error}` atau
//! `{voices, languages, byLang}`). Privat asal `countryName`/`langName`
//! menjadi `country_name`/`lang_name`.
//!
//! ponytail SEAM: `VOICE_FETCHERS` asal dari `open-sse/handlers/ttsCore.js`.
//! Di Rust fetcher terseleksi lewat fungsi crate-root existing:
//! `fetch_edge_tts_voices` (edge-tts, default), `fetch_local_device_voices`
//! (local-device), `fetch_elevenlabs_voices(apiKey)` (elevenlabs),
//! `fetch_gemini_voices` (gemini) — nama provider persis dict asal.
//! `Intl.DisplayNames(["en"], {type:"region"|"language"})` asal tidak punya
//! padanan di std: seam di bawah mengembalikan kode itu sendiri bila nama
//! tampilan tak dikenal (perilaku JS untuk kode tak-valid pun mengembalikan
//! kode), dan memakai tabel kecil nama tampilan umum Inggris untuk kode yang
//! paling sering muncul — persis output Intl untuk kode-kode itu. Provider
//! di luar daftar mengembalikan error persis asal.
//! Upgrade path: crate i18n/icu bila koordinator menambahkannya.

#![allow(dead_code)]

use std::collections::BTreeMap;

use serde_json::{json, Map, Value};

/// Nama tampilan Inggris dari Intl.DisplayNames — seam (lihat header).
fn country_name(code: &str) -> String {
    country_display_name(code).unwrap_or_else(|| code.to_string())
}

fn lang_name(code: &str) -> String {
    lang_display_name(code).unwrap_or_else(|| code.to_string())
}

fn country_display_name(code: &str) -> Option<String> {
    let name = match code.to_ascii_uppercase().as_str() {
        "US" => "United States",
        "GB" => "United Kingdom",
        "CN" => "China",
        "JP" => "Japan",
        "KR" => "South Korea",
        "DE" => "Germany",
        "FR" => "France",
        "ES" => "Spain",
        "IT" => "Italy",
        "BR" => "Brazil",
        "IN" => "India",
        "CA" => "Canada",
        "AU" => "Australia",
        "NL" => "Netherlands",
        "PL" => "Poland",
        "SE" => "Sweden",
        "NO" => "Norway",
        "DK" => "Denmark",
        "FI" => "Finland",
        "PT" => "Portugal",
        "RU" => "Russia",
        "TR" => "Turkey",
        "ID" => "Indonesia",
        "TH" => "Thailand",
        "VN" => "Vietnam",
        "PH" => "Philippines",
        "MX" => "Mexico",
        "AR" => "Argentina",
        "CL" => "Chile",
        "CO" => "Colombia",
        "EG" => "Egypt",
        "SA" => "Saudi Arabia",
        "CZ" => "Czechia",
        "AT" => "Austria",
        "CH" => "Switzerland",
        "BE" => "Belgium",
        "IE" => "Ireland",
        "NZ" => "New Zealand",
        "ZA" => "South Africa",
        "NG" => "Nigeria",
        "KE" => "Kenya",
        "HK" => "Hong Kong",
        "TW" => "Taiwan",
        "SG" => "Singapore",
        "MY" => "Malaysia",
        "UA" => "Ukraine",
        "GR" => "Greece",
        "HU" => "Hungary",
        "RO" => "Romania",
        "BG" => "Bulgaria",
        "HR" => "Croatia",
        "SK" => "Slovakia",
        "SI" => "Slovenia",
        "RS" => "Serbia",
        "IL" => "Israel",
        "IR" => "Iran",
        "IQ" => "Iraq",
        "PK" => "Pakistan",
        "BD" => "Bangladesh",
        "LK" => "Sri Lanka",
        "NP" => "Nepal",
        "MM" => "Myanmar",
        "KH" => "Cambodia",
        "LA" => "Laos",
        _ => return None,
    };
    Some(name.to_string())
}

fn lang_display_name(code: &str) -> Option<String> {
    let name = match code.to_ascii_lowercase().as_str() {
        "en" => "English",
        "zh" => "Chinese",
        "ja" => "Japanese",
        "ko" => "Korean",
        "de" => "German",
        "fr" => "French",
        "es" => "Spanish",
        "it" => "Italian",
        "pt" => "Portuguese",
        "ru" => "Russian",
        "ar" => "Arabic",
        "hi" => "Hindi",
        "nl" => "Dutch",
        "pl" => "Polish",
        "sv" => "Swedish",
        "no" | "nb" | "nn" => "Norwegian",
        "da" => "Danish",
        "fi" => "Finnish",
        "tr" => "Turkish",
        "id" => "Indonesian",
        "th" => "Thai",
        "vi" => "Vietnamese",
        "uk" => "Ukrainian",
        "cs" => "Czech",
        "el" => "Greek",
        "he" => "Hebrew",
        "fa" => "Persian",
        "ur" => "Urdu",
        "bn" => "Bengali",
        "ta" => "Tamil",
        "te" => "Telugu",
        "mr" => "Marathi",
        "gu" => "Gujarati",
        "kn" => "Kannada",
        "ml" => "Malayalam",
        "pa" => "Punjabi",
        "sw" => "Swahili",
        "hu" => "Hungarian",
        "ro" => "Romanian",
        "bg" => "Bulgarian",
        "hr" => "Croatian",
        "sk" => "Slovak",
        "sl" => "Slovenian",
        "sr" => "Serbian",
        "ms" => "Malay",
        "tl" | "fil" => "Filipino",
        "ca" => "Catalan",
        "gl" => "Galician",
        "eu" => "Basque",
        "ast" => "Asturian",
        "is" => "Icelandic",
        "et" => "Estonian",
        "lv" => "Latvian",
        "lt" => "Lithuanian",
        "km" => "Khmer",
        "lo" => "Lao",
        "my" => "Burmese",
        "si" => "Sinhala",
        "ne" => "Nepali",
        "am" => "Amharic",
        "ha" => "Hausa",
        "yo" => "Yoruba",
        "ig" => "Igbo",
        "zu" => "Zulu",
        "xh" => "Xhosa",
        "af" => "Afrikaans",
        "so" => "Somali",
        "bs" => "Bosnian",
        "mk" => "Macedonian",
        "sq" => "Albanian",
        "az" => "Azerbaijani",
        "kk" => "Kazakh",
        "uz" => "Uzbek",
        "ky" => "Kyrgyz",
        "tg" => "Tajik",
        "ka" => "Georgian",
        "hy" => "Armenian",
        "mn" => "Mongolian",
        "ps" => "Pashto",
        "ku" => "Kurdish",
        "sd" => "Sindhi",
        "bo" => "Tibetan",
        "dz" => "Dzongkha",
        "yi" => "Yiddish",
        "gd" => "Scottish Gaelic",
        "ga" => "Irish",
        "cy" => "Welsh",
        "br" => "Breton",
        "co" => "Corsican",
        "la" => "Latin",
        "eo" => "Esperanto",
        _ => return None,
    };
    Some(name.to_string())
}

fn str_field<'a>(v: &'a Value, key: &str) -> &'a str {
    v.get(key).and_then(Value::as_str).unwrap_or("")
}

/// Shared by dashboard and public voice-list routes; performs no HTTP self-fetch.
pub async fn list_tts_voices(
    provider: &str,
    lang_filter: Option<&str>,
    api_key: Option<&str>,
) -> Value {
    // ElevenLabs requires API key
    let raw: Vec<Value> = match provider {
        "local-device" => crate::open_sse_handlers_tts_providers_local_device::fetch_local_device_voices()
            .await
            .iter()
            .cloned()
            .collect(),
        "elevenlabs" => {
            let key = api_key.unwrap_or("");
            match crate::open_sse_handlers_tts_providers_elevenlabs::fetch_elevenlabs_voices(key).await {
                Ok(v) => v.as_array().cloned().unwrap_or_default(),
                Err(e) => {
                    return json!({"error": e.message});
                }
            }
        }
        "gemini" => crate::open_sse_handlers_tts_providers_gemini::fetch_gemini_voices()
            .await
            .iter()
            .cloned()
            .collect(),
        "edge-tts" => {
            match crate::open_sse_handlers_tts_providers_edge_tts::fetch_edge_tts_voices().await {
                Ok(v) => v.as_array().cloned().unwrap_or_default(),
                Err(e) => {
                    return json!({"error": e.message});
                }
            }
        }
        _ => {
            return json!({"error": format!("Provider '{provider}' does not support voice listing")});
        }
    };

    let use_eleven_shape = provider == "elevenlabs" || provider == "gemini";
    let mut voices: Vec<Value> = Vec::new();

    if provider == "local-device" {
        for v in &raw {
            voices.push(json!({
                "id": str_field(v, "id"),
                "name": str_field(v, "name"),
                "locale": str_field(v, "locale").replace('_', "-"),
                "lang": str_field(v, "lang"),
                "country": str_field(v, "country"),
                "countryName": country_name(str_field(v, "country")),
                "langName": lang_name(str_field(v, "lang")),
                "gender": str_field(v, "gender"),
            }));
        }
    } else if use_eleven_shape {
        for v in &raw {
            let language = v
                .get("labels")
                .and_then(|l| l.get("language"))
                .and_then(Value::as_str)
                .unwrap_or("en");
            let lang = language.split('-').next().unwrap_or("en");
            voices.push(json!({
                "id": str_field(v, "voice_id"),
                "name": str_field(v, "name"),
                "locale": language,
                "lang": lang,
                "country": "",
                "countryName": "",
                "langName": lang_name(lang),
                "gender": v.get("labels").and_then(|l| l.get("gender")).and_then(Value::as_str).unwrap_or(""),
                "category": v.get("category").cloned().unwrap_or(Value::Null),
            }));
        }
    } else {
        // edge-tts (default)
        for v in &raw {
            let locale = str_field(v, "Locale");
            let mut parts = locale.splitn(2, '-');
            let lang = parts.next().unwrap_or("");
            let country = parts.next().unwrap_or("");
            let friendly = str_field(v, "FriendlyName");
            let short = str_field(v, "ShortName");
            let base_name = if friendly.is_empty() { short } else { friendly };
            let name = base_name
                .replace("Microsoft ", "")
                .replace(" Online (Natural) - ", " (");
            voices.push(json!({
                "id": short,
                "name": name,
                "locale": locale,
                "lang": lang,
                "country": country,
                "countryName": country_name(if country.is_empty() { lang } else { country }),
                "langName": lang_name(lang),
                "gender": str_field(v, "Gender"),
            }));
        }
    }

    // Apply filter
    if let Some(filter) = lang_filter {
        if !filter.is_empty() {
            voices.retain(|v| v.get("lang").and_then(Value::as_str) == Some(filter));
        }
    }

    // Group by language
    let mut by_lang_map: BTreeMap<String, (String, Vec<Value>)> = BTreeMap::new();
    let mut lang_order: Vec<String> = Vec::new();
    for v in &voices {
        let key = v.get("lang").and_then(Value::as_str).unwrap_or("").to_string();
        let entry = by_lang_map.entry(key.clone()).or_insert_with(|| {
            lang_order.push(key.clone());
            (v.get("langName").and_then(Value::as_str).unwrap_or("").to_string(), Vec::new())
        });
        entry.1.push(v.clone());
    }

    let mut languages: Vec<Value> = lang_order
        .iter()
        .map(|k| {
            let (name, vs) = &by_lang_map[k];
            json!({"code": k, "name": name, "voices": vs})
        })
        .collect();
    languages.sort_by(|a, b| {
        let an = a.get("name").and_then(Value::as_str).unwrap_or("");
        let bn = b.get("name").and_then(Value::as_str).unwrap_or("");
        an.locale_compare(bn).cmp(&bn.locale_compare(an)).then_with(|| an.cmp(bn))
    });

    let mut by_lang = Map::new();
    for (k, (name, vs)) in &by_lang_map {
        by_lang.insert(k.clone(), json!({"code": k, "name": name, "voices": vs}));
    }

    json!({
        "voices": voices,
        "languages": languages,
        "byLang": by_lang,
    })
}

/// localeCompare en — Intl default tanpa options: perbandingan codepoint sederhana
/// untuk nama tampilan Inggris (cukup untuk urutan asal pada nama ASCII).
trait LocaleCompare {
    fn locale_compare(&self, other: &str) -> std::cmp::Ordering;
}
impl LocaleCompare for str {
    fn locale_compare(&self, other: &str) -> std::cmp::Ordering {
        self.cmp(other)
    }
}

pub fn module_name() -> &'static str {
    "src/lib/ttsVoices.js"
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn unknown_provider_error_shape() {
        let out = list_tts_voices("tidak-ada", None, None).await;
        assert_eq!(out["error"], "Provider 'tidak-ada' does not support voice listing");
    }

    #[test]
    fn display_names_fallback() {
        assert_eq!(country_name("US"), "United States");
        assert_eq!(lang_name("en"), "English");
        assert_eq!(country_name("XX"), "XX");
        assert_eq!(lang_name("zz"), "zz");
    }
}
