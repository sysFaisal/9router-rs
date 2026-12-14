//! Port dari 9router `open-sse/utils/zstdCompat.js` (8 baris).
//!
//! JS asal memilih value berdasarkan runtime: `zlib.createZstdDecompress`
//! hanya ada dari Node 22.15; mengiklankan zstd di runtime yang tidak bisa
//! inflate memberi body mentah (issue #5539).
//!
//! ponytail (jujur soal dukungan): crate `reqwest` di repo ini dibangun
//! TANPA feature kompresi apa pun (`default-features = false`, features
//! `json/stream/socks/rustls-tls` — verifikasi `cargo tree -i reqwest`),
//! jadi tidak ada satu pun dari gzip/deflate/br/zstd yang di-decode reqwest
//! secara otomatis; nilai ini hanya teks header `Accept-Encoding` yang
//! dikirim executor ke upstream. Agar tidak berbohong, `ACCEPT_ENCODING`
//! di slice ini adalah cabang "tanpa zstd" asal persis juga:
//! `"gzip, deflate, br"`. Upgrade path: bila reqwest kelak diaktifkan
//! dengan feature `zstd` (butuh crate baru di Cargo.toml — di luar scope
//! slice ini), ganti nilai ini menjadi `"gzip, deflate, br, zstd"` persis
//! cabang pertama asal, dan cek lagi di sini.
//!
//! Mapping nama: `ACCEPT_ENCODING` tetap nama asal.

#![allow(dead_code)]

/// `ACCEPT_ENCODING` asal — lihat catatan dukungan di header modul.
pub const ACCEPT_ENCODING: &str = "gzip, deflate, br";

pub fn module_name() -> &'static str {
    "open-sse/utils/zstdCompat.js"
}
