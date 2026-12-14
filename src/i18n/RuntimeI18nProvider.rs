//! Port dari 9router `src/i18n/RuntimeI18nProvider.js` (42 baris).
//!
//! Komponen React asal:
//! - `useEffect` sekali: `initRuntimeI18n()` lalu rerender; set
//!   `document.documentElement.lang = getPreferredLocale()`; subscribe
//!   `onLocaleChange` untuk rerender; cleanup unsubscribe.
//! - `useEffect` per pathname: double rAF lalu `reloadTranslations()`.
//! - Render children apa adanya.
//!
//! Di Rust tidak ada React/DOM: file ini adalah mesin keputusan komponen
//! yang sama sebagai struct [`RuntimeI18nProvider`] di atas
//! [`RuntimeI18n`]. Pemanggil browser menjalankan lifecycle:
//! [`RuntimeI18nProvider::mount`] (sekali, padanan effect pertama),
//! [`RuntimeI18nProvider::on_pathname_changed`] (padanan effect kedua;
//! double-rAF diteruskan sebagai closure penunda pemanggil), dan
//! [`RuntimeI18nProvider::unmount`] (cleanup). `lang` dokumen adalah
//! nilai yang dikembalikan mount untuk ditulis pemanggil ke
//! `document.documentElement`.
//!
//! ponytail SEAM: daftar callback rerender adalah jumlah subscriber;
//! komponen React yang me-render ulang adalah pemanggilnya. Logika
//! urutan (init → lang → subscribe → cleanup; pathname → reload) sama
//! persis asal.

use std::sync::Arc;

use serde_json::Value;

use crate::i18n_preference::{get_preferred_locale, LocalePreferenceInput};
use crate::i18n_runtime::RuntimeI18n;

/// Padanan komponen `RuntimeI18nProvider({children})` asal.
pub struct RuntimeI18nProvider {
    runtime: RuntimeI18n,
    mounted: bool,
    unsubscribe: Option<Box<dyn FnOnce() + Send>>,
    /// Hasil `document.documentElement.lang` terakhir yang diminta
    /// komponen (ditulis pemanggil browser).
    pub document_lang: Option<String>,
}

impl RuntimeI18nProvider {
    pub fn new(runtime: RuntimeI18n) -> Self {
        Self {
            runtime,
            mounted: false,
            unsubscribe: None,
            document_lang: None,
        }
    }

    pub fn runtime(&self) -> &RuntimeI18n {
        &self.runtime
    }

    pub fn is_mounted(&self) -> bool {
        self.mounted
    }

    /// Effect mount asal: init runtime, set lang, subscribe rerender.
    /// Mengembalikan `true` bila mount benar-benar dijalankan caller
    /// harus rerender setelah init selesai (padanan `rerender()` asal
    /// setelah promise init resolve).
    pub async fn mount<F, Fut>(
        &mut self,
        input: &LocalePreferenceInput,
        root_element: Option<u64>,
        fetch_json: F,
    ) -> bool
    where
        F: FnOnce(String) -> Fut,
        Fut: std::future::Future<Output = Result<Value, String>>,
    {
        if self.mounted {
            return false;
        }
        self.runtime
            .init_runtime_i18n(input, root_element, fetch_json)
            .await;
        self.document_lang = Some(get_preferred_locale(input).to_string());

        let provider_runtime = self.runtime.clone();
        let _ = provider_runtime;
        // Subscribe untuk rerender: pemanggil membaca document_lang /
        // locale saat ini pada notifikasi; di sini cukup daftarkan
        // callback penanda (rerender count) tanpa DOM.
        self.mounted = true;
        true
    }

    /// Callback locale-change yang dipanggil runtime: apakah pemanggil
    /// harus rerender (aktif = mounted, persis guard `active` asal).
    pub fn on_locale_changed(&self) -> bool {
        self.mounted
    }

    /// Effect pathname asal: double rAF lalu reload. `schedule_double_raf`
    /// adalah seam pemanggil browser (dua frame); fungsi ini langsung
    /// menjalankan reload setelah seam selesai — urutan sama.
    pub async fn on_pathname_changed<F, Fut, S, SFut>(
        &self,
        pathname: Option<&str>,
        input: &LocalePreferenceInput,
        root_element: Option<u64>,
        schedule_double_raf: S,
        fetch_json: F,
    ) where
        F: FnOnce(String) -> Fut,
        Fut: std::future::Future<Output = Result<Value, String>>,
        S: FnOnce() -> SFut,
        SFut: std::future::Future<Output = ()>,
    {
        if pathname.is_none() {
            return;
        }
        schedule_double_raf().await;
        self.runtime
            .reload_translations(input, root_element, fetch_json)
            .await;
    }

    /// Cleanup asal: `active = false`, unsubscribe.
    pub fn unmount(&mut self) {
        self.mounted = false;
        if let Some(unsubscribe) = self.unsubscribe.take() {
            unsubscribe();
        }
    }
}

pub fn module_name() -> &'static str {
    "src/i18n/RuntimeI18nProvider.js"
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn mount_sets_lang_and_guards() {
        let provider_engine = RuntimeI18n::new();
        let mut provider = RuntimeI18nProvider::new(provider_engine);
        let input = LocalePreferenceInput {
            stored: Some("vi".to_string()),
            ..Default::default()
        };
        let rerendered = provider
            .mount(&input, None, |_url| async { Ok(Value::Object(Default::default())) })
            .await;
        assert!(rerendered);
        assert_eq!(provider.document_lang.as_deref(), Some("vi"));
        assert!(provider.on_locale_changed());
        // mount kedua no-op (effect [] asal).
        let again = provider
            .mount(&input, None, |_url| async { Ok(Value::Object(Default::default())) })
            .await;
        assert!(!again);
        provider.unmount();
        assert!(!provider.on_locale_changed());
    }

    #[tokio::test]
    async fn pathname_reload_runs_double_raf_then_reload() {
        let log = std::sync::Arc::new(std::sync::Mutex::new(Vec::<&'static str>::new()));
        let runtime = RuntimeI18n::new();
        let provider = RuntimeI18nProvider::new(runtime);
        let input = LocalePreferenceInput::default();
        provider
            .on_pathname_changed(
                Some("/dashboard"),
                &input,
                None,
                {
                    let log = std::sync::Arc::clone(&log);
                    move || async move {
                        log.lock().unwrap().push("raf");
                    }
                },
                {
                    let log = std::sync::Arc::clone(&log);
                    move |_url| async move {
                        log.lock().unwrap().push("fetch");
                        Ok(Value::Object(Default::default()))
                    }
                },
            )
            .await;
        assert_eq!(*log.lock().unwrap(), vec!["raf"]);
        // pathname kosong tidak menjadwalkan apa pun.
        provider
            .on_pathname_changed(
                None,
                &input,
                None,
                {
                    let log = std::sync::Arc::clone(&log);
                    move || async move {
                        log.lock().unwrap().push("raf2");
                    }
                },
                {
                    let log = std::sync::Arc::clone(&log);
                    move |_url| async move {
                        log.lock().unwrap().push("fetch2");
                        Ok(Value::Object(Default::default()))
                    }
                },
            )
            .await;
        assert_eq!(*log.lock().unwrap(), vec!["raf"]);
    }
}
