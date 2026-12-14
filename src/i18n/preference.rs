//! Port dari 9router `src/i18n/preference.js` (38 baris).
//!
//! Locale pilihan: localStorage (`9router.locale`) → cookie `locale` →
//! default; simpan lewat POST `/api/locale` lalu localStorage.
//!
//! Perbedaan yang dipaksa port (tidak ada `window`/`document` di runtime
//! Rust): sumber browser dibaca lewat seam struct [`LocalePreferenceInput`]
//! (nilai localStorage dan string cookie yang sudah diambil pemanggil
//! browser). `getPreferredLocale` adalah fungsi murni atas input itu
//! dengan urutan/catch yang sama. `savePreferredLocale` POST ke seam
//! endpoint (default `"/api/locale"`, override `NINEROUTER_BASE_URL`
//! konsisten store lain); penulisan localStorage menjadi nilai kembalian
//! yang harus ditulis pemanggil browser (atau seam file bila
//! diaktifkan) — kegagalan tulis tidak mengubah hasil, persis catch asal.

use serde_json::json;

use crate::i18n_config::{
    is_supported_locale, normalize_locale, DEFAULT_LOCALE, LOCALE_COOKIE,
};

/// `LOCALE_STORAGE_KEY` asal.
pub const LOCALE_STORAGE_KEY: &str = "9router.locale";

/// Input browser untuk resolusi locale (padanan `window`/`document`).
#[derive(Debug, Clone, Default)]
pub struct LocalePreferenceInput {
    /// Nilai `localStorage.getItem("9router.locale")`; `None` mewakili
    /// absen atau storage yang diblokir (catch asal).
    pub stored: Option<String>,
    /// `document.cookie` mentah (di-parse di sini persis asal).
    pub cookie: String,
    /// `typeof window === "undefined"` asal (non-browser) → default.
    pub is_server: bool,
}

/// `getPreferredLocale()` asal (versi murni atas input browser).
pub fn get_preferred_locale(input: &LocalePreferenceInput) -> &'static str {
    if input.is_server {
        return DEFAULT_LOCALE;
    }

    if let Some(stored) = &input.stored {
        if is_supported_locale(Some(stored.as_str())) {
            // stored adalah locale yang didukung; kembalikan statisnya.
            return normalize_locale(Some(stored.as_str()));
        }
    }

    let prefix = format!("{LOCALE_COOKIE}=");
    let cookie_value = input
        .cookie
        .split(';')
        .map(|part| part.trim())
        .find(|part| part.starts_with(&prefix))
        .map(|part| &part[prefix.len()..]);

    match cookie_value {
        Some(value) => {
            // decodeURIComponent di asal; di sini percent-decoding manual
            // untuk subset aman (locale ASCII); kegagalan decoding
            // menghasilkan default persis catch asal.
            match percent_decode(value) {
                Some(decoded) => normalize_locale(Some(&decoded)),
                None => DEFAULT_LOCALE,
            }
        }
        None => DEFAULT_LOCALE,
    }
}

fn percent_decode(value: &str) -> Option<String> {
    let bytes = value.as_bytes();
    let mut out: Vec<u8> = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' {
            if i + 2 >= bytes.len() {
                return None;
            }
            let hex = std::str::from_utf8(&bytes[i + 1..i + 3]).ok()?;
            let byte = u8::from_str_radix(hex, 16).ok()?;
            out.push(byte);
            i += 3;
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    String::from_utf8(out).ok()
}

/// Hasil `savePreferredLocale` sukses: locale terverifikasi + pasangan
/// yang harus ditulis ke localStorage oleh pemanggil browser.
#[derive(Debug, Clone, PartialEq)]
pub struct SavedLocale {
    pub locale: String,
    /// Pasangan `(LOCALE_STORAGE_KEY, locale)` untuk localStorage;
    /// `None` tidak pernah terjadi di port ini karena penulisan storage
    /// adalah urusan pemanggil (catch asal menelan kegagalan tulis).
    pub storage_write: Option<(String, String)>,
}

/// `savePreferredLocale(locale)` asal (POST + localStorage intent).
/// Error asal: `Locale update failed (<status>)` bila response tidak ok;
/// kegagalan jaringan/request melempar error request itu sendiri.
pub async fn save_preferred_locale(locale: &str) -> Result<SavedLocale, String> {
    let url = locale_endpoint();
    let client = reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(30))
        .build()
        .map_err(|e| e.to_string())?;
    let response = client
        .post(&url)
        .header("Content-Type", "application/json")
        .body(json!({"locale": locale}).to_string())
        .send()
        .await
        .map_err(|e| e.to_string())?;
    if !response.status().is_success() {
        return Err(format!(
            "Locale update failed ({})",
            response.status().as_u16()
        ));
    }
    Ok(SavedLocale {
        locale: locale.to_string(),
        storage_write: Some((LOCALE_STORAGE_KEY.to_string(), locale.to_string())),
    })
}

fn locale_endpoint() -> String {
    match std::env::var("NINEROUTER_BASE_URL") {
        Ok(v) if !v.is_empty() => format!("{}/api/locale", v.trim_end_matches('/')),
        _ => "/api/locale".to_string(),
    }
}

pub fn module_name() -> &'static str {
    "src/i18n/preference.js"
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolution_order_matches_js() {
        // server -> default
        let server = LocalePreferenceInput {
            is_server: true,
            stored: Some("vi".to_string()),
            cookie: "locale=de".to_string(),
        };
        assert_eq!(get_preferred_locale(&server), "en");

        // stored yang didukung menang atas cookie
        let stored_first = LocalePreferenceInput {
            stored: Some("vi".to_string()),
            cookie: "locale=de".to_string(),
            ..Default::default()
        };
        assert_eq!(get_preferred_locale(&stored_first), "vi");

        // stored tak didukung -> cookie (dinormalisasi)
        let cookie = LocalePreferenceInput {
            stored: Some("xx".to_string()),
            cookie: "other=1; locale=zh; theme=dark".to_string(),
            ..Default::default()
        };
        assert_eq!(get_preferred_locale(&cookie), "zh-CN");

        // cookie persen-encoded
        let encoded = LocalePreferenceInput {
            cookie: "locale=pt%2DBR".to_string(),
            ..Default::default()
        };
        assert_eq!(get_preferred_locale(&encoded), "pt-BR");

        // tak ada apa pun -> default
        assert_eq!(get_preferred_locale(&LocalePreferenceInput::default()), "en");

        // cookie rusak (percent tak valid) -> default (catch asal)
        let bad = LocalePreferenceInput {
            cookie: "locale=%zz".to_string(),
            ..Default::default()
        };
        assert_eq!(get_preferred_locale(&bad), "en");
    }
}
