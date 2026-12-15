//! Port dari 9router `cli/src/cli/utils/input.js` v0.5.123.
//!
//! JS async (`prompt`/`select`/`confirm`/`pause`/`selectMenu`) berbasis
//! `readline` + raw mode. Di Rust: versi sinkron sekuensial (cukup untuk
//! TUI CLI satu-thread) plus varian `async` tipis via `spawn_blocking`
//! agar pemanggil `.await` tetap bisa ditulis 1:1.
//!
//! Raw-mode (`stty` di Unix) dipakai hanya selama [`select_menu`]; di
//! luar itu input baris biasa. Bila stdin bukan TTY, `select_menu`
//! mengembalikan `-1` sama seperti JS.
//!
//! ponytail: tanpa kode crossterm; upgrade path bila butuh event key
//! penuh (window resize, mouse) — saat ini cukup panah atas/bawah,
//! Enter, Esc, Ctrl+C.

use std::io::{BufRead, Read, Write};

pub fn module_name() -> &'static str {
    "cli/src/cli/utils/input.js"
}

pub const COLOR_RESET: &str = "\x1b[0m";
pub const COLOR_BRIGHT: &str = "\x1b[1m";
pub const COLOR_DIM: &str = "\x1b[2m";
pub const COLOR_UNDERLINE: &str = "\x1b[4m";
pub const COLOR_REVERSE: &str = "\x1b[7m";
pub const COLOR_CYAN: &str = "\x1b[36m";
pub const COLOR_GREEN: &str = "\x1b[32m";
pub const COLOR_YELLOW: &str = "\x1b[33m";
pub const COLOR_BLUE: &str = "\x1b[34m";
pub const COLOR_WHITE: &str = "\x1b[37m";
pub const COLOR_BG_GREEN: &str = "\x1b[42m";
pub const COLOR_BG_BLUE: &str = "\x1b[44m";
pub const COLOR_BLACK: &str = "\x1b[30m";
pub const COLOR_TERRACOTTA: &str = "\x1b[38;2;217;119;87m";
pub const COLOR_BG_TERRACOTTA: &str = "\x1b[48;2;217;119;87m";

/// Item menu JS: `{ label, icon? }`. `icon` dipertahankan tapi renderer
/// upstream selalu memakai ★/☆ berdasarkan status selected.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MenuItem {
    pub label: String,
    pub icon: Option<String>,
}

impl MenuItem {
    pub fn new(label: impl Into<String>) -> Self {
        Self { label: label.into(), icon: None }
    }

    pub fn with_icon(label: impl Into<String>, icon: impl Into<String>) -> Self {
        Self { label: label.into(), icon: Some(icon.into()) }
    }
}

impl From<&str> for MenuItem {
    fn from(s: &str) -> Self {
        MenuItem::new(s)
    }
}

impl From<String> for MenuItem {
    fn from(s: String) -> Self {
        MenuItem::new(s)
    }
}

fn read_line_trimmed() -> String {
    let stdin = std::io::stdin();
    let mut handle = stdin.lock();
    let mut line = String::new();
    match handle.read_line(&mut line) {
        Ok(_) => line.trim().to_string(),
        Err(_) => String::new(),
    }
}

/// Port `prompt(question)`: tampilkan pertanyaan, baca satu baris, trim.
/// EOF -> string kosong (JS resolve `""`).
pub fn prompt(question: &str) -> String {
    print!("{question}");
    let _ = std::io::stdout().flush();
    read_line_trimmed()
}

/// Port async `prompt`.
pub async fn prompt_async(question: &str) -> String {
    let q = question.to_string();
    tokio::task::spawn_blocking(move || prompt(&q))
        .await
        .unwrap_or_default()
}

/// Port `select(question, options) -> index (0-based)`.
/// Loop sampai input numerik valid, sama seperti JS.
pub fn select(question: &str, options: &[String]) -> i32 {
    println!("{question}");
    for (i, opt) in options.iter().enumerate() {
        println!("  {}. {}", i + 1, opt);
    }
    loop {
        let answer = prompt("\nSelect option (number): ");
        if let Ok(num) = answer.parse::<i64>() {
            if num >= 1 && num <= options.len() as i64 {
                return (num - 1) as i32;
            }
        }
        println!(
            "Invalid selection. Please enter a number between 1 and {}",
            options.len()
        );
    }
}

/// Port async `select`.
pub async fn select_async(question: &str, options: &[String]) -> i32 {
    let q = question.to_string();
    let opts = options.to_vec();
    tokio::task::spawn_blocking(move || select(&q, &opts))
        .await
        .unwrap_or(-1)
}

/// Port `confirm(question) -> bool`.
pub fn confirm(question: &str) -> bool {
    loop {
        let answer = prompt(&format!("{question} (y/n): "));
        let lower = answer.to_lowercase();
        if lower == "y" || lower == "yes" {
            return true;
        }
        if lower == "n" || lower == "no" {
            return false;
        }
        println!("Please answer 'y' or 'n'");
    }
}

/// Port async `confirm`.
pub async fn confirm_async(question: &str) -> bool {
    let q = question.to_string();
    tokio::task::spawn_blocking(move || confirm(&q))
        .await
        .unwrap_or(false)
}

/// Port `pause(message = "Press Enter to continue...")`.
pub fn pause() {
    pause_with_message("Press Enter to continue...")
}

/// Port `pause` dengan pesan eksplisit.
pub fn pause_with_message(message: &str) {
    print!("{message}");
    let _ = std::io::stdout().flush();
    let _ = read_line_trimmed();
}

/// Port async `pause`.
pub async fn pause_async() {
    let _ = tokio::task::spawn_blocking(|| pause()).await;
}

fn terminal_width() -> usize {
    // JS: Math.min(process.stdout.columns || 40, 40)
    if let Ok(cols) = std::env::var("COLUMNS") {
        if let Ok(n) = cols.parse::<usize>() {
            if n > 0 {
                return n.min(40);
            }
        }
    }
    40
}

fn is_stdin_tty() -> bool {
    // std::io::IsTerminal (stabil sejak Rust 1.70).
    use std::io::IsTerminal;
    std::io::stdin().is_terminal()
}

/// Render persis cabang `renderMenu` JS (clear + header terracotta +
/// breadcrumb + headerContent + baris ★/☆). Diekspor untuk test dan
/// agar menu lain bisa me-render manual bila perlu.
pub fn render_menu_string(
    title: &str,
    items: &[MenuItem],
    selected_index: usize,
    subtitle: &str,
    header_content: &str,
    breadcrumb: &[String],
) -> String {
    let width = terminal_width();
    let mut out = String::new();
    out.push_str("\x1b[2J\x1b[H");
    out.push_str(&format!("\n{COLOR_TERRACOTTA}{}{COLOR_RESET}\n", "=".repeat(width)));
    out.push_str(&format!("  {COLOR_BRIGHT}{COLOR_TERRACOTTA}{title}{COLOR_RESET}\n"));
    if !subtitle.is_empty() {
        out.push_str(&format!("  {COLOR_DIM}{subtitle}{COLOR_RESET}\n"));
    }
    out.push_str(&format!("{COLOR_TERRACOTTA}{}{COLOR_RESET}\n", "=".repeat(width)));
    if !breadcrumb.is_empty() {
        out.push_str(&format!("  {COLOR_DIM}{}{COLOR_RESET}\n", breadcrumb.join(" > ")));
    }
    out.push('\n');
    if !header_content.is_empty() {
        out.push_str(header_content);
        out.push('\n');
        out.push('\n');
    }
    let is_win = cfg!(windows);
    for (index, item) in items.iter().enumerate() {
        let is_selected = index == selected_index;
        let icon = if is_win {
            if is_selected { ">" } else { " " }
        } else if is_selected {
            "★"
        } else {
            "☆"
        };
        if is_selected {
            out.push_str(&format!(
                " {COLOR_REVERSE}{COLOR_BRIGHT}{icon} {}{COLOR_RESET}\n",
                item.label
            ));
        } else {
            out.push_str(&format!("  {icon} {}\n", item.label));
        }
    }
    out
}

/// Guard raw-mode Unix via `stty`. Di non-Unix/no-tty adalah no-op.
struct RawModeGuard {
    saved: Option<String>,
}

impl RawModeGuard {
    fn enter() -> Self {
        if !is_stdin_tty() {
            return Self { saved: None };
        }
        // ponytail: hanya Unix yang punya stty; Windows memakai mode
        // baris biasa (renderer tetap jalan, navigasi panah tidak).
        #[cfg(unix)]
        {
            if let Ok(out) = std::process::Command::new("stty").arg("-g").stdin(std::process::Stdio::inherit()).output() {
                let saved = String::from_utf8_lossy(&out.stdout).trim().to_string();
                if !saved.is_empty() {
                    let _ = std::process::Command::new("stty")
                        .args(["-icanon", "min", "0", "time", "1", "-echo"])
                        .stdin(std::process::Stdio::inherit())
                        .stdout(std::process::Stdio::null())
                        .stderr(std::process::Stdio::null())
                        .status();
                    return Self { saved: Some(saved) };
                }
            }
        }
        Self { saved: None }
    }
}

impl Drop for RawModeGuard {
    fn drop(&mut self) {
        #[cfg(unix)]
        if let Some(saved) = &self.saved {
            let _ = std::process::Command::new("stty")
                .arg(saved)
                .stdin(std::process::Stdio::inherit())
                .stdout(std::process::Stdio::null())
                .stderr(std::process::Stdio::null())
                .status();
        }
        #[cfg(not(unix))]
        let _ = &self.saved;
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Key {
    Up,
    Down,
    Enter,
    Escape,
    CtrlC,
    Other,
    Eof,
}

fn read_key() -> Key {
    let mut stdin = std::io::stdin().lock();
    let mut buf = [0u8; 1];
    match stdin.read(&mut buf) {
        Ok(0) => Key::Eof,
        Ok(_) => match buf[0] {
            3 => Key::CtrlC,
            27 => {
                // Escape sequence: baca [A / [B bila tersedia.
                let mut b2 = [0u8; 1];
                match stdin.read(&mut b2) {
                    Ok(1) if b2[0] == b'[' => {
                        let mut b3 = [0u8; 1];
                        match stdin.read(&mut b3) {
                            Ok(1) => match b3[0] {
                                b'A' => Key::Up,
                                b'B' => Key::Down,
                                _ => Key::Other,
                            },
                            _ => Key::Escape,
                        }
                    }
                    _ => Key::Escape,
                }
            }
            b'\r' | b'\n' => Key::Enter,
            _ => Key::Other,
        },
        Err(_) => Key::Eof,
    }
}

/// Port sinkron `selectMenu(title, items, defaultIndex = 0, subtitle = "",
/// headerContent = "", breadcrumb = []) -> index | -1`.
///
/// Mengembalikan `-1` bila stdin bukan TTY/pipinstalled non-interaktif
/// atau user menekan Esc (sama seperti JS). Ctrl+C -> `process.exit(0)`
/// di JS; di Rust keluar dengan `std::process::exit(0)` juga.
pub fn select_menu(
    title: &str,
    items: &[MenuItem],
    default_index: usize,
    subtitle: &str,
    header_content: &str,
    breadcrumb: &[String],
) -> i32 {
    if !is_stdin_tty() || items.is_empty() {
        return -1;
    }
    let _guard = RawModeGuard::enter();
    let mut selected = if default_index >= items.len() { 0 } else { default_index };
    print!(
        "{}",
        render_menu_string(title, items, selected, subtitle, header_content, breadcrumb)
    );
    let _ = std::io::stdout().flush();
    loop {
        match read_key() {
            Key::Up => {
                selected = (selected + items.len() - 1) % items.len();
                print!(
                    "{}",
                    render_menu_string(title, items, selected, subtitle, header_content, breadcrumb)
                );
                let _ = std::io::stdout().flush();
            }
            Key::Down => {
                selected = (selected + 1) % items.len();
                print!(
                    "{}",
                    render_menu_string(title, items, selected, subtitle, header_content, breadcrumb)
                );
                let _ = std::io::stdout().flush();
            }
            Key::Enter => return selected as i32,
            Key::Escape | Key::Eof => return -1,
            Key::CtrlC => std::process::exit(0),
            Key::Other => {}
        }
    }
}

/// Port `selectMenu` dengan parameter default JS.
pub fn select_menu_simple(title: &str, items: &[MenuItem]) -> i32 {
    select_menu(title, items, 0, "", "", &[])
}

/// Port async `selectMenu`.
pub async fn select_menu_async(
    title: &str,
    items: &[MenuItem],
    default_index: usize,
    subtitle: &str,
    header_content: &str,
    breadcrumb: &[String],
) -> i32 {
    let title = title.to_string();
    let items = items.to_vec();
    let subtitle = subtitle.to_string();
    let header_content = header_content.to_string();
    let breadcrumb = breadcrumb.to_vec();
    tokio::task::spawn_blocking(move || {
        select_menu(&title, &items, default_index, &subtitle, &header_content, &breadcrumb)
    })
    .await
    .unwrap_or(-1)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn render_marks_selected_with_reverse_and_star() {
        let items = vec![MenuItem::new("Satu"), MenuItem::new("Dua")];
        let s = render_menu_string("Judul", &items, 1, "", "", &["Beranda".into()]);
        assert!(s.contains("\x1b[2J\x1b[H"));
        assert!(s.contains("Beranda"));
        assert!(s.contains("Dua"));
        // Baris terpilih memakai reverse+bright; tidak memakai underline.
        let selected_line = s.lines().find(|l| l.contains("Dua")).unwrap();
        assert!(selected_line.contains(COLOR_REVERSE));
        assert!(selected_line.contains(COLOR_BRIGHT));
        assert!(selected_line.ends_with(COLOR_RESET));
    }

    #[test]
    fn menu_item_from_str() {
        let m: MenuItem = "Halo".into();
        assert_eq!(m.label, "Halo");
        assert_eq!(m.icon, None);
    }
}
