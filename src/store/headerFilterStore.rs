//! Port dari 9router `src/store/headerFilterStore.js` (1:1).
//!
//! Header Filter Store — reusable filter dropdown in Header.
//! Pages register options on mount, read value, unregister on unmount.
//!
//! ponytail: Zustand → Pinia plan di Rust = struct state + metode aksi
//! persis JS (tanpa framework reaktivitas tambahan).

#[derive(Clone, Debug, PartialEq)]
pub struct HeaderFilterOption {
    pub value: String,
    pub label: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct HeaderFilterStore {
    pub options: Vec<HeaderFilterOption>,
    pub value: String,
    pub visible: bool,
}

impl Default for HeaderFilterStore {
    fn default() -> Self {
        Self {
            options: Vec::new(),
            value: String::new(),
            visible: false,
        }
    }
}

impl HeaderFilterStore {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn set_value(&mut self, value: &str) {
        self.value = value.to_string();
    }

    pub fn register(&mut self, options: Vec<HeaderFilterOption>, value: &str) {
        self.visible = !options.is_empty();
        self.options = options;
        self.value = value.to_string();
    }

    pub fn unregister(&mut self) {
        self.visible = false;
        self.options = Vec::new();
        self.value = String::new();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn opt(v: &str) -> HeaderFilterOption {
        HeaderFilterOption {
            value: v.to_string(),
            label: v.to_string(),
        }
    }

    #[test]
    fn register_unregister_cycle_matches_js() {
        let mut s = HeaderFilterStore::new();
        assert!(!s.visible);
        s.register(vec![opt("a"), opt("b")], "a");
        assert!(s.visible);
        assert_eq!(s.value, "a");
        s.set_value("b");
        assert_eq!(s.value, "b");
        s.unregister();
        assert!(!s.visible);
        assert!(s.options.is_empty());
        assert_eq!(s.value, "");
    }

    #[test]
    fn register_empty_options_is_not_visible() {
        let mut s = HeaderFilterStore::new();
        s.register(vec![], "x");
        assert!(!s.visible);
    }
}
