//! Port dari 9router `src/store/themeStore.js` (54 baris).
//!
//! Zustand `persist` store: state `theme` disimpan di storage dengan
//! nama `THEME_CONFIG.storageKey` ("theme"), default
//! `THEME_CONFIG.defaultTheme` ("system") dari
//! `@/shared/constants/config`.
//!
//! Perbedaan yang dipaksa port (browser tidak ada di runtime Rust):
//! - Persistence `localStorage` menjadi file seam di bawah `DATA_DIR`:
//!   [`ThemeStore::load_persisted`] membaca `theme` saat store dibuat
//!   pemanggil; [`ThemeStore::persist`] menulisnya di setiap perubahan
//!   (setTheme/toggleTheme). Nama file mengikuti storageKey asal.
//!   ponytail: koordinator dapat mengganti seam file dengan backend
//!   persistance pilihan saat integrasi dashboard; kontraknya adalah
//!   string theme yang sama.
//! - `applyTheme` (manipulasi `document.documentElement` + `matchMedia`)
//!   menjadi [`effective_theme`] murni + [`apply_theme_class`] pada
//!   daftar kelas yang disimpan pemanggil; pemanggil browser adalah
//!   satu-satunya yang benar-benar600 menerapkan ke DOM. Di runtime
//!   server fungsi ini hanya menghitung kelas yang akan ditambahkan.

use std::path::PathBuf;

/// `THEME_CONFIG` dari `@/shared/constants/config` (storageKey/defaultTheme).
pub const THEME_STORAGE_KEY: &str = "theme";
pub const THEME_DEFAULT: &str = "system";

fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

/// Theme store (instance disimpan pemanggil, seperti store lain).
#[derive(Clone, Debug)]
pub struct ThemeStore {
    pub theme: String,
    /// Kelas `dark` saat ini (cerminan `root.classList` asal setelah
    /// applyTheme terakhir).
    pub dark_class_applied: bool,
    /// Hasil `matchMedia("(prefers-color-scheme: dark)").matches` —
    /// disuntik pemanggil (server: false default, browser: seam DOM).
    pub system_prefers_dark: bool,
    /// Path file persist (bila diaktifkan lewat [`ThemeStore::with_persist_path`]).
    pub persist_path: Option<PathBuf>,
}

impl Default for ThemeStore {
    fn default() -> Self {
        Self {
            theme: THEME_DEFAULT.to_string(),
            dark_class_applied: false,
            system_prefers_dark: false,
            persist_path: None,
        }
    }
}

impl ThemeStore {
    pub fn new() -> Self {
        Self::default()
    }

    /// Aktifkan persistensi file (setara opsi `name` zustand/persist).
    pub fn with_persist_path(mut self, path: PathBuf) -> Self {
        self.persist_path = Some(path);
        self
    }

    /// Muat theme yang ter-persist (padanan rehidrasi persist asal);
    /// bila file absen/rusak, default asal dipertahankan.
    pub fn load_persisted(&mut self) {
        let Some(path) = &self.persist_path else { return };
        if let Ok(text) = std::fs::read_to_string(path) {
            let trimmed = text.trim();
            if !trimmed.is_empty() {
                self.theme = trimmed.to_string();
            }
        }
    }

    fn persist(&self) {
        let Some(path) = &self.persist_path else { return };
        if let Some(parent) = path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        let _ = std::fs::write(path, &self.theme);
    }

    /// `setTheme(theme)` asal.
    pub fn set_theme(&mut self, theme: &str) {
        self.theme = theme.to_string();
        self.apply_theme();
        self.persist();
    }

    /// `toggleTheme()` asal: dark→light, selainnya→dark (`system` ikut
    /// jatuh ke dark seperti asal: currentTheme==="dark" ? "light":"dark").
    pub fn toggle_theme(&mut self) {
        let next = if self.theme == "dark" { "light" } else { "dark" };
        self.theme = next.to_string();
        self.apply_theme();
        self.persist();
    }

    /// `initTheme()` asal: apply theme saat ini tanpa mengubahnya.
    pub fn init_theme(&mut self) {
        self.apply_theme();
    }

    /// `applyTheme(theme)` asal (versi murni): kelas `dark` ditambahkan
    /// bila tema efektif dark; `system` memakai preferensi sistem.
    pub fn apply_theme(&mut self) {
        self.dark_class_applied = effective_theme(&self.theme, self.system_prefers_dark) == "dark";
    }
}

/// Tema efektif asal: `theme === "system" ? systemTheme : theme`.
pub fn effective_theme(theme: &str, system_prefers_dark: bool) -> &'static str {
    // Nilai keluar selain "dark" diperlakukan setara asal yang hanya
    // menambahkan kelas untuk "dark": pemanggil membandingkan == "dark".
    match theme {
        "system" => {
            if system_prefers_dark {
                "dark"
            } else {
                "light"
            }
        }
        "dark" => "dark",
        _ => "light",
    }
}

/// Path persist default: `<DATA_DIR>/theme` (storageKey asal), memakai
/// env `DATA_DIR` / fallback `~/.9router-rs` yang sama dengan
/// `catalogOverride.rs`.
pub fn default_persist_path() -> PathBuf {
    let dir = match std::env::var("DATA_DIR") {
        Ok(dir) if !dir.is_empty() => PathBuf::from(dir),
        _ => PathBuf::from(std::env::var("HOME").unwrap_or_default()).join(".9router-rs"),
    };
    dir.join(THEME_STORAGE_KEY)
}

pub fn module_name() -> &'static str {
    "src/store/themeStore.js"
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn matches_js_semantics() {
        let mut store = ThemeStore::new();
        assert_eq!(store.theme, "system");

        store.system_prefers_dark = true;
        store.init_theme();
        assert!(store.dark_class_applied); // system + prefers dark -> dark

        store.set_theme("light");
        assert_eq!(store.theme, "light");
        assert!(!store.dark_class_applied);

        store.toggle_theme(); // light -> dark
        assert_eq!(store.theme, "dark");
        assert!(store.dark_class_applied);

        store.toggle_theme(); // dark -> light
        assert_eq!(store.theme, "light");
        assert!(!store.dark_class_applied);

        // system mengalihkan toggle ke dark (asal: !== "dark").
        store.set_theme("system");
        store.toggle_theme();
        assert_eq!(store.theme, "dark");
    }

    #[test]
    fn persist_roundtrip() {
        let path = std::env::temp_dir()
            .join(format!("9router-rs-theme-test-{}-{}", std::process::id(), now_ms()));
        let mut store = ThemeStore::new().with_persist_path(path.clone());
        store.set_theme("dark");
        let mut loaded = ThemeStore::new().with_persist_path(path.clone());
        loaded.load_persisted();
        assert_eq!(loaded.theme, "dark");
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn effective_system_resolution() {
        assert_eq!(effective_theme("system", true), "dark");
        assert_eq!(effective_theme("system", false), "light");
        assert_eq!(effective_theme("dark", false), "dark");
        assert_eq!(effective_theme("light", true), "light");
    }
}
