//! Port dari 9router `cli/src/cli/utils/clipboard.js` v0.5.123.
//!
//! `copyToClipboard(text) -> bool`: pbcopy (macOS), clip (Windows),
//! xclip lalu xsel (Linux). Semua kegagalan -> `false`, tanpa panic.

use std::io::Write;
use std::process::{Command, Stdio};

pub fn module_name() -> &'static str {
    "cli/src/cli/utils/clipboard.js"
}

fn run_with_input(program: &str, args: &[&str], text: &str) -> bool {
    // ponytail: shell-string upstream (`xclip -selection clipboard`) diganti
    // arg-vector; perilaku sama, tanpa shell quoting issue.
    let mut child = match Command::new(program)
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
    {
        Ok(c) => c,
        Err(_) => return false,
    };
    if let Some(stdin) = child.stdin.as_mut() {
        if stdin.write_all(text.as_bytes()).is_err() {
            let _ = child.kill();
            let _ = child.wait();
            return false;
        }
    }
    matches!(child.wait(), Ok(status) if status.success())
}

/// Salin teks ke clipboard berdasarkan OS. Mengembalikan status sukses.
pub fn copy_to_clipboard(text: &str) -> bool {
    #[cfg(target_os = "macos")]
    {
        run_with_input("pbcopy", &[], text)
    }
    #[cfg(target_os = "windows")]
    {
        run_with_input("clip", &[], text)
    }
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    {
        // Linux: coba xclip dulu, lalu xsel (urutan upstream).
        if run_with_input("xclip", &["-selection", "clipboard"], text) {
            return true;
        }
        run_with_input("xsel", &["--clipboard", "--input"], text)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn empty_text_does_not_panic() {
        // Headless CI biasanya tidak punya clipboard tool; yang penting tidak panic.
        let _ = copy_to_clipboard("");
    }
}
