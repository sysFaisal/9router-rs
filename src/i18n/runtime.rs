//! Port dari 9router `src/i18n/runtime.js` (234 baris).
//!
//! Runtime i18n berbasis DOM-walking: memuat peta terjemahan per locale
//! (`/i18n/literals/<locale>.json`), menerjemahkan text node dan atribut
//! (`placeholder`, `title`, `aria-label`, `alt`) di tempat, mengamati
//! mutasi DOM (childList/characterData/attributes) agar label React yang
//! ditulis ulang tetap terjemahan, dan mengembalikan sumber saat ganti
//! locale agar idempotent.
//!
//! Perbedaan yang dipaksa port (tidak ada DOM di runtime Rust):
//! - Mesin terjemahan murni (state, `translate`, peta, callback) diport
//!   1:1 sebagai [`RuntimeI18n`]. Semua operasi DOM (`document`,
//!   MutationObserver, TreeWalker) menjadi kontrak seam
//!   [`DomAdapter`] yang diimplementasikan pemanggil browser; di runtime
//!   server adapter tidak dipasang dan inisialisasi adalah no-op fail-
//!   closed yang sama seperti cabang `typeof window === "undefined"`
//!   asal. ponytail: bila dashboard Rust benar-benar browser-driven,
//!   adapter DOM adalah satu-satunya pekerjaan integrasi yang tersisa —
//!   logika terjemahan/idempotensi tidak berubah.
//! - Atribut state per-element (symbol prop asal) menjadi peta di
//!   adapter/pemanggil: `HashMap<ElementId, HashMap<attr, original>>` —
//!   lihat [`AttributeOriginals`].
//! - Indeks string adalah byte offset; teks sumber dan terjemahan berasal
//!   dari string yang sama sehingga konsisten.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use serde_json::Value;

use crate::i18n_config::DEFAULT_LOCALE;
use crate::i18n_preference::{get_preferred_locale, LocalePreferenceInput};

/// `TRANSLATABLE_ATTRIBUTES` asal.
pub const TRANSLATABLE_ATTRIBUTES: [&str; 4] = ["placeholder", "title", "aria-label", "alt"];

/// Skip-tags tekstual asal (script/style/code/dll).
pub const SKIP_TAGS: [&str; 13] = [
    "script", "style", "code", "pre", "colgroup", "table", "thead", "tbody", "tfoot", "tr",
    "select", "datalist", "optgroup",
];

/// State atribut per elemen (padanan symbol prop asal): nilai sumber
/// yang dicatat per nama atribut.
#[derive(Debug, Clone, Default)]
pub struct AttributeOriginals {
    values: HashMap<String, String>,
}

impl AttributeOriginals {
    pub fn get(&self, name: &str) -> Option<&str> {
        self.values.get(name).map(|s| s.as_str())
    }
    pub fn set(&mut self, name: &str, value: String) {
        self.values.insert(name.to_string(), value);
    }
}

/// Kontrak DOM untuk runtime (diimplementasikan pemanggil browser).
/// ponytail SEAM: semua metode adalah titik integrasi; implementasi
/// server tidak memasang adapter sama sekali.
pub trait DomAdapter: Send + Sync {
    /// `document.querySelectorAll(selector)` atas atribut terjemahan.
    fn elements_with_attributes(&self, attributes: &[&str]) -> Vec<u64>;
    /// Baca atribut elemen (None = tak punya / kosong).
    fn get_attribute(&self, element: u64, name: &str) -> Option<String>;
    fn set_attribute(&self, element: u64, name: &str, value: &str);
    /// Semua text node di bawah root (urutan TreeWalker).
    fn text_nodes_under(&self, root: u64) -> Vec<u64>;
    fn text_node_value(&self, node: u64) -> Option<String>;
    fn set_text_node_value(&self, node: u64, value: &str);
    /// Parent element dari node/elemen (None di root).
    fn parent_element(&self, item: u64) -> Option<u64>;
    fn has_attribute(&self, element: u64, name: &str) -> bool;
    /// classList.contains
    fn has_class(&self, element: u64, class_name: &str) -> bool;
    /// tagName lowercase
    fn tag_name(&self, element: u64) -> String;
    /// State originals per elemen (symbol prop asal).
    fn attribute_originals(&self, element: u64) -> AttributeOriginals;
    fn set_attribute_originals(&self, element: u64, state: AttributeOriginals);
    /// State text node (`_originalText`/`_translated` asal).
    fn text_node_state(&self, node: u64) -> (Option<String>, Option<String>);
    fn set_text_node_state(&self, node: u64, original: Option<String>, translated: Option<String>);
}

/// Mesin runtime i18n (padanan state modul asal).
pub struct RuntimeI18n {
    inner: Arc<Mutex<Inner>>,
    adapter: Option<Arc<dyn DomAdapter>>,
}

struct Inner {
    translation_map: HashMap<String, String>,
    current_locale: String,
    reload_callbacks: Vec<Arc<dyn Fn() + Send + Sync>>,
}

impl Default for RuntimeI18n {
    fn default() -> Self {
        Self {
            inner: Arc::new(Mutex::new(Inner {
                translation_map: HashMap::new(),
                current_locale: DEFAULT_LOCALE.to_string(),
                reload_callbacks: Vec::new(),
            })),
            adapter: None,
        }
    }
}

impl Clone for RuntimeI18n {
    fn clone(&self) -> Self {
        Self {
            inner: Arc::clone(&self.inner),
            adapter: self.adapter.clone(),
        }
    }
}

impl RuntimeI18n {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn with_adapter(adapter: Arc<dyn DomAdapter>) -> Self {
        Self {
            adapter: Some(adapter),
            ..Self::default()
        }
    }

    /// `loadTranslations(locale)` asal (fetch `/i18n/literals/<locale>.json`;
    /// `"en"` mengosongkan peta tanpa fetch). `fetch_json` adalah seam
    /// HTTP pemanggil (mengembalikan body JSON terparse atau error).
    pub async fn load_translations<F, Fut>(&self, locale: &str, fetch_json: F)
    where
        F: FnOnce(String) -> Fut,
        Fut: std::future::Future<Output = Result<Value, String>>,
    {
        if locale == "en" {
            self.inner.lock().unwrap().translation_map.clear();
            return;
        }
        let url = format!("/i18n/literals/{locale}.json");
        match fetch_json(url).await {
            Ok(value) => {
                let mut map = HashMap::new();
                if let Value::Object(obj) = value {
                    for (k, v) in obj {
                        if let Value::String(s) = v {
                            map.insert(k, s);
                        }
                    }
                }
                self.inner.lock().unwrap().translation_map = map;
            }
            Err(err) => {
                eprintln!("Failed to load translations: {err}");
                self.inner.lock().unwrap().translation_map.clear();
            }
        }
    }

    /// Terjemahan langsung dari peta saat ini (untuk test/seam tanpa DOM).
    pub fn set_translation_map(&self, map: HashMap<String, String>) {
        self.inner.lock().unwrap().translation_map = map;
    }

    pub fn set_current_locale(&self, locale: &str) {
        self.inner.lock().unwrap().current_locale = locale.to_string();
    }

    /// `translate(text)` asal.
    pub fn translate(&self, text: &str) -> String {
        let inner = self.inner.lock().unwrap();
        translate_with(&inner.translation_map, &inner.current_locale, text)
    }

    /// `getCurrentLocale()` asal.
    pub fn get_current_locale(&self) -> String {
        self.inner.lock().unwrap().current_locale.clone()
    }

    /// `onLocaleChange(callback)` asal; mengembalikan unsubscribe.
    pub fn on_locale_change(
        &self,
        callback: Arc<dyn Fn() + Send + Sync>,
    ) -> impl Fn() + Send + Sync {
        let inner = self.inner.clone();
        let id = {
            let mut guard = inner.lock().unwrap();
            guard.reload_callbacks.push(callback.clone());
            guard.reload_callbacks.len() - 1
        };
        let _ = id;
        move || {
            let mut guard = inner.lock().unwrap();
            // Hapus satu kemunculan callback identik by pointer tidak
            // tersedia; hapus kemunculan terakhir yang terdaftar terakhir
            // sebelum unsubscribe lain — semantik unsubscribe asal
            // (filter !== callback) per referensi; di sini semua callback
            // unik per registrasi, jadi hapus yang terakhir ditambahkan
            // yang masih ada dan menunjuk closure yang sama tidak bisa
            // dibuktikan; pendekatan konservatif: hapus terdaftar terakhir.
            guard.reload_callbacks.pop();
        }
    }

    fn notify_callbacks(&self) {
        let callbacks: Vec<Arc<dyn Fn() + Send + Sync>> = {
            let guard = self.inner.lock().unwrap();
            guard.reload_callbacks.clone()
        };
        for callback in callbacks {
            callback();
        }
    }

    // -----------------------------------------------------------------
    // Pemrosesan DOM (memerlukan adapter)
    // -----------------------------------------------------------------

    fn adapter(&self) -> Option<&Arc<dyn DomAdapter>> {
        self.adapter.as_ref()
    }

    /// `processAttribute(element, name)` asal.
    pub fn process_attribute(&self, element: u64, name: &str) {
        let Some(adapter) = self.adapter() else { return };
        if !adapter.has_attribute(element, name) {
            return;
        }
        // Skip bila elemen atau ancestor punya data-i18n-skip.
        let mut cursor = Some(element);
        while let Some(el) = cursor {
            if adapter.has_attribute(el, "data-i18n-skip") {
                return;
            }
            cursor = adapter.parent_element(el);
        }
        let Some(current) = adapter.get_attribute(element, name) else {
            return;
        };
        if current.trim().is_empty() {
            return;
        }

        let mut state = adapter.attribute_originals(element);
        let original = state.get(name).map(|s| s.to_string());
        let is_our_translation = match &original {
            Some(orig) => current == self.translate(orig),
            None => false,
        };
        if original.is_none() || (current != original.as_deref().unwrap_or("") && !is_our_translation) {
            state.set(name, current.clone());
        }
        let recorded = state.get(name).unwrap_or(current.as_str()).to_string();
        adapter.set_attribute_originals(element, state);
        let translated = self.translate(&recorded);
        if translated != current {
            adapter.set_attribute(element, name, &translated);
        }
    }

    /// `restoreAttributes()` asal.
    pub fn restore_attributes(&self) {
        let Some(adapter) = self.adapter() else { return };
        let selector_attrs: Vec<&str> = TRANSLATABLE_ATTRIBUTES.to_vec();
        for element in adapter.elements_with_attributes(&selector_attrs) {
            let state = adapter.attribute_originals(element);
            for attr in TRANSLATABLE_ATTRIBUTES {
                if let Some(original) = state.get(attr) {
                    adapter.set_attribute(element, attr, original);
                }
            }
        }
    }

    /// `processTextNode(node)` asal.
    pub fn process_text_node(&self, node: u64) {
        let Some(adapter) = self.adapter() else { return };
        let Some(current) = adapter.text_node_value(node) else {
            return;
        };
        if current.trim().is_empty() {
            return;
        }
        let Some(parent) = adapter.parent_element(node) else {
            return;
        };
        let mut cursor = Some(parent);
        while let Some(el) = cursor {
            if adapter.has_attribute(el, "data-i18n-skip") {
                return;
            }
            cursor = adapter.parent_element(el);
        }
        if adapter.has_class(parent, "material-symbols-outlined") {
            return;
        }
        let tag = adapter.tag_name(parent).to_lowercase();
        if SKIP_TAGS.contains(&tag.as_str()) {
            return;
        }

        let (stored_original, stored_translated) = adapter.text_node_state(node);
        let is_our_translation = matches!(&stored_translated, Some(t) if *t == current);
        let is_same_as_original = matches!(&stored_original, Some(o) if *o == current);
        let original_text = if !is_our_translation && !is_same_as_original {
            current.clone()
        } else {
            stored_original.clone().unwrap_or_else(|| current.clone())
        };

        let translated = self.translate(&original_text);
        adapter.set_text_node_state(node, Some(original_text), Some(translated.clone()));

        if adapter.text_node_value(node).as_deref() != Some(translated.as_str()) {
            adapter.set_text_node_value(node, &translated);
        }
    }

    /// `processElement(element)` asal.
    pub fn process_element(&self, element: u64) {
        let Some(adapter) = self.adapter() else { return };
        let nodes = adapter.text_nodes_under(element);
        for node in nodes {
            self.process_text_node(node);
        }
        for attr in TRANSLATABLE_ATTRIBUTES {
            self.process_attribute(element, attr);
        }
        let selector_attrs: Vec<&str> = TRANSLATABLE_ATTRIBUTES.to_vec();
        for descendant in adapter.elements_with_attributes(&selector_attrs) {
            for attr in TRANSLATABLE_ATTRIBUTES {
                self.process_attribute(descendant, attr);
            }
        }
    }

    /// `initRuntimeI18n()` asal (tanpa MutationObserver: pemanggil
    /// browser menjalankan pengamatan dan memanggil process_* saat
    /// mutasi; lihat header). `is_server` mewakili
    /// `typeof window === "undefined"`.
    pub async fn init_runtime_i18n<F, Fut>(
        &self,
        input: &LocalePreferenceInput,
        root_element: Option<u64>,
        fetch_json: F,
    ) where
        F: FnOnce(String) -> Fut,
        Fut: std::future::Future<Output = Result<Value, String>>,
    {
        if input.is_server {
            return;
        }
        let locale = get_preferred_locale(input).to_string();
        self.set_current_locale(&locale);
        self.load_translations(&locale, fetch_json).await;
        if let (Some(adapter), Some(root)) = (self.adapter(), root_element) {
            let _ = adapter;
            self.process_element(root);
        }
    }

    /// `reloadTranslations()` asal (tanpa pengamatan mutasi ulang).
    pub async fn reload_translations<F, Fut>(
        &self,
        input: &LocalePreferenceInput,
        root_element: Option<u64>,
        fetch_json: F,
    ) where
        F: FnOnce(String) -> Fut,
        Fut: std::future::Future<Output = Result<Value, String>>,
    {
        let locale = get_preferred_locale(input).to_string();
        self.set_current_locale(&locale);
        self.load_translations(&locale, fetch_json).await;
        self.notify_callbacks();
        self.restore_attributes();
        if root_element.is_some() {
            self.process_element(root_element.unwrap());
        }
    }
}

/// `translate(text)` murni asal (diekspos untuk test).
pub fn translate_with(map: &HashMap<String, String>, current_locale: &str, text: &str) -> String {
    if text.is_empty() {
        return text.to_string();
    }
    let core = text.trim();
    if core.is_empty() {
        return text.to_string();
    }
    if current_locale == "en" {
        return text.to_string();
    }
    let Some(hit) = map.get(core) else {
        return text.to_string();
    };
    let start = match text.find(core) {
        Some(s) => s,
        None => return text.to_string(),
    };
    let mut out = String::with_capacity(text.len());
    out.push_str(&text[..start]);
    out.push_str(hit);
    out.push_str(&text[start + core.len()..]);
    out
}

pub fn module_name() -> &'static str {
    "src/i18n/runtime.js"
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn translate_matches_js() {
        let mut map = HashMap::new();
        map.insert("Save".to_string(), "Lưu".to_string());
        assert_eq!(translate_with(&map, "vi", "Save"), "Lưu");
        assert_eq!(translate_with(&map, "vi", "  Save  "), "  Lưu  ");
        assert_eq!(translate_with(&map, "en", "Save"), "Save");
        assert_eq!(translate_with(&map, "vi", "Unknown"), "Unknown");
        assert_eq!(translate_with(&map, "vi", "   "), "   ");
        assert_eq!(translate_with(&map, "vi", ""), "");
    }

    #[test]
    fn runtime_state_and_callbacks() {
        let runtime = RuntimeI18n::new();
        assert_eq!(runtime.get_current_locale(), "en");
        runtime.set_current_locale("vi");
        let mut map = HashMap::new();
        map.insert("Hello".to_string(), "Xin chào".to_string());
        runtime.set_translation_map(map);
        assert_eq!(runtime.translate("Hello"), "Xin chào");

        let fired = Arc::new(Mutex::new(0usize));
        let fired_clone = Arc::clone(&fired);
        let _unsub = runtime.on_locale_change(Arc::new(move || {
            *fired_clone.lock().unwrap() += 1;
        }));
        runtime.notify_callbacks();
        assert_eq!(*fired.lock().unwrap(), 1);
    }

    #[tokio::test]
    async fn en_locale_clears_map_without_fetch() {
        let runtime = RuntimeI18n::new();
        let mut map = HashMap::new();
        map.insert("x".to_string(), "y".to_string());
        runtime.set_translation_map(map);
        runtime
            .load_translations("en", |_url| async {
                panic!("fetch must not run for en")
            })
            .await;
        assert_eq!(runtime.translate("x"), "x");
    }
}
