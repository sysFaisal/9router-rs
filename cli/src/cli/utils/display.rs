//! Port dari 9router `cli/src/cli/utils/display.js` v0.5.123.
//!
//! JS mencetak langsung ke stdout (`console.log`). Di Rust tersedia dua
//! bentuk: fungsi cetak (`show_*`, sama seperti JS) dan builder string
//! (`*_string`) agar menu bisa menguji/menggabungkan output.

pub fn module_name() -> &'static str {
    "cli/src/cli/utils/display.js"
}

pub const COLOR_RESET: &str = "\x1b[0m";
pub const COLOR_SUCCESS: &str = "\x1b[32m";
pub const COLOR_ERROR: &str = "\x1b[31m";
pub const COLOR_WARNING: &str = "\x1b[33m";
pub const COLOR_INFO: &str = "\x1b[36m";
pub const COLOR_DIM: &str = "\x1b[2m";
pub const COLOR_BOLD: &str = "\x1b[1m";
pub const COLOR_BRIGHT: &str = "\x1b[1m";
pub const COLOR_CYAN: &str = "\x1b[36m";

/// Tipe status JS: `"success" | "error" | "warning" | "info"`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StatusType {
    Success,
    Error,
    Warning,
    Info,
}

impl StatusType {
    pub fn as_str(&self) -> &'static str {
        match self {
            StatusType::Success => "success",
            StatusType::Error => "error",
            StatusType::Warning => "warning",
            StatusType::Info => "info",
        }
    }

    fn color(&self) -> &'static str {
        match self {
            StatusType::Success => COLOR_SUCCESS,
            StatusType::Error => COLOR_ERROR,
            StatusType::Warning => COLOR_WARNING,
            StatusType::Info => COLOR_INFO,
        }
    }

    fn symbol(&self) -> &'static str {
        match self {
            StatusType::Success => "✓",
            StatusType::Error => "✗",
            StatusType::Warning => "⚠",
            StatusType::Info => "ℹ",
        }
    }
}

impl Default for StatusType {
    fn default() -> Self {
        StatusType::Info
    }
}

/// Panjang tampilan (char count, bukan byte) — padEnd JS bekerja per code unit UTF-16;
/// untuk teks CLI mostly-ASCII cukup char count.
fn char_len(s: &str) -> usize {
    s.chars().count()
}

fn pad_end(s: &str, width: usize) -> String {
    let len = char_len(s);
    if len >= width {
        s.to_string()
    } else {
        format!("{}{}", s, " ".repeat(width - len))
    }
}

/// Builder `showBox`: kembalikan string berisi box (tanpa newline akhir
/// per baris tambahan; tiap baris diakhiri `\n`).
pub fn show_box_string(title: &str, content: &str, width: usize) -> String {
    let inner_width = width.saturating_sub(4);
    let mut out = String::new();
    // Persis JS: top = "┌" + "──" + " {title} " + repeat(max(0, innerWidth-title-3)) + "┐".
    let top_fill = inner_width.saturating_sub(char_len(title) + 3);
    out.push_str(&format!("┌── {title} {}┐\n", "─".repeat(top_fill)));
    for line in content.split('\n') {
        out.push_str(&format!("│ {} │\n", pad_end(line, inner_width)));
    }
    out.push_str(&format!("└{}┘\n", "─".repeat(inner_width + 2)));
    out
}

/// Port `showBox(title, content, width = 60)`: cetak box ke stdout.
pub fn show_box(title: &str, content: &str) {
    show_box_with_width(title, content, 60);
}

/// Port `showBox` dengan lebar eksplisit.
pub fn show_box_with_width(title: &str, content: &str, width: usize) {
    print!("{}", show_box_string(title, content, width));
}

/// Builder `showMenu`.
pub fn show_menu_string(title: &str, items: &[String], footer: Option<&str>) -> String {
    let mut out = String::new();
    out.push_str(&format!("\n{COLOR_BOLD}{title}{COLOR_RESET}\n"));
    out.push_str(&format!("{}{}{}\n", COLOR_DIM, "─".repeat(char_len(title)), COLOR_RESET));
    for (index, item) in items.iter().enumerate() {
        out.push_str(&format!("  {COLOR_INFO}{}.{COLOR_RESET} {item}\n", index + 1));
    }
    if let Some(footer) = footer {
        if !footer.is_empty() {
            out.push_str(&format!("\n{COLOR_DIM}{footer}{COLOR_RESET}\n"));
        }
    }
    out.push('\n');
    out
}

/// Port `showMenu(title, items, footer?)`.
pub fn show_menu(title: &str, items: &[String], footer: Option<&str>) {
    print!("{}", show_menu_string(title, items, footer));
}

/// Builder `showTable`. Sel kosong pada JS (`row[i] || ""`) -> string kosong.
pub fn show_table_string(headers: &[String], rows: &[Vec<String>]) -> String {
    if headers.is_empty() || rows.is_empty() {
        return String::new();
    }
    let col_widths: Vec<usize> = headers
        .iter()
        .enumerate()
        .map(|(i, header)| {
            let max_data = rows
                .iter()
                .map(|row| row.get(i).map(|c| char_len(c)).unwrap_or(0))
                .max()
                .unwrap_or(0);
            char_len(header).max(max_data)
        })
        .collect();

    let header_row = headers
        .iter()
        .enumerate()
        .map(|(i, h)| pad_end(h, col_widths[i]))
        .collect::<Vec<_>>()
        .join(" │ ");
    let separator = col_widths.iter().map(|w| "─".repeat(*w)).collect::<Vec<_>>().join("─┼─");

    let mut out = String::new();
    out.push_str(&format!("{COLOR_BOLD}{header_row}{COLOR_RESET}\n"));
    out.push_str(&format!("{COLOR_DIM}{separator}{COLOR_RESET}\n"));
    for row in rows {
        let row_str = (0..headers.len())
            .map(|i| pad_end(row.get(i).map(|c| c.as_str()).unwrap_or(""), col_widths[i]))
            .collect::<Vec<_>>()
            .join(" │ ");
        out.push_str(&row_str);
        out.push('\n');
    }
    out
}

/// Port `showTable(headers, rows)`.
pub fn show_table(headers: &[String], rows: &[Vec<String>]) {
    print!("{}", show_table_string(headers, rows));
}

/// Builder `showStatus(message, type = "info")`.
pub fn show_status_string(message: &str, status_type: StatusType) -> String {
    format!("{}{} {message}{COLOR_RESET}\n", status_type.color(), status_type.symbol())
}

/// Port `showStatus(message, type = "info")`.
pub fn show_status(message: &str, status_type: StatusType) {
    print!("{}", show_status_string(message, status_type));
}

/// Port `clearScreen()`: ANSI clear + cursor home (ekuivalen `console.clear()`).
pub fn clear_screen() {
    print!("\x1b[2J\x1b[H");
}

/// Builder `showHeader`.
pub fn show_header_string(title: &str, subtitle: Option<&str>) -> String {
    let mut out = String::new();
    out.push_str(&format!("\n{}\n", "=".repeat(60)));
    out.push_str(&format!("  {COLOR_BRIGHT}{COLOR_CYAN}{title}{COLOR_RESET}\n"));
    if let Some(subtitle) = subtitle {
        if !subtitle.is_empty() {
            out.push_str(&format!("  {COLOR_DIM}{subtitle}{COLOR_RESET}\n"));
        }
    }
    out.push_str(&format!("{}\n\n", "=".repeat(60)));
    out
}

/// Port `showHeader(title, subtitle?)`.
pub fn show_header(title: &str, subtitle: Option<&str>) {
    print!("{}", show_header_string(title, subtitle));
}

/// Port `showHeader` persis JS: dua argumen wajib wujud di pemanggil JS.
pub fn show_header_with_subtitle(title: &str, subtitle: &str) {
    show_header(title, Some(subtitle));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn box_top_border_counts() {
        // width=10 -> innerWidth=6; top = "┌── T " + repeat(max(0, 6-1-3)=2) + "┐" = 9 char persis JS.
        let s = show_box_string("T", "hi", 10);
        let first = s.lines().next().unwrap();
        assert_eq!(first.chars().count(), 9);
        assert!(s.contains("│ hi     │"));
        assert!(s.starts_with("┌── T "));
    }

    #[test]
    fn status_uses_symbol_and_color() {
        let s = show_status_string("ok", StatusType::Success);
        assert!(s.contains("✓ ok"));
        assert!(s.contains(COLOR_SUCCESS));
        assert!(s.contains(COLOR_RESET));
    }

    #[test]
    fn table_empty_is_blank() {
        assert_eq!(show_table_string(&[], &[vec!["a".into()]]), "");
        assert_eq!(show_table_string(&["a".into()], &[]), "");
    }

    #[test]
    fn header_has_subtitle_and_separators() {
        let s = show_header_string("Judul", Some("sub"));
        assert!(s.contains("Judul"));
        assert!(s.contains("sub"));
        assert_eq!(s.lines().filter(|l| *l == "=".repeat(60)).count(), 2);
    }
}
