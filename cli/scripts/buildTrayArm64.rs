//! Port dari 9router `cli/scripts/buildTrayArm64.js` v0.5.123.
//!
//! ponytail: upstream me-rebuild binary Go `tray_darwin_arm64` (cgo/AppKit,
//! harus di macOS) untuk ditimpa di atas `systray2` x86_64. Build Rust 9router-rs
//! tidak membundel/mengunduh systray2 sama sekali (tray macOS tidak
//! tersedia), jadi script ini **tidak membangun atau mengunduh apa pun**
//! dan melaporkannya secara eksplisit.

pub fn module_name() -> &'static str {
    "cli/scripts/buildTrayArm64.js"
}

/// Tidak berlaku untuk build Rust saat ini: tidak ada yang dibangun.
pub fn run() -> i32 {
    println!("[9router-rs] buildTrayArm64: not applicable to the Rust build — nothing built.");
    println!(
        "Upstream buildTrayArm64.js rebuilt the native tray_darwin_arm64 Go binary for the systray2 overlay on Apple Silicon; the Rust build bundles no systray2 tray binary, so macOS tray is unavailable."
    );
    0
}
