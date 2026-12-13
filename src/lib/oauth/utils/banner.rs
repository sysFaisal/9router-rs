//! Port dari 9router `src/lib/oauth/utils/banner.js`.
//! figlet/gradient-string/chalk-animation tidak punya padanan Rust di deps yang ada;
//! teks banner dipertahankan, animasi diringkas ke versi statis.
//! ponytail: figlet font "ANSI Shadow"/"Standard" butuh crate figlet; tambah bila CLI diport.

use std::io::Write;

/// showBanner() — "LLM Proxy" + "🚀 OAuth CLI for AI Providers"
pub fn show_banner() {
    let mut out = std::io::stdout();
    let _ = writeln!(out, "\nLLM Proxy\n");
    let _ = writeln!(out, "  🚀 OAuth CLI for AI Providers\n");
}

/// showSimpleBanner() — "EP CLI" + "OAuth CLI for AI Providers"
pub fn show_simple_banner() {
    let mut out = std::io::stdout();
    let _ = writeln!(out, "\nEP CLI\n");
    let _ = writeln!(out, "  OAuth CLI for AI Providers\n");
}

/// showSuccess(message) — JS: animasi rainbow 1 detik lalu resolve.
pub async fn show_success(message: &str) {
    println!("\n✨ {}\n", message);
    tokio::time::sleep(std::time::Duration::from_millis(1000)).await;
}

/// Handle loading-frame (showLoading JS: {stop()}).
pub struct LoadingHandle {
    abort: tokio::task::AbortHandle,
}

/// showLoading(text) — frame spinner 80ms ke stdout; `stop()` menghentikan.
pub fn show_loading(text: &str) -> LoadingHandle {
    let frames = ["⠋", "⠙", "⠹", "⠸", "⠼", "⠴", "⠦", "⠧", "⠇", "⠏"];
    let text = text.to_string();
    let task = tokio::spawn(async move {
        let mut i = 0;
        loop {
            print!("\r{} {}", frames[i % frames.len()], text);
            let _ = std::io::stdout().flush();
            i += 1;
            tokio::time::sleep(std::time::Duration::from_millis(80)).await;
        }
    });
    LoadingHandle { abort: task.abort_handle() }
}

impl LoadingHandle {
    /// stop() JS — {stop: () => clearInterval + tulis "\r"}.
    pub fn stop(self) {
        self.abort.abort();
        print!("\r");
        let _ = std::io::stdout().flush();
    }
}
