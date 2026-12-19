//! Port dari 9router `cli/scripts/buildMitm.js` v0.5.123.
//!
//! ponytail: upstream membundel MITM server JS (`src/mitm/server.js`)
//! dengan esbuild ke `cli/app/src/mitm/server.js`. Build Rust 9router-rs tidak
//! memakai bundle itu, jadi script ini **tidak membangun apa pun** dan
//! melaporkannya secara eksplisit. Tambahkan build MITM Rust bila server
//! Rust membutuhkannya.

pub fn module_name() -> &'static str {
    "cli/scripts/buildMitm.js"
}

/// Tidak berlaku untuk build Rust saat ini: tidak ada yang dibangun.
pub fn run() -> i32 {
    println!("[9router-rs] buildMitm: not applicable to the Rust build — nothing built.");
    println!(
        "Upstream buildMitm.js bundled the JS MITM server (src/mitm/server.js) with esbuild into cli/app/src/mitm/; the Rust server does not use that bundle."
    );
    0
}
