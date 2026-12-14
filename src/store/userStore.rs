//! Port dari 9router `src/store/userStore.js` (20 baris).
//!
//! Zustand store (`create((set) => ...)`) di Rust menjadi struct +
//! metode, konsisten dengan `providerStore.rs` existing: pemanggil
//! menyimpan instance di state aplikasi. State dan setter persis asal:
//! `user`, `loading`, `error`, `setUser`, `clearUser`, `setLoading`,
//! `setError`.

use serde_json::{Map, Value};

/// Nilai `user` (object bebas JS) — `None` mewakili `null` awal dan
/// hasil `clearUser()`.
#[derive(Clone, Debug, Default)]
pub struct UserStore {
    pub user: Option<Map<String, Value>>,
    pub loading: bool,
    pub error: Option<String>,
}

impl UserStore {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn set_user(&mut self, user: Option<Map<String, Value>>) {
        self.user = user;
    }

    pub fn clear_user(&mut self) {
        self.user = None;
    }

    pub fn set_loading(&mut self, loading: bool) {
        self.loading = loading;
    }

    pub fn set_error(&mut self, error: Option<&str>) {
        self.error = error.map(|s| s.to_string());
    }
}

pub fn module_name() -> &'static str {
    "src/store/userStore.js"
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn matches_js_semantics() {
        let mut store = UserStore::new();
        assert!(store.user.is_none());
        assert!(!store.loading);
        assert!(store.error.is_none());

        let mut user = Map::new();
        user.insert("id".to_string(), json!("u1"));
        user.insert("name".to_string(), json!("Ada"));
        store.set_user(Some(user));
        assert_eq!(store.user.as_ref().unwrap()["name"], "Ada");

        store.set_loading(true);
        assert!(store.loading);
        store.set_error(Some("boom"));
        assert_eq!(store.error.as_deref(), Some("boom"));
        store.set_error(None);
        assert!(store.error.is_none());

        store.clear_user();
        assert!(store.user.is_none());
    }
}
