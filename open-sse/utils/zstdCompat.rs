//! Port dari 9router `open-sse/utils/zstdCompat.js`.
//!
//! Upstream memilih berdasarkan kemampuan runtime Node: bila
//! `zlib.createZstdDecompress` ada (Node >= 22.15) ia mengiklankan
//! `"gzip, deflate, br, zstd"`, selain itu `"gzip, deflate, br"` —
//! mengiklankan zstd tanpa decoder memberi body mentah (issue #5539).
//! Cabang setara di port ini adalah himpunan yang benar-benar bisa
//! didekode reqwest: feature `gzip`/`deflate`/`br` aktif di Cargo.toml
//! dan tidak ada decoder zstd, jadi zstd tidak diiklankan.
//!
//! Mapping nama: `ACCEPT_ENCODING` tetap nama asal.

#![allow(dead_code)]

/// `ACCEPT_ENCODING` asal — lihat catatan dukungan di header modul.
pub const ACCEPT_ENCODING: &str = "gzip, deflate, br";

pub fn module_name() -> &'static str {
    "open-sse/utils/zstdCompat.js"
}
