//! Port dari 9router `src/lib/oauth/utils/ui.js`.
//! JS memakai chalk+ora (CLI interaktif); di Rust cukup println!/eprintln! dengan
//! prefix simbol yang sama (✓/✗/⚠). Spinner ora → no-op tercatat (connect() service
//! tidak bergantung pada animasinya).
//! ponytail: spinner asli butuh crate ora-equivalent; tambah bila CLI launcher diport.

/// success(message) — chalk.green
pub fn success(message: &str) { println!("\n✓ {}\n", message); }
/// error(message) — chalk.red
pub fn error(message: &str) { eprintln!("\n✗ {}\n", message); }
/// info(message) — chalk.blue
pub fn info(message: &str) { println!("\n{}\n", message); }
/// warn(message) — chalk.yellow
pub fn warn(message: &str) { println!("\n⚠ {}\n", message); }
/// gray(message)
pub fn gray(message: &str) { println!("{}", message); }
/// printSection(title)
pub fn print_section(title: &str) { println!("\n{}\n", title); }
/// printKeyValue(key, value, isSuccess=false)
pub fn print_key_value(key: &str, value: &str, is_success: bool) {
    let mark = if is_success { "✓" } else { " " };
    println!("{}  {}: {}", mark, key, value);
}
/// printList(items, isSuccess=false)
pub fn print_list(items: &[&str], is_success: bool) {
    let symbol = if is_success { "✓" } else { "✗" };
    for item in items {
        println!("  {} {}", symbol, item);
    }
}

/// spinner(text) — ora(text) di JS; di Rust: pegangan no-op dengan API sama
/// (start/text/succeed/fail/stop), output ke stderr sekali per perubahan teks.
pub struct Spinner { text: String, started: bool }

/// spinner(text) JS.
pub fn spinner(text: &str) -> Spinner { Spinner { text: text.to_string(), started: false } }

impl Spinner {
    pub fn start(mut self, text: Option<&str>) -> Self {
        if let Some(t) = text { self.text = t.to_string(); }
        self.started = true;
        eprintln!("{}", self.text);
        self
    }
    pub fn set_text(&mut self, text: &str) {
        self.text = text.to_string();
        if self.started { eprintln!("{}", self.text); }
    }
    pub fn succeed(&mut self, text: &str) { println!("✓ {}", text); self.started = false; }
    pub fn fail(&mut self, text: &str) { eprintln!("✗ {}", text); self.started = false; }
    pub fn stop(&mut self) { self.started = false; }
    pub fn text(&self) -> &str { &self.text }
}
