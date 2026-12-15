//! Port dari 9router `cli/src/cli/utils/menuHelper.js` v0.5.123.
//!
//! JS `showMenuWithBack` / `showListMenu` menerima callback (`refresh`,
//! `action`, `fetchItems`, `formatItem`, `onSelect`, `createAction`)
//! dan loop sampai Back/ESC atau action mengembalikan `false`.
//!
//! Di Rust callback berupa closure sinkron; versi async disediakan
//! untuk `refresh`/`header_content`/`fetch_items`/`on_select` yang
//! butuh `.await`. Item pertama selalu Back (`"← Back"` default).

use std::future::Future;

use super::input::{select_menu, MenuItem};

pub fn module_name() -> &'static str {
    "cli/src/cli/utils/menuHelper.js"
}

/// Hasil `action` JS: `false` = keluar menu; selain itu lanjut loop.
pub type ActionResult = bool;

/// Satu item menu JS `{ label, action }`. Label bisa fungsi dari data
/// hasil refresh (`typeof item.label === "function"`).
#[derive(Clone)]
pub enum MenuLabel {
    Static(String),
    /// Closure dari data refresh (`Option<&serde_json::Value>` di JS `refreshedData`).
    Dynamic(fn(&Option<serde_json::Value>) -> String),
}

impl MenuLabel {
    pub fn resolve(&self, data: &Option<serde_json::Value>) -> String {
        match self {
            MenuLabel::Static(s) => s.clone(),
            MenuLabel::Dynamic(f) => f(data),
        }
    }
}

impl From<&str> for MenuLabel {
    fn from(s: &str) -> Self {
        MenuLabel::Static(s.to_string())
    }
}

impl From<String> for MenuLabel {
    fn from(s: String) -> Self {
        MenuLabel::Static(s)
    }
}

/// Item untuk [`show_menu_with_back`]: label + action atas data refresh.
pub struct BackMenuItem {
    pub label: MenuLabel,
    pub action: fn(&Option<serde_json::Value>) -> ActionResult,
}

impl BackMenuItem {
    pub fn new(label: impl Into<MenuLabel>, action: fn(&Option<serde_json::Value>) -> ActionResult) -> Self {
        Self { label: label.into(), action }
    }
}

/// `headerContent` JS bisa string atau fungsi async legenda.
pub enum HeaderContent {
    Static(String),
    Dynamic(fn(&Option<serde_json::Value>) -> String),
}

impl HeaderContent {
    pub fn resolve(&self, data: &Option<serde_json::Value>) -> String {
        match self {
            HeaderContent::Static(s) => s.clone(),
            HeaderContent::Dynamic(f) => f(data),
        }
    }
}

impl Default for HeaderContent {
    fn default() -> Self {
        HeaderContent::Static(String::new())
    }
}

impl From<&str> for HeaderContent {
    fn from(s: &str) -> Self {
        HeaderContent::Static(s.to_string())
    }
}

/// Konfigurasi [`show_menu_with_back`] (sinkron).
pub struct ShowMenuWithBackConfig {
    pub title: String,
    pub header_content: HeaderContent,
    pub items: Vec<BackMenuItem>,
    pub back_label: String,
    pub default_index: usize,
    pub breadcrumb: Vec<String>,
    /// JS `refresh`: `null` = keluar menu. `None` = tanpa refresh.
    pub refresh: Option<fn() -> Option<serde_json::Value>>,
}

impl Default for ShowMenuWithBackConfig {
    fn default() -> Self {
        Self {
            title: String::new(),
            header_content: HeaderContent::default(),
            items: Vec::new(),
            back_label: "← Back".to_string(),
            default_index: 0,
            refresh: None,
            breadcrumb: Vec::new(),
        }
    }
}

/// Port sinkron `showMenuWithBack(config)`.
pub fn show_menu_with_back(config: ShowMenuWithBackConfig) {
    let back_label = if config.back_label.is_empty() { "← Back".to_string() } else { config.back_label.clone() };
    loop {
        let refreshed_data: Option<serde_json::Value> = match &config.refresh {
            Some(f) => match f() {
                Some(v) => Some(v),
                None => return,
            },
            None => None,
        };

        let mut menu_items: Vec<MenuItem> = Vec::with_capacity(config.items.len() + 1);
        menu_items.push(MenuItem::with_icon(back_label.clone(), "☆"));
        for item in &config.items {
            menu_items.push(MenuItem::with_icon(item.label.resolve(&refreshed_data), "☆"));
        }

        let resolved_header = config.header_content.resolve(&refreshed_data);
        let selected = select_menu(
            &config.title,
            &menu_items,
            config.default_index,
            "",
            &resolved_header,
            &config.breadcrumb,
        );

        if selected == -1 || selected == 0 {
            return;
        }
        let action_index = (selected - 1) as usize;
        if let Some(item) = config.items.get(action_index) {
            let should_continue = (item.action)(&refreshed_data);
            if !should_continue {
                return;
            }
        }
    }
}

/// Port async `showMenuWithBack(config)`:
/// `refresh` dan `header_content` boleh async.
pub async fn show_menu_with_back_async<R, RFut>(
    title: String,
    header_content: HeaderContent,
    items: Vec<BackMenuItem>,
    back_label: String,
    default_index: usize,
    breadcrumb: Vec<String>,
    refresh: Option<R>,
) where
    R: FnMut() -> RFut + Send,
    RFut: Future<Output = Option<serde_json::Value>> + Send,
{
    let mut refresh = refresh;
    let back_label = if back_label.is_empty() { "← Back".to_string() } else { back_label };
    loop {
        let refreshed_data: Option<serde_json::Value> = match &mut refresh {
            Some(f) => match f().await {
                Some(v) => Some(v),
                None => return,
            },
            None => None,
        };

        let mut menu_items: Vec<MenuItem> = Vec::with_capacity(items.len() + 1);
        menu_items.push(MenuItem::with_icon(back_label.clone(), "☆"));
        for item in &items {
            menu_items.push(MenuItem::with_icon(item.label.resolve(&refreshed_data), "☆"));
        }

        let resolved_header = header_content.resolve(&refreshed_data);
        let selected = super::input::select_menu_async(
            &title,
            &menu_items,
            default_index,
            "",
            &resolved_header,
            &breadcrumb,
        )
        .await;

        if selected == -1 || selected == 0 {
            return;
        }
        let action_index = (selected - 1) as usize;
        if let Some(item) = items.get(action_index) {
            let should_continue = (item.action)(&refreshed_data);
            if !should_continue {
                return;
            }
        }
    }
}

/// Hasil `fetchItems` JS: `{ items, metadata }`.
#[derive(Debug, Clone, Default)]
pub struct ListFetchResult<T> {
    pub items: Vec<T>,
    pub metadata: serde_json::Value,
}

/// Aksi buat-baru JS opsional: `{ label, action }`.
pub struct CreateAction {
    pub label: String,
    pub action: fn(),
}

/// Port sinkron `showListMenu(config)`.
/// `T: Clone` dibutuhkan karena JS memanggil `onSelect(items[i])`
/// lalu loop fetch ulang; clone menjaga kesamaan semantik tanpa move.
pub fn show_list_menu<T: Clone, FF, FI, FSel>(
    title: &str,
    header_content: HeaderContent,
    mut fetch_items: FF,
    format_item: FI,
    mut on_select: FSel,
    create_action: Option<CreateAction>,
    back_label: &str,
    breadcrumb: &[String],
) where
    FF: FnMut() -> Option<ListFetchResult<T>>,
    FI: Fn(&T) -> String,
    FSel: FnMut(T),
{
    let back_label = if back_label.is_empty() { "← Back" } else { back_label };
    loop {
        let Some(result) = fetch_items() else {
            return;
        };
        let items = result.items;
        let metadata = Some(result.metadata.clone());

        let mut menu_items: Vec<MenuItem> = vec![MenuItem::with_icon(back_label, "☆")];
        if let Some(create) = &create_action {
            menu_items.push(MenuItem::with_icon(create.label.clone(), "☆"));
        }
        for item in &items {
            menu_items.push(MenuItem::with_icon(format_item(item), "☆"));
        }

        let header = header_content.resolve(&metadata);
        let selected = select_menu(title, &menu_items, 0, "", &header, breadcrumb);

        if selected == -1 || selected == 0 {
            return;
        }
        if create_action.is_some() && selected == 1 {
            (create_action.as_ref().unwrap().action)();
            continue;
        }
        let offset: i32 = if create_action.is_some() { 2 } else { 1 };
        let item_index = selected - offset;
        if item_index >= 0 && (item_index as usize) < items.len() {
            on_select(items[item_index as usize].clone());
        }
    }
}

/// Port async `showListMenu(config)` dengan `fetch_items`/`on_select` async.
pub async fn show_list_menu_async<T, FF, FFut, FI, FSel, SFut>(
    title: String,
    header_content: HeaderContent,
    mut fetch_items: FF,
    format_item: FI,
    mut on_select: FSel,
    create_action: Option<CreateAction>,
    back_label: String,
    breadcrumb: Vec<String>,
) where
    T: Clone + Send,
    FF: FnMut() -> FFut + Send,
    FFut: Future<Output = Option<ListFetchResult<T>>> + Send,
    FI: Fn(&T) -> String + Send,
    FSel: FnMut(T) -> SFut + Send,
    SFut: Future<Output = ()> + Send,
{
    let back_label = if back_label.is_empty() { "← Back".to_string() } else { back_label };
    loop {
        let Some(result) = fetch_items().await else {
            return;
        };
        let items = result.items;
        let metadata = Some(result.metadata.clone());

        let mut menu_items: Vec<MenuItem> = vec![MenuItem::with_icon(back_label.clone(), "☆")];
        if let Some(create) = &create_action {
            menu_items.push(MenuItem::with_icon(create.label.clone(), "☆"));
        }
        for item in &items {
            menu_items.push(MenuItem::with_icon(format_item(item), "☆"));
        }

        let header = header_content.resolve(&metadata);
        let selected = super::input::select_menu_async(&title, &menu_items, 0, "", &header, &breadcrumb).await;

        if selected == -1 || selected == 0 {
            return;
        }
        if create_action.is_some() && selected == 1 {
            (create_action.as_ref().unwrap().action)();
            continue;
        }
        let offset: i32 = if create_action.is_some() { 2 } else { 1 };
        let item_index = selected - offset;
        if item_index >= 0 && (item_index as usize) < items.len() {
            on_select(items[item_index as usize].clone()).await;
            return;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_back_label_is_arrow_back() {
        let cfg = ShowMenuWithBackConfig::default();
        // Default dari JS destructuring.
        assert_eq!(cfg.back_label, "← Back");
        assert_eq!(cfg.default_index, 0);
    }

    #[test]
    fn dynamic_label_receives_data() {
        let label = MenuLabel::Dynamic(|data| match data {
            Some(v) => format!("n={}", v.get("n").and_then(|x| x.as_i64()).unwrap_or(-1)),
            None => "kosong".to_string(),
        });
        assert_eq!(label.resolve(&Some(serde_json::json!({"n": 7}))), "n=7");
        assert_eq!(label.resolve(&None), "kosong");
    }
}
