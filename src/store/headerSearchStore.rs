//! Port dari 9router `src/store/headerSearchStore.js` (1:1).
//!
//! Header Search Store — reusable search input in Header.
//! Pages register placeholder on mount, read query, unregister on unmount.

#[derive(Clone, Debug, PartialEq)]
pub struct HeaderSearchStore {
    pub query: String,
    pub placeholder: String,
    pub visible: bool,
}

impl Default for HeaderSearchStore {
    fn default() -> Self {
        Self {
            query: String::new(),
            placeholder: String::new(),
            visible: false,
        }
    }
}

impl HeaderSearchStore {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn set_query(&mut self, query: &str) {
        self.query = query.to_string();
    }

    pub fn register(&mut self, placeholder: Option<&str>) {
        self.visible = true;
        self.placeholder = placeholder.unwrap_or("Search...").to_string();
        self.query = String::new();
    }

    pub fn unregister(&mut self) {
        self.visible = false;
        self.placeholder = String::new();
        self.query = String::new();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn register_unregister_cycle_matches_js() {
        let mut s = HeaderSearchStore::new();
        s.register(None);
        assert!(s.visible);
        assert_eq!(s.placeholder, "Search...");
        s.set_query("abc");
        assert_eq!(s.query, "abc");
        s.unregister();
        assert!(!s.visible);
        assert_eq!(s.query, "");
        assert_eq!(s.placeholder, "");
    }

    #[test]
    fn register_custom_placeholder() {
        let mut s = HeaderSearchStore::new();
        s.register(Some("Filter providers..."));
        assert_eq!(s.placeholder, "Filter providers...");
    }
}
